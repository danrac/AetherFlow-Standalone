#[path = "studio_support/atmosphere_ui.rs"]
mod atmosphere_ui;
#[path = "studio_support/agent_manager.rs"]
mod agent_manager;
#[path = "studio_support/alpha.rs"]
mod alpha;
#[path = "studio_support/artwork_ui.rs"]
mod artwork_ui;
#[path = "studio_support/authoring.rs"]
mod authoring;
#[path = "studio_support/alignment.rs"]
mod alignment;
#[path = "studio_support/region_viewer.rs"]
mod region_viewer;
#[path = "studio_support/capability_tools.rs"]
mod capability_tools;
#[path = "studio_support/captions_ui.rs"]
mod captions_ui;
#[path = "studio_support/chroma_ui.rs"]
mod chroma_ui;
#[path = "studio_support/cloud_provider_setup.rs"]
mod cloud_provider_setup;
#[path = "studio_support/color_adjustments_ui.rs"]
mod color_adjustments_ui;
#[path = "studio_support/comp_gizmo.rs"]
mod comp_gizmo;
#[path = "studio_support/composition_nodes.rs"]
mod composition_nodes;
#[path = "studio_support/crash_report_ui.rs"]
mod crash_report_ui;
#[path = "studio_support/assistant_debug_command.rs"]
mod assistant_debug_command;
#[path = "studio_support/creative_assistant.rs"]
mod creative_assistant;
#[path = "studio_support/creative_assistant_story.rs"]
mod creative_assistant_story;
#[path = "studio_support/detail_preview.rs"]
mod detail_preview;
#[path = "studio_support/dictation.rs"]
mod dictation;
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
#[path = "studio_support/graph_canvas_common.rs"]
mod graph_canvas_common;
#[path = "studio_support/graph_speed.rs"]
mod graph_speed;
#[path = "studio_support/graph_tangents.rs"]
mod graph_tangents;
#[path = "studio_support/graph_multi.rs"]
mod graph_multi;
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
#[path = "studio_support/mograph_graph.rs"]
mod mograph_graph;
#[path = "studio_support/mograph_spatial.rs"]
mod mograph_spatial;
#[path = "studio_support/narration_insert.rs"]
mod narration_insert;
#[path = "studio_support/motion_adjust.rs"]
mod motion_adjust;
#[path = "studio_support/motion_revision.rs"]
mod motion_revision;
#[path = "studio_support/picture_transition.rs"]
mod picture_transition;
#[path = "studio_support/cutaway_transition.rs"]
mod cutaway_transition;
#[path = "studio_support/template_adapt.rs"]
mod template_adapt;
#[path = "studio_support/template_variants.rs"]
mod template_variants;
#[path = "studio_support/node_editor.rs"]
mod node_editor;
#[cfg(target_os = "macos")]
#[path = "studio_support/open_documents.rs"]
mod open_documents;
#[path = "studio_support/profiler.rs"]
mod profiler;
#[path = "studio_support/scopes.rs"]
mod scopes;
#[cfg(test)]
#[path = "studio_support/panel_stack.rs"]
mod panel_stack;
#[path = "studio_support/pen.rs"]
mod pen;
#[path = "studio_support/playback_metrics.rs"]
mod playback_metrics;
#[path = "studio_support/mask_transform.rs"]
mod mask_transform;
#[path = "studio_support/point_editor.rs"]
mod point_editor;
#[path = "studio_support/preview.rs"]
mod preview;
#[path = "studio_support/selection_overlay.rs"]
mod selection_overlay;
#[path = "studio_support/spatial_path_ui.rs"]
mod spatial_path_ui;
#[path = "studio_support/project_preview.rs"]
mod project_preview;
#[path = "studio_support/media_relink_ui.rs"]
mod media_relink_ui;
#[path = "studio_support/project_properties.rs"]
mod project_properties;
#[path = "studio_support/properties_layout.rs"]
mod properties_layout;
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
#[path = "studio_support/shader_panel.rs"]
mod shader_panel;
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
#[path = "studio_support/wireframe_viewer.rs"]
mod wireframe_viewer;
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

/// Shared native-macOS and fallback menu definition. Every item names a
/// supported native creation command; no unsupported lights or meshes are
/// advertised as placeholders.
const LAYER_CREATION_SUBMENUS:&[(&str,&[(&str,&str)])]=&[
    ("Primitives",&[
        ("new_cube","New 3D Cube"),
        ("new_sphere","New 3D Sphere"),
        ("new_cylinder","New 3D Cylinder"),
        ("new_plane","New 3D Plane"),
        ("new_curve3d","New 3D Curve"),
        ("new_curve3d_circle","New 3D Circle Curve"),
    ]),
    ("Lighting",&[
        ("new_directional_light","New Directional Light"),
        ("new_point_light","New Point Light"),
        ("new_spotlight","New Spotlight"),
        ("new_area_light","New Area Light"),
        ("new_ambient_light","New Ambient Light"),
    ]),
];

#[derive(Clone,Debug,serde::Serialize)]
struct PreviewRequestContext {
    mode:&'static str,
    route:&'static str,
    effective_stage:&'static str,
    idle_divisor:u32,
    adaptive_admitted:bool,
    native_reduced_supported:bool,
    interaction:bool,
    reason:&'static str,
    deferrable_refinement:bool,
}
/// Complete, immutable render-work recipe. The camera transform is applied
/// to the exact source revision only on the worker for a captured foreground
/// gesture. The eager path uses exactly this helper; no quality, dependency
/// or document validation bypass and no accepted-preview enrollment.
#[derive(Clone,Copy)]
struct PreviewWorkRecipe{
    stage:preview::AdaptiveStage,interaction:bool,hardware:Option<bool>,layout:bool,layout_fog:bool,layout_contact:[u8;2],
    layout_motion_lod:Option<f64>,adaptive_native_authored:bool,resident_stage:bool,
}
impl PreviewWorkRecipe{
    fn prepare(self,source:&Document,view:Option<&aetherflow_headless::editor_camera::Navigation>)->aetherflow_headless::Result<Document>{
        let mut work=match view{Some(nav)=>aetherflow_headless::editor_camera::preview_document(source,nav)?,None=>source.clone()};
        self.stage.apply(&mut work);
        if self.stage==preview::AdaptiveStage::Proxy&&self.interaction{
            aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut work);
        }
        if let Some(fog)=self.hardware{aetherflow_headless::scene_render_settings::request_hardware_viewport(&mut work,fog);}
        if self.layout{
            aetherflow_headless::scene_render_settings::request_layout_viewport(&mut work);
            aetherflow_headless::scene_render_settings::request_layout_fog_preview(&mut work,self.layout_fog);
            aetherflow_headless::scene_render_settings::request_layout_contact(&mut work,self.layout_contact[0],self.layout_contact[1]);
            if let Some(zoom)=self.layout_motion_lod{aetherflow_headless::scene_render_settings::request_layout_motion_lod(&mut work,zoom);}
            if self.interaction&&self.stage==preview::AdaptiveStage::Proxy{
                aetherflow_headless::scene_render_settings::request_layout_motion_raster(&mut work);
            }
        }
        if self.adaptive_native_authored{render::request_adaptive_native_viewport(&mut work);}
        render::configure_resident_scene_stage_preview(&mut work,self.resident_stage);
        Ok(work)
    }
}
struct RenderRequest {
    guide_overlay: bool,
    divisor: u32,
    preview_context:Option<PreviewRequestContext>,
    display_extent: [u32; 2],
    resident_frame: Option<Arc<aetherflow_headless::gpu_frame::GpuFrame>>,
    accepted:Option<Arc<aetherflow_headless::capabilities::dispatch::AcceptedPreview>>,
    view: Option<aetherflow_headless::editor_camera::Navigation>,
    priority: RenderPriority,
    ticket: RenderTicket,
    generation: u64,
    /// Exact prepared work document, or immutable source revision while
    /// deferred_camera is present. Only the native worker can materialize
    /// the deferred source before rendering.
    doc: Arc<Document>,
    deferred_camera:Option<PreviewWorkRecipe>,
    revision: u64,
    frame: i64,
    session: u64,
    started: Instant,
}
impl RenderRequest{
    fn materialize_deferred_camera(&mut self,cancelled:&dyn Fn()->bool)->Result<(),String>{
        let Some(recipe)=self.deferred_camera.take() else{return Ok(());};
        if cancelled(){return Err("preview render superseded".into());}
        if self.priority!=RenderPriority::Foreground||self.view.is_none()||!recipe.interaction
            ||recipe.stage!=preview::AdaptiveStage::Proxy||recipe.resident_stage
            ||self.accepted.is_some()||self.resident_frame.is_some(){
            return Err("Invalid deferred camera preview envelope".into());
        }
        let _profile=aetherflow_headless::profile_capture::scope("Studio worker / deferred camera work-document preparation");
        let prepared=recipe.prepare(&self.doc,self.view.as_ref()).map_err(|e|e.to_string())?;
        if cancelled(){return Err("preview render superseded".into());}
        self.doc=Arc::new(prepared);
        Ok(())
    }
}
/// Captured only after the actual foreground channel accepts the request.
#[derive(Clone, Copy)]
struct PendingRenderActivity {
    key: (u64,u64,i64),
    ticket: RenderTicket,
    generation: u64,
    quality: transport::RenderActivityQuality,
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
        Option<Arc<aetherflow_headless::capabilities::dispatch::AcceptedPreview>>,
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
/// An active interaction is a distinct worker domain, not a new document
/// on every pointer sample. Only the captured camera gesture may coalesce
/// navigation poses. All other render scope fields remain exact.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CameraMotionScope {
    frame: i64,
    drag_generation: u64,
    pilot_camera: Option<String>,
    authored_divisor: u32,
}
#[derive(Clone, Debug, PartialEq)]
struct RenderScopeKey {
    guide_overlay: bool,
    session: u64,
    revision: u64,
    divisor: u32,
    stage: preview::AdaptiveStage,
    adaptive_reduced:bool,
    layout:bool,
    hardware:Option<bool>,
    layout_fog:bool,
    layout_contact:[u8;2],
    wireframe:bool,
    display_extent: [u32; 2],
    view: Option<aetherflow_headless::editor_camera::Navigation>,
    camera_motion: Option<CameraMotionScope>,
    // Held timeline scrub owns one live proxy; release re-enters exact frame scope.
    scrub_motion: bool,
}
impl RenderScopeKey {
    fn same_worker_scope(&self,other:&Self)->bool {
        self.session==other.session && self.revision==other.revision
            && self.divisor==other.divisor && self.stage==other.stage
            && self.adaptive_reduced==other.adaptive_reduced && self.layout==other.layout && self.hardware==other.hardware && self.layout_fog==other.layout_fog && self.layout_contact==other.layout_contact && self.wireframe==other.wireframe && self.display_extent==other.display_extent
            && self.camera_motion==other.camera_motion
            && self.scrub_motion==other.scrub_motion && self.guide_overlay==other.guide_overlay
            && (self.camera_motion.is_some() || self.view==other.view)
    }
}
#[derive(Clone, Debug, PartialEq)]
struct ResidentPreviewFrameKey {
    guide_overlay: bool,
    session: u64,
    revision: u64,
    frame: i64,
    divisor: u32,
    stage: preview::AdaptiveStage,
    adaptive_reduced:bool,
    layout:bool,
    hardware:Option<bool>,
    layout_fog:bool,
    layout_contact:[u8;2],
    view: Option<aetherflow_headless::editor_camera::Navigation>,
}
impl ResidentPreviewFrameKey {
    fn displayed(
        &self,resident:Option<&Self>,shown:Option<(u64,u64,i64)>,
        native:Option<(u64,u64,i64)>,shown_view:Option<&aetherflow_headless::editor_camera::Navigation>,
        output_extent:Option<[u32;2]>,required_extent:[u32;2],
    )->bool {
        let key=(self.session,self.revision,self.frame);
        resident==Some(self) && shown==Some(key) && native==Some(key)
            && shown_view==self.view.as_ref() && output_extent==Some(required_extent)
    }
}
// Only a registered Viewer resident owns the media monitor. Requests may
// retain the raw frame for native preparation, but cannot retain the display
// lease after the owner/route has replaced or closed it.
struct AcceptedDisplayLease(Arc<aetherflow_headless::capabilities::dispatch::AcceptedPreview>);
impl Drop for AcceptedDisplayLease {
    fn drop(&mut self) { self.0.invalidate(); }
}
struct ResidentPreviewFrame {
    key: ResidentPreviewFrameKey,
    frame: Arc<aetherflow_headless::gpu_frame::GpuFrame>,
    accepted:Option<Arc<aetherflow_headless::capabilities::dispatch::AcceptedPreview>>,
    accepted_display_lease:Option<Arc<AcceptedDisplayLease>>,
}
#[derive(Clone)]
enum Action {
    New,
    Example(Box<Document>),
    Recovered(Box<Document>),
    Open(PathBuf),
    OpenOrigin(PathBuf,aetherflow_headless::provenance::Origin,bool),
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
    render_engine: aetherflow_headless::scene_render_settings::Settings,
    motion_blur: aetherflow_headless::document::MotionBlur,
    viewer_background: Option<[u8;3]>,
    name: String,
    width: u32,
    height: u32,
    fps: Time,
    seconds: f64,
    error: String,
    inspector_blocker: Option<String>,
    // Per-open state: never load remembered expanded panels into a new modal.
    render_sections: [bool;7],
    motion_section: bool,
    reset_scroll: bool,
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

fn settings_dialog_actions(ui: &mut egui::Ui, confirm_enabled:bool) -> (bool, bool) {
    ui.separator();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let ok = ui
            .add_enabled(confirm_enabled,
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
struct StartupLoading {
    status: String,
    failure: Option<String>,
    receiver: Option<std::sync::mpsc::Receiver<ux::StartupEffectsEvent>>,
    project: Option<PathBuf>,
    operator_mcp: Option<aetherflow_headless::capabilities::operator_launch::Plan>,
}
struct Studio {
    region_viewer:region_viewer::State,
    crash_reports: crash_report_ui::State,
    particle_bake_job: Option<workspace::ParticleBakeJob>,
    recovery: recovery_ui::State,
    scripts: scripts_ui::State,
    capability_tools: capability_tools::State,
    creative_assistant: creative_assistant::State,
    template_adapt: template_adapt::State,
    agent_manager: agent_manager::State,
    #[cfg(target_os = "macos")]
    storyboard: storyboard_ui::State,
    captions: captions_ui::State,
    project_selection: String,
    item_editor: Option<workspace::ItemDraft>,
    expanded_layers: std::collections::BTreeSet<String>,
    layer_drag: Option<workspace::LayerDrag>,
    visibility_paint: Option<timeline_columns::VisibilityPaint>,
    timeline_scrub: bool,
    last_timeline_scrub: Option<Instant>,
    clip_drag: Option<workspace::ClipDrag>,
    layer_marquee: Option<workspace::LayerMarquee>,
    project_drag: Option<workspace::ProjectDrag>,
    timeline_drop: Rect,
    rotation: f64,
    anchor: [f64; 2],
    authoring: authoring::State,
    alignment: alignment::State,
    scale: [f64; 2],
    audio: Option<workspace::AudioPlayback>,
    audio_key: Option<(u64, u64, Instant, i64)>,
    #[cfg(target_os = "macos")]
    menus: Option<menus::Menus>,
    show_inspector: bool,
    shader_open: bool,
    shader_previews: shader_panel::PreviewCache,
    material_delete: Option<(u64,u64,String,u64)>,
    show_layers: bool,
    show_help: bool,
    show_splash: bool,
    // Global viewer presentation toggle; None preserves legacy per-source default.
    viewer_checker: Option<bool>,
    startup_loading: Option<StartupLoading>,
    update_check: Option<release_updates::State>,
    app_version: String,
    splash_texture: Option<NativePreviewTexture>,
    splash_logo: Option<NativePreviewTexture>,
    splash_texture_attempts: u8,
    splash_logo_attempts: u8,
    show_diagnostics: bool,
    profiler: profiler::State,
    scopes: scopes::State,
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
    proxy_verification: Option<workspace::ProxyVerification>,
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
    pending_render_activity: Option<PendingRenderActivity>,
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
    native_node_inspector_preview: Option<NativePreviewTexture>,
    native_node_item_preview: Option<NativePreviewTexture>,
    native_project_preview: Option<NativePreviewTexture>,
    native_detail_preview: Option<NativePreviewTexture>,
    native_item_preview: Option<NativePreviewTexture>,
    native_roto_preview: Option<NativePreviewTexture>,
    native_roto_provisional: Option<NativePreviewTexture>,
    native_tracking_preview: Option<NativePreviewTexture>,
    native_chroma_preview: Option<NativePreviewTexture>,
    native_preview_key: Option<(u64, u64, i64)>,
    preview_composition: Option<String>,
    preview_divisor: u32,
    preview_display_extent: [u32; 2],
    preview_display_zoom: f32,
    preview_cache_display_extent:[u32;2],
    adaptive_viewport:preview::AdaptiveViewport,
    viewport_layout:bool,
    viewport_hardware:bool,
    viewport_hardware_fog:bool,
    viewport_layout_fog:bool,
    viewport_layout_contact:[u8;2],
    viewport_wireframe:bool,
    viewport_3d_controls:bool,
    wireframe_overlay:wireframe_viewer::State,
    viewport_layout_lod:bool,
    preview_editor: Option<aetherflow_headless::editor_camera::Navigation>,
    shown_editor: Option<aetherflow_headless::editor_camera::Navigation>,
    pen: pen::State,
    mask_transform: Option<mask_transform::MaskTransform>,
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
        self.stop_capability_tools();
        self.capability_tools.host.cancel_all();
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
        self.scopes.cancel();
        self.preview_cache.purge();
        self.detail.cancel_pending();
        self.project_preview.cancel_pending();
        self.shader_previews.cancel_pending();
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
        self.release_design_preview_archive();
        self.authoring.nodes.workflows.cancel_gpu_preview();
        let previews = self.take_native_previews();
        if let Some(state) = self.gpu_render_state.as_ref() {
            release_native_previews(&mut state.renderer.write(), previews);
        }
    }

    fn take_native_previews(&mut self) -> [Option<NativePreviewTexture>; 19] {
        [
            self.capability_tools.texture.take(),
            self.region_viewer.reset(),
            self.wireframe_overlay.reset(),
            self.native_preview.take(),
            self.native_node_preview.take(),
            self.native_workflow_preview.take(),
            self.native_node_inspector_preview.take(),
            self.native_node_item_preview.take(),
            self.native_project_preview.take(),
            self.native_detail_preview.take(),
            self.native_item_preview.take(),
            self.native_roto_preview.take(),
            self.native_roto_provisional.take(),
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
    #[serde(skip_serializing_if="Option::is_none")]
    preview_context:Option<PreviewRequestContext>,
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
        false,
        cancelled,
    )
    .map(|(display, report, _)| (display, report))
}

#[cfg(test)]
fn render_preview_worker_frame_with_resident_source(
    doc: &Document,
    time: Time,
    divisor: u32,
    display_extent: [u32; 2],
    resident_frame: Option<Arc<aetherflow_headless::gpu_frame::GpuFrame>>,
    profiler_gpu_timestamps: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        PreviewWorkerReport,
        Arc<aetherflow_headless::gpu_frame::GpuFrame>,
    ),
    String,
> {
    render_preview_worker_frame_with_guide(doc,time,divisor,display_extent,resident_frame,profiler_gpu_timestamps,false,cancelled)
}

fn render_preview_worker_frame_with_guide(
    doc: &Document,
    time: Time,
    divisor: u32,
    display_extent: [u32; 2],
    resident_frame: Option<Arc<aetherflow_headless::gpu_frame::GpuFrame>>,
    profiler_gpu_timestamps: bool,
    guide_overlay: bool,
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
    let (degraded,missing)=aetherflow_headless::missing_effects::effective_preview(doc);
    let doc=degraded.as_ref().unwrap_or(doc);
    // Never adopt/cache a raw authored frame as this degraded result.
    let resident_frame=if missing.is_empty()&&aetherflow_headless::scene_render_settings::hardware_requested(doc).is_none(){resident_frame}else{None};

    let profile_started = Instant::now();
    let resource_context = aetherflow_headless::gpu_context::shared().ok();
    let resource_baseline = resource_context
        .as_ref()
        .and_then(|context| context.reset_gpu_resource_high_water().ok());
    let env_gpu_timestamps = std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some();
    let capture_gpu_timestamps = env_gpu_timestamps || profiler_gpu_timestamps;
    let (timestamp_scope, pass_timestamp_scope, mut timestamp_capability, mut pass_timestamp_capability) =
        if capture_gpu_timestamps {
            let context =
                aetherflow_headless::gpu_context::shared().map_err(|error| error.to_string())?;
            let mut queue_status = context.queue_timestamp_status().to_owned();
            let mut pass_status = context.pass_timestamp_status().to_owned();
            let queue = match context.begin_gpu_queue_timestamp_scope() {
                Ok(scope) => scope,
                Err(error) if env_gpu_timestamps => return Err(error.to_string()),
                Err(error) => { queue_status = format!("query unavailable: {error}"); None }
            };
            let pass = match context.begin_gpu_pass_timestamp_scope() {
                Ok(scope) => scope,
                Err(error) if env_gpu_timestamps => return Err(error.to_string()),
                Err(error) => { pass_status = format!("query unavailable: {error}"); None }
            };
            (queue, pass, queue_status, pass_status)
        } else {
            (None, None, "disabled".to_owned(), "disabled".to_owned())
        };
    aetherflow_headless::gpu_effects::clear_reports();
    aetherflow_headless::gpu_particles::clear_reports();
    aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
    aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
    aetherflow_headless::media::reset_gpu_media_source_counters();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(pass_timestamp_scope.is_some() || env_gpu_timestamps);
    render::reset_gpu_vector_frame_cache_stats();

    let source_counters_before = aetherflow_headless::media::gpu_media_source_counters();
    let source_frame_reused = resident_frame.is_some();
    let render_started = Instant::now();
    let mut hardware_work=None;
    let mut layout_fog_work=None;
    let mut layout_motion_work=None;
    let frame = match resident_frame {
        Some(frame) => frame,
        None if aetherflow_headless::scene_render_settings::hardware_requested(doc).is_some()=>{
            let (frame,work)=render::at_time_gpu_hardware_preview_cancelable(doc,time,divisor,cancelled).map_err(|error|error.to_string())?;
            hardware_work=Some(work);Arc::new(frame)
        }
        None if aetherflow_headless::scene_render_settings::layout_motion_raster_requested(doc)&&matches!(divisor,2|4)=>{
            let (frame,work)=render::at_time_gpu_layout_motion_preview_cancelable(doc,time,divisor,cancelled).map_err(|error|error.to_string())?;
            layout_motion_work=Some(work);Arc::new(frame)
        }
        None if aetherflow_headless::scene_render_settings::layout_requested(doc)=>{
            let (frame,stats)=render::at_time_gpu_preview_with_fog_report(doc,time,divisor,cancelled).map_err(|error|error.to_string())?;
            layout_fog_work=Some(stats);Arc::new(frame)
        }
        None => Arc::new(render::at_time_gpu_preview_cancelable(doc, time, divisor, cancelled).map_err(|error| error.to_string())?),
    };
    let render_wall_ms = if source_frame_reused {
        0.0
    } else {
        render_started.elapsed().as_secs_f64() * 1000.0
    };
    let mask_rasterization =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    let source_counters = aetherflow_headless::media::gpu_media_source_counters();
    let display_started = Instant::now();
    let display_extent = [
        display_extent[0].clamp(1, frame.width()),
        display_extent[1].clamp(1, frame.height()),
    ];
    let overlay=if guide_overlay {Some(aetherflow_headless::guide_layer::overlay(doc,time,divisor,&frame,cancelled).map_err(|e|e.to_string())?)}else{None};
    let display = aetherflow_headless::gpu_display::prepare_viewer_sized_with_tone(
        overlay.as_ref().unwrap_or(&frame),
        display_extent[0],
        display_extent[1],
        aetherflow_headless::color_finishing::proof(doc,&doc.composition().id),aetherflow_headless::color_finishing::display_tone(doc),
        cancelled,
    )
    .map_err(|error| error.to_string())?;
    let display_wall_ms = display_started.elapsed().as_secs_f64() * 1000.0;
    let pass_timestamp_report = match pass_timestamp_scope {
        Some(scope) => match scope.finish() {
            Ok(report) => report,
            Err(error) if env_gpu_timestamps => return Err(error.to_string()),
            Err(error) => {
                pass_timestamp_capability = format!("query resolve unavailable: {error}");
                aetherflow_headless::gpu_context::GpuPassTimestampReport::default()
            }
        },
        None => aetherflow_headless::gpu_context::GpuPassTimestampReport::default(),
    };
    let gpu_queue_ms = match timestamp_scope {
        Some(scope) => match scope.finish() {
            Ok(ms) => Some(ms),
            Err(error) if env_gpu_timestamps => return Err(error.to_string()),
            Err(error) => { timestamp_capability = format!("query resolve unavailable: {error}"); None }
        },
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
    let backend=if let Some(work)=hardware_work{
        format!("Fast Preview · {backend} · {} reduced native groups · {} full-raster fallbacks · fog {} · non-exact",
            work.native_scene_groups,work.full_raster_fallbacks,
            if aetherflow_headless::scene_render_settings::hardware_requested(doc)==Some(true){format!("{} depth-clipped · {} no geometry · {} omitted (no coherent depth)",work.fog.clipped,work.fog.no_geometry,work.fog.omitted_no_coherent_depth)}else{"off".into()})
    }else if let Some(work)=layout_motion_work{
        format!("Layout motion · {backend} · {} reduced native groups · {} native raster pixels · {} ordinary-route fallbacks · fog {}",
            work.native_scene_groups,work.native_scene_pixels,work.full_raster_fallbacks,
            if doc.extensions.get("org.aetherflow.layout-volume-preview").and_then(|v|v.as_bool())==Some(true){format!("{} depth-clipped · {} no geometry · {} omitted",work.fog.clipped,work.fog.no_geometry,work.fog.omitted_no_coherent_depth)}else{"off".into()})
    }else if let Some(fog)=layout_fog_work.filter(|f|f.clipped+f.no_geometry+f.omitted_no_coherent_depth>0){
        format!("Layout · {backend} · fog {} depth-clipped · {} no geometry · {} omitted (no coherent native depth)",fog.clipped,fog.no_geometry,fog.omitted_no_coherent_depth)
    }else{backend};
    let target_frame_bytes = (target_width as u64)
        .saturating_mul(target_height as u64)
        .saturating_mul(16);
    let display_bytes = (display.width() as u64)
        .saturating_mul(display.height() as u64)
        .saturating_mul(4);
    let timestamp_status = if !capture_gpu_timestamps {
        "disabled".to_owned()
    } else if let Some(milliseconds) = gpu_queue_ms {
        format!("{milliseconds:.3}ms queue interval")
    } else {
        format!("unavailable ({timestamp_capability})")
    };
    let pass_timestamp_status = if !capture_gpu_timestamps {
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
        preview_context:None,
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
        gpu_pass_timestamp_status: if !capture_gpu_timestamps {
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

#[cfg(test)]
fn worker(ctx: egui::Context) -> (RenderSenders, RenderResultReceiver, RenderEpochs) {
    worker_with_profiler(ctx, Arc::new(profiler::Capture::default()))
}
fn worker_with_profiler(ctx: egui::Context, capture: Arc<profiler::Capture>) -> (RenderSenders, RenderResultReceiver, RenderEpochs) {
    let epochs = RenderEpochs::default();
    let (senders, requests) = render_queue(epochs.clone());
    let (results, rx) = render_result_queue();
    let worker_epochs = epochs.clone();
    std::thread::spawn(move || {
        while let Some(mut r) = requests.recv() {
            let deferrable=r.accepted.is_none()&&r.preview_context.as_ref()
                .is_some_and(|p|p.route=="timeline"&&p.reason!="cached_transport"&&!p.interaction
                    &&(r.priority==RenderPriority::Background||p.deferrable_refinement));
            // Latch a cooperative yield even if the assistant finishes before
            // the worker returns. Only the corresponding speculative ticket
            // is retired; foreground/explicit RAM and existing accepted-frame
            // ownership checks are unchanged.
            let yielded=std::cell::Cell::new(false);
            let result = if !worker_epochs.is_work_current(r.ticket) {
                RenderOutcome::Superseded
            } else {
                let rendered = aetherflow_headless::native_render_admission::with_background_viewer(deferrable,|| {
                    let ticket=r.ticket;
                    let cancelled = || {
                        if aetherflow_headless::native_render_admission::background_should_yield(){yielded.set(true);}
                        yielded.get()||!worker_epochs.is_work_current(ticket)
                    };
                    let _preview_permit = worker_epochs
                        .acquire_preview_job(&cancelled)
                        .ok_or_else(|| "preview render superseded".to_owned())?;
                    if cancelled() {
                        return Err("preview render superseded".into());
                    }
                    let profile_ticket = capture.ticket();
                    let queued_ms = profile_ticket.map(|_| r.started.elapsed().as_secs_f64() * 1000.);
                    let stage_capture = profile_ticket.map(|_| aetherflow_headless::profile_capture::begin());
                    r.materialize_deferred_camera(&cancelled)?;
                    let time = evaluate::frame_time(r.doc.composition(), r.frame)
                        .map_err(|e| e.to_string())?;
                    let worker_stats_before =
                        aetherflow_headless::plugin_api::cpu_effect_worker_stats();
                    let interactive_optics=r.priority==RenderPriority::Foreground&&r.preview_context.as_ref()
                        .is_some_and(|p|p.route=="timeline"&&p.reason!="cached_transport"&&p.mode!="layout"&&p.mode!="fast_preview");
                    // Revalidate the exact raw accepted frame on the native
                    // worker, never a UI/cross-owner render bypass. Its Guide
                    // and color presentation are prepared through the same
                    // existing display worker; stale bytes fall back live.
                    let offered=r.accepted.take();let had_offer=offered.is_some();
                    let accepted_raw=offered.as_ref().and_then(|p|p.frame_if_current(&r.doc,r.session,r.revision,r.frame,r.divisor,&cancelled));
                    let mut accepted=if accepted_raw.is_some(){offered}else{
                        if let Some(p)=offered{p.invalidate();ctx.request_repaint();}None
                    };
                    let normal_source=r.resident_frame.take();
                    let normal_source=if had_offer{drop(normal_source);None}else{normal_source};
                    let render_source=|frame|aetherflow_headless::gpu_context::with_interactive_scene_pacing(interactive_optics,||
                        render_preview_worker_frame_with_guide(&r.doc,time,r.divisor,r.display_extent,frame,
                            profile_ticket.is_some_and(|ticket| ticket.gpu_timestamps()),r.guide_overlay,&cancelled));
                    let adopted_result=render_source(accepted_raw.or(normal_source));
                    let (mut display,mut backend,mut resident_frame)=match adopted_result{
                        Ok(v)=>v,
                        Err(error) if accepted.is_some()=>{
                            // Release the one optional source before using the
                            // ordinary renderer/admission. No budget bypass or
                            // stale display when Guide/display preparation fails.
                            if let Some(p)=accepted.take(){p.invalidate();ctx.request_repaint();}
                            if cancelled(){return Err(error);}
                            render_source(None)?
                        },
                        Err(error)=>return Err(error),
                    };
                    if accepted.as_ref().is_some_and(|p|!p.still_current(&r.doc,r.session,r.revision,r.frame,r.divisor,&cancelled)){
                        if let Some(p)=accepted.take(){p.invalidate();ctx.request_repaint();}
                        if cancelled(){return Err("preview render superseded".into());}
                        drop(display);drop(resident_frame);
                        (display,backend,resident_frame)=render_source(None)?;
                    }
                    if accepted.is_some(){
                        backend.status.push_str(" · accepted exact native source");
                    }
                    backend.telemetry.preview_context=r.preview_context.clone();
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
                    if let Some(ticket) = profile_ticket {
                        let stages = stage_capture.map(|s| s.finish_report()).unwrap_or_default();
                        capture.record(ticket, r.frame, r.revision, matches!(r.priority, RenderPriority::Background),
                            r.divisor, r.started.elapsed().as_secs_f64() * 1000.,
                            queued_ms.unwrap_or_default(), worker_epochs.is_work_current(r.ticket),
                            backend.telemetry, stages);
                    }
                    Ok((display, backend.status, resident_frame,accepted))
                });
                if yielded.get(){RenderOutcome::Superseded}
                else if !worker_epochs.is_scope_current(r.ticket) {
                    RenderOutcome::Superseded
                } else {
                    match rendered {
                        Ok((image, backend, frame,accepted)) => {
                            RenderOutcome::ReadyGpu(image, backend, frame,accepted)
                        }
                        Err(error) if !worker_epochs.is_work_current(r.ticket) => {
                            let _ = error;
                            RenderOutcome::Superseded
                        }
                        Err(error) => RenderOutcome::Failed(error),
                    }
                }
            };
            if matches!(&result, RenderOutcome::Superseded)&&!yielded.get() {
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
    fn new(cc: &eframe::CreationContext<'_>, previous_crash_report: Option<PathBuf>, operator_mcp: Option<aetherflow_headless::capabilities::operator_launch::Plan>, paired:Option<aetherflow_headless::capabilities::paired_operator::Policy>) -> Self {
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
        let capture = Arc::new(profiler::Capture::default());
        let (tx, rx, render_epochs) = worker_with_profiler(cc.egui_ctx.clone(), capture.clone());
        let explicit_base=std::env::args_os().skip(1)
            .find(|argument| !argument.to_str().is_some_and(|v|v.starts_with("--plugin-sandbox="))).map(PathBuf::from);
        let base = explicit_base.clone()
            .or_else(||paired.as_ref().filter(|p|p.reopen_on_launch).map(|p|p.project.clone()))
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
        let startup = operator_mcp.as_ref().map(|p|p.project.clone()).or_else(||base.is_file().then(||base.clone()));
        let directory = if startup.is_some() {
            base.parent()
                .unwrap_or(std::path::Path::new("."))
                .to_path_buf()
        } else {
            base
        };
        let mut studio = Self::from_startup_parts(tx, rx, directory);
        studio.load_remembered_pairing(paired);
        studio.gpu_render_state = cc.wgpu_render_state.clone();
        if let Some(error) = gpu_startup_error {
            studio.status = format!("GPU preview unavailable: {error}");
        }
        studio.crash_reports.previous_report = previous_crash_report;
        studio.render_epochs = render_epochs;
        studio.profiler.capture = capture;
        // The untouched startup example must not block a Finder open as unsaved work.
        studio.session.saved(&studio.session.snapshot());
        studio.load_startup_preferences();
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
        studio.apply_interface_appearance(&cc.egui_ctx);
        #[cfg(target_os = "macos")]
        match menus::Menus::new(cc.egui_ctx.clone()) {
            Ok(menus) => studio.menus = Some(menus),
            Err(e) => studio.status = format!("Menus unavailable: {e}"),
        }
        // No project render, plugin execution or input before the freshly
        // painted startup card and verified registry initialization.
        studio.show_splash = true;
        studio.startup_loading = Some(StartupLoading {
            status: "Preparing workspace…".into(), failure: None,
            receiver: None, project: startup, operator_mcp,
        });
        studio
    }
    // Keep the historical two-layer fixture available to existing offscreen
    // interaction tests. Real application launch uses the artist starter.
    fn from_parts(
        tx: impl Into<RenderSenders>,
        rx: impl Into<RenderResultReceiver>,
        base: PathBuf,
    ) -> Self {
        let mut document=editor::demo();editor::materialize_sources(&mut document).unwrap();
        Self::from_document_parts(tx,rx,base,document,"solid-red".into(),"Drag the violet solid, change a value, or press Space to play.".into())
    }
    fn from_startup_parts(
        tx:impl Into<RenderSenders>,rx:impl Into<RenderResultReceiver>,base:PathBuf,
    )->Self{
        let (document,selected,status)=match aetherflow_headless::starter::default_cube(){
            Ok((document,cube))=>(document,cube,"Default Cube · edit the native mesh, camera or light.".into()),
            Err(error)=>{
                // No old Motion Study fallback. Keep a usable blank project
                // and visible reason if a future native starter is invalid.
                let document=aetherflow_headless::starter::blank_project().unwrap_or_else(|_|editor::new_project());
                let selected=document.composition().layer_order.last().cloned().unwrap_or_default();
                (document,selected,format!("Default Cube could not open: {error}"))
            }
        };
        Self::from_document_parts(tx,rx,base,document,selected,status)
    }
    fn from_document_parts(
        tx:impl Into<RenderSenders>,rx:impl Into<RenderResultReceiver>,base:PathBuf,
        document:Document,selected:String,status:String,
    )->Self{
        Self {
            crash_reports: Default::default(),
            particle_bake_job: None,
            recovery: Default::default(),
            scripts: Default::default(),
            capability_tools: Default::default(),
            region_viewer:Default::default(),
            creative_assistant: Default::default(),
            template_adapt: Default::default(),
            agent_manager: Default::default(),
            #[cfg(target_os = "macos")]
            storyboard: Default::default(),
            captions: Default::default(),
            project_selection: String::new(),
            item_editor: None,
            expanded_layers: Default::default(),
            layer_drag: None,
            visibility_paint: None,
            timeline_scrub: false,
            last_timeline_scrub: None,
            clip_drag: None,
            layer_marquee: None,
            project_drag: None,
            timeline_drop: Rect::NOTHING,
            rotation: 0.,
            anchor: [0., 0.],
            authoring: Default::default(),
            alignment: Default::default(),
            scale: [1., 1.],
            audio: None,
            audio_key: None,
            #[cfg(target_os = "macos")]
            menus: None,
            show_inspector: true,
            shader_open: false,
            shader_previews: Default::default(),
            material_delete: None,
            show_layers: true,
            show_help: false,
            show_splash: false,
            viewer_checker: None,
            startup_loading: None,
            update_check: None,
            app_version: APP_VERSION.trim().to_owned(),
            splash_texture: None,
            splash_logo: None,
            splash_texture_attempts: 0,
            splash_logo_attempts: 0,
            show_diagnostics: false,
            profiler: Default::default(),
            scopes: Default::default(),
            workspace_generation: 0,
            history_gesture: None,
            history_user_phase: false,
            session: Session::new(document).unwrap(),
            settings: None,
            solid_draft: None,
            key_editor: None,
            export_dialog: false,
            export_first: 0,
            export_last: 95,
            export_job: None,
            alpha: Default::default(),
            proxy_verification: None,
            ux: Default::default(),
            last_export: None,
            selected,
            frame: 0,
            playing: false,
            play_start: Instant::now(),
            play_frame: 0,
            cache_intent: preview::CacheIntent::Idle,
            cache_cursor: 0,
            path: base.join("My Composition.afp").display().to_string(),
            target: None,
            status,
            pending: None,
            allow_close: false,
            tx: tx.into(),
            rx: rx.into(),
            requested: None,
            pending_render_activity: None,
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
            native_node_inspector_preview: None,
            native_node_item_preview: None,
            native_project_preview: None,
            native_detail_preview: None,
            native_item_preview: None,
            native_roto_preview: None,
            native_roto_provisional: None,
            native_tracking_preview: None,
            native_chroma_preview: None,
            native_preview_key: None,
            preview_composition: None,
            preview_divisor: 1,
            preview_display_extent: [0, 0],
            preview_display_zoom: 0.,
            preview_cache_display_extent:[0,0],
            adaptive_viewport:Default::default(),
            viewport_layout:false,
            viewport_hardware:false,
            viewport_hardware_fog:false,
            viewport_layout_fog:false,
            viewport_layout_contact:[0,10],
            viewport_wireframe:false,
            viewport_3d_controls:true,
            wireframe_overlay:Default::default(),
            viewport_layout_lod:false,
            preview_editor: None,
            shown_editor: None,
            pen: Default::default(),
            mask_transform: None,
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
    fn close_command_blocked(&self,ctx:&egui::Context)->bool{
        self.dialog_open()
            || self.authoring.live_layer.is_some()
            || self.ux.project_rename.is_some()
            || ctx.text_edit_focused()
            || egui::Popup::is_any_open(ctx)
            || !ctx.input(|i|i.focused)
    }
    fn dispatch(&mut self, id: &str, ctx: &egui::Context) {
        if id=="close" {
            // Cmd+Q must never run the contextual Cmd+W tab-close action.
            // Keep drafts/modal decisions intact and provide the reason if
            // a user must finish them before the normal window-close pipeline.
            if self.document_dialog_open(){
                self.status=if self.pending.is_some(){
                    "Choose Save and continue, Discard changes or Cancel in the open dialog before quitting.".into()
                }else{"Finish or cancel the open dialog before quitting (Escape to cancel where available).".into()};
                return;
            }
            if self.authoring.live_layer.is_some()||self.ux.project_rename.is_some(){
                self.status="Finish or cancel the active text or rename edit before quitting.".into();
                return;
            }
            // The splash alone is not a pending document operation.
            self.show_splash=false;
            // Existing native window-close pipeline handles dirty projects,
            // invalid Inspector fields, render queue and export cancellation.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if id=="close_window" {
            if self.close_command_blocked(ctx){return;}
            self.update_hover_panel(ctx);
            if self.timeline_tab_close_context() {
                self.close_active_comp_tab();
            }else{
                // Normal native window-close pipeline still owns the dirty
                // project prompt, queued export and cancellation behavior.
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }

        if self.material_delete.is_some() { return; }
        self.update_hover_panel(ctx);
        let text = self.authoring.live_layer.is_some() || ctx.egui_wants_keyboard_input();
        if self.composition_tab_suspended()
            && !id.starts_with("panel_")
            && !matches!(id,"new"|"new_comp"|"open"|"save"|"save_as"|"import"|"import_layered_psd"|"import_vector"|"collect"|"new_item"|"new_folder"|"edit_item"|"item_viewer"|"open_render_project"|"recover"|"crash_reports"|"preferences"|"project_settings"|"workspaces"|"runtime_manager"|"plugin_manager"|"render_queue"|"purge_cache"|"undo"|"redo"|"demo"|"rhythms"|"inspector"|"layers"|"reset"|"help"|"diagnostics")
            && !(self.ux.project_focus && matches!(id,"delete"|"select_all"|"deselect_all"|"copy"|"cut"|"paste"|"duplicate"))
            && !(text && matches!(id,"copy"|"cut"|"paste"|"select_all"|"undo"|"redo"))
        {
            self.status="Open a composition from Project to use this command".into();
            return;
        }
        if text && matches!(id, "delete" | "duplicate") {
            return;
        }
        if !text
            && !self.composition_tab_suspended()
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
            if matches!(id,"delete"|"cut"|"copy"|"duplicate")&&self.refuse_handle_only_command(){
                if id=="delete"{ctx.input_mut(|input|{input.consume_key(egui::Modifiers::NONE,egui::Key::Delete);input.consume_key(egui::Modifiers::NONE,egui::Key::Backspace);});}
                return;
            }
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
                "delete" if self.ux.hover_panel=="Timeline"&&self.authoring.shape_key.is_some()=>{
                    self.delete_shape_modifier_key();return;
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
        if !text&&!self.dialog_open()&&self.ux.hover_panel=="Node Editor"&&self.authoring.nodes.workflows.attached_mograph.is_some(){
            match id{
                "select_all"=>{self.select_all_mograph_graph_nodes();return;}
                "deselect_all"=>{self.deselect_mograph_graph_nodes();return;}
                "cut"=>{self.copy_mograph_graph_selection();self.delete_mograph_graph_selection();return;}
                _=>{}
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
            self.open_context_picker(ctx);
            return;
        }
        if let Some(kind) = id.strip_prefix("effect_") {
            self.apply_effect_to_selection(kind);
            return;
        }
        match id {
            "new_curve3d" => {let doc=self.session.shared_document();self.new_spatial_item(aetherflow_headless::curve3d::create(&doc));self.alpha.tool=alpha::Tool::Select;}
            "new_curve3d_circle" => {let doc=self.session.shared_document();self.new_spatial_item(aetherflow_headless::curve3d::create_preset(&doc,aetherflow_headless::curve3d::CurvePreset::Circle));self.alpha.tool=alpha::Tool::Select;}
            "convert_curve3d" => {let id=self.selected.clone();let doc=self.session.shared_document();self.new_spatial_item(aetherflow_headless::curve3d::convert_2d_layer(&doc,&id,self.time()));}
            "new_cube" | "new_sphere" | "new_cylinder" | "new_plane" => {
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
            "new_directional_light" | "new_point_light" | "new_spotlight" | "new_area_light" | "new_ambient_light" => {
                let before = self.session.revision();
                self.apply(vec![Command::AddSceneLight {
                    kind: if id=="new_ambient_light" {
                        aetherflow_headless::scene_lights::Kind::Ambient
                    } else if id == "new_area_light" {
                        aetherflow_headless::scene_lights::Kind::Area
                    } else if id == "new_spotlight" {
                        aetherflow_headless::scene_lights::Kind::Spot
                    } else if id == "new_point_light" {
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
            "effects" => self.show_effects_panel(),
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
            "new_null"|"new_null_3d" => match if id=="new_null_3d"{editor::new_null_3d(&self.session.snapshot().document)}else{editor::new_null(&self.session.snapshot().document)} {
                Ok((id, command)) => {
                    self.apply(vec![command]);
                    self.selected = id;
                    self.sync_fields();
                }
                Err(e) => self.status = e.to_string(),
            },
            "new_rectangle_shape" | "new_ellipse_shape" => {
                if self.flush_fields() {
                    match aetherflow_headless::shape_contents::create_item_layer(
                        &self.session.snapshot().document,
                        id == "new_ellipse_shape",
                    ) {
                        Ok((doc, source, layer)) => {
                            self.replace_project(doc);
                            self.project_selection = source;
                            self.select_layer(&layer);
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
            }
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
                self.shader_previews.cancel_pending();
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
                    .add_filter("AetherFlow render", &["png", "tif", "tiff", "exr", "mov", "mp4"])
                    .pick_file()
                {
                    self.open_source_from_render(&path,false,ctx);
                }
            }
            "open" => self.choose_open(ctx),
            "save" => {
                self.save(false);
            }
            "save_as" => {
                self.save(true);
            }
            "undo" => self.history(false),
            "redo" => self.history(true),
            "add" => self.open_solid_dialog(),
            "solid_settings" => self.edit_selected_solid_source(),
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
            "demo" => match aetherflow_headless::starter::stock_example(editor::demo()){Ok(d)=>self.action(Action::Example(Box::new(d)),ctx),Err(e)=>self.status=e.to_string()},
            "rhythms" => match aetherflow_headless::starter::stock_example(editor::rhythms()){Ok(d)=>self.action(Action::Example(Box::new(d)),ctx),Err(e)=>self.status=e.to_string()},
            "export" if self.flush_fields() => {
                self.playing = false;
                let (first, last) = timeline_layout::work_area(&self.session.snapshot().document);
                self.export_first = first;
                self.export_last = last.min(first + export::MAX_EXPORT_FRAMES - 1);
                self.enqueue_composition();
            }
            "png" if self.flush_fields() => {
                self.playing = false;
                let mut doc = self.session.snapshot().document;
                let format=export::image_format(&doc);
                let profile=aetherflow_headless::color_finishing::output(&doc);
                if let Err(e)=profile.validate_image(format){self.status=e.to_string();return;}
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Export current frame")
                    .add_filter(format.label(), &[format.extension()])
                    .set_file_name(format!("Frame {:04}.{}", self.frame,format.extension()))
                    .save_file()
                {
                    let valid_extension=path.extension().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(format.extension())||
                        (format.extension()=="tiff"&&s.eq_ignore_ascii_case("tif")));
                    if !valid_extension{self.status=format!("File extension must match {}",format.label());return;}
                    aetherflow_headless::provenance::attach(
                        &mut doc,
                        std::path::Path::new(&self.path),
                        self.ux.prefs.embed_project_path && self.target.as_ref().is_some_and(|(path,target)|path==&self.path && target.verify_saved().is_ok()),
                    );
                    aetherflow_headless::provenance::update_range(&mut doc,self.frame,self.frame);
                    let cancelled = AtomicBool::new(false);
                    self.status =
                        match aetherflow_headless::roto::preflight(&doc, self.frame, self.frame)
                            .and_then(|_| evaluate::frame_time(doc.composition(), self.frame))
                            .and_then(|time| render::at_time_gpu_cancelable(&doc, time, &|| false))
                            .and_then(|frame| {
                                export::gpu_image_bytes_profile_tone(
                                    &frame,
                                    format,
                                    profile,doc.composition().render_engine.tone_mapping,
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
                ui.heading("Create your first composition");
                for line in [
                    "1. Edit the default cube, camera and light, or use File → New for a blank composition.",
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
        #[cfg(debug_assertions)]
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

    /// Shared display-only toggle; an active native edit gesture must finish
    /// before its hit targets can disappear. Nothing enters scene identity.
    fn viewer_3d_controls_button(&mut self,ui:&mut egui::Ui,busy:bool){
        let response=ui.add_enabled_ui(!busy,|ui|icons::button(ui,icons::Icon::Controls3d,self.viewport_3d_controls,
            "3D Controls · show/hide viewport manipulators and transform controls; selection and render unchanged")).inner;
        #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("controls-3d-actual-hit-test"),(response.rect,ui.clip_rect())));
        if response.clicked(){self.viewport_3d_controls=!self.viewport_3d_controls;ui.ctx().request_repaint();}
    }

    fn composition_zoom_controls(&mut self,ui:&mut egui::Ui,mut graph_view:Option<(&mut f32,&mut Vec2)>){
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
                    // The authored navigation scale remains 0.1–8.0. Present
                    // a spacious editable percentage rather than clipped ratio.
                    let mut percentage=*zoom as f64*100.;
                    let response=ui.add(icons::Number::new(&mut percentage).fixed_width(72.)
                        .range(10. ..=800.).speed(5.).suffix("%"))
                        .on_hover_text("Composition zoom · click to type percentage");
                    if response.changed(){*zoom=(percentage/100.) as f32;}
                    #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-zoom-field-test"),(response.rect,ui.clip_rect(),response.id)));

    }

    fn composition_viewer_options(
        &mut self, ui: &mut egui::Ui, mut graph_view: Option<(&mut f32, &mut Vec2)>, guide_scope: Option<&str>,
    ) {
        if let Some((zoom,pan))=graph_view.as_mut(){self.composition_zoom_controls(ui,Some((&mut **zoom,&mut **pan)));}
        else{self.composition_zoom_controls(ui,None);}
        self.composition_viewer_options_after_zoom(ui,graph_view,guide_scope);
    }

    fn composition_viewer_options_after_zoom(
        &mut self,ui:&mut egui::Ui,graph_view:Option<(&mut f32,&mut Vec2)>,guide_scope:Option<&str>,
    ){
                    if graph_view.is_none()&&!self.alpha.item_view{
                        self.editor_camera_tools(ui);
                    }
                    if self.authoring.views.enabled&&self.viewport_3d_controls { self.four_view_tools(ui); }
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
                            "Preview resolution · Final refinements follow selected quality. Fast Preview and Layout render selected resolution directly when parked; motion may use a temporary reduced proxy. Static 2D, RAM preview and exports keep their own paths.",
                        );
                    if old_quality != self.ux.prefs.preview_divisor {
                        self.save_preferences();
                    }
                    if graph_view.is_none() && !self.alpha.item_view
                        && aetherflow_headless::scene_render_settings::hardware_scene(self.session.document()){
                        let layout_available=aetherflow_headless::scene_render_settings::layout_scene(self.session.document());
                        let mut mode=if self.viewport_hardware{1}else if self.viewport_layout&&layout_available{2}else{0};
                        let old_mode=mode;
                        let old_lod=self.viewport_layout_lod;let old_hardware_fog=self.viewport_hardware_fog;let old_layout_fog=self.viewport_layout_fog;let old_contact=self.viewport_layout_contact;
                        egui::ComboBox::from_id_salt("composition-viewport-render-mode").width(105.)
                            .selected_text(match mode{1=>"Fast Preview",2=>"Layout",_=>"Final"})
                            .show_ui(ui,|ui|{
                                ui.selectable_value(&mut mode,0,"Final").on_hover_text("Exact authored shaded Preview. Final export still uses the composition Final settings.");
                                ui.selectable_value(&mut mode,1,"Fast Preview").on_hover_text("Actual textures and basic lighting; advanced shadows/GI/AO/reflections/refraction, physical lens and motion blur omitted. No exact render evidence.");
                                ui.add_enabled_ui(layout_available,|ui|ui.selectable_value(&mut mode,2,"Layout")).inner.on_hover_text("Native neutral geometry in the active 3D composition, not material evidence.");
                                if mode==2{ui.checkbox(&mut self.viewport_layout_lod,"Motion LOD (preview)");ui.checkbox(&mut self.viewport_layout_fog,"Approx. depth fog");
                                    let mut on=self.viewport_layout_contact[0]>0;
                                    if ui.checkbox(&mut on,"Contact AO (screen space)").on_hover_text("Layout-only approximate contact shadows using visible native depth. Only actual fully opaque native pixels; partial alpha and special depth groups are excluded. No hidden/cross-group contacts. Independent wireframe overlays remain separate. Never exported.").changed(){self.viewport_layout_contact[0]=if on{90}else{0};}
                                    if on{ui.add(egui::Slider::new(&mut self.viewport_layout_contact[0],1..=100).text("Strength"));ui.add(egui::Slider::new(&mut self.viewport_layout_contact[1],1..=24).text("Radius (raster px)"));}}
                                if mode==1{ui.checkbox(&mut self.viewport_hardware_fog,"Approx. depth fog");}
                            }).response.on_hover_text("Viewer-only: Final = authored shaded Preview; Fast Preview = textured/basic lighting; Layout = neutral geometry. Optional homogeneous fog clips at proven opaque native geometry; partial-alpha/coverage pixels are left unchanged. Fog is omitted where native geometry has no coherent depth guide. It is not full volume; 2D/rain can retain their actual cost. Exports unchanged.");
                        if mode!=old_mode{
                            if mode==1{self.set_viewport_hardware(true);}else if mode==2{self.set_viewport_layout(true);}else{self.set_viewport_hardware(false);self.set_viewport_layout(false);}
                        }else if old_lod!=self.viewport_layout_lod||old_layout_fog!=self.viewport_layout_fog||old_contact!=self.viewport_layout_contact||old_hardware_fog!=self.viewport_hardware_fog{
                            self.clear_viewport_mode_cache();
                        }
                    }
                    // Selected parked resolution is the control; the
                    // effective adaptive stage belongs in the Profiler.
                    // Right-side review and guide tools. When the dock is narrow,
                    // the existing horizontal toolbar scrolling keeps their order.
                    let comp_tools=graph_view.is_none();
                    let show_wire=comp_tools&&!self.alpha.item_view&&aetherflow_headless::scene_render_settings::hardware_scene(self.session.document());
                    let show_path=comp_tools&&!self.authoring.views.enabled;
                    if comp_tools {
                        // Exact fixed icon widths, including Motion Path;
                        // only positive spare space in a wide dock is used.
                        let count=5+usize::from(show_path)+usize::from(show_wire)+1+1+1+usize::from(show_wire||self.authoring.views.enabled);
                        let reserve=count as f32*23.+36.
                            +ui.spacing().item_spacing.x*(count as f32+7.)+8.;
                        let spare=ui.clip_rect().right()-ui.next_widget_position().x-reserve;
                        if spare.is_finite()&&spare>0.{ui.add_space(spare);}
                    }
                    let group_divider=|ui:&mut egui::Ui,width:f32|{
                        let (r,_)=ui.allocate_exact_size(egui::vec2(width,20.),egui::Sense::hover());
                        let x=r.center().x;let y=r.center().y;
                        ui.painter().line_segment([egui::pos2(x,y-6.),egui::pos2(x,y+6.)],
                            egui::Stroke::new(1.,ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.7)));
                    };
                    if comp_tools{group_divider(ui,6.);}else{ui.separator();}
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
                            "Show off-canvas layer bounds",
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
                        "Action and title safe guides · customize in Preferences",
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
                    if comp_tools{
                        if show_path||show_wire{group_divider(ui,6.);}
                        if show_path{self.spatial_path_controls(ui);}
                        if show_wire{
                        let wire_control=icons::button(ui,icons::Icon::WireSphere,self.viewport_wireframe,"Wireframe · authored native tessellated/displaced geometry depth, independent of adaptive beauty. Ignores material alpha, fog and compositing. Camera pane only; never exported.");
                        #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-wireframe-icon-test"),wire_control.rect));
                        if wire_control.clicked(){self.set_viewport_wireframe(!self.viewport_wireframe);}
                        }
                        group_divider(ui,6.);self.region_toolbar(ui);
                        group_divider(ui,6.);
                        let bg=project_properties::background(self.session.document());
                        view_navigation::backdrop_button(ui,&mut self.viewer_checker,bg);
                        group_divider(ui,12.);
                        if show_wire||self.authoring.views.enabled{
                            let busy=self.gizmo_active()||self.authoring.views.transform_drag_active()||self.authoring.views.editor.drag.is_some();
                            self.viewer_3d_controls_button(ui,busy);
                        }
                    }
                    if icons::button(
                        ui,
                        icons::Icon::FourViews,
                        self.authoring.views.enabled,
                        "Toggle four-view 3D workspace",
                    )
                    .clicked()
                    {
                        self.authoring.views.enabled = !self.authoring.views.enabled;self.authoring.views.reset_tilde_layout();
                    }

    }

    fn composition_viewer_controls(&mut self, ui: &mut egui::Ui) {
        let chrome = transport::viewer_chrome(ui);
        let doc = self.session.shared_document();
        let rate = doc.composition().fps.seconds();
        let last = editor::timeline_frames(&doc).unwrap_or(1) - 1;
        let mut clock_cell = transport::chrome_cell(ui, "comp-clock", chrome.clock, false);
        let clock = transport::viewer_clock(&mut clock_cell, self.frame, rate);
        let mut left = transport::chrome_cell(ui, "comp-tools", chrome.left, false);
        let (first,out) = timeline_layout::work_area(&doc);
        let mut range = transport::chrome_cell(ui,"comp-range",chrome.range,true);
        transport::viewer_range(&mut range,first,out,rate);
        // The composition displays the last completed image while preparing
        // a new frame. Explain that on the existing clock's tooltip without
        // making routine asynchronous presentation part of the artwork.
        if let Some(quality)=self.composition_render_activity_quality(){
            clock.on_hover_text(quality.tooltip());
        }
        // Fit and Zoom stay outside the horizontal overflow lane, so
        // scrolling guide/review icons never crops the editing field.
        left.horizontal(|ui|{
            ui.spacing_mut().item_spacing.x=1.5;
            self.composition_zoom_controls(ui,None);
            transport::inline_viewer_tools(ui,|ui|self.composition_viewer_options_after_zoom(ui,None,None));
        });
        let mut right = transport::chrome_cell(ui, "comp-playback", chrome.right, false);
        if let Some(action) = transport::viewer_playback_buttons(&mut right, self.playing,
            if self.playing { "Pause preview" } else { "Play in real time" })
        {
            self.transport_action(action, last + 1);
        }
        let cached = self.preview_cache.cached_frames();
        let mut ruler = transport::chrome_cell(ui, "comp-ruler", chrome.ruler, false);
        if alpha::scrub_strip_with_range(&mut ruler, &mut self.frame, last, rate, false, false, &cached, None) {
            self.playing = false;
            self.cache_intent = preview::CacheIntent::Idle;
            self.request_render(ui.ctx());
        }
        ui.shrink_clip_rect(chrome.content);
    }

    fn composition_render_activity_quality(&self) -> Option<transport::RenderActivityQuality> {
        if self.pending_gizmo_proxy() && self.gpu_device_lost.is_none(){
            return Some(transport::RenderActivityQuality::Proxy);
        }
        let request = self.requested?;
        let activity = self.pending_render_activity?;
        (request == activity.key
            && request.0 == self.session.session_id() && request.1 == self.session.revision()
            && activity.generation == self.preview_cache.generation
            && self.render_epochs.is_work_current(activity.ticket)
            && self.gpu_device_lost.is_none()
            && (self.failed_preview.is_none() || self.current_preview_failure().is_none()))
            .then_some(activity.quality)
    }
    fn composition_render_pending(&self) -> bool {
        self.composition_render_activity_quality().is_some()
    }

    fn composition_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, d: &Document) {
        self.composition_contents_inner(ui, ctx, d);
        if let Some(quality) = self.composition_render_activity_quality() {
            if !self.composition_tab_suspended() && !self.alpha.item_view && !self.authoring.views.enabled
                && !self.region_viewer.active && !self.smart_viewer_is_node()
            {
                if let Some(viewport) = self.ux.viewer_rect {
                    transport::viewer_render_activity_at_quality(ui.painter(), viewport, quality);
                }
            }
        }
    }

    fn composition_contents_inner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, d: &Document) {
        if self.authoring.views.enabled||self.viewport_3d_controls||self.ux.prefs.show_layer_bounds{
            aetherflow_headless::workflows::with_material_book_scope(d,|d|self.composition_contents_scoped(ui,ctx,d));
        }else{self.composition_contents_scoped(ui,ctx,d);}
    }
    fn composition_contents_scoped(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,d:&Document){
        if self.composition_tab_suspended() {
            self.ux.viewer_rect=None;
            self.ux.viewer_layer=None;
            if self.alpha.item_view {
                ui.horizontal(|ui| {
                    if ui.button("Composition").clicked(){self.alpha.item_view=false;}
                    ui.strong("Item viewer");
                });
                if self.alpha.item_view {self.item_viewer(ui,ctx);return;}
            }
            ui.vertical_centered(|ui|{
                ui.add_space(24.);
                ui.strong("No composition open");
                ui.label("Double-click a composition in Project to reopen it.");
            });
            return;
        }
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
            // Errors remain actionable when adaptive preview keeps an older
            // image visible. Ordinary edits never paint status over the canvas.
            if !studio.alpha.item_view && !studio.smart_viewer_is_node()
                && !studio.authoring.views.enabled && studio.viewer_preview_texture_id(d).is_some()
            {
                if let Some(message)=studio.current_preview_failure().map(str::to_owned){
                    ui.colored_label(Color32::LIGHT_RED,"Preview failed").on_hover_text(&message);
                    if ui.small_button("Retry preview").on_hover_text(message).clicked(){
                        studio.retry_failed_preview();
                        ctx.request_repaint();
                    }
                }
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
        studio.composition_viewer_controls(ui);
        if studio.authoring.views.enabled && !ramp_on_timeline {
            studio.four_views(ui, ctx, d);
            return;
        }
        let outer = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = rulers::content(outer, studio.authoring.guides.rulers);
        let hand=view_navigation::space_hand_canvas(ui,viewport,"composition-canvas",view_navigation::HandTap::Timeline);
        studio.alpha.pan+=hand.delta;
        if !hand.busy&&!ramp_on_timeline&&!studio.region_viewer.active&&!studio.dialog_open()&&!studio.gizmo_active()
            &&ctx.pointer_hover_pos().is_some_and(|p|viewport.contains(p)&&ctx.layer_id_at(p)==Some(ui.layer_id()))
            &&!ctx.egui_wants_keyboard_input()&&aetherflow_headless::scene_render_settings::hardware_scene(d)
            &&ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::F)){
            studio.frame_selected_single_camera(d,viewport);
        }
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
        let mut guide_busy = hand.busy || (!ramp_on_timeline
            && !studio.region_viewer.active && studio.ruler_input(ui, d, outer, viewport, guide_origin, guide_scale));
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
        if studio.region_viewer.active{
            studio.paint_region_viewer(ui,ctx,d,origin,size,scale,hand.busy);
            return;
        }
        let camera_navigating=!hand.busy&&!ramp_on_timeline&&studio.authored_camera_input(ui,canvas);
        guide_busy|=camera_navigating;
        if let Some((source, point)) = project_drop {
            if !hand.busy && !camera_navigating && !ramp_on_timeline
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
        let preview_texture = studio.gizmo_display_texture(d,0)
            .or_else(||studio.viewer_preview_texture_id(d));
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
            let exact = studio.shown == Some((studio.session.session_id(), studio.session.revision(), studio.frame))&&studio.shown_editor==studio.editor_view();
            view_navigation::paint_backdrop(ui.painter(),Rect::from_min_size(origin,size),
                view_navigation::backdrop(studio.viewer_checker,project_properties::background(d)));
            let response = ui.put(
                Rect::from_min_size(origin, size),
                egui::Image::new((texture_id, size)).sense(if exact && !hand.busy {egui::Sense::click_and_drag()} else {egui::Sense::hover()}),
            );
            let rect = response.rect;
            studio.paint_wireframe_overlay(ui,d,rect,ui.clip_rect());
            let toolbar_busy=studio.composition_gizmo_toolbar(ui,d,canvas,hand.busy||ramp_on_timeline);
            if hand.busy||camera_navigating {
                // No layer picking, mask/pen point changes, material drop,
                // marquee, gizmo or live authoring during a captured hand.
                studio.paint_layer_bounds(ui.painter(),d,rect.min,scale);
                studio.paint_composition_lights_at(ui.painter(),d,rect.min,scale,canvas,studio.time(),false);
                studio.comp_guides(ui,rect);
                studio.paint_user_guides(ui,rect.min,scale);
                return;
            }
            studio.paint_volume_domain(ui,d,canvas,|p|aetherflow_headless::scene3d::project_point(d,p,studio.time()).ok().flatten().map(|q|origin+egui::vec2(q[0] as f32,q[1] as f32)*scale));
            if !exact {
                studio.suppress_detail_preview();
                // Local repeat drag of this exact known selected object only:
                // project current authored geometry; never pick or edit the
                // stale pixels, unrelated layers, or a different owner.
                if studio.viewport_3d_controls&&!ramp_on_timeline && studio.held_known_gizmo_current(ctx){
                    if studio.gizmo_active()||(!guide_busy&&!toolbar_busy){
                        studio.composition_gizmo(ui,ctx,d,origin,scale,canvas);
                    }
                    studio.comp_guides(ui,Rect::from_min_size(origin,size));
                    studio.paint_user_guides(ui,origin,scale);
                    return;
                }
                // Presentation fallback is paint-only. The old image remains
                // noninteractive, but its viewport overlays do not vanish
                // between asynchronous frame commits. Match animated cages to
                // the displayed frame, never a future requested playhead pose.
                if let Some(time)=studio.displayed_composition_time(d){
                    studio.pending_composition_light_pick(ui,ctx,d,origin,scale,canvas,time,guide_busy||ramp_on_timeline||toolbar_busy);
                    studio.paint_composition_lights_at(ui.painter(),d,origin,scale,canvas,time,true);
                    if !studio.gizmo_active(){
                        studio.paint_layer_bounds_inner_at(ui.painter(),d,rect.min,scale,true,time);
                        studio.paint_held_composition_gizmo(ui,ctx,d,origin,scale,canvas,time);
                        studio.paint_selected_3d_bounds_at(ui.painter(),d,origin,scale,canvas,time,false,None);
                        studio.paint_selected_2d_bounds_at(ui,ctx,d,rect,scale,time,false);
                    }
                }else{
                    // A newly connected field may not exist in the held image's
                    // older revision. Its current authored guide remains visible
                    // and explicitly pending, never an editable stale image.
                    studio.paint_held_native_field(ui,ctx,d,origin,scale,canvas,0,studio.time());
                }
                studio.comp_guides(ui,Rect::from_min_size(origin,size));
                studio.paint_user_guides(ui,origin,scale);
                // Keep the focused text editor alive while the renderer is
                // preparing a newer revision; otherwise egui loses focus and
                // the next key/pointer event is routed to the timeline.
                if studio.authoring.live_layer.is_some() && !studio.dialog_open() {
                    studio.live_text_overlay(ui,d,Rect::from_min_size(origin,size),scale);
                }
                return;
            }
            if !studio.dialog_open() {
                if let Some(payload)=response.dnd_release_payload::<shader_panel::Entry>() {
                    if let Some(p)=ctx.pointer_hover_pos() {
                        let point=[((p.x-origin.x)/scale) as f64,((p.y-origin.y)/scale) as f64];
                        if let Some(l)=d.composition().layer_order.iter().rev().filter_map(|id|d.composition().layers.iter().find(|l|&l.id==id))
                            .find(|l|l.scene_3d&&evaluate::layer_enabled(l,studio.time())&&studio.hit_layer(d,l,point)) {
                            studio.assign_material_entry(&payload,&[l.id.clone()],None);
                            return;
                        }
                    }
                }
            }
            studio.detail_preview(ui, d, origin, scale, canvas);
            ramp_canvas = Some(rect);
            studio.paint_layer_bounds_inner(ui.painter(), d, rect.min, scale, true);
            studio.paint_composition_lights_at(ui.painter(),d,origin,scale,canvas,studio.time(),true);
            let gizmo_drag_was_active=studio.gizmo_active();
            let guide_busy = guide_busy
                || ramp_on_timeline
                || {let path_clip=ui.clip_rect();studio.spatial_path_overlay(ui,ctx,d,origin,scale,path_clip)}
                || studio.composition_gizmo(ui, ctx, d, origin, scale, canvas)
                || toolbar_busy;
            studio.paint_camera_feature_overlay(ui, d, origin, scale, rect);
            if !guide_busy && studio.alpha.tool == alpha::Tool::Select && !studio.dialog_open() {
                let select_for_menu = response.secondary_clicked()
                    && response.interact_pointer_pos().is_some_and(|position| {
                        studio.pick_camera_feature(d, rect, scale, position, false)
                    });
                if select_for_menu || response.context_menu_opened() {
                    response.context_menu(|ui| studio.camera_attachment_buttons(ui, ctx));
                }
            }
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
                && studio.composition_light_hit_at(d,origin,scale,studio.time(),ctx.pointer_hover_pos().unwrap_or(rect.center())).is_none()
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
                    .find(|l| l.light.is_none()&&studio.hit_layer(d, l, local))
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
                            if let Some(id)=studio.pick_live_volume_domain(ui,d,pos,false,&|q|{
                                aetherflow_headless::scene3d::project_point(d,q,studio.time()).ok().flatten()
                                    .map(|q|origin+egui::vec2(q[0] as f32,q[1] as f32)*scale)
                            }){studio.select_with_modifiers(&id,ctx.input(|i|i.modifiers));continue;}
                            let picked_anchor = c
                                .layers
                                .iter()
                                .filter(|l| studio.selected_ids().contains(&l.id) && !l.scene_3d
                                    && evaluate::layer_enabled_in_scope(d,l,studio.time())
                                    && studio.live_volume_owner(&l.id).is_none())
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
                                .filter(|l| studio.selected_ids().contains(&l.id) && !l.scene_3d
                                    && evaluate::layer_enabled_in_scope(d,l,studio.time())
                                    && studio.live_volume_owner(&l.id).is_none())
                            {
                                let (p, _) = evaluate::layer_values(layer, studio.time()).unwrap();
                                let tr = evaluate::transform(layer, studio.time()).unwrap();
                                let Ok(Some(bounds))=aetherflow_headless::shape_contents::layer_bounds(d,layer,studio.time()) else{continue};
                                for corner in selection_overlay::bounds_handles(bounds) {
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
                            let mask_hit = studio.canvas_mask_path_at(d, rect, scale, pos);
                            if let Some((layer, mask_index)) = mask_hit {
                                studio.select_layer(&layer.id);
                                studio.edit_pen_path(layer, Some(mask_index));
                                studio.pen.vertices.clear();
                                studio.pen.selected = None;
                                studio.pen.event_frame = Some(frame_nr);
                                continue;
                            }
                            if canvas.contains(pos){
                                if let Some(id)=studio.composition_light_hit_at(d,origin,scale,studio.time(),pos){
                                    studio.select_composition_light_marker(&id,ctx.input(|i|i.modifiers));
                                    continue;
                                }
                            }
                            let local = [
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64,
                            ];
                            let mut hit = false;
                            for id in c.layer_order.iter().rev() {
                                let l = c.layers.iter().find(|l| &l.id == id).unwrap();
                                if l.light.is_none() && evaluate::layer_active(l, studio.time())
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
                                .filter(|l| !l.scene_3d && studio.live_volume_owner(&l.id).is_none())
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
                                let Ok(Some(bounds))=aetherflow_headless::shape_contents::layer_bounds(d,&layer,studio.time()) else{continue};
                                let (point, value) = preview::scale_bounds_corner(
                                    &layer,
                                    studio.time(),
                                    corner,
                                    bounds,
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
            studio.paint_selected_3d_bounds_at(ui.painter(),d,origin,scale,canvas,studio.time(),
                gizmo_drag_was_active||studio.gizmo_active(),Some(ctx));
            studio.paint_selected_2d_bounds_at(ui,ctx,d,rect,scale,studio.time(),true);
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
            } else if !studio.composition_render_pending() {
                ui.label("Preparing preview…");
            }
            let time=studio.time();
            let rect=Rect::from_min_size(origin,size);
            let toolbar_busy=studio.composition_gizmo_toolbar(ui,d,canvas,hand.busy||ramp_on_timeline);
            guide_busy|=toolbar_busy;
            studio.pending_composition_light_pick(ui,ctx,d,origin,scale,canvas,time,guide_busy||ramp_on_timeline||hand.busy);
            studio.paint_layer_bounds_inner_at(ui.painter(),d,origin,scale,true,time);
            studio.paint_composition_lights_at(ui.painter(),d,origin,scale,canvas,time,true);
            if !hand.busy{studio.paint_held_composition_gizmo(ui,ctx,d,origin,scale,canvas,time);}
            studio.paint_selected_3d_bounds_at(ui.painter(),d,origin,scale,canvas,time,false,None);
            studio.paint_selected_2d_bounds_at(ui,ctx,d,rect,scale,time,false);
        }
        studio.comp_guides(ui, Rect::from_min_size(origin, size));
        if hand.busy {
            studio.paint_user_guides(ui,origin,scale);
            return;
        }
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
    fn canvas_mask_path_at<'a>(
        &self,
        doc: &'a Document,
        rect: Rect,
        scale: f32,
        pos: egui::Pos2,
    ) -> Option<(&'a Layer, usize)> {
        let comp = doc.composition();
        let selected = self.selected_ids();
        let mut best = None;
        let mut distance = 8.0_f32;
        for id in comp.layer_order.iter().rev().filter(|id| selected.contains(*id)) {
            let Some(layer) = comp.layers.iter().find(|layer| &layer.id == id) else {
                continue;
            };
            if layer.scene_3d || !evaluate::layer_active(layer, self.time())
                || !evaluate::layer_enabled_in_scope(doc,layer,self.time())
                || layer.masks.is_empty()
            {
                continue;
            }
            let Ok(matrix) = parenting::world(doc, layer, self.time()) else {
                continue;
            };
            let Ok(shapes) = alpha::evaluated_mask_shapes_at_time(layer, self.time()) else {
                continue;
            };
            for (index, mask) in layer.masks.iter().enumerate().rev().filter(|(_, m)| m.enabled) {
                let shape = shapes.as_ref().map_or(&mask.shape, |shapes| &shapes[index]);
                let path = alpha::mask_outline_points(shape)
                    .into_iter()
                    .map(|p| {
                        let p = parenting::point(matrix, p);
                        rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
                    })
                    .collect::<Vec<_>>();
                let Some(mut a) = path.last().copied() else {
                    continue;
                };
                for b in path {
                    let edge = b - a;
                    let t = if edge.length_sq() > 0. {
                        ((pos - a).dot(edge) / edge.length_sq()).clamp(0., 1.)
                    } else {
                        0.
                    };
                    let hit = pos.distance(a + edge * t);
                    if hit < distance {
                        best = Some((layer, index));
                        distance = hit;
                    }
                    a = b;
                }
            }
        }
        best
    }

    /// Last displayed pose, not the playhead demand. A pending old document
    /// revision is not safe for geometric overlays, but static guides still paint.
    fn displayed_composition_time(&self,doc:&Document)->Option<Time>{
        let (session,revision,frame)=self.shown?;
        if session!=self.session.session_id()||revision!=self.session.revision()
            ||self.preview_composition.as_ref()!=Some(&doc.composition().id)
            ||self.shown_editor.is_some(){return None;}
        evaluate::frame_time(doc.composition(),frame).ok()
    }

    /// Only visible editor chrome is selectable. Exact light-stroke
    /// distance wins before ordinary artwork, with top layer order for ties.
    fn composition_light_hit_at(&self,doc:&Document,origin:egui::Pos2,scale:f32,time:Time,pos:egui::Pos2)->Option<String>{
        if !self.viewport_3d_controls{return None;}
        let selected=self.selected_ids();let c=doc.composition();let mut best:Option<(f32,String)>=None;
        for l in c.layer_order.iter().rev().filter_map(|id|c.layers.iter().find(|l|&l.id==id))
            .filter(|l|l.light.is_some()&&evaluate::layer_enabled_in_scope(doc,l,time)
                &&(self.ux.prefs.show_layer_bounds||selected.contains(&l.id))){
            let Some(hit)=four_views::light_marker_in_document(doc,l,time,|p|{
                aetherflow_headless::scene3d::project_point(doc,p,time).ok().flatten()
                    .map(|q|origin+egui::vec2(q[0] as f32,q[1] as f32)*scale)
            }).and_then(|m|m.hit_distance(pos)) else{continue;};
            if best.as_ref().is_none_or(|(distance,_)|hit<*distance){best=Some((hit,l.id.clone()));}
        }
        best.map(|(_,id)|id)
    }
    fn select_composition_light_marker(&mut self,id:&str,mods:egui::Modifiers){
        self.playing=false;
        if mods.shift||mods.command||!self.selected_ids().contains(id){self.select_with_modifiers(id,mods);}
    }
    /// While the renderer holds an older same-revision frame (or the first
    /// image is still cold) selection of its visible light chrome is safe.
    /// Never start a drag, pick artwork, or change authoring on stale pixels.
    fn pending_composition_light_pick(&mut self,ui:&egui::Ui,ctx:&egui::Context,doc:&Document,
        origin:egui::Pos2,scale:f32,canvas:Rect,time:Time,guide_busy:bool){
        if guide_busy||self.gizmo_active()||self.inspector_field_dirty||self.drag_origin.is_some()
            ||self.authoring.scale_drag.is_some()||self.ux.anchor_drag.is_some()
            ||self.alpha.tool!=alpha::Tool::Select||self.authoring.live_layer.is_some()||self.dialog_open(){return;}
        let frame_nr=ctx.cumulative_frame_nr();if self.pointer_frame==Some(frame_nr){return;}
        let Some((pos,mods))=ctx.input(|i|i.events.iter().find_map(|event|match event{
            egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,modifiers}
                if canvas.contains(*pos)&&ui.clip_rect().contains(*pos)=>Some((*pos,*modifiers)),_=>None
        }))else{return;};
        // egui's context input callback owns its internal lock; query
        // layer ownership after releasing that context callback.
        if ctx.layer_id_at(pos)!=Some(ui.layer_id()){return;}
        if let Some(id)=self.composition_light_hit_at(doc,origin,scale,time,pos){
            self.pointer_frame=Some(frame_nr);self.select_composition_light_marker(&id,mods);ctx.request_repaint();
        }
    }

    // Same native light geometry and orientation used by the 3D views,
    // projected through the composition camera. No mesh/render changes.
    fn paint_composition_lights_at(&self,painter:&egui::Painter,doc:&Document,origin:egui::Pos2,
        scale:f32,canvas:Rect,time:Time,selected_drawn_elsewhere:bool){
        if !self.viewport_3d_controls||!self.ux.prefs.show_layer_bounds{return;}
        let selected=self.selected_ids();
        for l in doc.composition().layers.iter().filter(|l|l.light.is_some()
            && evaluate::layer_enabled_in_scope(doc,l,time)
            && (!selected_drawn_elsewhere||!selected.contains(&l.id))){
            if let Some(marker)=four_views::light_marker_in_document(doc,l,time,|p|{
                aetherflow_headless::scene3d::project_point(doc,p,time).ok().flatten()
                    .map(|q|origin+egui::vec2(q[0] as f32,q[1] as f32)*scale)
            }){
                marker.paint(&painter.with_clip_rect(canvas),false);
            }
        }
    }

    fn paint_selected_3d_bounds_at(&self,painter:&egui::Painter,doc:&Document,origin:egui::Pos2,
        scale:f32,canvas:Rect,time:Time,skip_draft:bool,candidate_ctx:Option<&egui::Context>){
        if !self.viewport_3d_controls{return;}
        let selected=self.selected_ids();
        for l in doc.composition()
            .layers
            .iter()
            .filter(|l| l.scene_3d && selected.contains(&l.id)
                && evaluate::layer_enabled_in_scope(doc,l,time))
        {
            if l.light.is_some(){
                // Unlike ordinary mesh cages the generic transform gizmo
                // only draws a pivot cross for lights. Keep the real marker
                // present and use the live inspector/rotation draft.
                let shown=candidate_ctx.map_or_else(||l.clone(),|ctx|self.gizmo_candidate(l,ctx));
                if let Some(marker)=four_views::light_marker_in_document(doc,&shown,time,|p|{
                    aetherflow_headless::scene3d::project_point(doc,p,time).ok().flatten()
                        .map(|q|origin+egui::vec2(q[0] as f32,q[1] as f32)*scale)
                }){
                    marker.paint(&painter.with_clip_rect(canvas),true);
                }
                continue;
            }
            if skip_draft && l.id==self.selected{
                // The projected gizmo already paints the draft cage.
                continue;
            }
            if let Ok((vertices, edges, _)) =
                aetherflow_headless::scene3d::selection_geometry(doc, l, time)
            {
                for edge in edges {
                    let points: Vec<_> = edge
                        .iter()
                        .filter_map(|i| {
                            aetherflow_headless::scene3d::project_point(
                                doc,
                                vertices[*i],
                                time,
                            )
                            .ok()
                            .flatten()
                        })
                        .map(|p| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                        .collect();
                    if points.len() == 2 {
                        painter.with_clip_rect(canvas).line_segment(
                            [points[0], points[1]],
                            egui::Stroke::new(1.5, Color32::LIGHT_BLUE),
                        );
                    }
                }
            }
        }
    }

    /// Paint only: native pending frames never receive pointer/drag handlers.
    /// The exact path can also display the existing interactive draft transforms.
    fn paint_selected_2d_bounds_at(&self,ui:&egui::Ui,ctx:&egui::Context,doc:&Document,
        rect:Rect,scale:f32,time:Time,interactive:bool){
        let selected = self.selected_ids();
        for l in doc.composition()
            .layers
            .iter()
            .filter(|l| selected.contains(&l.id) && !l.scene_3d && !workspace::is_audio(doc, l)
                && evaluate::layer_enabled_in_scope(doc,l,time) && self.live_volume_owner(&l.id).is_none())
        {
            let Ok((mut p,_))=evaluate::layer_values(l,time) else{continue};
            let delta = if interactive&&self.drag.is_some() {
                self.drag_delta
            } else {
                Vec2::ZERO
            };
            let Ok(mut tr)=evaluate::transform(l,time) else{continue};
            let Ok(Some(bounds))=aetherflow_headless::shape_contents::layer_bounds(doc,l,time) else{continue};
            if let Some((layer, corner, pos)) = self
                .authoring
                .scale_drag
                .as_ref()
                .filter(|(layer, _, _)| interactive&&layer.id == l.id)
            {
                let (point, value) = preview::scale_bounds_corner(
                    layer,
                    time,
                    *corner,
                    bounds,
                    parenting::point(
                        parenting::inverse(
                            parenting::correction(doc, layer, time).unwrap(),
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
            let Ok(correction)=parenting::correction(doc,l,time) else{continue};
            let to_view = |local| {
                let world = parenting::point(correction, evaluate::world(local, p, &tr));
                rect.min + egui::vec2(world[0] as f32 + delta.x, world[1] as f32 + delta.y) * scale
            };
            let points = selection_overlay::bounds_handles(bounds).map(to_view);
            let tint = workspace::layer_color(doc, &l.id);
            let active_shape_path = self.pen.target.as_ref().is_some_and(|(id, mask)| {
                id == &l.id && mask.is_none() && !self.pen.points.is_empty()
            }) && matches!(self.alpha.tool, alpha::Tool::Pen | alpha::Tool::Points | alpha::Tool::Tangent);
            if !active_shape_path && !self.group_shape_points_contains(&l.id) {
                if let Some(shape) = &l.shape {
                    let path = alpha::mask_outline_points(shape).into_iter().map(to_view).collect::<Vec<_>>();
                    if path.len() > 1 {
                        ui.painter().add(egui::Shape::closed_line(path, egui::Stroke::new(1.25, tint)));
                    }
                }
            }
            selection_overlay::paint_external_box(
                ui.painter(), &points[..4], rect, egui::Stroke::new(1.25, tint),
            );
            let mask_shapes = alpha::evaluated_mask_shapes_at_time(l, time);
            for (mask_index, mask) in l.masks.iter().enumerate() {
                if !mask.enabled || self.mask_transform_contains(&l.id, mask_index) { continue; }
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
                let path = alpha::mask_outline_points(shape).into_iter().map(to_view).collect::<Vec<_>>();
                if path.len() > 1 {
                    let selected_mask = self.pen.target.as_ref().is_some_and(|(id, index)| {
                        id == &l.id && *index == Some(mask_index)
                    });
                    let color = [
                        Color32::from_rgb(116, 212, 143),
                        Color32::from_rgb(231, 111, 122),
                        Color32::from_rgb(109, 191, 233),
                        Color32::from_rgb(231, 191, 109),
                    ][mask_index % 4];
                    ui.painter().add(egui::Shape::closed_line(
                        path, egui::Stroke::new(if selected_mask { 1.8 } else { 1.2 }, color),
                    ));
                }
            }
            if self.active_path_box_contains_layer(&l.id) {
                continue; // Show the mask box's anchor, not a competing layer anchor.
            }
            selection_overlay::paint_handles(ui.painter(), points, tint);
            let p=parenting::point(correction,p);
            let anchor = self
                .ux
                .anchor_drag
                .as_ref()
                .filter(|(layer, _)| interactive&&layer.id == l.id)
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
    }

    fn paint_layer_bounds(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
    ) {
        self.paint_layer_bounds_inner(painter, doc, origin, scale, false);
    }

    fn paint_layer_bounds_inner(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        selected_drawn_elsewhere: bool,
    ) {
        self.paint_layer_bounds_inner_at(painter,doc,origin,scale,selected_drawn_elsewhere,self.time());
    }
    fn paint_layer_bounds_inner_at(&self,painter:&egui::Painter,doc:&Document,origin:egui::Pos2,
        scale:f32,selected_drawn_elsewhere:bool,time:Time){
        if !self.ux.prefs.show_layer_bounds {
            return;
        }
        aetherflow_headless::workflows::with_material_book_scope(doc,|doc|{
        let stroke = egui::Stroke::new(1., Color32::from_white_alpha(100));
        let comp = doc.composition();
        let projection=if comp.layers.iter().any(|l|l.scene_3d){aetherflow_headless::scene3d::SelectionProjection::new(doc,time).ok()}else{None};
        let canvas = Rect::from_min_size(origin, egui::vec2(comp.width as f32, comp.height as f32) * scale);
        let selected = self.selected_ids();
        let to_screen = |p: [f64; 2]| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale;
        for layer in &comp.layers {
            if !evaluate::layer_enabled_in_scope(doc,layer,time) || workspace::is_audio(doc, layer) || layer.camera.is_some() || layer.light.is_some() {
                continue;
            }
            if selected_drawn_elsewhere && selected.contains(&layer.id) { continue; }
            if layer.scene_3d {
                if let Ok((vertices, edges, _)) =
                    aetherflow_headless::scene3d::selection_geometry(doc, layer, time)
                {
                    let points: Vec<_> = vertices
                        .iter()
                        .map(|p| {
                            projection.as_ref().and_then(|camera|camera.project(*p)).map(to_screen)
                        })
                        .collect();
                    for [a, b] in edges {
                        if let (Some(a), Some(b)) = (points[a], points[b]) {
                            painter.line_segment([a, b], stroke);
                        }
                    }
                }
            } else if let Ok(transform) = parenting::world(doc, layer, time) {
                let Ok(Some((min,max)))=aetherflow_headless::shape_contents::layer_bounds(doc,layer,time) else{continue};
                let points = [min,[max[0],min[1]],max,[min[0],max[1]]];
                let points = points.map(|p| to_screen(parenting::point(transform, p)));
                let tint = workspace::layer_color(doc, &layer.id).gamma_multiply(0.58);
                selection_overlay::paint_external_box(painter, &points, canvas, egui::Stroke::new(1., tint));
            }
        }
        });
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
    fn present_roto_provisional_gpu(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU Roto preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let mut renderer = state.renderer.write();
        let id = if let Some(current) = &self.native_roto_provisional {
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
        self.native_roto_provisional = Some(NativePreviewTexture { id, output });
        Ok(id)
    }
    fn clear_roto_provisional_gpu(&mut self) {
        if let Some(texture) = self.native_roto_provisional.take() {
            if let Some(state) = &self.gpu_render_state {
                state.renderer.write().free_texture(&texture.id);
            }
        }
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
    // All composition views must present the same GPU-resident preview.
    // CPU texture handles are retained only for the legacy/fallback route.
    fn viewer_preview_texture_id(&self, doc: &Document) -> Option<egui::TextureId> {
        if !self.can_show_preview(doc) { return None; }
        self.native_preview.as_ref()
            .filter(|_| self.native_preview_key == self.shown)
            .map(|preview| {
                debug_assert!(preview.output.width() > 0 && preview.output.height() > 0);
                preview.id
            })
            .or_else(|| self.texture.as_ref().map(egui::TextureHandle::id))
    }
    fn can_show_preview(&self, doc: &Document) -> bool {
        self.shown.is_some_and(|(sid, _, _)| {
            sid == self.session.session_id()
                && self.preview_composition.as_ref() == Some(&doc.composition().id)
                && (self.authoring.views.enabled || self.shown_editor.is_none()
                    ||self.shown_editor.as_ref().and_then(|v|v.pilot_camera.as_ref()).is_some_and(|id|
                        doc.composition().layers.iter().find(|l|l.camera.is_some()&&evaluate::layer_active(l,self.time())).is_some_and(|l|&l.id==id)))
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
        self.show_splash || self.document_dialog_open()
    }

    fn document_dialog_open(&self) -> bool {
        self.ux.effect_picker.is_some()
            || self.node_palette_open()
            || self.ux.preferences_open
            || self.ux.plugin_manager_open
            || self.ux.workspace_dialog
            || self.ux.project_delete.is_some()
            || self.material_delete.is_some()
            || self.ux.project_settings
            || self.item_editor.is_some()
            || self.ux.media_relink.dialog_open()
            || self.settings.is_some()
            || self.solid_draft.is_some()
            || self.authoring.precompose.is_some()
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
    fn finish_startup_loading(&mut self, ctx: &egui::Context) {
        let Some(startup) = self.startup_loading.take() else { return; };
        let before_session=self.session.session_id();
        if let Some(path) = startup.project {
            self.perform(Action::Open(path), ctx);
        }
        if let Some(plan)=startup.operator_mcp {
            let result=if startup.failure.is_some(){Err("Startup effect initialization failed; authorize explicitly in Settings after resolving it".into())}else{self.start_operator_mcp(&plan,before_session)};
            if let Err(error)=result{
                self.status=format!("Local MCP launch refused: {error}");
                eprintln!("{}",self.status);
            }
        }else if startup.failure.is_none()&&self.session.session_id()!=before_session{
            if let Err(error)=self.reconnect_remembered_pairing(){
                self.status="Remembered assistant not connected. Check External Assistants.".into();
                eprintln!("Remembered assistant connection refused: {error}");
            }
        }
        self.show_splash = false;
        ctx.request_repaint();
    }

    fn startup_loading_frame(&mut self, ctx: &egui::Context) -> bool {
        let Some(startup) = self.startup_loading.as_mut() else { return false; };
        if let Some(receiver) = &startup.receiver {
            let mut done = None;
            let mut disconnected = false;
            loop {
                match receiver.try_recv() {
                    Ok(ux::StartupEffectsEvent::Status(status)) => startup.status=status,
                    Ok(ux::StartupEffectsEvent::Finished(result)) => { done=Some(result); break; }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => { disconnected=true; break; }
                }
            }
            if let Some(result) = done {
                let failure=self.apply_startup_effects(result);
                if let Some(failure)=failure {
                    let startup=self.startup_loading.as_mut().unwrap();
                    startup.failure=Some(failure);
                    startup.receiver=None;
                    startup.status="Effect initialization needs attention".into();
                } else {
                    self.finish_startup_loading(ctx);
                    return false;
                }
            } else if disconnected {
                let startup=self.startup_loading.as_mut().unwrap();
                startup.failure=Some("Effect setup worker stopped before completion.".into());
                startup.receiver=None;
            }
        }
        // Paint loading before kicking off even the first worker; only this
        // UI is interactive until registry init completes or an error is acknowledged.
        self.splash_ui(ctx);
        let startup=self.startup_loading.as_ref();
        if startup.is_some_and(|startup|startup.receiver.is_none() && startup.failure.is_none()) {
            let receiver=self.start_effect_setup(ctx.clone());
            if let Some(startup)=self.startup_loading.as_mut() { startup.receiver=Some(receiver); }
        }
        true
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
        if self.startup_loading.is_none() && ctx.input(|i| i.pointer.any_click()) {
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
                        if let Some(startup)=self.startup_loading.as_ref() {
                            // The native status retains the complete verified ID;
                            // remove the stock namespace visually so the actual
                            // effect name fits on the compact splash line.
                            let status=startup.status.replace("com.aetherflow.builtin.","");
                            ui.add(egui::Label::new(egui::RichText::new(status).small()).truncate());
                            if let Some(failure)=&startup.failure {
                                ui.colored_label(Color32::from_rgb(255,150,132),failure);
                                if ui.button("Continue with available effects").clicked() {
                                    self.finish_startup_loading(ctx);
                                }
                            }
                        } else {
                            ui.label(egui::RichText::new("Click anywhere to continue").small().weak());
                        }
                    });
            });
    }
    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        if self.project_comp_properties(ui) {
            return;
        }
        if self.has_basic_2d_shape_properties(){
            self.basic_2d_shape_inspector(ui);
            return;
        }
        let scope=self.properties_scope();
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
        if let Some(layer)=self.layer().filter(|l|l.scene_3d||l.extrusion.is_some()){
            self.selected_layer_graph_links(ui,&layer.id);
        }
        if self
            .layer()
            .is_some_and(|l| workspace::is_audio(self.session.document(), &l))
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
            self.properties_effects_card(ui,&scope);
            return;
        }
        if let Some(layer) = self.layer().filter(|l| l.camera.is_some()) {
            self.object_controls(ui);
            self.graph_controls(ui, &layer);
            self.properties_effects_card(ui,&scope);
            return;
        }
        if let Some(layer) = self.layer() {
            if let Some(id) = &layer.source {
                self.visual_item_controls(ui, id);
            }
        }
        if let Some(layer)=self.layer() {
            let doc=self.session.shared_document();
            if aetherflow_headless::text_animation::eligible(&doc,&layer) || (layer.scene_3d && layer.extrusion.is_some() && layer.source.as_deref().is_some_and(|id|aetherflow_headless::text::source(&doc,id).is_some())){
                egui::CollapsingHeader::new("Text")
                    .id_salt((&layer.id,"inspector-source-text")).default_open(true)
                    .show_unindented(ui,|ui|{
                        if aetherflow_headless::text_animation::eligible(&doc,&layer){self.source_text_controls(ui,&doc,&layer);}
                        else{self.extruded_text_content_controls(ui,&doc,&layer);}
                    });
            }
        }
        properties_layout::section(ui,&scope,properties_layout::Section::Transform,"Transform",true,|ui| {
                self.object_controls(ui);
                if self.layer().is_some_and(|l| l.scene_3d) {
                    return;
                }
                let (focused, dragging, finished) = self.transform_controls(ui);
                field_focused |= focused;
                field_dragging |= dragging;
                field_finished |= finished;
            });
        if let Some(layer)=self.layer().filter(|l|l.scene_3d||l.extrusion.is_some()) {
            self.properties_material(ui,&layer.id);
        }
        let inline_source = self.layer().is_some_and(|l| l.source.is_none() && l.light.is_none());
        if inline_source {
            properties_layout::section(ui,&scope,properties_layout::Section::Appearance,"Appearance",false,|ui| {
                icons::property_row(ui,"Color",|ui|{
                    let response=ui.color_edit_button_srgba_unmultiplied(&mut self.color);
                    if response.changed(){self.playing=false;self.inspector_field_dirty=true;}
                    field_focused|=response.has_focus();field_dragging|=response.dragged();
                    field_finished|=response.lost_focus()||response.drag_stopped();
                });
                for (axis,label) in [(1,"Height"),(0,"Width")]{
                    icons::property_row(ui,label,|ui|{
                        let response=ui.add(icons::Number::new(&mut self.size[axis]).range(1.0..=10000.).suffix(" px"));
                        if response.changed(){self.playing=false;self.inspector_field_dirty=true;}
                        field_focused|=response.has_focus();field_dragging|=response.dragged();
                        field_finished|=response.lost_focus()||response.drag_stopped();
                    });
                }
            });
        }
        self.auto_commit_inspector_fields(field_focused, field_dragging, field_finished);
        if let Some((layer_id, mut amount)) = self.layer().filter(|layer| {
            aetherflow_headless::document::can_feather_shape_edge(self.session.document(), layer)
        }).map(|layer| (layer.id.clone(), layer.edge_feather)) {
            ui.horizontal(|ui| {
                ui.label("Edge Feather");
                let edit = ui.add(egui::DragValue::new(&mut amount)
                    .range(0.0..=aetherflow_headless::document::SHAPE_EDGE_FEATHER_MAX)
                    .speed(0.5)
                    .suffix(" px"))
                    .on_hover_text("Soften the actual shape edge. Existing layer masks stay independent.");
                if edit.changed() && self.flush_fields() {
                    self.playing = false;
                    self.apply(vec![Command::Property {
                        layer: layer_id,
                        property: "edgeFeather".into(),
                        value: serde_json::json!(amount),
                    }]);
                }
            });
        }
        self.properties_effects_card(ui,&scope);
        if self.layer().is_some_and(|l|!l.masks.is_empty()){
            properties_layout::section(ui,&scope,properties_layout::Section::Masks,"Masks",true,|ui|self.mask_controls_in_properties_card(ui));
        }
        self.properties_modifiers_card(ui,&scope,false);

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
        // A valid Inspector draft must retain its normal commit boundary.
        // A failed draft must not silently swallow the unrelated settings
        // command, or be dropped merely because the artist opens a dialog.
        let inspector_blocker=if self.flush_fields(){None}else{Some(self.status.clone())};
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
            render_engine: if creating { Default::default() } else { c.render_engine },
            motion_blur: c.motion_blur.clone(),
            viewer_background: if creating {None}else{project_properties::background(&doc)},
            name,
            width: if creating { editor::DEFAULT_CANVAS_EXTENT[0] } else { c.width },
            height: if creating { editor::DEFAULT_CANVAS_EXTENT[1] } else { c.height },
            fps: c.fps,
            seconds: c.duration.seconds(),
            error: String::new(),
            inspector_blocker,
            render_sections:[false;7],
            motion_section:false,
            reset_scroll:true,
        });
    }
    fn discard_blocking_settings_inspector_draft(&mut self,settings:&mut CompositionDraft){
        if settings.inspector_blocker.is_none() || self.device_loss_staged_uncommitted
            || self.gpu_device_lost.is_some(){return;}
        // Explicit user action only. Re-read the committed layer fields; do
        // not create Undo history, change the document, or discard the
        // separate GPU-device-loss recovery draft.
        self.inspector_field_dirty=false;
        self.fields_for=None;
        self.sync_fields();
        settings.inspector_blocker=None;
        settings.error.clear();
        self.status="Uncommitted Inspector edit discarded; composition settings remain a draft".into();
    }
    fn settings_ui(&mut self, ctx: &egui::Context) {
        let Some(mut settings) = self.settings.take() else {
            return;
        };
        let mut keep = true;
        let screen=ctx.content_rect();
        let width=(screen.width()-40.).clamp(120.,460.);
        let body_height=(screen.height()-132.).clamp(64.,382.);
        let modal = egui::Modal::new(egui::Id::new("composition_settings_bounded")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading("Composition Settings");
            let was_advanced=settings.advanced;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut settings.advanced, false, "Basic");
                ui.selectable_value(&mut settings.advanced, true, "Advanced");
            });
            ui.separator();
            if was_advanced!=settings.advanced {settings.reset_scroll=true;}
            // Keep title, tabs and actions outside the scrolling body. A
            // fixed viewport means opening every section cannot grow the modal.
            let mut scroll=egui::ScrollArea::vertical().id_salt("composition-settings-body")
                .max_height(body_height).min_scrolled_height(body_height)
                .auto_shrink([false,false]);
            if settings.reset_scroll {
                scroll=scroll.vertical_scroll_offset(0.);
                settings.reset_scroll=false;
            }
            // Diagnostics stay in the draft and at the footer until corrected
            // or dismissed; preview/status updates can't overwrite them.
            let has_error=!settings.error.is_empty();
            if has_error {
                scroll=scroll.max_height((body_height-60.).max(48.))
                    .min_scrolled_height((body_height-60.).max(48.));
            }
            let body=scroll.show(ui, |ui| {
            if let Some(message)=settings.inspector_blocker.clone(){
                ui.colored_label(Color32::LIGHT_RED,"An uncommitted Inspector edit is blocking changes.");
                ui.label(message);
                ui.small("Cancel to keep and correct the Inspector draft. No composition settings have been applied.");
                if ui.add_enabled(!self.device_loss_staged_uncommitted && self.gpu_device_lost.is_none(),
                    egui::Button::new("Discard Inspector draft and continue")).clicked(){
                    self.discard_blocking_settings_inspector_draft(&mut settings);
                }
                ui.separator();
            }
            icons::property_row(ui, "Composition Name", |ui| {
                ui.add_sized(
                    [ui.available_width(), 22.],
                    egui::TextEdit::singleline(&mut settings.name),
                );
            });
            if settings.advanced {
                alpha::render_engine_properties_draft(ui, &mut settings.scene_samples,
                    &mut settings.render_engine,&mut settings.render_sections);
                if workspace::draft_group_header(ui,"Motion Blur",&mut settings.motion_section){
                    workspace::effect_section_body(ui,|ui|{
                        alpha::motion_settings(ui, &mut settings.motion_blur);
                    });
                }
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
                if !settings.creating {ui.small("Same aspect ratio preserves 3D camera framing; 2D layer coordinates stay unchanged. Aspect changes retain normal reframing.");}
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
                project_properties::background_field(ui,&mut settings.viewer_background);
            }
            });
            #[cfg(test)]
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-settings-body-test"),
                (body.inner_rect,body.content_size,body.state.offset.y)));
            let _=body;
            if has_error {
                egui::ScrollArea::vertical().id_salt("composition-settings-error")
                    .max_height(48.).show(ui,|ui|{
                        ui.colored_label(Color32::LIGHT_RED, &settings.error);
                    });
            }
            #[cfg(test)]
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-settings-footer-test"),ui.cursor().min));
            let (confirm, cancel) = settings_dialog_actions(ui,settings.inspector_blocker.is_none());
            if confirm {
                match self.commit_composition_dialog(&settings) {
                    Ok(()) => keep = false,
                    Err(error) => settings.error = error.to_string(),
                }
            }
            keep &= !cancel;
        });
        // Don't dismiss a failed transaction on an incidental click outside.
        // Cancel and Escape remain explicit dismissal actions.
        if settings.error.is_empty() {
            keep &= !modal.should_close();
        } else if modal.is_top_modal && !modal.any_popup_open
            && ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)) {
            keep=false;
        }
        #[cfg(test)]
        ctx.data_mut(|d|d.insert_temp(egui::Id::new("composition-settings-modal-test"),modal.response.rect));
        if keep {
            self.settings = Some(settings);
        }
    }
    fn commit_composition_dialog(
        &mut self,
        settings: &CompositionDraft,
    ) -> aetherflow_headless::Result<()> {
        if let Some(message)=&settings.inspector_blocker{
            return Err(aetherflow_headless::error("EDIT_BLOCKED","composition settings",
                &format!("Correct or explicitly discard the pending Inspector draft first: {message}")));
        }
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
        let comp_id=next.composition().id.clone();
        project_properties::set_background(&mut next,&comp_id,settings.viewer_background);
        next.composition_mut().render_engine = settings.render_engine;
        if !settings.render_engine.is_default() { editor::feature(&mut next, "render-engine-properties.v1"); }
        if !settings.render_engine.engine.is_default(){editor::feature(&mut next,aetherflow_headless::scene_render_settings::ENGINE_FEATURE);}
        if settings.render_engine.preview.mapped_secondary||settings.render_engine.final_render.mapped_secondary{editor::feature(&mut next,aetherflow_headless::scene_render_settings::MAPPED_SECONDARY_FEATURE);}
        if settings.render_engine.preview.directional_diffuse_transport||settings.render_engine.final_render.directional_diffuse_transport{editor::feature(&mut next,aetherflow_headless::scene_render_settings::DIRECTIONAL_DIFFUSE_FEATURE);}
        if settings.render_engine.preview.diffuse_gi_denoise||settings.render_engine.final_render.diffuse_gi_denoise{editor::feature(&mut next,aetherflow_headless::scene_render_settings::DIFFUSE_GI_DENOISE_FEATURE);}
        if settings.render_engine.preview.bounded_scene_dispatch||settings.render_engine.final_render.bounded_scene_dispatch{editor::feature(&mut next,aetherflow_headless::scene_render_settings::BOUNDED_SCENE_DISPATCH_FEATURE);}
        if settings.render_engine.preview.wavefront_diffuse_gi||settings.render_engine.final_render.wavefront_diffuse_gi{editor::feature(&mut next,aetherflow_headless::scene_render_settings::WAVEFRONT_DIFFUSE_GI_FEATURE);}
        if settings.render_engine.preview.wavefront_banded_residency||settings.render_engine.final_render.wavefront_banded_residency{editor::feature(&mut next,aetherflow_headless::scene_render_settings::WAVEFRONT_BANDED_RESIDENCY_FEATURE);}
        if settings.render_engine.preview.local_opaque_shadow_acceleration||settings.render_engine.final_render.local_opaque_shadow_acceleration{editor::feature(&mut next,aetherflow_headless::scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE);}
        if settings.render_engine.preview.diffuse_path_samples>0||settings.render_engine.final_render.diffuse_path_samples>0{editor::feature(&mut next,aetherflow_headless::scene_render_settings::DIFFUSE_PATH_SAMPLES_FEATURE);}
        if new_comp.is_none() || settings.motion_blur != Default::default() {
            next.composition_mut().motion_blur = settings.motion_blur.clone();
            editor::feature(&mut next, "motion-blur.v1");
        }
        editor::timeline_frames(&next)?;
        next.validate()?;
        if new_comp.is_none() && next==*self.session.document(){
            // Applying unchanged settings is a successful no-op, not an
            // EDIT_FAILED merely because Undo revision did not increment.
            return Ok(());
        }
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
            self.ux.comp_tabs_suspended=false;
            self.frame = 0;
            self.project_selection = id.clone();
            self.open_authored_comp(&id);
            self.reveal_composition_workflow(&id);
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
            let (confirm, cancel) = settings_dialog_actions(ui,true);
            if confirm {
                match self.insert_plane_layer(
                    "solid",
                    draft.name.trim(),
                    draft.size,
                    draft.color.map(f64::from),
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
        let previous = self.session.shared_document();
        match self.session.apply_grouped_editor(
            revision,
            &commands,
            if self.history_user_phase {
                self.history_gesture
            } else {
                None
            },
            true,
        ) {
            Ok(_) => {
                self.reveal_new_project_item(&previous);
                self.ensure_selection();
                self.fields_for = None;
                self.edit_started = Some(Instant::now());
                self.status = "Edit applied · Cmd+Z to undo".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn history(&mut self, redo: bool) {
        if !self.flush_generation_prompts(None){return;}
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
        if !self.flush_generation_prompts(None){return;}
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
        self.persist_creative_conversations();
        match a {
            Action::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::New => {
                let d=match aetherflow_headless::starter::blank_project(){Ok(d)=>d,Err(error)=>{self.status=error.to_string();return;}};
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
            Action::Open(_) | Action::OpenOrigin(..) => {
                let (path, origin) = match a {
                    Action::Open(path)=>(path,None),
                    Action::OpenOrigin(path,origin,legacy)=>(path,Some((origin,legacy))),
                    _=>unreachable!(),
                };
                let linked_comp=origin.as_ref().map(|(origin,_)|origin.composition.clone());
                let loaded = match origin {
                    Some((origin,legacy))=>aetherflow_headless::provenance::open_verified_project(&origin,&path,legacy)
                        .map(|(document,target)|(document,Some(target))),
                    None=>storage::open(&path).map(|document|(document,None)),
                };
                match loaded.and_then(|(mut d,target)| {
                    editor::materialize_sources(&mut d)?;
                    editor::timeline_frames(&d)?;
                    let migration =
                        aetherflow_headless::workflows::reconcile_graph_output_instances_for_open(&d)
                            .map_err(|message| {
                                aetherflow_headless::error("INVALID_WORKFLOW_BRIDGE", "project", &message)
                            })?;
                    Ok((d, migration,target))
                }) {
                    Ok((d, migration,target)) => match target.map(Ok).unwrap_or_else(||storage::SaveTarget::new(path.clone())) {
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
                        self.remember_recent_project(&path);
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
                        if let Some(comp)=linked_comp {
                            self.activate_comp(&comp);
                        }
                    }
                    Err(e) => self.status = e.to_string(),
                },
                Err(e) => self.status = e.to_string(),
            }
            }
        }
    }
    fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
                    self.dispatch(id, ctx);
                }
                if id == "open" {
                    self.open_recent_menu(ui, ctx);
                }
            }
        });
    }
    fn open_recent_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let entries = self.recent_projects().to_vec();
        ui.menu_button("Open Recent", |ui| {
            if entries.is_empty() {
                ui.weak("No recent projects");
                return;
            }
            for path in entries {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                let response = ui.button(name.as_ref()).on_hover_text(path.display().to_string());
                if response.clicked() {
                    ui.close();
                    // Only the explicit click resolves the possibly offline path;
                    // menu paint performs no filesystem probes on external drives.
                    self.open_recent_project(path, ctx);
                }
            }
        });
    }
    fn open_recent_project(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.dialog_open() { return; }
        if !path.is_file() {
            self.status = format!("Recent project is unavailable: {}", path.display());
        } else {
            self.action(Action::Open(path), ctx);
        }
    }
    fn file_dialog(&self) -> rfd::FileDialog {
        let path = PathBuf::from(&self.path);
        rfd::FileDialog::new()
            .add_filter("AetherFlow project", &["afp", "aetherflow", "json"])
            .set_directory(path.parent().unwrap_or(std::path::Path::new(".")))
            .set_file_name(path.file_name().unwrap_or_default().to_string_lossy())
    }
    /// Resolve only on explicit user request; never follow imported metadata
    /// merely to display an asset or populate its project item.
    fn open_source_from_render(&mut self, render:&std::path::Path, relink:bool, ctx:&egui::Context) {
        let origin=match aetherflow_headless::provenance::from_render(render) {
            Ok(value)=>value,
            Err(e)=>{self.status=e.to_string();return;}
        };
        let legacy=origin.details.is_none();
        let hint=PathBuf::from(&origin.project_path);
        let selected = if relink || legacy || !hint.is_file() {
            let mut dialog=rfd::FileDialog::new()
                .set_title(if legacy {"Select original project (legacy link; identity unavailable)"} else {"Locate the linked source project"})
                .add_filter("AetherFlow project",&["afp","aetherflow","json"]);
            if let Some(parent)=hint.parent().filter(|p|p.is_dir()) {dialog=dialog.set_directory(parent);}
            if let Some(name)=hint.file_name().and_then(|x|x.to_str()){dialog=dialog.set_file_name(name);}
            let Some(path)=dialog.pick_file() else {self.status="Source project selection canceled".into();return;};
            path
        } else {hint};
        self.action(Action::OpenOrigin(selected,origin,legacy),ctx);
    }
    fn choose_open(&mut self, ctx: &egui::Context) {
        self.playing = false;
        if let Some(path) = self.file_dialog().pick_file() {
            self.action(Action::Open(path), ctx);
        }
    }
    fn save(&mut self, save_as: bool) -> bool {
        if !self.flush_generation_prompts(None){return false;}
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
                return self.save_project_to_new_path(path);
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
                self.creative_conversations_project_saved(false);
                self.remember_recent_project(&PathBuf::from(&self.path));
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }
    fn save_project_to_new_path(&mut self, path: PathBuf) -> bool {
        let snap = self.session.snapshot();
        let result = storage::SaveTarget::new(path.clone()).and_then(|mut target| {
            let relocations = target.save_with_particle_bake_relocations(
                &snap.document,
                storage::Fault::None,
            )?;
            Ok((target, relocations))
        });
        match result {
            Ok((target, relocations)) => {
                let fork = self.target.is_some();
                self.path = path.display().to_string();
                self.target = Some((self.path.clone(), target));
                self.adopt_saved_snapshot(&snap, &relocations);
                self.creative_conversations_project_saved(fork);
                self.remember_recent_project(&path);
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
        if id!=self.selected{self.clear_known_gizmo_release();}
        self.ux.selected_timeline_group=None;
        self.authoring.shape_key=None;
        self.authoring.reveal_shape_key=false;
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
            self.select_tool_for_3d_object();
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
        if self.composition_tab_suspended(){return None;}
        self.session
            .document()
            .composition()
            .layers
            .iter()
            .find(|l| l.id == self.selected)
            .cloned()
    }
    fn set_position(&mut self, p: [f64; 2]) {
        if self.selected_ids().iter().any(|id|self.live_volume_owner(id).is_some()){
            self.status="Move the live 3D volume using its 3D world gizmo or Density graph controls.".into();return;
        }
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
                let resize=workspace::timeline_inline_shape_resize(self.session.document(),&l,self.size);
                if resize.is_empty(){
                    commands.push(Command::Size { layer:l.id.clone(),value:self.size });
                }else{
                    commands.extend(resize);
                }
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
            guide_layer: false,
        solo: false,
            scale_unlinked: false,
            modifiers: vec![],
            path_style: None,
            light: None,
            extrusion: None,
            material: None,
            render_time: None,
            edge_feather: 0.0,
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
            animation_nodes: vec![],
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
    /// Layout is editor chrome state, never project/Undo/export state.
    fn viewport_layout_for_document(&self,doc:&Document)->bool{
        self.viewport_layout && !self.alpha.item_view && !self.smart_viewer_is_node()
            && aetherflow_headless::scene_render_settings::layout_scene(doc)
    }
    fn set_viewport_layout(&mut self,layout:bool){
        if self.viewport_layout==layout&&(!layout||!self.viewport_hardware){return;}
        self.viewport_layout=layout;if layout{self.viewport_hardware=false;}
        self.clear_viewport_mode_cache();
        self.status=if layout{"Layout viewport · neutral geometry, no optical passes"}else{"Final viewport · authored shaded Preview"}.into();
    }
    fn viewport_hardware_for_document(&self,doc:&Document)->bool{
        self.viewport_hardware&&!self.alpha.item_view&&!self.smart_viewer_is_node()
            &&aetherflow_headless::scene_render_settings::hardware_scene(doc)
    }
    fn set_viewport_hardware(&mut self,enabled:bool){
        if self.viewport_hardware==enabled{return;}
        self.viewport_hardware=enabled;if enabled{self.viewport_layout=false;}
        self.clear_viewport_mode_cache();
        self.status=if enabled{"Fast Preview · actual textures/basic lighting; optional depth-aware fog; partial-alpha pixels skipped"}else{"Final viewport · authored shaded Preview"}.into();
    }
    fn viewport_wireframe_for_document(&self,doc:&Document)->bool{
        self.viewport_wireframe&&!self.alpha.item_view&&!self.smart_viewer_is_node()&&aetherflow_headless::scene_render_settings::layout_scene(doc)
    }
    fn set_viewport_wireframe(&mut self,enabled:bool){
        if self.viewport_wireframe==enabled{return;}
        self.viewport_wireframe=enabled;
        if enabled{self.wireframe_overlay.refresh_sources();}else{self.wireframe_overlay.cancel();}
        self.status=if enabled{"Independent geometry-depth Wireframe enabled (viewport only)"}else{"Wireframe overlay hidden"}.into();
    }
    fn set_resident_scene_stage_preview(&mut self,enabled:bool){
        if self.ux.prefs.resident_scene_stage_preview==enabled{return;}
        self.ux.prefs.resident_scene_stage_preview=enabled;
        // Force a new real parked worker request so enabling can seed the
        // 3D contribution of the already displayed frame. No project edit,
        // no change to saved renderer settings, and no export enrollment.
        self.clear_viewport_mode_cache();
        self.status=if enabled{"Exact resident 3D preview enabled for eligible scenes"}else{"Exact resident 3D preview disabled"}.into();
    }
    fn clear_viewport_mode_cache(&mut self){
        // A mode switch cancels in-flight shaded/layout results and all
        // derived display/draft/cache inputs, even if project revision and
        // frame are unchanged. Do not expose a shaded RAM/source frame in Layout.
        self.render_epochs.new_scope();
        self.render_scope=None;self.requested=None;self.background_requested=None;
        self.foreground_demand=None;self.failed_preview=None;
        self.shown=None;self.shown_editor=None;self.native_preview_key=None;
        self.preview_composition=None;self.resident_preview_frame=None;self.texture=None;
        self.playing=false;self.cache_intent=preview::CacheIntent::Idle;
        self.preview_cache.purge();self.preview_cache.warming=false;
        self.adaptive_viewport=Default::default();
        let wire=self.wireframe_overlay.reset();self.release_native_preview(wire);
        self.suppress_detail_preview();self.scopes.cancel();
        let native=self.native_preview.take();self.release_native_preview(native);
        let draft=self.authoring.comp_gizmo.take_preview();self.release_native_preview(draft);
    }
    fn request_render(&mut self, ctx: &egui::Context) {
        let identity=(self.session.session_id(),self.session.revision());
        let doc=self.session.shared_document();
        self.request_render_with_snapshot(ctx,&doc,identity);
    }

    fn camera_motion_scope(&self,editor:Option<&aetherflow_headless::editor_camera::Navigation>,
        adaptive_enabled:bool,stage:preview::AdaptiveStage,authored_divisor:u32)->Option<CameraMotionScope> {
        let view=editor?;
        if !adaptive_enabled || stage!=preview::AdaptiveStage::Proxy || self.timeline_scrub
            || self.cache_intent!=preview::CacheIntent::Idle {
            return None;
        }
        let dragging=self.authoring.views.editor.drag.is_some();
        // Piloted playback and a captured Editor Perspective gesture share
        // one coalescing worker lane across timeline frames. Each request
        // still owns its exact frame and view. Editor playback without a
        // gesture retains the ordinary transport lane; release cancels the
        // orbit lane without stopping the clock or authoring a camera.
        if self.playing {
            if view.pilot_camera.is_none()&&!dragging{return None;}
            return Some(CameraMotionScope{frame:-1,drag_generation:if dragging{self.authoring.views.editor.drag_generation}else{0},pilot_camera:view.pilot_camera.clone(),authored_divisor});
        }
        if !dragging{return None;}
        Some(CameraMotionScope{frame:self.frame,drag_generation:self.authoring.views.editor.drag_generation,
            pilot_camera:view.pilot_camera.clone(),authored_divisor})
    }

    fn scrub_motion_scope(&self, adaptive:bool,stage:preview::AdaptiveStage,editor:Option<&aetherflow_headless::editor_camera::Navigation>)->bool {
        adaptive && stage==preview::AdaptiveStage::Proxy && self.timeline_scrub && !self.playing
            && editor.is_none() && self.cache_intent==preview::CacheIntent::Idle
    }

    fn current_preview_failure(&self) -> Option<&str> {
        let stage=self.adaptive_viewport.stage;
        let editor=self.editor_view();
        let authored_divisor=preview::divisor(self.ux.prefs.preview_divisor);
        let camera_motion=self.camera_motion_scope(editor.as_ref(),
            self.adaptive_viewport.enabled(),stage,authored_divisor);
        let layout=self.viewport_layout_for_document(self.session.document());
        let hardware=self.viewport_hardware_for_document(self.session.document()).then_some(self.viewport_hardware_fog);
        let layout_fog=layout&&self.viewport_layout_fog;let layout_contact=if layout{self.viewport_layout_contact}else{[0,10]};
        let wireframe=false;
        let divisor=stage.viewport_divisor(authored_divisor,layout);
        let scope = RenderScopeKey {
            guide_overlay:self.render_scope.as_ref().is_some_and(|scope|scope.guide_overlay),
            session: self.session.session_id(),
            revision: self.session.revision(),
            divisor,
            stage,
            adaptive_reduced:self.adaptive_viewport.enabled() && divisor>1,
            layout,hardware,layout_fog,layout_contact,wireframe,
            display_extent: self.preview_display_extent,
            scrub_motion:self.scrub_motion_scope(self.adaptive_viewport.enabled(),stage,editor.as_ref()),
            view: editor,
            camera_motion,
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
        // An automatically opened node Item that replaced the shared
        // Composition viewer owns that route too. Do not render the hidden
        // Timeline's expensive scene while its node preview waits for GPU.
        let hidden_timeline_route=node_graph_view||self.automatic_node_item_hides_timeline();
        let entered_suppression = self.timeline_route_gate.update(
            hidden_timeline_route,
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

    fn authored_viewer_policy_parked(&self)->bool{
        let doc=self.session.document();
        !self.composition_tab_suspended()&&!self.alpha.item_view&&!self.smart_viewer_is_node()
            &&!self.automatic_node_item_hides_timeline()&&!self.region_viewer.active&&self.ramp_pick_viewer.is_none()
            &&!self.playing&&!self.timeline_scrub&&!self.gizmo_active()&&self.cache_intent==preview::CacheIntent::Idle
            &&self.editor_view().is_none()&&!self.viewport_layout_for_document(doc)&&!self.viewport_hardware_for_document(doc)
            &&self.authoring.views.editor.drag.is_none()&&!self.authoring.comp_gizmo.is_dragging()&&self.gpu_device_lost.is_none()
    }
    fn request_render_with_snapshot(
        &mut self,
        ctx: &egui::Context,
        ui_document: &Document,
        ui_identity: (u64, u64),
    ) {
        if self.composition_tab_suspended(){
            // The last-tab close advanced render epochs, so any old worker
            // replies are stale. Drain them without publishing a hidden image.
            while self.rx.try_recv().is_ok(){self.stale_count+=1;}
            return;
        }
        self.reconcile_inspector_object_drag(ctx,true);
        self.reconcile_known_gizmo_release(ctx);
        self.reconcile_volume_drag(ctx);
        self.reconcile_wireframe_overlay();
        let timeline_render_suppressed = self.sync_preview_routes();
        if self.gpu_device_lost.is_some() {
            self.requested = None;
            self.background_requested = None;
            return;
        }
        // UI widgets can commit edits after the frame's initial snapshot.
        // Reuse that document only while its identity is current; otherwise
        // refresh once so the render input and cache key stay paired.
        let identity=(self.session.session_id(),self.session.revision());
        let refreshed=(identity!=ui_identity).then(||self.session.shared_document());
        let (doc,session_id,revision)=refreshed.as_deref().map_or((ui_document,ui_identity.0,ui_identity.1),
            |current|(current,identity.0,identity.1));
        if self.suppress_full_preview_for_region(ctx,doc){return;}
        // A transform/camera edit must cancel obsolete cache-fill intent
        // before choosing effective quality. Computing admission first made
        // that edit's initial worker request use the stale authored path.
        if self.preview_cache.scope.is_some_and(|scope|scope!=(session_id,revision))
            && self.cache_intent!=preview::CacheIntent::Idle{
            self.cache_intent=preview::CacheIntent::Idle;
            self.playing=false;
            self.status="Preview stopped because the project changed".into();
        }
        // The playback clock advances before this request, while docked
        // camera controls update afterward. Sample the exact current pose
        // before cloning the camera work document, not one UI frame late.
        self.refresh_camera_pilot();
        let editor = self.editor_view();
        let authored_divisor=preview::divisor(self.ux.prefs.preview_divisor);
        let trace_route = if self.alpha.item_view {
            None
        } else if self.smart_viewer_is_node() {
            Some(playback_metrics::ViewerRoute::NodeCanvas)
        } else {
            Some(playback_metrics::ViewerRoute::Timeline)
        };
        let composition_extent = [doc.composition().width, doc.composition().height];
        let viewer_points = self.authoring.views.enabled.then(||self.authoring.views.camera_points()).flatten().unwrap_or_else(||self.ux.viewer_rect.map_or(
            [composition_extent[0] as f32, composition_extent[1] as f32],
            |rect| [rect.width(), rect.height()],
        ));
        // Adaptive 3D is intrinsic to eligible interactive Timeline views,
        // not a preference. Legacy saved opt-out cannot disable it.
        let adaptive_enabled=trace_route==Some(playback_metrics::ViewerRoute::Timeline)
            && !timeline_render_suppressed
            && self.cache_intent==preview::CacheIntent::Idle
            && (editor.is_some() || self.viewport_hardware_for_document(doc) || doc.composition().layers.iter().any(|l|l.scene_3d && l.visible));
        let interaction=self.playing || self.timeline_scrub || self.authoring.views.editor.drag.is_some()
            || self.authoring.comp_gizmo.is_dragging();
        // Orthographic zoom/hover cannot change the camera render demand.
        let viewport_zoom=if self.authoring.views.enabled {self.authoring.views.navigation[0].zoom}else{self.zoom};
        let adaptive_demand=adaptive_enabled.then(||preview::AdaptiveDemand{
            session:session_id,revision,frame:self.frame,view:editor.clone(),zoom:viewport_zoom,
            viewport:viewer_points.map(|x|x.max(0.).round() as u32),cap:authored_divisor,
        });
        if !interaction && (self.authoring.views.enabled||!self.viewport_layout_for_document(doc)&&!self.viewport_hardware_for_document(doc)) {
            if let Some(demand)=adaptive_demand.as_ref() {
                self.adaptive_viewport.preserve_display_only_resize(demand);
            }
        }
        let direct_interactive=self.viewport_hardware_for_document(doc)||self.viewport_layout_for_document(doc);
        self.adaptive_viewport.update_for_policy(adaptive_demand,interaction,Instant::now(),direct_interactive);
        // A matching exact authored route only. Explicit Viewer-authored
        // native projection retains the actual selected cap and pass samples;
        // ordinary preview or interactive proxy cannot impersonate it.
        let accepted_route=!timeline_render_suppressed&&trace_route==Some(playback_metrics::ViewerRoute::Timeline)
            &&!interaction&&!self.gizmo_active()&&!self.viewport_layout_for_document(doc)&&!self.viewport_hardware_for_document(doc)
             &&editor.is_none()&&self.cache_intent==preview::CacheIntent::Idle;
        let accepted_source=self.capability_tools.host.take_accepted_preview().and_then(|p|{
            (accepted_route&&p.matches_owner(&self.session,self.frame,authored_divisor)).then(||Arc::new(p))
        });
        if accepted_source.is_some(){self.adaptive_viewport.stage=preview::AdaptiveStage::Authored;self.adaptive_viewport.presented=false;}
        let stage=self.adaptive_viewport.stage;
        // A draft-transform worker owns the image during a gizmo gesture.
        // Rendering the unchanged committed scene at the same time both
        // competes for GPU and can make the original object appear to jump
        // back. Retain the previously presented committed image as fallback.
        if self.gizmo_active() && !timeline_render_suppressed && !self.playing {
            if self.render_scope.take().is_some() || self.requested.is_some()
                || self.background_requested.is_some(){
                self.render_epochs.new_scope();
            }
            self.requested=None;self.background_requested=None;self.foreground_demand=None;
            while self.rx.try_recv().is_ok(){self.stale_count+=1;}
            return;
        }
        let layout=self.viewport_layout_for_document(doc)&&!timeline_render_suppressed;
        let hardware=(self.viewport_hardware_for_document(doc)&&!timeline_render_suppressed).then_some(self.viewport_hardware_fog);
        let layout_fog=layout&&self.viewport_layout_fog;let layout_contact=if layout{self.viewport_layout_contact}else{[0,10]};
        let wireframe=false;
        let divisor=stage.viewport_divisor(authored_divisor,layout);
        let adaptive_reduced=adaptive_enabled&&divisor>1;
        let camera_motion=self.camera_motion_scope(editor.as_ref(),adaptive_enabled,stage,authored_divisor);
        let scrub_motion=self.scrub_motion_scope(adaptive_enabled,stage,editor.as_ref());
        // Direct native reduced frames differ from legacy box-downsampled
        // Manual frames; never mix them in the authored cache.
        let guide_overlay=trace_route==Some(playback_metrics::ViewerRoute::Timeline)&&self.cache_intent==preview::CacheIntent::Idle&&aetherflow_headless::guide_layer::has_active(doc);
        let guide_transition=self.render_scope.as_ref().is_some_and(|previous|previous.guide_overlay!=guide_overlay);
        if guide_transition {
            self.adaptive_viewport.presented=false;self.shown=None;self.native_preview_key=None;
            if !guide_overlay {
                // A RAM transport or different viewer must not hold a previously
                // composited guide image while waiting for its clean frame.
                let old=self.native_preview.take();self.release_native_preview(old);self.texture=None;
            }
        }
        let cache_allowed=!guide_overlay && !layout && hardware.is_none() && !wireframe && editor.is_none() && stage==preview::AdaptiveStage::Authored && !adaptive_reduced;
        let adaptive_cache_allowed=!guide_overlay && !layout && hardware.is_none() && !wireframe && adaptive_enabled && editor.is_none()
            && matches!(stage,preview::AdaptiveStage::Proxy|preview::AdaptiveStage::Refine);
        // Explicit RAM transport has first claim on the existing authored
        // memory budget. Non-adaptive and editor views never reuse these proxies.
        if !adaptive_enabled || editor.is_some() {self.preview_cache.clear_adaptive();}
        self.playback_metrics.end_if_route_changed(trace_route);
        if trace_route == Some(playback_metrics::ViewerRoute::Timeline) {
            let spec = self.timeline_playback_trace_spec(doc, session_id, revision, divisor);
            self.playback_metrics.sync(spec);
        }
        let extent_for=|q:u32|preview::display_extent(
            composition_extent.map(|x|x.div_ceil(q.max(1))),
            composition_extent,viewer_points,viewport_zoom,ctx.pixels_per_point(),q);
        let mut display_extent=extent_for(divisor);
        let mut authored_display_extent=extent_for(authored_divisor);
        let mut scope = RenderScopeKey {
            guide_overlay,session:session_id,revision,divisor,stage,adaptive_reduced,
            layout,hardware,layout_fog,layout_contact,wireframe,display_extent,view:editor.clone(),camera_motion:camera_motion.clone(),scrub_motion,
        };
        let previous_extent=self.preview_display_extent;
        let same_scene_display= display_extent!=previous_extent && !timeline_render_suppressed && !interaction && (self.authoring.views.enabled||!layout&&hardware.is_none()) && !wireframe
            && self.cache_intent==preview::CacheIntent::Idle && self.preview_display_zoom==viewport_zoom
            && self.preview_divisor==authored_divisor && !previous_extent.contains(&0)
            && self.shown==Some((session_id,revision,self.frame)) && self.shown_editor==editor
            && self.preview_composition.as_ref()==Some(&doc.composition().id)
            && self.viewer_preview_texture_id(doc).is_some()
            && self.render_scope.as_ref().is_some_and(|before|{
                let mut display_only=scope.clone();display_only.display_extent=before.display_extent;
                before.same_worker_scope(&display_only)
            });
        let exact_resident_source=same_scene_display && self.resident_preview_frame.as_ref().is_some_and(|resident|{
            let k=&resident.key;
            k.session==session_id && k.revision==revision && k.frame==self.frame && k.divisor==divisor
                && k.stage==stage && k.adaptive_reduced==adaptive_reduced && k.layout==layout && k.hardware==hardware && k.layout_fog==layout_fog
                && k.guide_overlay==guide_overlay && k.view==editor
        });
        let exact_display_only=if adaptive_enabled {
            self.adaptive_viewport.presented
        }else{
            self.preview_cache.scope==Some((session_id,revision)) && self.preview_cache.contains(self.frame)
        };
        let same_exact_image=same_scene_display && (exact_resident_source || exact_display_only);
        if same_exact_image && display_extent!=previous_extent {
            let needs_more_pixels=display_extent[0]>previous_extent[0]||display_extent[1]>previous_extent[1];
            // A shrink needs no work. If only a certified completed display
            // is cached, retain it rather than re-render a scene solely for
            // dock sizing. A higher-quality conversion can use the exact raw
            // resident frame when one exists. A new scene/frame/stage goes
            // through normal admission and never inherits this exception.
            if !needs_more_pixels || !exact_resident_source {
                display_extent=previous_extent;
                if stage==preview::AdaptiveStage::Authored {authored_display_extent=display_extent;}
                scope.display_extent=display_extent;
            }
        }
        self.preview_display_zoom=viewport_zoom;
        let previous_cache_extent=self.preview_cache_display_extent;
        let commit_cache_extent=!adaptive_enabled || stage==preview::AdaptiveStage::Authored;
        if commit_cache_extent {self.preview_cache_display_extent=authored_display_extent;}
        self.preview_display_extent=display_extent;
        let adaptive_key=adaptive_cache_allowed.then_some(preview::AdaptiveCacheKey{
            session:session_id,revision,frame:self.frame,stage,divisor,extent:display_extent,
        });
        // Interactive quality changes never evict the authored RAM cache or
        // blank the last displayed image. A real authored display-size or
        // selected quality change still invalidates incompatible cache entries.
        if commit_cache_extent && previous_cache_extent != [0,0] && previous_cache_extent!=authored_display_extent {
            self.preview_cache.clear_frames();
            let hold_same_projection=!guide_transition&&!layout&&!wireframe&&self.shown_editor==editor
                &&self.shown.is_some_and(|(sid,_,_)|sid==session_id)
                &&self.preview_composition.as_ref()==Some(&doc.composition().id);
            if !adaptive_enabled && !same_exact_image && !hold_same_projection {self.shown=None;self.native_preview_key=None;}
        }
        if self.preview_divisor != authored_divisor {
            self.preview_divisor = authored_divisor;
            self.preview_cache.purge();
            self.requested = None;
            self.detail = Default::default();
        }
        if self.preview_editor != editor {
            if !adaptive_enabled {
                if self.preview_editor.is_some() && editor.is_some() {
                    self.preview_cache.clear_frames();
                } else {
                    self.preview_cache.purge();
                }
            }
            self.preview_editor = editor.clone();
            // During the same drag, the one admitted worker may finish at
            // its exact requested pose. Do not forget its request on a new
            // pointer sample; the eventual result frees the lane.
            if camera_motion.is_none(){self.requested = None;}
        }
        let resident_frame_key = ResidentPreviewFrameKey {
            guide_overlay,
            session: session_id,
            revision,
            frame: self.frame,
            divisor,
            stage,
            adaptive_reduced,
            layout,hardware,layout_fog,layout_contact,
            view: editor.clone(),
        };
        if let Some(accepted)=self.resident_preview_frame.as_ref().and_then(|r|r.accepted.as_ref()){
            let invalid=accepted.invalidated();let ineligible=!accepted_route;
            if invalid||ineligible{
                // Adopted media frames never become a RAM fill/transport or
                // adaptive proxy source. Drop its raw witness on route change
                // and let ordinary scheduler/cache admission take over.
                self.resident_preview_frame=None;self.adaptive_viewport.presented=false;
                self.requested=None;self.background_requested=None;self.foreground_demand=None;
                self.render_epochs.new_scope();
                if invalid{
                    self.shown=None;self.native_preview_key=None;
                    let old=self.native_preview.take();self.release_native_preview(old);self.texture=None;
                }
            }
        }
        if self.resident_preview_frame.as_ref().is_some_and(|resident| resident.key != resident_frame_key){
            self.resident_preview_frame = None;
        }

        if self.failed_preview.as_ref().is_some_and(|failure| {
            failure.scope != scope
                || failure.frame != self.frame
                || failure.generation != self.preview_cache.generation
        }) {
            self.failed_preview = None;
        }
        if !self.render_scope.as_ref().is_some_and(|before|before.same_worker_scope(&scope)) {
            self.render_epochs.new_scope();
            self.requested = None;
            self.background_requested = None;
            self.foreground_demand = None;
        }
        // Retain the exact latest pose for failure/presentation checks, even
        // when its worker domain is stable within the current gesture.
        self.render_scope=Some(scope.clone());
        let key = (session_id, revision, self.frame);
        let realtime = self.playing
            && self.cache_intent==preview::CacheIntent::Idle && !self.timeline_scrub;
        self.preview_cache
            .set_budget(self.ux.prefs.preview_cache_mib);
        let previous_scope = self.preview_cache.scope;
        if previous_scope != Some((session_id, revision)) {
            // Stage-specific results are only reusable for the exact immutable
            // revision, even for non-rendering document edits.
            self.preview_cache.clear_adaptive();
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
            // Motion permits only the single admitted foreground generation.
            // An older generation (including a duplicate completion) cannot
            // overwrite a more recent pose. Release/new gesture changes scope.
            let motion_result=camera_motion.as_ref().is_some_and(|motion|
                r.priority==RenderPriority::Foreground && (r.frame==motion.frame || (realtime&&motion.frame==-1))
                    && self.requested==Some((r.session,r.revision,r.frame))
                    && r.view.as_ref().is_some_and(|view|view.pilot_camera==motion.pilot_camera)
                    && self.render_epochs.is_work_current(r.ticket));
            // The held Timeline pointer may advance faster than the renderer.
            // Finish the single admitted proxy, then take the newest frame.
            // The scope flag retires its ticket on release, edit or route change.
            let scrub_result=scrub_motion && r.priority==RenderPriority::Foreground
                && self.requested==Some((r.session,r.revision,r.frame))
                && r.view==editor && self.render_epochs.is_work_current(r.ticket);
            if !self.render_epochs.is_scope_current(r.ticket)
                || (camera_motion.is_some()&&!motion_result)
                || (scrub_motion&&!scrub_result)
                || r.generation != self.preview_cache.generation
                || r.divisor != divisor
                || (r.session, r.revision) != (key.0, key.1)
            {
                self.stale_count += 1;
                continue;
            }
            if r.view == editor || motion_result {
                let request_key = (r.session, r.revision, r.frame);
                match r.priority {
                    RenderPriority::Foreground if self.requested == Some(request_key) => {
                        self.requested = None;
                        self.pending_render_activity = None;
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
                    if r.view == editor && cache_allowed {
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
                        && (preview_matches((r.session, r.revision, r.frame), key)
                            || ((scrub_result || (motion_result&&realtime)) && self.shown!=Some(key)))
                    {
                        self.native_preview_key = None;
                        self.texture = Some(texture);
                        self.preview_composition = Some(doc.composition().id.clone());
                        self.shown_editor = r.view;
                        self.shown = Some((r.session, r.revision, r.frame));
                        if self.shown_editor==editor && self.shown==Some(key) {self.adaptive_viewport.note_presented(Instant::now());}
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
                RenderOutcome::ReadyGpu(output, backend, source_frame,accepted) => {
                    // A dependency watcher can invalidate between worker
                    // completion and this UI frame. Never publish that result.
                    if accepted.as_ref().is_some_and(|p|p.invalidated()||!accepted_route){continue;}
                    let adopted=accepted.is_some();
                    let result_key = (r.session, r.revision, r.frame);
                    if adopted && (result_key != key || r.view != editor
                        || r.priority != RenderPriority::Foreground || timeline_render_suppressed || wireframe) {continue;}
                    if r.view == editor
                        && r.priority == RenderPriority::Foreground
                        && !timeline_render_suppressed && !wireframe
                    {
                        let accepted_display_lease=accepted.as_ref().map(|source|{
                            self.resident_preview_frame.as_ref()
                                .and_then(|old|old.accepted_display_lease.as_ref())
                                .filter(|lease|Arc::ptr_eq(&lease.0,source))
                                .cloned()
                                .unwrap_or_else(||Arc::new(AcceptedDisplayLease(source.clone())))
                        });
                        self.resident_preview_frame = Some(ResidentPreviewFrame {
                            key: ResidentPreviewFrameKey {
                                guide_overlay,
                                session: r.session,
                                revision: r.revision,
                                frame: r.frame,
                                divisor: r.divisor,
                                stage,
                                adaptive_reduced,
                                layout,hardware,layout_fog,layout_contact,
                                view: r.view.clone(),
                            },
                            frame: source_frame,
                            accepted,
                            accepted_display_lease,
                        });
                    }
                    if !adopted && r.view == editor && cache_allowed {
                        self.preview_cache.insert_gpu(r.frame, output.clone());
                        if matches!(
                            self.cache_intent,
                            preview::CacheIntent::SpaceFillAndPlay { .. }
                                | preview::CacheIntent::RamFillAndPlay { .. }
                        ) {
                            self.cache_cursor = r.frame.saturating_add(1);
                        }
                    }
                    if !adopted && r.view.is_none() {
                        if let Some(cache_key)=adaptive_key {
                            self.preview_cache.insert_adaptive(cache_key.for_frame(r.frame),output.clone());
                        }
                    }
                    // The wall clock may pass a slow, valid foreground render.
                    // Draw it only as a labelled non-editable hold, never over an exact image.
                    let realtime_hold = realtime && r.priority==RenderPriority::Foreground
                        && self.shown!=Some(key);
                    let scrub_hold=scrub_result && self.shown!=Some(key);
                    if !timeline_render_suppressed && (preview_matches(result_key, key) || realtime_hold || scrub_hold) {
                        match self.present_gpu_preview(output) {
                            Ok(_) => {
                                self.texture = None;
                                self.native_preview_key = Some(result_key);
                                self.preview_composition = Some(doc.composition().id.clone());
                                self.shown_editor = r.view;
                                self.shown = Some(result_key);
                                if adopted {
                                    if let Some(lease)=self.resident_preview_frame.as_ref().and_then(|r|r.accepted_display_lease.as_ref()){
                                        let wake=ctx.clone();lease.0.monitor(move||wake.request_repaint());
                                    }
                                }
                                let exact_pose=self.shown_editor==editor;
                                if result_key==key && exact_pose {self.adaptive_viewport.note_presented(Instant::now());}
                                if motion_result {
                                    self.profiler.record_camera_motion_presentation(r.session,r.revision,r.frame,
                                        r.ticket.scope_epoch,r.ticket.foreground_epoch,r.divisor,exact_pose,r.started);
                                }
                                self.backend = backend;
                                self.playback_metrics.select_texture(
                                    r.frame,
                                    Some(r.frame),
                                    playback_metrics::TextureSource::TimelineFreshGpu,
                                    Instant::now(),
                                );
                            }
                            Err(error) => {
                                if adopted {self.resident_preview_frame=None;}
                                self.status = error;
                            },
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
                        guide_overlay,
                        session: r.session,
                        revision: r.revision,
                        divisor: r.divisor,
                        stage,
                        adaptive_reduced,
                        layout,hardware,layout_fog,layout_contact,wireframe,
                        display_extent: self.preview_display_extent,
                        view: r.view.clone(),
                        camera_motion:camera_motion.clone(),
                        scrub_motion,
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
                        if !adaptive_enabled {
                            self.shown = None;
                            self.shown_editor = None;
                            self.preview_composition = None;
                            self.native_preview_key = None;
                            let old_preview = self.native_preview.take();
                            self.release_native_preview(old_preview);
                            self.texture = None;
                        }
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
        if !timeline_render_suppressed && cache_allowed {
            if let Some(texture) = self.preview_cache.get(self.frame) {
                self.texture = Some(texture);
                self.native_preview_key = None;
                self.preview_composition = Some(doc.composition().id.clone());
                self.shown_editor = editor.clone();
                self.shown = Some(key);
                self.adaptive_viewport.note_presented(Instant::now());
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
                        self.adaptive_viewport.note_presented(Instant::now());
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
        let mut adaptive_cached_current=false;
        if !timeline_render_suppressed {
            if let Some(cache_key)=adaptive_key {
                if let Some(output)=self.preview_cache.get_adaptive(cache_key) {
                    // A fresh result may already have been committed above.
                    // Do not falsely count it as a reused frame or rebind the
                    // same texture every idle UI redraw.
                    let already_displayed=self.shown==Some(key) && self.native_preview_key==Some(key)
                        && self.shown_editor.is_none() && self.native_preview.as_ref()
                            .is_some_and(|current|Arc::ptr_eq(&current.output,&output));
                    let presented=already_displayed || match self.present_gpu_preview(output) {
                        Ok(_)=>{
                            self.preview_cache.note_adaptive_reuse();
                            self.resident_preview_frame=None; // display-only; not a scopes source
                            self.texture=None;self.native_preview_key=Some(key);
                            self.preview_composition=Some(doc.composition().id.clone());
                            self.shown_editor=None;self.shown=Some(key);
                            self.playback_metrics.select_texture(self.frame,None,
                                playback_metrics::TextureSource::TimelineAdaptiveCacheGpu,Instant::now());
                            true
                        }
                        Err(error)=>{
                            self.preview_cache.remove_adaptive(cache_key);
                            self.status=error;false
                        }
                    };
                    if presented {
                        adaptive_cached_current=true;
                        self.adaptive_viewport.note_presented(Instant::now());
                        // A hit is also a foreground demand. Retire competing
                        // stale requests promptly, rather than leaving them to
                        // block the next uncached scrub frame.
                        if self.foreground_demand!=Some(key) && !(scrub_motion && self.requested.is_some()) {
                            self.render_epochs.new_foreground_demand();
                            self.foreground_demand=Some(key);
                            self.requested=None;
                            self.background_requested=None;
                        }
                    }
                }
            }
        }
        if !timeline_render_suppressed && self.shown==Some(key) && self.preview_composition.as_ref()==Some(&doc.composition().id){
            self.profiler.record_text_presentation(session_id,revision);
        }
        let cached_current=adaptive_cached_current || (cache_allowed && self.preview_cache.contains(self.frame));
        // With an explicit editor/pilot view the ordinary timeline cache is
        // disabled. A current GPU display is still complete work; do not
        // keep scheduling redisplays of its identical resident source.
        let resident_display_current=resident_frame_key.displayed(
            self.resident_preview_frame.as_ref().map(|r|&r.key),self.shown,self.native_preview_key,
            self.shown_editor.as_ref(),self.native_preview.as_ref().map(|preview|
                [preview.output.width(),preview.output.height()]),display_extent);
        let adaptive_ready=adaptive_enabled && self.adaptive_viewport.presented
            && (resident_display_current || cached_current || self.native_preview.is_none());
        if !timeline_render_suppressed
            && !cached_current && !adaptive_ready && !resident_display_current
            && self.foreground_demand != Some(key)
            && (!(realtime || scrub_motion) || self.requested.is_none())
        {
            self.render_epochs.new_foreground_demand();
            self.foreground_demand = Some(key);
            // Any queued warm frame from the prior urgent demand is obsolete;
            // its completed output may still be retained if it reached the UI.
            self.background_requested = None;
            self.requested = None;
        }
        let mut target = if !timeline_render_suppressed && !cached_current && !adaptive_ready && !resident_display_current
        {
            Some(self.frame)
        } else {
            None
        };
        if self.current_preview_failure().is_some() || ((realtime || camera_motion.is_some() || scrub_motion) && self.requested.is_some()) {
            target = None;
        }
        let may_warm = !guide_overlay && !adaptive_enabled && preview::background_warming_allowed(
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
            let wanted = (key.0, key.1, frame);
            let priority = if frame == self.frame && !cached_current {
                RenderPriority::Foreground
            } else {
                RenderPriority::Background
            };
            let already_requested = match priority {
                RenderPriority::Foreground => self.requested == Some(wanted),
                RenderPriority::Background => self.background_requested == Some(wanted),
            };
            // Defer only speculative warming and a parked quality refinement
            // when the same scene, revision, composition and frame already has
            // a visible image. Never postpone an accepted exact resident frame,
            // first image, active gesture/playback or explicit RAM transport.
            let held_current_pose=self.shown==Some(key)&&self.preview_composition.as_ref()==Some(&doc.composition().id)
                &&self.shown_editor==editor&&self.native_preview.is_some();
            let deferrable_refinement=adaptive_enabled&&stage!=preview::AdaptiveStage::Proxy
                &&held_current_pose&&!interaction&&!layout&&hardware.is_none()&&!wireframe&&editor.is_none()
                &&accepted_source.is_none()&&self.cache_intent==preview::CacheIntent::Idle;
            let deferrable_idle=trace_route==Some(playback_metrics::ViewerRoute::Timeline)
                &&self.cache_intent==preview::CacheIntent::Idle&&!interaction
                &&(priority==RenderPriority::Background||deferrable_refinement);
            let defer=deferrable_idle&&aetherflow_headless::native_render_admission::assistant_preview_pending();
            if defer{ctx.request_repaint_after(Duration::from_millis(100));}
            if !already_requested&&!defer {
                // An actual Composition worker receives this only after the
                // normal adaptive sequence settles at full authored Preview.
                // No animation/transport fill, camera editor, reduced raster,
                // Layout/Wireframe, Node/Item or Final request is enrolled.
                let resident_request=self.ux.prefs.resident_scene_stage_preview
                    &&trace_route==Some(playback_metrics::ViewerRoute::Timeline)
                    &&adaptive_enabled&&stage==preview::AdaptiveStage::Authored&&divisor==1
                    &&priority==RenderPriority::Foreground&&frame==self.frame
                    &&!interaction&&editor.is_none()&&!layout&&hardware.is_none()&&!wireframe
                    &&self.cache_intent==preview::CacheIntent::Idle;
                // For an adopted source, compare the exact draft/view
                // Document rather than adding a resident-render-only flag.
                let accepted=if accepted_route&&priority==RenderPriority::Foreground&&frame==self.frame{
                    accepted_source.clone().or_else(||self.resident_preview_frame.as_ref()
                        .filter(|r|r.key==resident_frame_key).and_then(|r|r.accepted.clone()))
                }else{None};
                let recipe=PreviewWorkRecipe{stage,interaction,hardware,layout,layout_fog,layout_contact,
                    layout_motion_lod:(layout&&self.viewport_layout_lod&&stage==preview::AdaptiveStage::Proxy&&interaction)
                        .then(||(viewport_zoom as f64*ctx.pixels_per_point() as f64).max(1.)),
                    adaptive_native_authored:adaptive_enabled&&stage==preview::AdaptiveStage::Authored&&divisor>1,
                    resident_stage:resident_request&&accepted.is_none()};
                // Only the actual Priority render worker supports deferred
                // capture. Legacy/synthetic channels keep inspecting the
                // exact eager prepared document as before. Source pointer
                // equality is required: never substitute an unpaired doc.
                let deferred_camera=matches!(&self.tx,RenderSenders::Priority(_))
                    &&priority==RenderPriority::Foreground&&camera_motion.is_some()
                    &&self.authoring.views.editor.drag.is_some()&&editor.is_some()
                    &&!recipe.resident_stage&&accepted.is_none()
                    &&(session_id,revision)==(self.session.session_id(),self.session.revision())
                    &&std::ptr::eq(doc,self.session.document());
                let view_doc=if deferred_camera{
                    self.session.shared_document()
                }else{
                    let _prepare=aetherflow_headless::profile_capture::scope("Studio / admitted preview work-document preparation");
                    match recipe.prepare(doc,editor.as_ref()){Ok(work)=>Arc::new(work),Err(e)=>{self.status=e.to_string();return;}}
                };
                let native_reduced_supported=render::adaptive_native_3d_supported(doc);
                let adaptive_reason=if trace_route!=Some(playback_metrics::ViewerRoute::Timeline){"non_timeline_viewer"}
                    else if timeline_render_suppressed{"timeline_suppressed"}
                    else if self.cache_intent!=preview::CacheIntent::Idle{"cached_transport"}
                    else if !adaptive_enabled{"no_visible_3d"}
                    else if divisor>1&&!native_reduced_supported{"compatibility_full_raster"}
                    else if stage==preview::AdaptiveStage::Authored&&divisor>1{"authored_reduced"}
                    else {"eligible"};
                // Advance a generation only when submitting the next motion
                // pose, after the previous admitted result was consumed. This
                // does not cancel a live render on each pointer event.
                if camera_motion.is_some() || scrub_motion {self.render_epochs.new_foreground_demand();}
                let request = RenderRequest {
                    guide_overlay,
                    divisor,
                    preview_context:Some(PreviewRequestContext{
                        mode:if layout{"layout"}else if hardware.is_some(){"fast_preview"}else if adaptive_enabled{"auto"}else{"authored"},
                        route:match trace_route{Some(playback_metrics::ViewerRoute::Timeline)=>"timeline",Some(playback_metrics::ViewerRoute::NodeCanvas)=>"node_canvas",None=>"item"},
                        effective_stage:stage.viewport_label(divisor),
                        idle_divisor:authored_divisor,adaptive_admitted:adaptive_enabled,
                        native_reduced_supported,
                        interaction,reason:adaptive_reason,deferrable_refinement,
                    }),
                    display_extent,
                    resident_frame: (!deferred_camera).then(||self
                        .resident_preview_frame
                        .as_ref()
                        .filter(|resident| {
                            !wireframe && frame == self.frame && resident.key == resident_frame_key
                        })
                        .map(|resident| resident.frame.clone())).flatten(),
                    accepted,
                    view: editor.clone(),
                    priority,
                    ticket: self.render_epochs.ticket(),
                    generation: self.preview_cache.generation,
                    doc: view_doc,
                    deferred_camera:deferred_camera.then_some(recipe),
                    revision,
                    frame,
                    session: session_id,
                    started: Instant::now(),
                };
                let request_activity = PendingRenderActivity {
                    key: wanted, ticket: request.ticket, generation: request.generation,
                    quality: if adaptive_enabled {
                        match stage {
                            preview::AdaptiveStage::Proxy => transport::RenderActivityQuality::Proxy,
                            preview::AdaptiveStage::Refine => transport::RenderActivityQuality::Refine,
                            preview::AdaptiveStage::Authored if hardware.is_some() => transport::RenderActivityQuality::FastSettled,
                            preview::AdaptiveStage::Authored if layout => transport::RenderActivityQuality::LayoutSettled,
                            preview::AdaptiveStage::Authored => transport::RenderActivityQuality::Authored,
                        }
                    } else { transport::RenderActivityQuality::Fixed },
                };
                if self.tx.try_send(request) {
                    match priority {
                        RenderPriority::Foreground => {
                            self.requested = Some(wanted);
                            self.pending_render_activity = Some(request_activity);
                        },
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
                || (!adaptive_enabled && editor.is_none() && self.preview_cache.warming))
            && self.requested.is_none()
            && self.current_preview_failure().is_none()
        {
            // The worker requests an immediate repaint when it finishes. Avoid
            // polling at 125 Hz (and cloning the document each poll) while a
            // slow frame is rendering; keep a modest retry only if no worker
            // request is outstanding.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if self.adaptive_viewport.needs_idle_tick() && !interaction && self.current_preview_failure().is_none() {
            ctx.request_repaint_after(Duration::from_millis(70));
        }
    }
}
impl eframe::App for Studio {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.startup_loading.is_some() { return; }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.persist_creative_conversations();
        }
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
        if self.startup_loading_frame(&ctx) { return; }
        self.sync_comp_tabs();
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
                if id.starts_with("recent_project:") {
                    let path = self.menus.as_ref().and_then(|m|m.recent_project(&id));
                    if let Some(path) = path { self.open_recent_project(path, &ctx); }
                } else { self.dispatch(&id, &ctx); }
            }
        }
        self.finish_assistant_project_image_drop(&ctx);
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
            if self.try_assistant_file_drop(&ctx,&dropped) {
                // A chat drop is a local draft attachment, never Project import.
            } else if dropped.len() == 1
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
                    Ok(path) if self.ignore_duplicate_admitted_gemma_open(&path) => {}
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
        self.poll_media_import(&ctx);
        self.poll_media_relink(&ctx);
        self.poll_generation(&ctx);
        self.poll_export(&ctx);
        self.run_queue(&ctx);
        self.poll_proxy_verification(&ctx);
        self.poll_tracking(&ctx);
        self.poll_roto(&ctx);
        self.poll_artwork(&ctx);
        self.poll_script(&ctx);
        self.poll_capabilities(&ctx);
        self.poll_creative_assistant(&ctx);
        #[cfg(target_os = "macos")]
        self.poll_storyboard(&ctx);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            self.history_gesture = Some(ctx.cumulative_frame_nr());
        } else if !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
            self.history_gesture = None;
        }
        self.history_user_phase = true;
        self.shot_window(&ctx);
        // Cancel only the close request. Returning from ui here presents an
        // empty surface and hides the very dialog the user must interact with.
        let mut closing=ctx.input(|i| i.viewport().close_requested());
        if closing {
            if self.dialog_open(){
                self.status="Finish or cancel the open dialog before closing.".into();
                closing=false;
            }else{
                self.alpha.queue_running=false;
                if !self.alpha.queue.is_empty(){
                    self.show_render_queue();
                    self.status="Save or clear pending render jobs before closing.".into();
                    closing=false;
                }else if let Some(job)=self.export_job.as_ref(){
                    job.cancel.store(true, Ordering::Release);
                    self.status="Cancelling export. Close again after it finishes.".into();
                    closing=false;
                }
            }
            if !closing{ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);}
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
        if closing && !self.allow_close {
            if !self.flush_generation_prompts(None)||!self.flush_fields(){
                self.status=format!("Cannot quit with an invalid Inspector draft. Correct it or open Composition Settings to explicitly discard it: {}",self.status);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }else if self.session.dirty(){
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending=Some(Action::Close);
            }
        }
        self.sync_comp_tabs();
        let ui_identity = (self.session.session_id(), self.session.revision());
        let d = self.session.shared_document();
        let c = d.composition();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — AetherFlow Studio",
            if self.composition_tab_suspended(){"No composition open"}else{&c.name},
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
            } else if cache_active && matches!(self.cache_intent, preview::CacheIntent::RamPlayCached { .. }) {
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
        if self.authoring.live_layer.is_none() && !ctx.egui_wants_keyboard_input() && !self.dialog_open() {
            let source_focus = matches!(self.ux.hover_panel.as_str(), "Tracking" | "Chroma Key")
                || self.smart_viewer_canvas_focused()
                || self.roto_viewer_focused();
            self.timeline_playback_shortcut(&ctx);
            let mods = ctx.input(|i| i.modifiers);
            if !self.native_menus() && mods.command && ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                self.history(mods.shift);
            }
            if !source_focus
                && !self.composition_tab_suspended()
                && !self.native_menus()
                && mods.command
                && ctx.input(|i| i.key_pressed(egui::Key::D))
            {
                self.duplicate();
            }
        }
        self.profiler_tick(&ctx);
        self.auxiliary_windows(&ctx);
        self.application_windows(&ctx);
        self.effect_picker_ui(&ctx);
        self.node_palette_ui(&ctx);
        #[cfg(target_os = "macos")]
        if self.menus.is_some() {
            let recent = self.recent_projects().to_vec();
            let menus = self.menus.as_ref().unwrap();
            menus.update_recent_projects(&recent, self.dialog_open());
            menus.update(menus::State {
                blocked: self.dialog_open(),
                close_blocked:self.close_command_blocked(&ctx),
                timeline_tab_context:self.timeline_tab_close_context(),
                text: self.authoring.live_layer.is_some() || ctx.egui_wants_keyboard_input(),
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
                layers: if self.composition_tab_suspended(){0}else{c.layers.len()},
                curve_convertible: !self.composition_tab_suspended()&&c.layers.iter().find(|l|l.id==self.selected).is_some_and(|l|aetherflow_headless::curve3d::convertible_2d_layer(self.session.document(),l)),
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
                            ("add", "New Solid Layer…"),
                            ("solid_settings", "Edit selected Solid Source…"),
                            ("adjustment", "New Adjustment Layer"),
                            ("new_rectangle_shape", "New Rectangle Shape Layer"),
                            ("new_ellipse_shape", "New Ellipse Shape Layer"),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.dispatch(id, &ctx);
                            }
                        }
                        for &(title,entries) in LAYER_CREATION_SUBMENUS{
                            ui.menu_button(title,|ui|{
                                for &(id,label) in entries{
                                    if ui.button(label).clicked(){
                                        ui.close();
                                        self.dispatch(id,&ctx);
                                    }
                                }
                            });
                        }
                        let can_curve=self.layer().is_some_and(|layer|aetherflow_headless::curve3d::convertible_2d_layer(self.session.document(),&layer));
                        if ui.add_enabled(can_curve,egui::Button::new("Convert to 3D Curve")).on_hover_text("Create an independent editable guide at the playhead; keep the original 2D Shape").clicked(){ui.close();self.dispatch("convert_curve3d",&ctx);}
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
                            ui.close();self.dispatch("new_null", &ctx);
                        }
                        if ui.button("New 3D Null").clicked(){ui.close();self.dispatch("new_null_3d",&ctx);}
                    });
                    self.file_menu(ui, &ctx);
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
                            ("panel_profiler", "Profiler"),
                            ("panel_alignment", "Alignment"),
                            ("panel_scopes", "Scopes"),
                        ]
                        .iter()
                        .copied()
                        .chain(creative_assistant::window_commands().iter().copied())
                        {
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
                            let session_id=self.session.session_id();
                            let missing=aetherflow_headless::missing_effects::cached_report(self.session.document(),session_id,self.session.revision());
                            if missing.is_empty(){
                                ui.add(egui::Label::new(&self.status).truncate()).on_hover_text(&self.status);
                            }else{
                                let ctx=ui.ctx().clone();let dismiss_id=egui::Id::new(("unavailable-effects-notice",session_id));
                                let show=ctx.data(|d|!d.get_temp::<bool>(dismiss_id).unwrap_or(false));
                                let clicked=ui.add(egui::Button::new(format!("{} unavailable effects · degraded preview",missing.len())).small()).on_hover_text("Review missing effects").clicked();
                                if show||clicked{
                                    let mut opened=true;let mut dismiss=false;
                                    egui::Window::new("Missing Effects").id(dismiss_id.with("window")).open(&mut opened).collapsible(false).default_width(435.).show(&ctx,|ui|{
                                        ui.label("These effects are muted in the Viewer until available. Original settings are preserved.");
                                        egui::ScrollArea::vertical().max_height(250.).show(ui,|ui|{
                                            for item in &missing{
                                                ui.strong(&item.name);
                                                ui.small(format!("{} · {}",item.location,item.reason));
                                                if item.generator{ui.small("Generator uses its disabled base.");}
                                            }
                                        });
                                        ui.separator();ui.label("Restore or enable the verified package in Plugin Manager and restart, or explicitly disable the effect before final rendering.");
                                        if ui.button("Continue editing").clicked(){dismiss=true;}
                                    });
                                    ctx.data_mut(|d|d.insert_temp(dismiss_id,!opened||dismiss));
                                }
                            }
                        },
                    );
                });
            });
        });
        self.sync_fields();
        self.request_render_with_snapshot(&ctx, &d, ui_identity);
        self.project_preview.begin_paint();
        self.docked_workspace(ui, &ctx, &d, frames);
        self.project_preview.end_paint();
        self.item_editor_ui(&ctx);
        self.media_relink_dialog(&ctx);
        self.project_delete_ui(&ctx);
        self.material_delete_ui(&ctx);
        self.sync_audio();
        self.settings_ui(&ctx);
        self.solid_dialog(&ctx);
        self.precompose_dialog(&ctx);
        self.key_editor_ui(&ctx);

        self.alpha_windows(&ctx);
        self.workspace_presets_ui(&ctx);
        self.scripts_ui(&ctx);
        self.capability_tools_ui(&ctx);
        self.agent_manager_ui(&ctx);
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
        if self.flush_generation_prompts(Some(ctx.cumulative_frame_nr()))&&self.session.revision()!=ui_identity.1{ctx.request_repaint();}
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

#[cfg(test)]
fn enable_review47_stone_effects_for_tests()->ExampleGpuEffectsTestGuard {
    let lock=EXTERNAL_EFFECT_CONFIGURATION_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous=aetherflow_headless::plugin_api::external_effect_plugins();
    let previous_directory=previous.first().and_then(|(plugin,_)|plugin.manifest_path.parent()?.parent()).map(std::path::Path::to_path_buf);
    let previous_enabled=previous.iter().filter(|(_,enabled)|*enabled).map(|(plugin,_)|plugin.manifest.id.clone()).collect();
    let root=std::path::PathBuf::from(std::env::var("AFS_REVIEW47_STONE_EFFECTS").expect("set copied fixture Effects path"));
    let enabled:std::collections::BTreeSet<String>=serde_json::from_slice(&std::fs::read(root.parent().unwrap().join("enabled.json")).unwrap()).unwrap();
    let scratch=std::env::temp_dir().join(format!("aetherflow-review47-fixture-{}-{}",std::process::id(),uuid::Uuid::new_v4()));
    let empty_directory=scratch.with_extension("empty");let package_directory=scratch;
    std::fs::create_dir(&empty_directory).unwrap();std::fs::create_dir(&package_directory).unwrap();
    for entry in std::fs::read_dir(root).unwrap(){let e=entry.unwrap();if e.file_type().unwrap().is_dir(){copy_studio_test_package(&e.path(),&package_directory.join(e.file_name())).unwrap();}}
    aetherflow_headless::plugin_api::configure_external_effects(&package_directory,enabled).expect("configure exact copied signed fixture effect registry");
    ExampleGpuEffectsTestGuard{_lock:lock,previous_directory,previous_enabled,empty_directory,package_directory}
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
    // Removed permissive environment startup: only the explicit scoped
    // operator command (or normal Settings authorization) starts live access.
    if std::env::var_os("AETHERFLOW_MCP_SCRATCH").is_some()||std::env::var_os("AETHERFLOW_MCP_EDIT_ACTIVE").is_some(){
        eprintln!("Legacy MCP startup environment is unsupported; use explicit --authorize-local-mcp and scope flags.");
        std::process::exit(2);
    }
    let args:Vec<_>=std::env::args_os().collect();
    let operator_mcp=match aetherflow_headless::capabilities::operator_launch::Plan::parse(&args[1..],&std::env::temp_dir()){
        Ok(plan)=>plan,Err(error)=>{eprintln!("Local MCP launch refused: {error}");std::process::exit(2);}
    };
    // Explicit CLI scope always wins; it can never inherit a remembered grant.
    let paired=if operator_mcp.is_none(){
        match aetherflow_headless::capabilities::paired_operator::Store::profile().and_then(|s|s.load()){
            Ok(policy)=>policy,Err(error)=>{eprintln!("Remembered assistant unavailable: {error}");None}
        }
    }else{None};
    // Refuse invalid debug configuration before starting a crash-report session
    // or touching native window/GPU state.
    let gpu_backends = match aetherflow_headless::gpu_backend::selected_backends() {
        Ok(backends) => backends,
        Err(error) => {
            eprintln!("GPU backend configuration: {error}");
            std::process::exit(2);
        }
    };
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
        Box::new(move |cc| Ok(Box::new(Studio::new(cc, previous_crash_report, operator_mcp, paired)))),
    );
    drop(crash_session);
    result
}

#[cfg(test)]
fn animated_active_camera_safety_fixture()->(Document,String,String){
    // Native project with a real authored active camera, an inactive second
    // camera, and two position keys. No camera/scene mutations are inferred
    // from synthetic preview frames; tests below assert actual document data.
    let (doc,object)=aetherflow_headless::starter::default_cube().unwrap();
    let camera=doc.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().id.clone();
    let (doc,second)=aetherflow_headless::editor_camera::create_from_view(&doc,&aetherflow_headless::editor_camera::Navigation::default()).unwrap();
    let mut s=Session::new(doc).unwrap();s.apply(s.revision(),&[Command::ActivateCamera{layer:Some(camera.clone())}]).unwrap();
    for frame in [0,9]{
        let doc=s.document();let layer=doc.composition().layers.iter().find(|l|l.id==camera).unwrap();
        let time=evaluate::frame_time(doc.composition(),frame).unwrap();
        let x=layer.object_transform.as_ref().unwrap().position[0]+frame as f64*1.25;
        let cmd=editor::property(layer,"objectPositionX",serde_json::json!(x),time,true);
        s.apply(s.revision(),&[cmd]).unwrap();
    }
    let doc=s.snapshot().document;
    assert_eq!(aetherflow_headless::scene_render_settings::active_camera(&doc,evaluate::frame_time(doc.composition(),0).unwrap()).unwrap().id,camera);
    assert!(!doc.composition().layers.iter().find(|l|l.id==second).unwrap().visible);
    assert!(doc.composition().layers.iter().find(|l|l.id==camera).unwrap().tracks.iter().any(|t|t.keys.len()==2));
    (doc,object,camera)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_startup_initializer_uses_cube_and_file_new_remains_distinct_from_fixture(){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_startup_parts(tx,rx,std::env::temp_dir());
        let launch=s.session.snapshot();assert_eq!(launch.document.compositions.len(),1);
        assert_eq!(launch.document.composition().name,"Default Cube");assert_eq!(launch.document.composition().layers.len(),3);
        let cube=launch.document.composition().layers.iter().find(|l|l.id==s.selected).unwrap();
        assert_eq!(cube.name,"Cube");assert!(cube.scene_3d);assert_eq!(s.frame,0);
        assert!(s.target.is_none());s.session.saved(&launch);assert!(!s.session.dirty());
        let ctx=egui::Context::default();s.perform(Action::New,&ctx);
        let new=s.session.snapshot();
        assert_ne!(new.document.document_id,launch.document.document_id);
        assert_eq!(new.document.composition().name,"Untitled composition");
        assert_eq!(new.document.composition().layers.len(),1);
        let l=&new.document.composition().layers[0];
        assert_eq!(l.transform.anchor,[320.,180.]);
        let folders=aetherflow_headless::project_folders::project_folders(&new.document).unwrap();
        assert!(l.source.as_ref().is_some_and(|id|folders.memberships.contains_key(id)));
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let fixture=Studio::from_parts(tx,rx,std::env::temp_dir());
        assert_eq!(fixture.session.snapshot().document.composition().name,"First motion study");assert_eq!(fixture.selected,"solid-red");
    }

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
        properties_layout::set_section_open_for_test(&ctx,&studio.properties_scope(),properties_layout::Section::Transform,true);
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
            guide_overlay:false,
            divisor: 1,
            preview_context:None,
            display_extent: [1, 1],
            resident_frame: None,
            accepted:None,
            view: None,
            priority,
            ticket,
            generation: 0,
            doc: Arc::new(editor::demo()),
            deferred_camera:None,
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

    #[test]
    #[ignore="native GPU pre-compose backdrop and masked-adjustment parity"]
    fn precompose_native_gpu_preserves_adjustment_backdrop_and_reopen(){
        let (_registry,_)=enable_recovery_preview_gpu_plugins();
        let time=Time::new(0,1).unwrap();
        let render=|doc:&Document|{
            let frame=render::at_time_gpu_cancelable(doc,time,&||false).unwrap();
            aetherflow_headless::export::gpu_image_bytes(&frame,aetherflow_headless::export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap()
        };
        let mut normal=editor::demo();
        normal.composition_mut().width=320;
        normal.composition_mut().height=180;
        let (_,Command::ReplaceDocument{document:nested})=authoring::precompose(&normal,&std::collections::BTreeSet::from(["solid-red".into()])).unwrap() else{panic!()};
        assert!(render(&normal)==render(&nested),"Single adjacent precomp changed native pixels");

        // The mask feature is qualified in the consolidated source only.
        // Base Review11 tests unmasked adjustment; combined source must also
        // run the real masked branch with exactly preserved backdrop.
        let has_mask=aetherflow_headless::document::FEATURES.contains(&"masked-adjustment-layers.v1");
        for masked in [false,true].into_iter().filter(|m|!*m||has_mask) {
            let mut doc=editor::blank();
            editor::feature(&mut doc,"adjustment-layers.v1");
            editor::feature(&mut doc,"color-effects.v1");
            editor::feature(&mut doc,"image-effects.v1");
            let comp=doc.composition_mut();
            comp.width=64;
            comp.height=32;
            let base=&mut comp.layers[0];
            base.size=[64.,32.];base.position=[0.,0.];base.color_linear=[0.2,0.4,0.8,1.];
            let mut adjustment=base.clone();
            adjustment.id="adjustment".into();adjustment.kind="adjustment".into();
            adjustment.opacity=0.5;
            let mut hue=aetherflow_headless::effects::default_effect("studio.aetherflow.hue");
            hue.amount=65.;
            adjustment.effects=vec![hue];
            if masked {
                adjustment.masks=serde_json::from_value(serde_json::json!([{
                    "shape":{"kind":"rectangle","points":[[8,4],[40,24]]},
                    "mode":"add","enabled":true,"inverted":false,"opacity":0.6
                }])).unwrap();
            }
            let mut foreground=base.clone();
            foreground.id="foreground".into();foreground.size=[8.,8.];foreground.position=[4.,2.];
            foreground.color_linear=[1.,0.,0.,1.];
            comp.layer_order.extend([adjustment.id.clone(),foreground.id.clone()]);
            comp.layers.extend([adjustment,foreground]);
            if masked {
                editor::feature(&mut doc,"masked-adjustment-layers.v1");
                editor::feature(&mut doc,"shape-masks.v1");
            }
            doc.validate().unwrap();
            let mut disabled=doc.clone();
            disabled.composition_mut().layers.iter_mut().find(|l|l.id=="adjustment").unwrap().visible=false;
            let before=render(&doc);
            assert!(before!=render(&disabled),"Adjustment fixture must visibly change pixels");
            assert!(authoring::precompose(&doc,&std::collections::BTreeSet::from(["adjustment".into()])).unwrap_err().contains("beneath"));
            let parent=doc.composition().id.clone();
            let scope=std::collections::BTreeSet::from(["solid-blue".into(),"adjustment".into()]);
            let (_,command)=authoring::precompose(&doc,&scope).unwrap();
            let mut session=Session::new(doc.clone()).unwrap();
            session.apply(session.revision(),&[command]).unwrap();
            let nested=session.snapshot().document;
            assert_eq!(nested.composition().id,parent);
            assert!(before==render(&nested),"Adjustment with complete backdrop changed composed GPU pixels");
            let reopened=Document::parse(&nested.serialize().unwrap()).unwrap();
            assert!(before==render(&reopened));
            session.undo(session.revision()).unwrap();
            assert_eq!(session.document(),&doc);
            session.redo(session.revision()).unwrap();
            assert_eq!(session.document(),&nested);
            eprintln!("qualified native precompose adjustment backdrop masked={masked}");
        }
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
            feather_y: None,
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
            feather_y: None,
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
    #[ignore = "requires native GPU and AF_PARKED_FEATHER_REVIEW_FIXTURE"]
    fn native_review12_mask_feather_play_pause_source_route() {
        let fixture=std::env::var_os("AF_PARKED_FEATHER_REVIEW_FIXTURE")
            .expect("set read-only frozen Review12 acceptance project path");
        let original=aetherflow_headless::storage::open(std::path::Path::new(&fixture)).unwrap();
        for name in ["14a Independent Mask Feather – X","14b Independent Mask Feather – Y"] {
            let mut doc=original.clone();
            doc.active_composition=Some(doc.compositions.iter().find(|c|c.name==name).unwrap().id.clone());
            assert!(render::composition_requires_authored_mask_sampling(&doc));
            let time=Time::new(1,2).unwrap();
            render::purge_gpu_vector_frame_cache();
            // Ordinary timeline worker used for playback (Auto is 3D-only;
            // these exact 2D acceptance compositions remain Full while playing).
            let (display,report,frame)=render_preview_worker_frame_with_resident_source(
                &doc,time,1,[128,128],None,false,&||false).unwrap();
            assert_eq!([display.width(),display.height()],[128,128]);
            assert!(!report.telemetry.source_frame_reused);
            let authored=frame.readback_image().unwrap();
            assert!(authored.pixels.iter().filter(|p|p[3]>0.06&&p[3]<0.94).count()>150);
            let (_,reused,reused_frame)=render_preview_worker_frame_with_resident_source(
                &doc,time,1,[96,96],Some(frame.clone()),false,&||false).unwrap();
            assert!(reused.telemetry.source_frame_reused);
            assert_eq!(reused_frame.readback_image().unwrap().pixels,authored.pixels);
            // Before the fix, parked high-density detail overlaid a differently
            // filtered source. The native viewport path now retains authored
            // samples, and Studio does not schedule the redundant detail.
            let parked=render::viewport_gpu_cancelable(&doc,time,[0.,0.],3.,[384,384],&||false)
                .unwrap().readback_image().unwrap();
            let mut s=studio();
            s.session=Session::new(doc.clone()).unwrap();
            s.playing=true;assert!(s.detail_preview_is_suppressed(&doc));
            s.playing=false;assert!(s.detail_preview_is_suppressed(&doc));
            for y in 0..128 {for x in 0..128 {
                let a=authored.pixels[y*128+x];
                let b=parked.pixels[(y*3+1)*384+x*3+1];
                assert!((a[3]-b[3]).abs()<0.012,"{name}: playback {a:?}, parked {b:?}, x{x} y{y}");
            }}
            // Force another actual source render after a seek; no previous
            // image or wrong cache entry may be substituted for this frame.
            let (_,_,new_source)=render_preview_worker_frame_with_resident_source(
                &doc,Time::new(1,1).unwrap(),1,[128,128],None,false,&||false).unwrap();
            assert_eq!(new_source.time(),Time::new(1,1).unwrap());
            assert_eq!(new_source.readback_image().unwrap().pixels,authored.pixels);
        }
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
            studio.native_node_inspector_preview = make_owner();
            studio.native_node_item_preview = make_owner();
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
            feather_y: None,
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
    fn camera_motion_worker_domain_coalesces_only_pose_within_same_gesture() {
        use aetherflow_headless::editor_camera::Navigation;
        let mut nav=Navigation::default();nav.pilot_camera=Some("pilot".into());
        let scope=RenderScopeKey{guide_overlay:false,session:1,revision:7,divisor:4,stage:preview::AdaptiveStage::Proxy,
            adaptive_reduced:true,layout:false,hardware:None,layout_fog:false,layout_contact:[0,10],wireframe:false,display_extent:[240,135],view:Some(nav.clone()),
            camera_motion:Some(CameraMotionScope{frame:23,drag_generation:9,pilot_camera:nav.pilot_camera.clone(),authored_divisor:1}),scrub_motion:false};
        let mut moved=scope.clone();
        moved.view.as_mut().unwrap().orbit(20.,6.);
        assert_ne!(scope,moved);
        assert!(scope.same_worker_scope(&moved));
        let mut altered=Vec::new();
        let mut a=moved.clone();a.session+=1;altered.push(a);
        let mut a=moved.clone();a.revision+=1;altered.push(a);
        let mut a=moved.clone();a.divisor=2;altered.push(a);
        let mut a=moved.clone();a.stage=preview::AdaptiveStage::Authored;altered.push(a);
        let mut a=moved.clone();a.adaptive_reduced=false;altered.push(a);
        let mut a=moved.clone();a.display_extent=[200,110];altered.push(a);
        let mut a=moved.clone();a.camera_motion.as_mut().unwrap().frame+=1;altered.push(a);
        let mut a=moved.clone();a.camera_motion.as_mut().unwrap().drag_generation+=1;altered.push(a);
        let mut a=moved.clone();a.camera_motion.as_mut().unwrap().pilot_camera=Some("other camera".into());altered.push(a);
        let mut a=moved.clone();a.camera_motion.as_mut().unwrap().authored_divisor=2;altered.push(a);
        let mut a=moved.clone();a.camera_motion=None;altered.push(a);
        for a in altered {assert!(!scope.same_worker_scope(&a),"{a:?}");}
        // Outside a captured motion lane, normal exact pose invalidation
        // remains intact, including parked and programmatic camera updates.
        let mut parked=scope.clone();parked.camera_motion=None;
        let mut new_pose=moved;new_pose.camera_motion=None;
        assert!(!parked.same_worker_scope(&new_pose));
    }

    #[test]
    fn actual_tilde_composition_dock_resize_retains_rendered_frame_and_invalidates_transform_edit() {
        for (adaptive,cap) in [(false,1),(false,2),(true,1)] {
            let (tx,requests)=mpsc::sync_channel(8);
            let (results,rx)=mpsc::sync_channel(8);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let (mut doc,id)=if adaptive {aetherflow_headless::primitives::add(&editor::blank(),"sphere").unwrap()}
                else {let doc=editor::demo();let id=doc.composition().layers[0].id.clone();(doc,id)};
            doc.composition_mut().width=1920;doc.composition_mut().height=1080;
            s.session=Session::new(doc.clone()).unwrap();
            s.show_splash=false;s.ux.prefs=ux::Preferences::default();
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.ux.prefs.preview_divisor=cap;
            s.authoring.views.enabled=false;s.select_layer(&id);
            let ctx=egui::Context::default();
            let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,860.));
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{
                let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{
                    s.app_shortcuts(&ctx);
                    let doc=s.session.shared_document();let frames=editor::timeline_frames(&doc).unwrap();
                    s.docked_workspace(ui,&ctx,&doc,frames);
                });
                out.textures_delta.clear();
            };
            let key_event=|pressed|egui::Event::Key{key:egui::Key::Backtick,physical_key:None,pressed,repeat:false,modifiers:Default::default()};
            let complete=|r:&RenderRequest|results.send(RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::filled([4,4],Color32::WHITE),"held exact test".into())}).unwrap();
            draw(&mut s,vec![]);
            let docked_size=s.ux.viewer_rect.expect("native docked composition viewport").size();
            s.request_render(&ctx);
            let first=requests.try_recv().expect("initial actual request");complete(&first);s.request_render(&ctx);
            if adaptive {
                s.adaptive_viewport.age_for_test();s.request_render(&ctx);
                let half=requests.try_recv().expect("real refinement");assert_eq!(half.divisor,2);complete(&half);s.request_render(&ctx);
                s.adaptive_viewport.age_for_test();s.request_render(&ctx);
                let full=requests.try_recv().expect("real authored pass");assert_eq!(full.divisor,1);complete(&full);s.request_render(&ctx);
            }
            // Ignore speculative non-current warm-cache submissions.
            while requests.try_recv().is_ok(){}
            let shown=s.shown;let texture=s.viewer_preview_texture_id(&doc).expect("completed image");
            let revision=s.session.revision();
            for expected in [Some("Composition"),None] {
                s.ux.hover_panel="Composition".into();
                draw(&mut s,vec![key_event(true)]);
                assert_eq!(s.ux.maximized_panel.as_deref(),expected);
                let size=s.ux.viewer_rect.unwrap().size();
                if expected.is_some(){assert!(size.x>docked_size.x&&size.y>docked_size.y);}
                s.request_render(&ctx);
                assert_eq!(s.shown,shown);assert_eq!(s.viewer_preview_texture_id(&doc),Some(texture));
                assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
                assert!(requests.try_iter().all(|r|r.priority==RenderPriority::Background),
                    "dock-only sizing must not submit another scene render");
                draw(&mut s,vec![key_event(false)]);
            }
            assert_eq!(s.session.revision(),revision);
            // Real transform/position change is still a new document and work.
            let mut edit=doc.clone();let layer=edit.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
            if let Some(object)=layer.object_transform.as_mut(){object.position[0]+=12.;}
            else{layer.position[0]+=12.;}
            s.session.apply(revision,&[Command::ReplaceDocument{document:edit}]).unwrap();
            s.request_render(&ctx);
            let changed=requests.try_iter().find(|r|r.priority==RenderPriority::Foreground).expect("actual edit invalidates source");
            assert_ne!(changed.revision,revision);assert!(changed.resident_frame.is_none());
            if adaptive {assert_eq!(changed.divisor,4);}
        }
    }

    #[test]
    fn nested_tilde_four_view_actual_hover_four_levels_keep_camera_and_selection(){
        let (tx,requests)=mpsc::sync_channel(8);let (results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let(doc,id,camera)=animated_active_camera_safety_fixture();
        s.session=Session::new(doc.clone()).unwrap();s.show_splash=false;s.select_layer(&id);
        s.ux.prefs=ux::Preferences::default();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.ux.prefs.preview_divisor=1;s.authoring.views.enabled=true;
        for i in 0..4{s.authoring.views.navigation[i].zoom=1.+i as f32*0.35;s.authoring.views.navigation[i].pan=egui::vec2(i as f32*13.,i as f32*-7.);}
        let nav=std::array::from_fn::<_,4,_>(|i|(s.authoring.views.navigation[i].zoom,s.authoring.views.navigation[i].pan));
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,860.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{
                s.app_shortcuts(&ctx);let doc=s.session.shared_document();let frames=editor::timeline_frames(&doc).unwrap();s.docked_workspace(ui,&ctx,&doc,frames);
            });out.textures_delta.clear();
        };
        let evt=|pressed|egui::Event::Key{key:egui::Key::Backtick,physical_key:None,pressed,repeat:false,modifiers:Default::default()};
        let tilde=|s:&mut Studio,p:egui::Pos2|{draw(s,vec![egui::Event::PointerMoved(p)]);draw(s,vec![evt(true)]);draw(s,vec![evt(false)]);};
        let point=|s:&Studio,i:usize|{let r=s.ux.viewer_rect.unwrap();r.min+egui::vec2((i%2)as f32*0.5+0.25,(i/2)as f32*0.5+0.25)*r.size()};
        let complete=|r:&RenderRequest|results.send(RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,revision:r.revision,frame:r.frame,
            session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,result:RenderOutcome::Ready(egui::ColorImage::filled([4,4],Color32::WHITE),"held native test".into())}).unwrap();
        draw(&mut s,vec![]);s.request_render(&ctx);let first=requests.try_recv().unwrap();complete(&first);s.request_render(&ctx);
        for _ in 0..2{s.adaptive_viewport.age_for_test();s.request_render(&ctx);let r=requests.try_recv().unwrap();complete(&r);s.request_render(&ctx);}
        while requests.try_recv().is_ok(){}
        let shown=s.shown;let texture=s.viewer_preview_texture_id(&doc).unwrap();let rev=s.session.revision();
        for view in 0..4{
            let p=point(&s,view);tilde(&mut s,p);assert_eq!(s.ux.maximized_panel.as_deref(),Some("Composition"));assert_eq!(s.authoring.views.full_view,None);
            let p=point(&s,view);tilde(&mut s,p);assert_eq!(s.ux.maximized_panel.as_deref(),Some("Composition"));assert_eq!(s.authoring.views.full_view,Some(view));
            let p=s.ux.viewer_rect.unwrap().center();tilde(&mut s,p);assert_eq!(s.ux.maximized_panel.as_deref(),Some("Composition"));assert_eq!(s.authoring.views.full_view,None);
            // Even if the pointer is now over a different quadrant the next
            // tilde exits whole-panel maximize, not another accidental solo.
            let p=point(&s,(view+1)%4);tilde(&mut s,p);assert_eq!(s.ux.maximized_panel,None);assert_eq!(s.authoring.views.full_view,None);
            assert_eq!(std::array::from_fn::<_,4,_>(|i|(s.authoring.views.navigation[i].zoom,s.authoring.views.navigation[i].pan)),nav);
            assert_eq!(s.session.document(),&doc);assert_eq!(s.session.revision(),rev);assert!(s.selected_ids().contains(&id));
            assert_eq!(aetherflow_headless::scene_render_settings::active_camera(s.session.document(),s.time()).unwrap().id,camera);
            s.request_render(&ctx);assert_eq!(s.shown,shown);assert_eq!(s.viewer_preview_texture_id(&doc),Some(texture));
            assert!(requests.try_iter().all(|r|r.priority==RenderPriority::Background));
        }
        let timeline=s.ux.panel_regions["Timeline"].0.center();tilde(&mut s,timeline);assert_eq!(s.ux.maximized_panel.as_deref(),Some("Timeline"));
        let timeline=s.ux.panel_regions["Timeline"].0.center();tilde(&mut s,timeline);assert_eq!(s.ux.maximized_panel,None);
    }

    #[test]
    fn maximized_composition_two_actual_known_gizmo_releases_before_beauty_rejects_late_result(){
        let (tx,requests)=mpsc::sync_channel(8);let (results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(doc,id,camera)=animated_active_camera_safety_fixture();
        s.session=Session::new(doc.clone()).unwrap();s.show_splash=false;
        s.ux.prefs=ux::Preferences::default();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.ux.prefs.preview_divisor=1;s.authoring.views.enabled=false;
        s.ux.maximized_panel=Some("Composition".into());s.select_layer(&id);s.set_gizmo_mode(0);
        let ctx=egui::Context::default();
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1400.,850.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{
                let doc=s.session.shared_document();let frames=editor::timeline_frames(&doc).unwrap();
                s.docked_workspace(ui,&ctx,&doc,frames);
            });out.textures_delta.clear();out
        };
        let complete=|r:&RenderRequest|results.send(RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::filled([8,8],Color32::WHITE),"synthetic completed native image".into())}).unwrap();
        let event=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut s,vec![]);s.request_render(&ctx);
        // Finish the real scheduler stages without touching GPU or live app.
        for stage in [4,2,1]{
            let request=requests.try_recv().unwrap();assert_eq!(request.divisor,stage);
            complete(&request);s.request_render(&ctx);
            if stage!=1{s.adaptive_viewport.age_for_test();s.request_render(&ctx);}
        }
        let base=s.session.snapshot();let held=s.shown;let texture=s.viewer_preview_texture_id(&doc).unwrap();
        let handle=||ctx.data(|d|d.get_temp::<(egui::Pos2,egui::Pos2)>(egui::Id::new(("known-object-gizmo-handle",0u8,0usize,0usize)))).expect("actual projected X handle");
        draw(&mut s,vec![]);let (p,q)=handle();
        draw(&mut s,vec![egui::Event::PointerMoved(p),event(p,true)]);
        assert!(s.gizmo_active());draw(&mut s,vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(),base.revision);
        draw(&mut s,vec![event(q,false)]);
        assert_eq!(s.session.revision(),base.revision+1);
        let after_first=s.session.snapshot();
        s.request_render(&ctx);let first=requests.try_recv().unwrap();assert_eq!(first.revision,after_first.revision);
        assert_eq!(s.shown,held);
        let held_out=draw(&mut s,vec![]);
        assert!(ctx.tessellate(held_out.shapes,held_out.pixels_per_point).iter().any(|p|matches!(&p.primitive,egui::epaint::Primitive::Mesh(m) if m.texture_id==texture)));
        let (p2,q2)=handle();assert!(p2.distance(p)>1.,"current authored guide advanced before beauty");
        draw(&mut s,vec![egui::Event::PointerMoved(p2),event(p2,true)]);
        assert!(s.gizmo_active(),"same known selected native X gizmo captures while beauty is pending");
        draw(&mut s,vec![egui::Event::PointerMoved(q2)]);
        assert_eq!(s.session.revision(),after_first.revision);
        s.request_render(&ctx);assert!(!s.render_epochs.is_scope_current(first.ticket));
        draw(&mut s,vec![event(q2,false)]);
        assert_eq!(s.session.revision(),after_first.revision+1);
        let after_second=s.session.snapshot();
        s.request_render(&ctx);let second=requests.try_recv().unwrap();assert_eq!(second.revision,after_second.revision);
        complete(&first);s.request_render(&ctx);
        assert_eq!(s.shown,held,"older result cannot paint a newer owner revision");
        assert_eq!(s.composition_render_activity_quality(),Some(transport::RenderActivityQuality::Proxy));
        complete(&second);s.request_render(&ctx);
        assert_eq!(s.shown,Some((after_second.session_id,after_second.revision,s.frame)));
        assert_eq!(s.composition_render_activity_quality(),None);
        let x=|d:&Document|d.composition().layers.iter().find(|l|l.id==id).unwrap().object_transform.as_ref().unwrap().position[0];
        assert!(x(&after_first.document)>x(&base.document)&&x(&after_second.document)>x(&after_first.document));
        for actual in [&after_first.document,&after_second.document]{
            for layer in base.document.composition().layers.iter().filter(|l|l.id!=id){
                assert_eq!(actual.composition().layers.iter().find(|l|l.id==layer.id).unwrap(),layer,"object drag changed unrelated layer {}",layer.id);
            }
            assert_eq!(aetherflow_headless::scene_render_settings::active_camera(actual,s.time()).unwrap().id,camera);
        }
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&after_first.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&base.document);
        assert!(!s.held_known_gizmo_current(&ctx),"undo/new revision cannot reuse the known local release");
    }

    #[test]
    fn native_priority_camera_motion_deferred_recipe_exact_and_cancelled(){
        let epochs=RenderEpochs::default();let(tx,receiver)=render_queue(epochs.clone());
        let(_results,rx)=mpsc::sync_channel(4);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.render_epochs=epochs.clone();
        let(doc,id,_camera)=animated_active_camera_safety_fixture();s.session=Session::new(doc).unwrap();
        s.ux.prefs=ux::Preferences::default();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.ux.prefs.preview_divisor=1;s.authoring.views.enabled=true;s.select_layer(&id);
        s.authoring.views.editor.enabled=true;s.authoring.views.editor.nav=aetherflow_headless::editor_camera::Navigation::frame(s.session.document(),s.time(),None);
        s.set_viewport_layout(true);s.viewport_layout_lod=true;s.viewport_layout_fog=false;s.viewport_layout_contact=[0,10];
        s.authoring.views.editor.drag=Some((egui::Pos2::ZERO,0,egui::PointerButton::Secondary));s.authoring.views.editor.drag_generation=1;
        let current=s.session.shared_document();let ctx=egui::Context::default();s.request_render(&ctx);
        let mut req=receiver.recv().expect("actual Priority camera work");
        let recipe=req.deferred_camera.expect("no UI materialization for captured camera drag");
        assert!(Arc::ptr_eq(&req.doc,&current));assert_eq!(req.revision,s.session.revision());
        let expected=recipe.prepare(&current,req.view.as_ref()).unwrap();
        assert_ne!(expected,*current);assert!(expected.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        req.materialize_deferred_camera(&||false).unwrap();
        assert_eq!(req.doc.as_ref(),&expected);assert!(req.deferred_camera.is_none());
        assert_eq!(s.session.document(),current.as_ref());
        // Simulate A completing the actual native document preparation
        // while a fresh B epoch becomes current. The second guard must
        // refuse A BEFORE the worker can evaluate frame time or submit GPU
        // work, not merely drop its completed texture.
        req.doc=current.clone();req.deferred_camera=Some(recipe);
        let ticket=req.ticket;let checks=std::cell::Cell::new(0u32);
        assert!(req.materialize_deferred_camera(&||{
            let n=checks.get()+1;checks.set(n);
            if n==2{s.render_epochs.new_scope();}
            !s.render_epochs.is_work_current(ticket)
        }).is_err());assert_eq!(checks.get(),2,"retired after real preparation");
        assert!(Arc::ptr_eq(&req.doc,&current));assert_eq!(s.session.document(),current.as_ref());
        let mut next=req.view.clone().unwrap();next.yaw+=12.;
        let expected_next=recipe.prepare(&current,Some(&next)).unwrap();
        req.ticket=s.render_epochs.ticket();req.view=Some(next);req.deferred_camera=Some(recipe);
        assert!(s.render_epochs.is_work_current(req.ticket));req.materialize_deferred_camera(&||false).unwrap();
        assert_eq!(req.doc.as_ref(),&expected_next);assert_ne!(req.doc.as_ref(),&expected);
    }

    #[test]
    fn adaptive_3d_viewport_requests_proxy_refine_authored_and_rejects_stale_motion() {
        let (tx,requests)=mpsc::sync_channel(4);
        let (results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let ctx=egui::Context::default();
        let (mut d,_)=aetherflow_headless::primitives::add(&editor::blank(),"sphere").unwrap();
        editor::feature(&mut d,"render-engine-properties.v1");
        editor::feature(&mut d,"scene-antialias.v1");editor::feature(&mut d,"scene-quality.v1");
        d.composition_mut().scene_samples=16;
        d.composition_mut().render_engine.preview.scene_reflections=true;
        d.composition_mut().render_engine.preview.reflection_samples=32;
        s.session=Session::new(d.clone()).unwrap();
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=true;
        s.authoring.views.editor.enabled=true;
        s.authoring.views.editor.nav=aetherflow_headless::editor_camera::Navigation::frame(&d,s.time(),None);
        let result=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"test".into())};
        s.request_render(&ctx);
        let first=requests.try_recv().unwrap();
        assert_eq!(first.divisor,4);assert_eq!(first.doc.composition().scene_samples,1);
        use transport::RenderActivityQuality::{Proxy,Refine,Authored,Fixed};
        assert_eq!(s.composition_render_activity_quality(),Some(Proxy));
        assert_eq!(first.doc.composition().render_engine.preview.reflection_samples,4);
        let initial_generation=s.preview_cache.generation;
        s.authoring.views.editor.nav.orbit(20.,5.);
        s.request_render(&ctx);
        let moving=requests.try_recv().unwrap();
        assert_eq!(moving.divisor,4);assert_ne!(moving.view,first.view);
        assert!(!s.render_epochs.is_scope_current(first.ticket));
        results.send(result(&first)).unwrap();s.request_render(&ctx);assert_ne!(s.shown_editor,first.view);
        results.send(result(&moving)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown_editor,moving.view);assert!(s.adaptive_viewport.presented);
        assert_eq!(s.composition_render_activity_quality(),None,"no pending refinement during hold");
        let shown=s.shown;let shown_pose=s.shown_editor.clone();
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);
        let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
        assert_eq!(s.composition_render_activity_quality(),Some(Refine));
        assert_eq!(half.doc.composition().render_engine.preview.reflection_samples,8);
        assert_eq!(s.shown,shown,"refinement must preserve proxy display");assert_eq!(s.shown_editor,shown_pose);
        s.authoring.views.editor.nav.orbit(12.,0.);
        s.request_render(&ctx);let next=requests.try_recv().unwrap();assert_eq!(next.divisor,4);
        assert!(!s.render_epochs.is_scope_current(half.ticket));
        assert_eq!(s.composition_render_activity_quality(),Some(Proxy));
        results.send(result(&half)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,shown_pose);
        assert_eq!(s.composition_render_activity_quality(),Some(Proxy),"stale half cannot recolor newer proxy");
        results.send(result(&next)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,next.view);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let half=requests.try_recv().unwrap();
        results.send(result(&half)).unwrap();s.request_render(&ctx);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let full=requests.try_recv().unwrap();
        assert_eq!(full.divisor,1);assert_eq!(full.doc.composition().scene_samples,16);
        assert_eq!(s.composition_render_activity_quality(),Some(Authored));
        assert_eq!(full.doc.composition().render_engine.preview.reflection_samples,32);
        assert_eq!(full.doc.composition().render_engine.final_render,d.composition().render_engine.final_render);
        results.send(result(&full)).unwrap();s.request_render(&ctx);
        assert!(s.adaptive_viewport.presented);assert_eq!(s.preview_cache.generation,initial_generation);
        assert_eq!(s.composition_render_activity_quality(),None);
        assert!(s.preview_cache.cached_frames().is_empty(),"editor-view proxies must never pollute authored composition cache");
        assert_eq!(s.session.document(),&d);
        s.playing=true;s.frame+=1;s.request_render(&ctx);let play=requests.try_recv().unwrap();
        assert_eq!(play.divisor,4);assert_eq!(play.doc.composition().render_engine.preview.reflection_samples,4);
        s.playing=false;s.cache_intent=preview::CacheIntent::Idle;
        s.authoring.views.enabled=false;
        s.toggle_ram_preview(&d);
        assert!(matches!(s.cache_intent,preview::CacheIntent::RamFillAndPlay{..}));
        s.request_render(&ctx);
        let authored=requests.try_recv().unwrap();assert_eq!(authored.divisor,1);
        assert_eq!(authored.preview_context.as_ref().unwrap().mode,"authored");
        assert_eq!(s.composition_render_activity_quality(),Some(Fixed));
        assert!(!s.render_epochs.is_scope_current(play.ticket));
        assert_eq!(s.session.document(),&d);
    }

    #[test]
    #[ignore="requires native GPU; drives actual Studio adaptive request documents through native preview evaluator"]
    fn adaptive_3d_viewport_native_proxy_refinement_preserves_authored_and_final() {
        let mut fixtures=vec![std::path::PathBuf::from("examples/native-primitives.afp")];
        if let Some(path)=std::env::var_os("AF_ADAPTIVE_DENSE_FIXTURE") {fixtures.push(path.into());}
        for (index,path) in fixtures.iter().enumerate(){
            let (tx,requests)=mpsc::sync_channel(4);let (results,rx)=mpsc::sync_channel(4);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
            let mut doc=storage::open(path).unwrap();
            editor::feature(&mut doc,"render-engine-properties.v1");
            editor::feature(&mut doc,"scene-antialias.v1");
            // A meaningful authored cap; keep the dense test bounded.
            doc.composition_mut().scene_samples=4;
            doc.composition_mut().render_engine.preview.reflection_samples=16;
            s.session=Session::new(doc.clone()).unwrap();
            s.ux.prefs.preview_divisor=1;
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
            let snapshot=s.session.snapshot();
            s.preview_cache.set_budget(256);
            s.preview_cache.reset_scope((snapshot.session_id,snapshot.revision));
            s.preview_cache.insert(1,ctx.load_texture("existing authored frame",egui::ColorImage::new([1,1],vec![Color32::WHITE]),egui::TextureOptions::LINEAR));
            let cache_generation=s.preview_cache.generation;
            let time=Time::new(0,1).unwrap();
            let before=render::at_time_gpu_cancelable(&doc,time,&||false).unwrap().readback_image().unwrap();
            let authored=render::at_time_gpu_preview_cancelable(&doc,time,1,&||false).unwrap().readback_image().unwrap();
            for divisor in [4,2,1] {
                s.request_render(&ctx);let r=requests.try_recv().expect("current adaptive render request");
                assert_eq!(r.divisor,divisor);assert_eq!(s.preview_cache.generation,cache_generation);
                assert!(s.preview_cache.contains(1),"authored frame retained across effective quality changes");
                let start=Instant::now();
                let frame=render::at_time_gpu_preview_cancelable(&r.doc,time,r.divisor,&||false).unwrap().readback_image().unwrap();
                eprintln!("Adaptive native fixture {index} divisor {divisor}: {}x{}, {:0.2}ms",frame.width,frame.height,start.elapsed().as_secs_f64()*1000.);
                assert_eq!(frame.width,doc.composition().width.div_ceil(divisor));assert_eq!(frame.height,doc.composition().height.div_ceil(divisor));
                if divisor==1 {assert_eq!(frame.pixels,authored.pixels);}
                if let Some(dir)=std::env::var_os("AF_ADAPTIVE_PROOF_DIR"){
                    std::fs::write(std::path::PathBuf::from(dir).join(format!("Adaptive-Fixture-{index}-Divisor-{divisor}.png")),render::png_bytes(&frame).unwrap()).unwrap();
                }
                // The GPU renderer really produced the frame above. Feed a
                // test display handle into the same UI result acknowledgement
                // to exercise scheduling without opening a second OS window.
                results.send(RenderResult{divisor:r.divisor,view:r.view,generation:r.generation,revision:r.revision,
                    frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                    result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"native test".into())}).unwrap();
                s.request_render(&ctx);
                assert!(s.adaptive_viewport.presented);
                if divisor>1 {assert!(!s.preview_cache.contains(0));}
                s.adaptive_viewport.age_for_test();
            }
            assert!(s.preview_cache.contains(0));assert_eq!(s.session.document(),&doc);
            // A viewer zoom begins a transient proxy, not an eviction of
            // valid authored-quality frames. Display-size invalidation is
            // deferred until a new authored-size request is parked.
            s.zoom=0.5;
            s.request_render(&ctx);let zoom=requests.try_recv().unwrap();
            assert_eq!(zoom.divisor,4);assert!(s.preview_cache.contains(0));assert!(s.preview_cache.contains(1));
            assert_eq!(s.preview_cache.generation,cache_generation);
            let after=render::at_time_gpu_cancelable(s.session.document(),time,&||false).unwrap().readback_image().unwrap();
            assert_eq!(before.pixels,after.pixels,"adaptive viewport must not change final output");
            let reopened:Document=serde_json::from_slice(&serde_json::to_vec(s.session.document()).unwrap()).unwrap();
            assert_eq!(reopened,doc);
            let prefs:ux::Preferences=serde_json::from_slice(&serde_json::to_vec(&s.ux.prefs).unwrap()).unwrap();
            assert_eq!(prefs.preview_divisor,1);
        }
    }

    #[test]
    #[ignore="requires native GPU; exercises actual Studio render request, worker and GPU display texture commit"]
    fn native_adaptive_authored_timeline_reuses_exact_stage_display_frames() {
        use aetherflow_headless::{document::{Key,Track},gpu_context,gpu_backend};
        use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();
        let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{
            backends,..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));
        let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        // No window/swapchain: use the same real device as the worker and
        // construct an egui renderer so present_gpu_preview commits real GPU
        // textures (not synthetic CPU responses or an actual OS input trace).
        let target_format=wgpu::TextureFormat::Rgba8Unorm;
        let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let state=eframe::egui_wgpu::RenderState{
            instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),
            queue:(**gpu.queue).clone(),target_format,
            // No swapchain/configure path or concurrent egui submission in this headless test.
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),
            renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),
            surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
        };
        let (tx,requests)=mpsc::sync_channel(16);let (results,rx)=mpsc::sync_channel(16);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        s.gpu_render_state=Some(state);
        let mut d=editor::blank();
        d.composition_mut().width=512;d.composition_mut().height=256;
        d.composition_mut().fps=Time::new(24,1).unwrap();
        d.composition_mut().duration=Time::new(2,1).unwrap();
        let (mut d,id)=aetherflow_headless::primitives::add(&d,"cube").unwrap();
        editor::feature(&mut d,"animated-3d.v1");
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.object_transform.as_mut().unwrap().scale=[0.25;3];
        l.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(80.),tangents:None},
            Key{time:Time::new(23,24).unwrap(),value:serde_json::json!(430.),tangents:None}
        ]});
        d.validate().unwrap();
        if let Some(path)=std::env::var_os("AF_ADAPTIVE_REUSE_FIXTURE"){
            let path=PathBuf::from(path);
            storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();
            assert_eq!(storage::open(&path).unwrap(),d);
        }
        s.session=Session::new(d.clone()).unwrap();
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=false;s.timeline_scrub=true;
        s.ux.prefs.preview_cache_mib=256;
        let worker=|r:&RenderRequest|{
            let t=evaluate::frame_time(r.doc.composition(),r.frame).unwrap();
            let (display,report,source)=render_preview_worker_frame_with_resident_source(
                &r.doc,t,r.divisor,r.display_extent,None,false,&||false).unwrap();
            assert!(!report.telemetry.source_frame_reused);
            RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,
                priority:r.priority,ticket:r.ticket,result:RenderOutcome::ReadyGpu(display,report.status,source,None)}
        };
        let bytes=|output:&aetherflow_headless::gpu_display::GpuDisplayTexture|{
            let stride=output.width()*4;let padded=stride.div_ceil(256)*256;
            let buf=gpu.device.create_buffer(&wgpu::BufferDescriptor{
                label:Some("adaptive timeline test-only display bytes"),size:u64::from(padded)*u64::from(output.height()),
                usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false,
            });
            let mut encoder=gpu.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{
                texture:output.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All,
            },wgpu::TexelCopyBufferInfo{buffer:&buf,layout:wgpu::TexelCopyBufferLayout{
                offset:0,bytes_per_row:Some(padded),rows_per_image:Some(output.height()),
            }},wgpu::Extent3d{width:output.width(),height:output.height(),depth_or_array_layers:1});
            let submission=gpu.queue.submit([encoder.finish()]);
            let (tx,rx)=mpsc::channel();
            buf.slice(..).map_async(wgpu::MapMode::Read,move|result|{let _=tx.send(result);});
            gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
            rx.recv().unwrap().unwrap();
            let mapped=buf.slice(..).get_mapped_range().unwrap();
            let packed:Vec<u8>=mapped.chunks(padded as usize).take(output.height() as usize)
                .flat_map(|row|row[..stride as usize].iter().copied()).collect();
            drop(mapped);buf.unmap();packed
        };
        let mut expected=Vec::new();let mut cold=Vec::new();let mut reuse=Vec::new();
        // Cold and repeat use exactly the same time sequence, 24 distinct
        // authored-camera animation frames. Timing excludes oracle readback.
        for frame in 0..24 {
            let start=Instant::now();s.frame=frame;s.request_render(&ctx);
            let r=requests.try_recv().expect("cold frame must be rendered");
            assert_eq!((r.frame,r.divisor),(frame,4));assert!(r.view.is_none());
            results.send(worker(&r)).unwrap();s.request_render(&ctx);
            cold.push(start.elapsed().as_secs_f64()*1000.);
            assert_eq!(s.shown,Some((r.session,r.revision,frame)));assert!(s.adaptive_viewport.presented);
            let actual=s.native_preview.as_ref().unwrap().output.clone();
            expected.push((r,bytes(&actual)));
        }
        assert_eq!(s.preview_cache.adaptive_frame_count(),24);
        assert_eq!(s.preview_cache.frame_count(),0,"proxy cannot satisfy authored RAM playback");
        assert!(expected.windows(2).all(|pair|pair[0].1!=pair[1].1),"test animation must change actual pixels");
        let baseline_bytes=s.preview_cache.bytes;
        for (r,oracle) in &expected {
            let start=Instant::now();s.frame=r.frame;s.request_render(&ctx);
            reuse.push(start.elapsed().as_secs_f64()*1000.);
            assert!(requests.try_recv().is_err(),"repeated proxy queued a redundant renderer");
            assert_eq!(s.shown,Some((r.session,r.revision,r.frame)));
            let shown=&s.native_preview.as_ref().unwrap().output;
            assert_eq!(bytes(shown),*oracle);
            // Independent fresh worker output, outside timing and UI queue.
            let fresh=worker(r);
            let RenderOutcome::ReadyGpu(output,_,_,_)=fresh.result else{panic!("fresh GPU output")};
            assert_eq!(bytes(&output),*oracle);
        }
        assert_eq!(s.preview_cache.adaptive_reused_presentations(),24);
        assert_eq!(s.preview_cache.bytes,baseline_bytes);
        assert_eq!(s.preview_cache.adaptive_bytes(),baseline_bytes);
        // Exact stage, extent and revision identity and no authored admission.
        let probe=preview::AdaptiveCacheKey{session:s.session.session_id(),revision:s.session.revision(),
            frame:0,stage:preview::AdaptiveStage::Proxy,divisor:4,extent:expected[0].0.display_extent};
        assert!(s.preview_cache.get_adaptive(probe).is_some());
        assert!(s.preview_cache.get_adaptive(preview::AdaptiveCacheKey{stage:preview::AdaptiveStage::Refine,..probe}).is_none());
        assert!(s.preview_cache.get_adaptive(preview::AdaptiveCacheKey{extent:[1,1],..probe}).is_none());
        assert!(s.preview_cache.get_adaptive(preview::AdaptiveCacheKey{revision:probe.revision+1,..probe}).is_none());
        assert!(s.preview_cache.get_adaptive(preview::AdaptiveCacheKey{session:probe.session+1,..probe}).is_none());
        // Park and begin Half; a new scrub invalidates it, even though the
        // newly demanded Quarter can be supplied without a worker.
        s.timeline_scrub=false;s.adaptive_viewport.age_for_test();s.request_render(&ctx);
        let stale_half=requests.try_recv().unwrap();assert_eq!(stale_half.divisor,2);
        s.timeline_scrub=true;s.frame=5;s.request_render(&ctx);
        assert!(!s.render_epochs.is_scope_current(stale_half.ticket));
        assert!(requests.try_recv().is_err());
        results.send(worker(&stale_half)).unwrap();s.request_render(&ctx);
        assert_eq!(bytes(&s.native_preview.as_ref().unwrap().output),expected[5].1);
        s.timeline_scrub=false;s.adaptive_viewport.age_for_test();s.request_render(&ctx);
        let half=requests.try_recv().unwrap();assert_eq!((half.frame,half.divisor),(5,2));
        results.send(worker(&half)).unwrap();s.request_render(&ctx);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);
        let full=requests.try_recv().unwrap();assert_eq!((full.frame,full.divisor),(5,1));
        results.send(worker(&full)).unwrap();s.request_render(&ctx);
        assert!(s.preview_cache.contains(5));let full_display=bytes(&s.native_preview.as_ref().unwrap().output);
        // A delayed Quarter cannot replace the already committed full output.
        results.send(worker(&expected[5].0)).unwrap();s.request_render(&ctx);
        assert_eq!(bytes(&s.native_preview.as_ref().unwrap().output),full_display);
        assert_eq!(s.session.document(),&d);
        // Entering an editor-only view invalidates the adaptive cache and
        // does not reuse authored-camera previews under a different camera.
        s.authoring.views.enabled=true;s.authoring.views.editor.enabled=true;
        s.authoring.views.editor.nav=aetherflow_headless::editor_camera::Navigation::frame(&d,s.time(),None);
        s.request_render(&ctx);let nav=requests.try_recv().unwrap();assert!(nav.view.is_some());
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        s.authoring.views.enabled=false;s.timeline_scrub=true;s.frame=0;
        s.request_render(&ctx);let a=requests.try_recv().unwrap();results.send(worker(&a)).unwrap();s.request_render(&ctx);
        assert_eq!(s.preview_cache.adaptive_frame_count(),1);
        // Project edit/Undo are new revisions, never a stage-identity alias.
        let mut edited=d.clone();edited.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().opacity=0.5;
        s.session.apply(s.session.revision(),&[Command::ReplaceDocument{document:edited}]).unwrap();
        s.request_render(&ctx);let changed=requests.try_recv().unwrap();assert_ne!(changed.revision,a.revision);
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        results.send(worker(&a)).unwrap();s.request_render(&ctx);assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        results.send(worker(&changed)).unwrap();s.request_render(&ctx);assert_eq!(s.preview_cache.adaptive_frame_count(),1);
        s.zoom=0.1;s.request_render(&ctx);
        let zoom=requests.try_recv().unwrap();assert_ne!(zoom.display_extent,changed.display_extent);
        results.send(worker(&zoom)).unwrap();s.request_render(&ctx);
        s.ux.prefs.preview_divisor=2;s.request_render(&ctx);
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        // The effective moving stage is still Quarter, so the same current
        // texture can remain visible. A newly demanded frame must not reuse
        // a stale cached entry from the old authored quality cap.
        assert!(requests.try_recv().is_err());
        s.frame=1;s.request_render(&ctx);
        let quality=requests.try_recv().unwrap();assert_eq!(quality.frame,1);
        results.send(worker(&quality)).unwrap();s.request_render(&ctx);assert_eq!(s.preview_cache.adaptive_frame_count(),1);
        s.preview_cache.purge();s.requested=None;s.foreground_demand=None;s.shown=None;s.native_preview_key=None;s.resident_preview_frame=None;s.adaptive_viewport.presented=false;
        s.request_render(&ctx);let purged=requests.try_recv().unwrap();
        assert_ne!(purged.generation,quality.generation);assert_eq!(s.preview_cache.adaptive_bytes(),0);
        results.send(worker(&quality)).unwrap();s.request_render(&ctx);
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        results.send(worker(&purged)).unwrap();s.request_render(&ctx);
        assert_eq!(s.preview_cache.adaptive_frame_count(),1);
        // Explicit RAM fill cannot admit retained adaptive display results
        // even when both use the same numerical divisor.
        s.timeline_scrub=false;
        let current=s.session.snapshot().document;
        s.toggle_ram_preview(&current);
        assert!(matches!(s.cache_intent,preview::CacheIntent::RamFillAndPlay{..}));
        s.request_render(&ctx);let authored=requests.try_recv().unwrap();
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        assert_eq!(authored.divisor,2);
        assert_eq!(authored.preview_context.as_ref().unwrap().mode,"authored");
        // New session identity invalidates even equal document contents.
        s.session=Session::new(d.clone()).unwrap();
        s.cache_intent=preview::CacheIntent::Idle;s.playing=false;s.request_render(&ctx);
        let new_session=requests.try_recv().unwrap();
        assert_ne!(new_session.session,authored.session);
        results.send(worker(&authored)).unwrap();s.request_render(&ctx);
        assert_eq!(s.preview_cache.adaptive_frame_count(),0);
        // Shared ceiling: opportunistic adaptive frames may not evict an
        // authored entry and cannot exceed one quarter of the cache budget.
        let mut cache=preview::Cache::default();cache.reset_scope((probe.session,probe.revision));cache.set_budget(256);
        let fresh=worker(&expected[0].0);let RenderOutcome::ReadyGpu(output,_,_,_)=fresh.result else{panic!("GPU output")};
        let size=output.width() as usize*output.height() as usize*4;
        cache.budget=size*8;cache.insert_gpu(0,output.clone());
        for frame in 0..5{cache.insert_adaptive(probe.for_frame(frame),output.clone());}
        assert!(cache.contains(0));assert_eq!(cache.adaptive_frame_count(),2);assert_eq!(cache.bytes,size*3);
        cache.clear_frames();assert_eq!(cache.bytes,0);assert_eq!(cache.adaptive_frame_count(),0);
        cold.sort_by(f64::total_cmp);reuse.sort_by(f64::total_cmp);
        let summary=serde_json::json!({
            "frames":24,"cold_worker_calls":24,"repeat_worker_calls":0,
            "fresh_gpu_pixel_oracles":24,"logical_adaptive_display_bytes":baseline_bytes,
            "scope":"synthetic timeline frame demands through Studio, native worker and egui GPU texture commit; no OS pointer/swapchain timing",
            "cold_ms":{"p50":(cold[11]+cold[12])/2.,"p95":cold[22],"sorted_samples":cold},
            "repeat_ms":{"p50":(reuse[11]+reuse[12])/2.,"p95":reuse[22],"sorted_samples":reuse},
        });
        println!("Adaptive authored-camera exact reuse: {}",summary);
        if let Some(path)=std::env::var_os("AF_ADAPTIVE_REUSE_RECEIPT"){
            std::fs::write(path,serde_json::to_vec_pretty(&summary).unwrap()).unwrap();
        }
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
    fn identical_presented_editor_frame_needs_no_idle_redisplay() {
        let current=ResidentPreviewFrameKey{guide_overlay:false,session:1,revision:23,frame:0,divisor:1,
            stage:preview::AdaptiveStage::Authored,adaptive_reduced:false,layout:false,hardware:None,layout_fog:false,layout_contact:[0,10],view:Some(Default::default())};
        let key=Some((1,23,0));
        let displayed=|expected:&ResidentPreviewFrameKey,actual:Option<&ResidentPreviewFrameKey>,extent:[u32;2]|
            expected.displayed(actual,key,key,current.view.as_ref(),Some([960,540]),extent);
        assert!(displayed(&current,Some(&current),[960,540]));
        assert!(!displayed(&current,Some(&current),[480,270]),"resize must redisplay source once");
        assert!(!displayed(&current,None,[960,540]));
        let mut moved=current.clone();moved.view.as_mut().unwrap().yaw+=1.;
        assert!(!displayed(&moved,Some(&current),[960,540]));
        let mut quality=current.clone();quality.stage=preview::AdaptiveStage::Proxy;quality.divisor=4;
        assert!(!displayed(&quality,Some(&current),[960,540]));
        let mut time=current.clone();time.frame+=1;
        assert!(!displayed(&time,Some(&current),[960,540]));
        let mut edit=current.clone();edit.revision+=1;
        assert!(!displayed(&edit,Some(&current),[960,540]));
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
    fn legacy_manual_preference_cannot_disable_adaptive_camera_or_change_authored_quality() {
        for cap in [1,2,4] {
            // Old preference files must not preserve a hidden false switch.
            let old=serde_json::json!({"adaptive_3d_viewport":false,"preview_divisor":cap,
                "smart_viewer_mode":"timeline"});
            let prefs:ux::Preferences=serde_json::from_value(old).unwrap();
            assert_eq!(prefs.preview_divisor,cap);
            assert!(serde_json::to_value(&prefs).unwrap().get("adaptive_3d_viewport").is_none());
            let (tx,requests)=mpsc::sync_channel(8);let (results,rx)=mpsc::sync_channel(8);
            let ctx=egui::Context::default();
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            s.ux.prefs=prefs;
            let (mut d,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
            editor::feature(&mut d,"render-engine-properties.v1");
            editor::feature(&mut d,"scene-antialias.v1");
            editor::feature(&mut d,"scene-quality.v1");
            d.composition_mut().scene_samples=16;
            d.composition_mut().render_engine.preview.reflection_samples=32;
            d.composition_mut().render_engine.preview.scene_reflections=true;
            d.composition_mut().render_engine.final_render.reflection_samples=64;
            d.validate().unwrap();
            s.session=Session::new(d.clone()).unwrap();
            s.authoring.views.enabled=true;s.authoring.views.editor.enabled=true;
            s.authoring.views.editor.nav=aetherflow_headless::editor_camera::Navigation::frame(&d,s.time(),None);
            let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"always adaptive migration".into())};
            s.request_render(&ctx);
            let first=requests.try_recv().unwrap();
            assert_eq!(first.divisor,4);
            assert_eq!(first.doc.composition().scene_samples,1);
            assert_eq!(first.doc.composition().render_engine.preview.reflection_samples,4);
            assert!(first.preview_context.as_ref().unwrap().adaptive_admitted);
            // Programmatic camera move is a disjoint pose (continuous
            // captured drag uses its independently tested motion lane).
            s.authoring.views.editor.nav.orbit(15.,5.);
            s.request_render(&ctx);
            let moving=requests.try_recv().unwrap();
            assert_eq!(moving.divisor,4);
            assert!(!s.render_epochs.is_scope_current(first.ticket));
            results.send(ready(&first)).unwrap();s.request_render(&ctx);
            assert_ne!(s.shown_editor,first.view);
            results.send(ready(&moving)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,moving.view);
            if cap==1 {
                s.adaptive_viewport.age_for_test();s.request_render(&ctx);
                let half=requests.try_recv().unwrap();
                assert_eq!(half.divisor,2);
                assert_eq!(half.doc.composition().render_engine.preview.reflection_samples,8);
                results.send(ready(&half)).unwrap();s.request_render(&ctx);
            }
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let parked=requests.try_recv().unwrap();
            assert_eq!(parked.divisor,cap);
            assert_eq!(parked.doc.composition().scene_samples,16);
            assert_eq!(parked.doc.composition().render_engine.preview.reflection_samples,32);
            assert_eq!(parked.doc.composition().render_engine.final_render,d.composition().render_engine.final_render);
            results.send(ready(&parked)).unwrap();s.request_render(&ctx);
            assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
            assert_eq!(s.shown_editor,parked.view);
            assert!(s.preview_cache.cached_frames().is_empty());
            assert_eq!(s.preview_cache.adaptive_frame_count(),0,"editor/pilot view remains excluded from timeline cache");
            assert_eq!(s.session.document(),&d);
            // Explicit authored RAM transport uses selected resolution and
            // authored render budgets, not the adaptive quarter work copy.
            s.authoring.views.enabled=false;
            s.toggle_ram_preview(&d);s.request_render(&ctx);
            let ram=requests.try_recv().unwrap();
            assert_eq!(ram.divisor,cap);
            assert!(!ram.preview_context.as_ref().unwrap().adaptive_admitted);
            assert_eq!(ram.doc.as_ref(),&d);
            // Ordinary static 2D composition uses selected resolution
            // directly, not the camera's motion lane/refinement.
            let flat=editor::blank();
            s.session=Session::new(flat.clone()).unwrap();
            s.playing=false;s.cache_intent=preview::CacheIntent::Idle;
            s.request_render(&ctx);
            let flat_frame=requests.try_recv().unwrap();
            assert_eq!(flat_frame.divisor,cap);
            assert_eq!(flat_frame.doc.as_ref(),&flat);
            assert!(!flat_frame.preview_context.as_ref().unwrap().adaptive_admitted);
            assert!(!s.adaptive_viewport.enabled());
        }
    }


    #[test]
    fn actual_guide_editor_requests_never_enter_ram_cache(){
        let(tx,requests)=mpsc::sync_channel(12);let(results,rx)=mpsc::sync_channel(12);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        studio.ux.prefs=ux::Preferences::default();studio.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        let d=editor::demo();let id=d.composition().layers[0].id.clone();
        let d=aetherflow_headless::guide_layer::set(&d,&id,true).unwrap();
        studio.session=Session::new(d.clone()).unwrap();
        let ctx=egui::Context::default();
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"test".into())};
        studio.request_render(&ctx);let editor=requests.try_recv().unwrap();
        assert!(editor.guide_overlay);
        results.send(ready(&editor)).unwrap();studio.request_render(&ctx);
        assert!(studio.preview_cache.cached_frames().is_empty());
        while requests.try_recv().is_ok(){}
        studio.toggle_ram_preview(&d);studio.request_render(&ctx);
        let ram=requests.try_recv().unwrap();assert!(!ram.guide_overlay);
        assert!(!studio.render_epochs.is_scope_current(editor.ticket));
        results.send(ready(&ram)).unwrap();studio.request_render(&ctx);
        assert!(studio.preview_cache.contains(ram.frame));
        studio.cache_intent=preview::CacheIntent::Idle;studio.playing=false;
        while requests.try_recv().is_ok(){}
        studio.request_render(&ctx);let editor_again=requests.try_recv().unwrap();
        assert!(editor_again.guide_overlay);
        assert_eq!(studio.session.document(),&d);
    }

    fn resident_stage_fixture()->(Document,String,String){
        let (mut d,mesh)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        d.composition_mut().width=128;d.composition_mut().height=96;
        let overlay=d.composition_mut().layers.iter_mut().find(|l|!l.scene_3d&&l.kind=="solid").unwrap();
        overlay.source=None;overlay.position=[0.;2];overlay.size=[128.,96.];overlay.color_linear=[0.2,0.3,0.4,1.];
        let id=overlay.id.clone();
        let object=d.composition_mut().layers.iter_mut().find(|l|l.id==mesh).unwrap().object_transform.as_mut().unwrap();
        object.position=[64.,48.,0.];object.scale=[0.2;3];
        d.validate().unwrap();(d,mesh,id)
    }
    const RESIDENT_STAGE_REQUEST:&str="org.aetherflow.resident-scene-stage-cache";
    fn parked_resident_stage_request(s:&mut Studio,ctx:&egui::Context,requests:&mpsc::Receiver<RenderRequest>)->RenderRequest{
        for _ in 0..3{
            s.request_render(ctx);
            let r=requests.try_recv().expect("actual Studio worker request");
            if s.adaptive_viewport.stage==preview::AdaptiveStage::Authored{return r;}
            assert!(!r.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST),"proxy/refine never enrolls");
            // Advance exactly the existing presentation/idle scheduler; no
            // fake renderer request or direct authored work-copy mutation.
            s.adaptive_viewport.note_presented(Instant::now());s.adaptive_viewport.age_for_test();
        }
        panic!("native preview did not reach parked authored quality")
    }
    #[test]
    fn resident_stage_host_setting_only_enrolls_parked_full_composition_work_copy(){
        let(tx,requests)=mpsc::sync_channel(12);let(_results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=ux::Preferences::default();
        let(d,_,_)=resident_stage_fixture();s.replace_project(d);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        let off=parked_resident_stage_request(&mut s,&ctx,&requests);
        assert!(!off.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.set_resident_scene_stage_preview(true);assert!(!s.render_epochs.is_scope_current(off.ticket));
        let on=parked_resident_stage_request(&mut s,&ctx,&requests);
        assert_eq!(on.divisor,1);assert_eq!(on.doc.extensions[RESIDENT_STAGE_REQUEST].as_str(),Some(before.document.composition().id.as_str()));
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        let mut unenrolled=on.doc.as_ref().clone();assert!(!render::configure_resident_scene_stage_preview(&mut unenrolled,false));assert_eq!(unenrolled,before.document);
        // Host controls don't leak into reduced, layout, wireframe, RAM
        // or ordinary 2D auth-quality worker requests.
        s.ux.prefs.preview_divisor=2;s.clear_viewport_mode_cache();
        let half=parked_resident_stage_request(&mut s,&ctx,&requests);assert_eq!(half.divisor,2);assert!(!half.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.ux.prefs.preview_divisor=1;s.set_viewport_layout(true);
        let layout=parked_resident_stage_request(&mut s,&ctx,&requests);assert!(!layout.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.set_viewport_layout(false);s.set_viewport_wireframe(true);
        let wire=parked_resident_stage_request(&mut s,&ctx,&requests);
        assert!(wire.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST),"overlay must not disable resident beauty cache");
        assert!(!aetherflow_headless::scene_render_settings::wireframe_requested(&wire.doc));
        s.set_viewport_wireframe(false);s.toggle_ram_preview(&before.document);
        s.request_render(&ctx);let ram=requests.try_recv().unwrap();assert!(!ram.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.cache_intent=preview::CacheIntent::Idle;s.playing=false;s.replace_project(editor::blank());
        s.request_render(&ctx);let flat=requests.try_recv().unwrap();assert!(!flat.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        // Legacy accidentally persisted private extension is stripped from
        // a disabled worker clone, without altering the user document.
        let(mut doc,_,_)=resident_stage_fixture();render::request_resident_scene_stage_cache(&mut doc);
        s.replace_project(doc);let materialized=s.session.snapshot();s.set_resident_scene_stage_preview(false);
        let disabled=parked_resident_stage_request(&mut s,&ctx,&requests);assert!(!disabled.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        assert_eq!(s.session.document(),&materialized.document);assert_eq!(s.session.revision(),materialized.revision);
    }
    #[test]
    #[ignore="actual native GPU; run only with explicit renderer qualification lease"]
    fn native_studio_resident_stage_2d_edit_hits_and_3d_edit_misses(){
        let(tx,requests)=mpsc::sync_channel(12);let(_results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=ux::Preferences::default();
        let(d,mesh,overlay)=resident_stage_fixture();s.replace_project(d);
        let original=s.session.snapshot();let ctx=egui::Context::default();
        s.set_resident_scene_stage_preview(true);
        let draw=|r:&RenderRequest,disable:bool|{
            let mut doc=r.doc.as_ref().clone();if disable{render::configure_resident_scene_stage_preview(&mut doc,false);}
            let time=evaluate::frame_time(doc.composition(),r.frame).unwrap();
            let cap=aetherflow_headless::profile_capture::begin();
            let(_display,_report,frame)=render_preview_worker_frame_with_resident_source(&doc,time,r.divisor,r.display_extent,None,false,&||false).unwrap();
            let profile=cap.finish_report();let pixels=frame.readback_image().unwrap().pixels;
            (pixels,profile)
        };
        let has=|r:&aetherflow_headless::profile_capture::CaptureReport,label:&str|r.counters.iter().any(|c|c.label==label&&c.sum==1);
        let seed=parked_resident_stage_request(&mut s,&ctx,&requests);
        let (base,r)=draw(&seed,false);assert!(has(&r,"3D resident stage cache miss"));let (oracle,off)=draw(&seed,true);assert_eq!(base,oracle);assert!(!off.counters.iter().any(|c|c.label.starts_with("3D resident stage cache")||c.label.starts_with("3D cross-worker exact BVH")));
        let mut changed=s.session.document().clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();l.color_linear=[0.7,0.2,0.1,1.];l.opacity=0.55;
        s.apply(vec![Command::ReplaceDocument{document:changed.clone()}]);
        let edited=parked_resident_stage_request(&mut s,&ctx,&requests);
        let (resident,r)=draw(&edited,false);assert!(has(&r,"3D resident stage cache hit"));assert!(!r.stages.iter().any(|v|v.label=="3D / scene preparation and raster (inclusive)"));
        assert_eq!(resident,draw(&edited,true).0);assert_ne!(base,resident);
        assert_eq!(s.session.document(),&changed);assert!(!s.session.document().extensions.contains_key(RESIDENT_STAGE_REQUEST));
        let mut scene=changed.clone();scene.composition_mut().layers.iter_mut().find(|l|l.id==mesh).unwrap().object_transform.as_mut().unwrap().position[0]+=8.;
        s.apply(vec![Command::ReplaceDocument{document:scene.clone()}]);
        let changed_3d=parked_resident_stage_request(&mut s,&ctx,&requests);
        let (pixels,r)=draw(&changed_3d,false);assert!(has(&r,"3D resident stage cache miss"));assert_eq!(pixels,draw(&changed_3d,true).0);assert_ne!(pixels,resident);
        assert_eq!(s.session.document(),&scene);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&changed);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&original.document);
        eprintln!("Actual Studio parked Full preview worker: exact seed, 2D edit resident hit/no 3D trace, 3D edit miss/live parity, project Undo exact");
    }

    fn resident_post_stage_fixture(s:&mut Studio)->(String,String){
        let(mut d,mesh,overlay)=resident_stage_fixture();
        d.composition_mut().layers.retain(|l|l.id!=overlay);
        d.composition_mut().layer_order.retain(|id|id!=&overlay);
        s.replace_project(d);
        s.add_adjustment_layer();let post=s.layer().unwrap().id.clone();
        let mut d=s.session.document().clone();editor::feature(&mut d,"color-effects.v1");
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap();
        l.effects=vec![aetherflow_headless::effects::default_effect("invert")];l.effects[0].amount=0.25;
        s.apply(vec![Command::ReplaceDocument{document:d}]);(mesh,post)
    }
    #[test]
    fn resident_post_stage_host_enrolls_only_parked_full_tail_adjustment(){
        let(tx,requests)=mpsc::sync_channel(12);let(_results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=ux::Preferences::default();
        let(_,post)=resident_post_stage_fixture(&mut s);let before=s.session.snapshot();let ctx=egui::Context::default();
        assert!(!parked_resident_stage_request(&mut s,&ctx,&requests).doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.set_resident_scene_stage_preview(true);
        let full=parked_resident_stage_request(&mut s,&ctx,&requests);assert_eq!(full.divisor,1);assert!(full.doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        assert_eq!(s.session.document(),&before.document);
        s.ux.prefs.preview_divisor=2;s.clear_viewport_mode_cache();
        assert!(!parked_resident_stage_request(&mut s,&ctx,&requests).doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
        s.ux.prefs.preview_divisor=1;let mut d=s.session.document().clone();
        d.composition_mut().layer_order.retain(|id|id!=&post);d.composition_mut().layer_order.insert(0,post);
        s.apply(vec![Command::ReplaceDocument{document:d}]);s.clear_viewport_mode_cache();
        assert!(!parked_resident_stage_request(&mut s,&ctx,&requests).doc.extensions.contains_key(RESIDENT_STAGE_REQUEST));
    }
    #[test]
    #[ignore="actual native GPU; explicit renderer qualification lease"]
    fn native_studio_resident_post_adjustment_edit_undo_and_scene_invalidation(){
        let effects_source=std::env::var_os("AFS_REVIEW_STOCK_EFFECTS").expect("Provide the authorized local qualification fixture explicitly");
        let effects=std::path::Path::new(&effects_source);
        aetherflow_headless::plugin_api::configure_external_effects(effects,["studio.aetherflow.invert".to_owned(),"studio.aetherflow.levels".to_owned()].into_iter().collect()).unwrap();
        let(tx,requests)=mpsc::sync_channel(12);let(_results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=ux::Preferences::default();
        let(mesh,post)=resident_post_stage_fixture(&mut s);let before=s.session.snapshot();let ctx=egui::Context::default();s.set_resident_scene_stage_preview(true);
        let draw=|r:&RenderRequest,disable:bool|{
            let mut doc=r.doc.as_ref().clone();if disable{render::configure_resident_scene_stage_preview(&mut doc,false);}
            let time=evaluate::frame_time(doc.composition(),r.frame).unwrap();
            let cap=aetherflow_headless::profile_capture::begin();let start=Instant::now();
            let(_display,_report,frame)=render_preview_worker_frame_with_resident_source(&doc,time,r.divisor,r.display_extent,None,false,&||false).unwrap();
            let image=frame.readback_image().unwrap();let profile=cap.finish_report();
            eprintln!("post stage live={disable}, seconds={:.6}, profile={}",start.elapsed().as_secs_f64(),serde_json::to_string(&profile).unwrap());
            let raw:Vec<u8>=image.pixels.iter().flatten().flat_map(|v|v.to_le_bytes()).collect();
            (raw,profile)
        };
        let has=|r:&aetherflow_headless::profile_capture::CaptureReport,label:&str|r.counters.iter().any(|c|c.label==label&&c.sum==1);
        let seed=parked_resident_stage_request(&mut s,&ctx,&requests);let (original,r)=draw(&seed,false);assert!(has(&r,"3D resident stage cache miss"));assert_eq!(original,draw(&seed,true).0);
        let mut d=s.session.document().clone();d.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0].amount=0.8;
        s.apply(vec![Command::ReplaceDocument{document:d.clone()}]);let changed=parked_resident_stage_request(&mut s,&ctx,&requests);let (post_pixels,r)=draw(&changed,false);
        assert!(has(&r,"3D resident stage cache hit"));assert!(!r.stages.iter().any(|v|v.label=="3D / scene preparation and raster (inclusive)"));
        assert_eq!(post_pixels,draw(&changed,true).0);assert_ne!(post_pixels,original);
        s.history(false);assert_eq!(s.session.document(),&before.document);
        let undo=parked_resident_stage_request(&mut s,&ctx,&requests);let (pixels,r)=draw(&undo,false);assert!(has(&r,"3D resident stage cache hit"));assert_eq!(pixels,original);
        s.history(true);assert_eq!(s.session.document(),&d);
        let redo=parked_resident_stage_request(&mut s,&ctx,&requests);let (pixels,r)=draw(&redo,false);assert!(has(&r,"3D resident stage cache hit"));assert_eq!(pixels,post_pixels);
        let time=evaluate::frame_time(seed.doc.composition(),seed.frame).unwrap();
        assert!(render::at_time_gpu_preview_cancelable(&seed.doc,time,1,&||true).is_err(),"cancelled request never publishes cached frame");
        // A different effect chain is a deliberate miss; subsequent actual
        // numeric parameter edits reuse the same exact 3D contribution.
        let mut levels=d.clone();editor::feature(&mut levels,"image-effects.v1");levels.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0]=aetherflow_headless::effects::default_effect("studio.aetherflow.levels");
        levels.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument{document:levels.clone()}]);assert_eq!(s.session.document(),&levels,"{}",s.status);let req=parked_resident_stage_request(&mut s,&ctx,&requests);let (level_base,r)=draw(&req,false);assert!(has(&r,"3D resident stage cache miss"));assert_eq!(level_base,draw(&req,true).0);
        let mut gamma=levels.clone();gamma.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0].params.insert("rgbGamma".into(),1.7);
        s.apply(vec![Command::ReplaceDocument{document:gamma.clone()}]);let req=parked_resident_stage_request(&mut s,&ctx,&requests);let (level_edit,r)=draw(&req,false);assert!(has(&r,"3D resident stage cache hit"));assert!(!r.stages.iter().any(|v|v.label=="3D / scene preparation and raster (inclusive)"));assert_eq!(level_edit,draw(&req,true).0);assert_ne!(level_edit,level_base);
        let mut scene=gamma.clone();scene.composition_mut().layers.iter_mut().find(|l|l.id==mesh).unwrap().object_transform.as_mut().unwrap().position[0]+=8.;
        s.apply(vec![Command::ReplaceDocument{document:scene.clone()}]);let edited=parked_resident_stage_request(&mut s,&ctx,&requests);let (pixels,r)=draw(&edited,false);
        assert!(has(&r,"3D resident stage cache miss"));assert_eq!(pixels,draw(&edited,true).0);assert_ne!(pixels,level_edit);
        let mut material=scene.clone();let light=aetherflow_headless::lighting::light(&material);
        let surface=aetherflow_headless::lighting::Surface{color:[0.7,0.2,0.3],roughness:0.2,..Default::default()};aetherflow_headless::lighting::set(&mut material,&mesh,surface,light).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:material.clone()}]);let req=parked_resident_stage_request(&mut s,&ctx,&requests);let (pixels,r)=draw(&req,false);assert!(has(&r,"3D resident stage cache miss"));assert_eq!(pixels,draw(&req,true).0);
        assert!(!s.session.document().extensions.contains_key(RESIDENT_STAGE_REQUEST));assert_eq!(s.session.document(),&material);
    }

    #[test]
    fn fast_and_layout_parked_quality_single_request_then_motion_and_settle_without_refinement(){
        use transport::RenderActivityQuality::{FastSettled,LayoutSettled,Proxy};
        for layout in [false,true]{for cap in [1,2,4]{
            let(tx,requests)=mpsc::sync_channel(8);let(results,rx)=mpsc::sync_channel(8);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let(doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
            s.replace_project(doc);s.ux.prefs=ux::Preferences::default();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
            s.ux.prefs.preview_divisor=cap;if layout{s.set_viewport_layout(true);}else{s.set_viewport_hardware(true);}
            let ctx=egui::Context::default();let before=s.session.snapshot();
            let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,revision:r.revision,frame:r.frame,
                session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,result:RenderOutcome::Ready(egui::ColorImage::filled([4,4],Color32::WHITE),"direct viewport test".into())};
            s.request_render(&ctx);let first=requests.try_recv().expect("one parked request");
            assert_eq!(first.divisor,cap);assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
            assert_eq!(s.composition_render_activity_quality(),Some(if layout{LayoutSettled}else{FastSettled}));
            results.send(ready(&first)).unwrap();s.request_render(&ctx);
            let shown=s.shown;let texture=s.viewer_preview_texture_id(&before.document).unwrap();
            for _ in 0..3{s.adaptive_viewport.age_for_test();s.request_render(&ctx);assert!(requests.try_iter().all(|r|r.priority!=RenderPriority::Foreground),"no idle refinement");}
            // Real timeline motion with a pending draft, then release without
            // waiting for the draft to complete. New scope rejects that result.
            s.timeline_scrub=true;s.frame=(s.frame+1).min(editor::timeline_frames(&before.document).unwrap()-1);
            s.request_render(&ctx);let draft=requests.try_iter().find(|r|r.priority==RenderPriority::Foreground).unwrap();
            assert_eq!(draft.divisor,if layout{2.max(cap)}else{4});assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Proxy);
            assert_eq!(s.composition_render_activity_quality(),Some(Proxy));assert_eq!(s.shown,shown);assert_eq!(s.viewer_preview_texture_id(&before.document),Some(texture));
            s.timeline_scrub=false;s.request_render(&ctx);let settled=requests.try_iter().find(|r|r.priority==RenderPriority::Foreground).unwrap();
            assert_eq!(settled.divisor,cap);assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
            assert!(!s.render_epochs.is_work_current(draft.ticket));results.send(ready(&draft)).unwrap();s.request_render(&ctx);assert_eq!(s.shown,shown);
            results.send(ready(&settled)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown,Some((settled.session,settled.revision,settled.frame)));
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);assert!(requests.try_iter().all(|r|r.priority!=RenderPriority::Foreground));
            assert_eq!(s.session.revision(),before.revision);
            // A genuine authored edit while parked is one new selected-quality request, never another ladder.
            let mut changed=before.document.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=1.;
            s.apply(vec![Command::ReplaceDocument{document:changed}]);s.request_render(&ctx);
            let edit=requests.try_iter().find(|r|r.priority==RenderPriority::Foreground).unwrap();assert_eq!(edit.divisor,cap);assert_ne!(edit.revision,before.revision);
            assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
        }}
    }
    #[test]
    fn fast_preview_mode_switch_is_explicit_cancels_worker_and_preserves_authored_document(){
        let (tx,requests)=mpsc::sync_channel(8);let (_results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.replace_project(doc);let doc=s.session.snapshot().document;let revision=s.session.revision();
        let ctx=egui::Context::default();
        s.request_render(&ctx);let final_request=requests.try_recv().unwrap();
        assert!(aetherflow_headless::scene_render_settings::hardware_requested(&final_request.doc).is_none());
        s.set_viewport_hardware(true);s.request_render(&ctx);let fast=requests.try_recv().unwrap();
        assert_eq!(aetherflow_headless::scene_render_settings::hardware_requested(&fast.doc),Some(false));
        assert_eq!(fast.preview_context.as_ref().unwrap().mode,"fast_preview");
        assert!(!s.render_epochs.is_scope_current(final_request.ticket));
        assert!(!s.authored_viewer_policy_parked());
        s.viewport_hardware_fog=true;s.clear_viewport_mode_cache();s.request_render(&ctx);let fog=requests.try_recv().unwrap();
        assert_eq!(aetherflow_headless::scene_render_settings::hardware_requested(&fog.doc),Some(true));
        assert!(!s.render_epochs.is_scope_current(fast.ticket));
        s.set_viewport_hardware(false);s.request_render(&ctx);let restored=requests.try_recv().unwrap();
        assert_eq!(aetherflow_headless::scene_render_settings::hardware_requested(&restored.doc),None);
        assert!(!s.render_epochs.is_scope_current(fog.ticket));
        assert_eq!(s.session.revision(),revision);assert_eq!(s.session.document(),&doc);
    }
    #[test]
    fn layout_mode_switch_cancels_worker_and_keeps_adaptive_preview_document_unchanged(){
        let (tx,requests)=mpsc::sync_channel(8);
        let (_results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.replace_project(doc.clone());
        let doc=s.session.snapshot().document;
        let ctx=egui::Context::default();
        s.request_render(&ctx);
        let shaded=requests.try_recv().unwrap();
        assert_eq!(shaded.divisor,4);
        assert!(!aetherflow_headless::scene_render_settings::layout_requested(&shaded.doc));
        let revision=s.session.revision();let generation=s.preview_cache.generation;
        s.set_viewport_layout(true);s.request_render(&ctx);
        let layout=requests.try_recv().unwrap();
        assert_eq!(layout.divisor,preview::divisor(s.ux.prefs.preview_divisor));assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);assert!(aetherflow_headless::scene_render_settings::layout_requested(&layout.doc));
        assert!(!s.render_epochs.is_scope_current(shaded.ticket));
        assert!(s.preview_cache.generation!=generation);
        assert!(s.render_scope.as_ref().unwrap().layout);
        assert_eq!(s.session.revision(),revision);assert_eq!(s.session.document(),&doc);
        let old_ticket=layout.ticket;
        s.set_viewport_layout(false);s.request_render(&ctx);
        let restored=requests.try_recv().unwrap();
        assert_eq!(restored.divisor,4);assert!(!aetherflow_headless::scene_render_settings::layout_requested(&restored.doc));
        assert!(!s.render_epochs.is_scope_current(old_ticket));
        assert!(!s.render_scope.as_ref().unwrap().layout);
        assert_eq!(s.session.document(),&doc);
    }

    #[test]
    fn layout_motion_lod_menu_is_explicit_and_invalidates_worker_scope(){
        let (tx,requests)=mpsc::sync_channel(12);let (_results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.replace_project(doc);
        let before=s.session.snapshot();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,500.))),
                events,..Default::default()},|ui|{ui.horizontal(|ui|s.composition_viewer_options(ui,None,None));})
        };
        fn find(shape:&egui::Shape,wanted:&str)->Option<egui::Pos2>{match shape{
            egui::Shape::Text(t) if t.galley.text()==wanted=>Some(t.pos+t.galley.size()*0.5),
            egui::Shape::Vec(items)=>items.iter().find_map(|s|find(s,wanted)),_=>None}}
        let label=|out:&egui::FullOutput,wanted:&str|out.shapes.iter().find_map(|s|find(&s.shape,wanted));
        let click=|s:&mut Studio,p:egui::Pos2|{
            let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            let _=draw(s,vec![egui::Event::PointerMoved(p),event(true)]);
            let _=draw(s,vec![event(false)]);
            draw(s,vec![])
        };
        assert!(!s.viewport_layout_lod); assert!(!s.viewport_layout);
        let out=draw(&mut s,vec![]);
        let combo=label(&out,"Final").unwrap();
        let out=click(&mut s,combo);
        assert!(label(&out,"Motion LOD (preview)").is_none(),"Shaded menu never advertises LOD");
        let choose=label(&out,"Layout").expect("Layout menu choice");
        let _=click(&mut s,choose);
        assert!(s.viewport_layout);assert!(!s.viewport_layout_lod);
        s.request_render(&ctx);let parked=requests.try_recv().unwrap();
        assert!(aetherflow_headless::scene_render_settings::layout_requested(&parked.doc));
        assert!(!parked.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        let old_generation=s.preview_cache.generation;
        let out=draw(&mut s,vec![]);let combo=label(&out,"Layout").unwrap();
        let out=click(&mut s,combo);
        let lod=label(&out,"Motion LOD (preview)").expect("Layout-only opt-in menu");
        let _=click(&mut s,lod);
        assert!(s.viewport_layout_lod&&s.viewport_layout);
        assert!(!s.render_epochs.is_scope_current(parked.ticket));
        assert_ne!(s.preview_cache.generation,old_generation);
        // Actual Timeline motion worker copy, not authored project state.
        s.timeline_scrub=true;s.request_render(&ctx);let moving=requests.try_recv().unwrap();
        assert!(moving.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        assert!(aetherflow_headless::scene_render_settings::layout_requested(&moving.doc));
        s.set_viewport_layout(false);s.timeline_scrub=true;
        s.request_render(&ctx);let shaded=requests.try_recv().unwrap();
        assert!(!s.render_epochs.is_scope_current(moving.ticket));
        assert!(!shaded.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        assert!(!aetherflow_headless::scene_render_settings::layout_requested(&shaded.doc));
        assert_eq!(s.session.document(),&before.document);
        assert_eq!(s.session.revision(),before.revision);
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        assert!(!Studio::from_parts(tx,rx,std::env::temp_dir()).viewport_layout_lod,
            "setting is transient per Studio session");
    }

    #[test]
    fn layout_motion_resolution_is_independent_and_respects_parked_cap(){
        use preview::AdaptiveStage::{Proxy,Refine,Authored};
        for cap in [1,2,4]{
            assert_eq!(Proxy.viewport_divisor(cap,true),2.max(cap));
            assert_eq!(Proxy.viewport_divisor(cap,false),4);
            assert_eq!(Refine.viewport_divisor(cap,true),Refine.divisor(cap));
            assert_eq!(Authored.viewport_divisor(cap,true),cap);
        }
        assert_eq!(Proxy.viewport_label(2),"Half proxy");
    }

    #[test]
    fn composition_quality_header_has_only_controls_not_effective_stage_badges() {
        let mut s=studio();
        let ctx=egui::Context::default();
        s.authoring.views.enabled=true;
        s.authoring.views.editor.enabled=true;
        let now=Instant::now();
        fn collect(shape:&egui::Shape,labels:&mut Vec<String>){
            match shape{
                egui::Shape::Text(t)=>labels.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v)=>for shape in v{collect(shape,labels);},
                _=>()
            }
        }
        for cap in [1,2,4]{
                s.ux.prefs.preview_divisor=cap;
                let demand=preview::AdaptiveDemand{
                    session:s.session.session_id(),revision:s.session.revision(),frame:s.frame,
                    view:s.editor_view(),zoom:s.zoom,viewport:[640,360],cap
                };
                s.adaptive_viewport.update(Some(demand),true,now);
                for stage in [preview::AdaptiveStage::Authored,preview::AdaptiveStage::Proxy,preview::AdaptiveStage::Refine]{
                    s.adaptive_viewport.stage=stage;
                    let mut output=ctx.run_ui(egui::RawInput{
                        screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,500.))),
                        ..Default::default()
                    },|ui|{ui.horizontal(|ui|s.composition_viewer_options(ui,None,None));});
                    output.textures_delta.clear();
                    let mut labels=vec![];
                    for clipped in &output.shapes{collect(&clipped.shape,&mut labels);}
                    let wanted=preview::quality_name(cap);
                    assert!(labels.iter().any(|text|text==wanted),"missing parked quality control {wanted}: {labels:?}");
                    assert!(!labels.iter().any(|text|text=="Auto"||text=="Manual"),"obsolete mode controls: {labels:?}");
                    for forbidden in ["Authored quality","Authored Half","Authored Quarter","native reduced","Quarter proxy","Half refining","Compatibility proxy","Auto inactive"]{
                        assert!(!labels.iter().any(|text|text.contains(forbidden)),"unexpected quality badge {forbidden}: {labels:?}");
                    }
                    assert_eq!(s.ux.prefs.preview_divisor,cap);
                    assert_eq!(s.adaptive_viewport.stage,stage,"painting the header never changes effective stage");
                    assert!(s.adaptive_viewport.enabled(),"painting the header never changes the demand");
                }
        }
        // Even an ineligible view has no persistent stage badge. Profiler
        // retains the actual effective quality detail.
        s.adaptive_viewport.update(None,false,now);
        let mut output=ctx.run_ui(Default::default(),|ui|{ui.horizontal(|ui|s.composition_viewer_options(ui,None,None));});
        output.textures_delta.clear();
        let mut labels=vec![];for clipped in &output.shapes{collect(&clipped.shape,&mut labels);}
        assert!(!labels.iter().any(|t|t.contains("Auto inactive")));
        assert_eq!(preview::AdaptiveStage::Authored.label(),"Authored quality");
        assert_eq!(preview::AdaptiveStage::Proxy.label(),"Quarter proxy");
    }

    #[test]
    fn failed_preview_expires_when_frame_scope_or_cache_generation_changes() {
        let mut studio = studio();
        let snapshot = studio.session.snapshot();
        let scope = RenderScopeKey {
            guide_overlay:false,
            session: snapshot.session_id,
            revision: snapshot.revision,
            divisor: preview::divisor(studio.ux.prefs.preview_divisor),
            stage:preview::AdaptiveStage::Authored,
            adaptive_reduced:false,
            layout:false,hardware:None,layout_fog:false,layout_contact:[0,10],wireframe:false,
            display_extent: studio.preview_display_extent,
            view: studio.editor_view(),
            camera_motion:None,
            scrub_motion:false,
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
    fn composition_preview_button_starts_wall_clock_without_ram_fill() {
        let mut s=studio();
        let frames=editor::timeline_frames(s.session.document()).unwrap();
        s.transport_action(2,frames);
        assert!(s.playing);
        assert_eq!(s.cache_intent,preview::CacheIntent::Idle);
        assert_eq!(s.play_frame,s.frame);
        s.transport_action(2,frames);
        assert!(!s.playing);
    }
    #[test]
    fn composition_previous_preview_keeps_artwork_clean_and_actual_errors_visible() {
        let mut s=studio();
        s.show_splash=false;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.alpha.item_view=false;
        s.authoring.views.enabled=false;
        s.deselect_layers();
        let doc=s.session.snapshot().document;
        let ctx=egui::Context::default();
        let texture=ctx.load_texture("composition-clean-preview",egui::ColorImage::filled([8,8],Color32::WHITE),Default::default());
        let texture_id=texture.id();
        s.texture=Some(texture);
        s.preview_composition=Some(doc.composition().id.clone());
        let key=(s.session.session_id(),s.session.revision(),s.frame);
        s.shown=Some(key);
        let draw=|s:&mut Studio|{
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(940.,620.))),
                ..Default::default()
            },|ui|s.composition_contents(ui,&ctx,&doc));
            out.textures_delta.clear();
            out
        };
        fn labels(shape:&egui::Shape,out:&mut Vec<String>){
            match shape{
                egui::Shape::Text(t)=>out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v)=>for shape in v{labels(shape,out);},
                _=>()
            }
        }
        let image = |out:&egui::FullOutput,id:egui::TextureId| {
            // egui::Image with no rotation emits RectShape::with_texture,
            // which becomes a textured Mesh only after tessellation.
            ctx.tessellate(out.shapes.clone(),out.pixels_per_point).iter().any(|p|
                matches!(&p.primitive,egui::epaint::Primitive::Mesh(m) if m.texture_id==id))
        };
        let strings=|out:&egui::FullOutput|{
            let mut text=vec![];for s in &out.shapes{labels(&s.shape,&mut text);}text.join(" ")
        };
        let exact=draw(&mut s);
        assert!(image(&exact,texture_id));
        assert!(!strings(&exact).contains("Updating preview"));
        // Next authored frame pending: preserve the existing texture, but no
        // diagnostic painter text appears in the real Composition canvas.
        s.frame+=1;
        s.edit_started=Some(Instant::now());
        s.requested=Some((key.0,key.1,s.frame));
        s.pending_render_activity=Some(PendingRenderActivity {
            key:s.requested.unwrap(),ticket:s.render_epochs.ticket(),generation:s.preview_cache.generation,
            quality:transport::RenderActivityQuality::Proxy,
        });
        let previous=draw(&mut s);
        assert!(image(&previous,texture_id));
        let text=strings(&previous);
        assert!(!text.contains("Updating preview")&&!text.contains("showing previous image")&&!text.contains("Preview pending"),"{text}");
        assert_eq!(s.shown,Some(key),"presentation does not mislabel the old texture");
        assert_eq!(s.requested,Some((key.0,key.1,s.frame)));
        // A long real request uses the same paint-only activity strip.
        s.edit_started=Some(Instant::now()-Duration::from_secs(2));
        let long=draw(&mut s);
        let strip = |out:&egui::FullOutput| out.shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Rect(r) if r.fill == Color32::from_rgb(43,49,56) && r.rect.height() == 3.));
        assert!(!strip(&exact));
        assert!(strip(&previous) && strip(&long));
        let stripes=|out:&egui::FullOutput,quality:transport::RenderActivityQuality| out.shapes.iter().any(|s|
            matches!(&s.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==quality.stripe()));
        assert!(stripes(&previous,transport::RenderActivityQuality::Proxy));
        for quality in [transport::RenderActivityQuality::Refine,transport::RenderActivityQuality::Authored,transport::RenderActivityQuality::Fixed] {
            s.pending_render_activity.as_mut().unwrap().quality=quality;
            let output=draw(&mut s);
            assert!(strip(&output)&&stripes(&output,quality));
        }
        assert!(!strings(&long).contains("Preview pending"));
        s.requested=None;
        let cancelled=draw(&mut s);
        assert!(!strip(&cancelled));
        s.requested=Some((key.0,key.1.saturating_add(1),s.frame));
        assert!(!strip(&draw(&mut s)), "stale revision cannot display activity");
        s.requested=Some((key.0,key.1,s.frame));
        assert!(!strings(&long).contains("Updating preview"));
        // Adaptive previews can keep the image after failure. The error and
        // retry must remain visible even on that previous-image route.
        s.failed_preview=Some(FailedPreview{
            scope:RenderScopeKey{
                guide_overlay:false,
                session:s.session.session_id(),revision:s.session.revision(),
                divisor:preview::divisor(s.ux.prefs.preview_divisor),stage:preview::AdaptiveStage::Authored,
                adaptive_reduced:false,layout:false,hardware:None,layout_fog:false,layout_contact:[0,10],wireframe:false,display_extent:s.preview_display_extent,view:s.editor_view(),camera_motion:None,scrub_motion:false
            },frame:s.frame,generation:s.preview_cache.generation,message:"Synthetic preview error".into()
        });
        assert_eq!(s.current_preview_failure(),Some("Synthetic preview error"));
        let error=draw(&mut s);
        assert!(strings(&error).contains("Preview failed")&&strings(&error).contains("Retry preview"));
        assert!(image(&error,texture_id));
        assert!(!strip(&error));
        assert!(!strings(&error).contains("Updating preview"));
        s.shown=None;s.texture=None;
        let no_image_error=draw(&mut s);
        let notices=strings(&no_image_error);
        assert!(notices.contains("Preview failed")&&notices.contains("Synthetic preview error")&&notices.contains("Retry preview"));
        s.retry_failed_preview();
        let initial=draw(&mut s);
        assert!(strings(&initial).contains("Preparing preview"));
    }

    #[test]
    fn composition_corner_tools_survive_exact_held_and_cold_playback_without_editing_pose(){
        let mut s=studio();let (doc,cube)=aetherflow_headless::starter::default_cube().unwrap();
        s.session=Session::new(doc.clone()).unwrap();s.show_splash=false;s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.alpha.item_view=false;s.authoring.views.enabled=false;s.select_layer(&cube);s.alpha.tool=alpha::Tool::Select;
        let ctx=egui::Context::default();s.texture=Some(ctx.load_texture("tool-preview",egui::ColorImage::filled([8,8],Color32::WHITE),Default::default()));
        s.preview_composition=Some(doc.composition().id.clone());let key=(s.session.session_id(),s.session.revision(),s.frame);s.shown=Some(key);
        let draw=|s:&mut Studio,events|{
            ctx.data_mut(|d|for mode in 0u8..4{d.remove::<Rect>(egui::Id::new(("composition-gizmo-mode-button",mode)));});
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(940.,620.))),events,..Default::default()},|ui|s.composition_contents(ui,&ctx,&doc));
            out.textures_delta.clear();
            ctx.data(|d|std::array::from_fn::<_,4,_>(|mode|d.get_temp::<Rect>(egui::Id::new(("composition-gizmo-mode-button",mode as u8))).expect("actual corner control missing")))
        };
        draw(&mut s,vec![]);let exact=draw(&mut s,vec![]);
        s.playing=true;s.frame+=1;s.requested=Some((key.0,key.1,s.frame));
        let held=draw(&mut s,vec![]);assert_eq!(exact,held);
        let pointer=held[1].center();
        let event=|pressed|egui::Event::PointerButton{pos:pointer,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut s,vec![egui::Event::PointerMoved(pointer),event(true)]);draw(&mut s,vec![event(false)]);
        assert!(s.authoring.comp_gizmo.rotate);assert_eq!(s.session.revision(),key.1);assert_eq!(s.session.document(),&doc);
        s.frame+=1;s.shown=Some((key.0,key.1,s.frame));assert_eq!(draw(&mut s,vec![]),held);
        s.texture=None;s.shown=None;s.frame+=1;let cold=draw(&mut s,vec![]);assert_eq!(cold,held);
        assert_eq!(s.session.document(),&doc);assert_eq!(s.selected,cube);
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
        assert_eq!(s.selected,id,"a held image must not accept an editing click");
        s.shown=Some((s.session.session_id(),s.session.revision(),s.frame));
        draw(&mut s,vec![egui::Event::PointerMoved(empty),pressed(empty,true)]);
        draw(&mut s,vec![pressed(empty,false)]);
        assert!(s.selected.is_empty());
    }

    #[test]
    fn composition_selects_and_drags_a_solid_with_two_add_masks() {
        let mut s = studio();
        let mut doc = s.session.document().clone();
        let comp = doc.composition_mut();
        let width = f64::from(comp.width);
        let mut layer = comp.layers.last().unwrap().clone();
        layer.position = [width - 180., 60.];
        layer.size = [356., 260.];
        layer.source = None;
        layer.transform = Default::default();
        layer.tracks.clear();
        layer.masks = serde_json::from_value(serde_json::json!([
            {"mode":"add","shape":{"kind":"rectangle","points":[[4,8],[300,142]]},"enabled":true,"inverted":false},
            {"mode":"add","shape":{"kind":"ellipse","points":[[167,118],[354,258]]},"enabled":true,"inverted":false}
        ])).unwrap();
        let id = layer.id.clone();
        comp.layers = vec![layer];
        comp.layer_order = vec![id.clone()];
        doc.required_features.push("shape-masks.v1".into());
        s.session = Session::new(doc.clone()).unwrap();
        s.deselect_layers();
        s.zoom = 0.5;
        let ctx = egui::Context::default();
        s.texture = Some(ctx.load_texture(
            "two add masks",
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
        let hit = origin + egui::vec2(comp.width as f32 - 120., 120.) * scale;
        assert!(view.contains(hit));
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(hit), pressed(hit, true)],
        );
        draw(&mut s, vec![pressed(hit, false)]);
        assert_eq!(s.selected, id);

        // Exercise the other Add mask too, on the pasteboard.
        s.deselect_layers();
        let ellipse_hit = origin + egui::vec2(comp.width as f32 + 80., 250.) * scale;
        assert!(view.contains(ellipse_hit));
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(ellipse_hit), pressed(ellipse_hit, true)],
        );
        draw(&mut s, vec![pressed(ellipse_hit, false)]);
        assert_eq!(s.selected, id);

        let destination = hit + egui::vec2(24., -16.) * scale;
        assert!(view.contains(destination));
        draw(&mut s, vec![pressed(hit, true)]);
        draw(&mut s, vec![egui::Event::PointerMoved(destination)]);
        draw(&mut s, vec![pressed(destination, false)]);
        let position = s.layer().unwrap().position;
        assert!((position[0] - (width - 156.)).abs() < 0.001);
        assert!((position[1] - 44.).abs() < 0.001);

        let empty = origin + egui::vec2(comp.width as f32 - 150., 280.) * scale;
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(empty), pressed(empty, true)],
        );
        draw(&mut s, vec![pressed(empty, false)]);
        assert!(s.selected.is_empty());
    }

    #[test]
    fn composition_path_tool_switches_and_transforms_masks() {
        let mut s = studio();
        let mut doc = s.session.document().clone();
        let comp = doc.composition_mut();
        let width = f64::from(comp.width);
        let mut layer = comp.layers.last().unwrap().clone();
        layer.position = [width - 180., 60.];
        layer.size = [356., 260.];
        layer.source = None;
        layer.transform = Default::default();
        layer.tracks.clear();
        layer.masks = serde_json::from_value(serde_json::json!([
            {"mode":"add","shape":{"kind":"rectangle","points":[[4,8],[300,142]]},"enabled":true,"inverted":false},
            {"mode":"add","shape":{"kind":"ellipse","points":[[167,118],[354,258]]},"enabled":true,"inverted":false}
        ])).unwrap();
        let id = layer.id.clone();
        comp.layers = vec![layer];
        comp.layer_order = vec![id.clone()];
        doc.required_features.push("shape-masks.v1".into());
        s.session = Session::new(doc.clone()).unwrap();
        s.deselect_layers();
        s.zoom = 0.5;
        let ctx = egui::Context::default();
        s.texture = Some(ctx.load_texture(
            "two add masks",
            egui::ColorImage::filled([4, 4], Color32::WHITE),
            Default::default(),
        ));
        s.shown = Some((s.session.session_id(), s.session.revision(), 0));
        s.preview_composition = Some(doc.composition().id.clone());
        let time = std::cell::Cell::new(0.0_f64);
        let draw = |s: &mut Studio, events| {
            time.set(time.get() + 0.03);
            let snapshot = s.session.snapshot();
            // The production viewer only accepts authoring on the exact preview.
            // This synthetic texture stands in for the refreshed GPU frame after Undo.
            s.shown = Some((snapshot.session_id, snapshot.revision, s.frame));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(650., 450.),
                    )),
                    time: Some(time.get()),
                    events,
                    ..Default::default()
                },
                |ui| s.composition_contents(ui, &ctx, &snapshot.document),
            );
            output.textures_delta.clear();
            output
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
        let rectangle = origin + egui::vec2(comp.width as f32 - 80., 68.) * scale;
        let ellipse = origin + egui::vec2(comp.width as f32 - 13., 248.) * scale;
        let click = |s: &mut Studio, p| {
            draw(s, vec![egui::Event::PointerMoved(p), pressed(p, true)]);
            draw(s, vec![pressed(p, false)]);
        };
        let revision = s.session.revision();
        s.select_layer(&id);
        s.alpha.tool = alpha::Tool::Points;
        click(&mut s, rectangle);
        assert_eq!(s.pen.target, Some((id.clone(), Some(0))));
        click(&mut s, ellipse);
        assert_eq!(s.pen.target, Some((id.clone(), Some(1))));
        assert!(s.pen.vertices.is_empty(), "clicking a path does not select a vertex");
        assert!(s.alpha.tool == alpha::Tool::Points);
        let outside_vertex = origin + egui::vec2(comp.width as f32 + 174., 248.) * scale;
        let painted = draw(&mut s, vec![]);
        assert!(painted.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(mark)
                if mark.rect.center().distance(outside_vertex) < 1.
                    && mark.rect.width() == 7. && shape.clip_rect.contains(outside_vertex))
        }), "off-canvas vertex is visible inside the Composition Viewer");
        click(&mut s, outside_vertex);
        assert_eq!(s.pen.vertices.len(), 1);
        click(&mut s, rectangle);
        assert_eq!(s.pen.target, Some((id.clone(), Some(0))));
        assert!(s.alpha.tool == alpha::Tool::Points);
        assert_eq!(s.session.revision(), revision, "switching paths is not a document edit");

        // Shift-clicking a second mask in ordinary point mode makes both
        // vertex sets visible, even before entering the free transform box.
        let shift_button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers { shift: true, ..Default::default() },
        };
        time.set(time.get() + 1.);
        draw(&mut s, vec![egui::Event::PointerMoved(ellipse), shift_button(ellipse, true)]);
        let shown = draw(&mut s, vec![shift_button(ellipse, false)]);
        assert!(s.mask_transform_contains(&id, 0) && s.mask_transform_contains(&id, 1));
        let rect_vertex = origin + egui::vec2(comp.width as f32 - 176., 68.) * scale;
        for vertex in [rect_vertex, outside_vertex] {
            assert!(shown.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(mark)
                    if mark.rect.center().distance(vertex) < 1.
                        && mark.rect.width() == 7. && shape.clip_rect.contains(vertex))
            }));
        }
        assert_eq!(s.session.revision(), revision);
        draw(&mut s, vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(s.mask_transform.is_none());

        // Add via the same selection action used by mask rows in the Timeline.
        let current = s.session.snapshot().document;
        let layer = s.layer().unwrap();
        assert!(s.select_mask_points(&current, &layer, 0, true));
        assert!(s.mask_transform_contains(&id, 0) && s.mask_transform_contains(&id, 1));
        click(&mut s, rect_vertex);
        draw(&mut s, vec![egui::Event::PointerMoved(outside_vertex), shift_button(outside_vertex, true)]);
        draw(&mut s, vec![shift_button(outside_vertex, false)]);
        let before_grouped_edit = s.layer().unwrap().masks;
        let moved = rect_vertex + egui::vec2(12., 8.) * scale;
        draw(&mut s, vec![egui::Event::PointerMoved(rect_vertex), pressed(rect_vertex, true)]);
        draw(&mut s, vec![egui::Event::PointerMoved(moved)]);
        draw(&mut s, vec![pressed(moved, false)]);
        let grouped_edit = s.layer().unwrap().masks;
        assert_eq!(s.session.revision(), revision + 1);
        for (before, after) in before_grouped_edit.iter().zip(&grouped_edit) {
            let before = pen::shape_editor_points(&before.shape).unwrap();
            let moved = before.iter().zip(&after.shape.points).filter(|(p, q)| {
                (q[0] - p[0] - 12.).abs() < 0.001 && (q[1] - p[1] - 8.).abs() < 0.001
            }).count();
            assert_eq!(moved, 3, "one anchor and its two handles moved on either mask");
        }
        s.history(false);
        assert_eq!(s.layer().unwrap().masks, before_grouped_edit);
        let revision = s.session.revision();

        // Double-click an outline, then Shift-click the other mask and move both.
        time.set(time.get() + 1.);
        click(&mut s, rectangle);
        click(&mut s, rectangle);
        assert!(s.mask_transform_contains(&id, 0));
        draw(&mut s, vec![egui::Event::PointerMoved(ellipse), shift_button(ellipse, true)]);
        draw(&mut s, vec![shift_button(ellipse, false)]);
        assert!(s.mask_transform_contains(&id, 1));
        let center = origin + egui::vec2(comp.width as f32 - 1., 193.) * scale;
        let box_overlay = draw(&mut s, vec![]);
        assert!(box_overlay.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Circle(mark)
                if mark.center.distance(center) < 1. && mark.radius == 5.)
        }), "the transform pivot is drawn at the center of both masks' bounds");
        let body = origin + egui::vec2(comp.width as f32 - 60., 165.) * scale;
        let destination = body + egui::vec2(-20., 15.) * scale;
        let before_masks = s.layer().unwrap().masks;
        draw(&mut s, vec![egui::Event::PointerMoved(body), pressed(body, true)]);
        draw(&mut s, vec![egui::Event::PointerMoved(destination)]);
        draw(&mut s, vec![pressed(destination, false)]);
        assert_eq!(s.session.revision(), revision + 1);
        let after = s.layer().unwrap();
        for (before, after) in before_masks.iter().zip(&after.masks) {
            let vertices = pen::shape_editor_points(&before.shape).unwrap();
            for (before, after) in vertices.iter().zip(&after.shape.points) {
                assert!((after[0] - before[0] + 20.).abs() < 0.001);
                assert!((after[1] - before[1] - 15.).abs() < 0.001);
            }
        }
        let enter = || egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut s, vec![enter()]);
        assert!(s.mask_transform.is_none());
        assert!(s.alpha.tool == alpha::Tool::Points);
        assert_eq!(s.session.revision(), revision + 1);
        s.history(false);
        assert_eq!(s.layer().unwrap().masks, before_masks);

        // Cmd-T applies to just the selected vertex and its Bézier handles.
        let layer = s.layer().unwrap();
        s.edit_pen_path(&layer, Some(0));
        s.pen.vertices.clear();
        s.pen.vertices.extend([0, 1]);
        s.pen.selected = Some(0);
        let vertex = origin + egui::vec2(comp.width as f32 - 176., 68.) * scale;
        draw(&mut s, vec![
            egui::Event::PointerMoved(vertex),
            egui::Event::Key {
                key: egui::Key::T,
                physical_key: Some(egui::Key::T),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers { command: true, ..Default::default() },
            },
        ]);
        assert!(s.mask_transform_contains(&id, 0));
        assert!(!s.mask_transform_contains(&id, 1));
        let subset_body = vertex + egui::vec2(84., 0.) * scale;
        let subset_end = subset_body + egui::vec2(0., 18.) * scale;
        draw(&mut s, vec![egui::Event::PointerMoved(subset_body), pressed(subset_body, true)]);
        draw(&mut s, vec![egui::Event::PointerMoved(subset_end)]);
        draw(&mut s, vec![enter()]);
        assert!(s.mask_transform.is_none());
        assert_eq!(s.pen.vertices.iter().copied().collect::<Vec<_>>(), vec![0, 1]);
        draw(&mut s, vec![pressed(subset_end, false)]);
        let outcome = s.layer().unwrap();
        assert_eq!(outcome.masks[1], before_masks[1]);
        let before = pen::shape_editor_points(&before_masks[0].shape).unwrap();
        for (index, (point, actual)) in before.iter().zip(&outcome.masks[0].shape.points).enumerate() {
            let dy = if index / 3 < 2 { 18. } else { 0. };
            assert!((actual[0] - point[0]).abs() < 0.001);
            assert!((actual[1] - point[1] - dy).abs() < 0.001);
        }

        time.set(time.get() + 1.);
        let fill = origin + egui::vec2(comp.width as f32 - 116., 120.) * scale;
        click(&mut s, fill);
        assert!(s.alpha.tool == alpha::Tool::Select);
        assert!(s.pen.target.is_none());
        assert_eq!(s.selected, id);

        let layer = s.layer().unwrap();
        s.edit_pen_path(&layer, Some(0));
        let background = origin + egui::vec2(40., 240.) * scale;
        click(&mut s, background);
        assert!(s.alpha.tool == alpha::Tool::Select);
        assert!(s.pen.target.is_none());
        assert!(s.selected.is_empty());

        s.history(false);
        let mask = &s.session.document().composition().layers[0].masks[0];
        let baseline = pen::shape_editor_points(&mask.shape).unwrap();
        // Start on the right midpoint and drag diagonally: X changes, Y is pinned.
        let right = origin + egui::vec2(comp.width as f32 + 120., 135.) * scale;
        for (handle, delta, axis, fixed, span) in [
            (right, egui::vec2(24., 16.), 0, 4., 296.),
            (origin + egui::vec2(comp.width as f32 - 28., 68.) * scale,
                egui::vec2(18., -20.), 1, 142., 134.),
        ] {
            s.select_layer(&id);
            let layer = s.layer().unwrap();
            s.edit_pen_path(&layer, Some(0));
            time.set(time.get() + 1.);
            click(&mut s, rectangle);
            click(&mut s, rectangle);
            assert!(s.mask_transform_contains(&id, 0));
            let drawn = draw(&mut s, vec![]);
            assert!(drawn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(mark) if mark.rect.center().distance(handle) < 1.
                    && mark.rect.width() == 7. && shape.clip_rect.contains(handle))));
            let end = handle + delta * scale;
            draw(&mut s, vec![egui::Event::PointerMoved(handle), pressed(handle, true)]);
            draw(&mut s, vec![egui::Event::PointerMoved(end)]);
            draw(&mut s, vec![pressed(end, false)]);
            let actual = s.layer().unwrap().masks[0].shape.points.clone();
            assert_eq!(actual.len(), baseline.len());
            let factor = 1. + (if axis == 0 { f64::from(delta.x) } else { -f64::from(delta.y) }) / span;
            for (p, q) in baseline.iter().zip(actual) {
                assert_eq!(q[1 - axis], p[1 - axis]);
                assert!((q[axis] - (fixed + (p[axis] - fixed) * factor)).abs() < 0.001);
            }
            s.history(false);
        }
    }

    #[test]
    fn composition_path_tool_can_drag_vertices_across_two_shapes() {
        let mut s = studio();
        let mut doc = s.session.document().clone();
        let base = doc.composition().layers.last().unwrap().clone();
        let layers = [
            ("first", [90., 75.], "rectangle"),
            ("second", [300., 95.], "ellipse"),
        ].map(|(id, position, kind)| {
            let mut layer = base.clone();
            layer.id = id.into();
            layer.name = id.into();
            layer.size = [100., 100.];
            layer.position = position;
            layer.transform = Default::default();
            layer.tracks.clear();
            layer.source = None;
            layer.shape = Some(serde_json::from_value(serde_json::json!({
                "kind":kind,"points":[[0,0],[100,100]]
            })).unwrap());
            layer
        });
        let comp = doc.composition_mut();
        comp.layer_order = layers.iter().map(|layer| layer.id.clone()).collect();
        comp.layers = layers.to_vec();
        if !doc.required_features.iter().any(|f| f == "shape-masks.v1") {
            doc.required_features.push("shape-masks.v1".into());
        }
        s.session = Session::new(doc).unwrap();
        s.select_layer("first");
        s.alpha.tool = alpha::Tool::Points;
        s.zoom = 0.9;
        let ctx = egui::Context::default();
        let snapshot = s.session.snapshot();
        let before = snapshot.document.clone();
        s.texture = Some(ctx.load_texture("two shape paths", egui::ColorImage::filled([4, 4], Color32::WHITE), Default::default()));
        s.shown = Some((snapshot.session_id, snapshot.revision, 0));
        s.preview_composition = Some(before.composition().id.clone());
        let time = std::cell::Cell::new(0.0);
        let draw = |s: &mut Studio, events| {
            time.set(time.get() + 0.04);
            let snapshot = s.session.snapshot();
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(650., 450.))),
                time: Some(time.get()),
                events,
                ..Default::default()
            }, |ui| s.composition_contents(ui, &ctx, &snapshot.document));
            output.textures_delta.clear();
            output
        };
        let _ = draw(&mut s, vec![]);
        let view = s.ux.viewer_rect.unwrap();
        let comp = before.composition();
        let scale = (view.width() / comp.width as f32).min(view.height() / comp.height as f32).min(1.5) * s.zoom;
        let origin = view.center() - egui::vec2(comp.width as f32, comp.height as f32) * scale * 0.5;
        let screen = |p: [f64; 2]| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale;
        let press = |pos, pressed, shift| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers { shift, ..Default::default() },
        };
        let click = |s: &mut Studio, pos, shift| {
            let _ = draw(s, vec![egui::Event::PointerMoved(pos), press(pos, true, shift)]);
            draw(s, vec![press(pos, false, shift)])
        };
        let world_points = |doc: &Document, id| {
            let layer = doc.composition().layers.iter().find(|l| l.id == id).unwrap();
            let matrix = parenting::world(doc, layer, Time { num: 0, den: 1 }).unwrap();
            pen::shape_editor_points(layer.shape.as_ref().unwrap()).unwrap().into_iter()
                .map(|p| parenting::point(matrix, p)).collect::<Vec<_>>()
        };
        let first = world_points(&before, "first");
        let second = world_points(&before, "second");
        let _ = click(&mut s, screen(first[0]), false);
        let drawn = click(&mut s, screen([350., 145.]), true);
        assert!(s.selected_ids().contains("first") && s.selected_ids().contains("second"));
        for vertex in [first[0], second[0]].map(screen) {
            assert!(drawn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(mark) if mark.rect.center().distance(vertex) < 1.
                    && mark.rect.width() == 7. && shape.clip_rect.contains(vertex))));
        }
        let _ = click(&mut s, screen(second[0]), true);
        let p = screen(first[0]);
        let q = p + egui::vec2(20., 15.) * scale;
        let _ = draw(&mut s, vec![egui::Event::PointerMoved(p), press(p, true, false)]);
        let _ = draw(&mut s, vec![egui::Event::PointerMoved(q)]);
        let _ = draw(&mut s, vec![press(q, false, false)]);
        assert_eq!(s.session.revision(), snapshot.revision + 1);
        let after = s.session.snapshot().document;
        for (id, expected) in [("first", first), ("second", second)] {
            for (i, (p, next)) in expected.iter().zip(world_points(&after, id)).enumerate() {
                let delta = if i < 3 { [20., 15.] } else { [0., 0.] };
                assert!((next[0] - p[0] - delta[0]).abs() < 0.001);
                assert!((next[1] - p[1] - delta[1]).abs() < 0.001);
            }
        }
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }


    #[test]
    fn composition_playback_pending_frames_keep_displayed_mograph_cages_and_guides(){
        use aetherflow_headless::document::{Key,Track};
        let (mut doc,source)=aetherflow_headless::starter::default_cube().unwrap();
        doc.composition_mut().width=640;doc.composition_mut().height=360;
        let src=doc.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();
        src.visible=false;src.object_transform.as_mut().unwrap().scale=[0.16;3];
        src.object_transform.as_mut().unwrap().position=[180.,180.,0.];
        let (mut doc,owner)=aetherflow_headless::mograph3d::create(&doc,&source).unwrap();
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),85.);
        l.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(0.),tangents:None},
            Key{time:Time::new(1,1).unwrap(),value:serde_json::json!(110.),tangents:None}]});
        editor::feature(&mut doc,"animated-3d.v1");editor::feature(&mut doc,"linear-tracks.v1");
        let comp_id=doc.composition().id.clone();
        doc.extensions.insert("org.aetherflow.guides".into(),serde_json::json!({(comp_id.clone()):[{"axis":0,"value":320.},{"axis":1,"value":160.}]}));
        doc.validate().unwrap();
        let mut s=studio();s.session=Session::new(doc.clone()).unwrap();s.alpha.item_view=false;s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=false;s.ux.prefs.show_layer_bounds=true;s.pen.safe=true;s.pen.thirds=true;s.authoring.guides.visible=true;
        s.ux.prefs.guide_appearance.safe_color=[231,117,39,204];s.ux.prefs.guide_appearance.thirds_color=[137,222,91];
        let ctx=egui::Context::default();let clock=std::cell::Cell::new(0.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            clock.set(clock.get()+0.05);let snapshot=s.session.snapshot();
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,590.))),
                time:Some(clock.get()),events,..Default::default()},|ui|s.composition_contents(ui,&ctx,&snapshot.document));
            out.textures_delta.clear();out
        };
        fn lines(out:&egui::FullOutput,color:Color32,width:f32)->Vec<[egui::Pos2;2]>{
            fn collect(s:&egui::Shape,color:Color32,width:f32,target:&mut Vec<[egui::Pos2;2]>){match s{
                egui::Shape::LineSegment{points,stroke} if stroke.color==color&&(stroke.width-width).abs()<0.001=>target.push(*points),
                egui::Shape::Vec(shapes)=>for shape in shapes{collect(shape,color,width,target)},_=>{}
            }}
            let mut v=vec![];for s in &out.shapes{collect(&s.shape,color,width,&mut v);}v
        }
        fn safe_labels(out:&egui::FullOutput)->usize{
            fn count(s:&egui::Shape)->usize{match s{egui::Shape::Text(t) if matches!(t.galley.text(),"Action"|"Title")=>1,
                egui::Shape::Vec(v)=>v.iter().map(count).sum(),_=>0}}out.shapes.iter().map(|s|count(&s.shape)).sum()
        }
        fn same_segments(a:Vec<[egui::Pos2;2]>,b:Vec<[egui::Pos2;2]>)->bool{
            // Image response rect and independently calculated canvas can
            // differ by float roundoff on centered fractional coordinates.
            a.iter().all(|p|b.iter().any(|q|p.iter().zip(q).all(|(x,y)|x.distance(*y)<0.01)))
                &&b.iter().all(|p|a.iter().any(|q|p.iter().zip(q).all(|(x,y)|x.distance(*y)<0.01)))
        }
        // The exact route also paints the transform gizmo's own blue
        // lines. Pending is intentionally noninteractive, so compare its
        // cage against the exact cage subset, not interactive adornments.
        fn cage_is_present(held:Vec<[egui::Pos2;2]>,exact:Vec<[egui::Pos2;2]>)->bool{
            !held.is_empty()&&held.iter().all(|p|exact.iter().any(|q|
                p.iter().zip(q).all(|(x,y)|x.distance(*y)<0.1)||
                p.iter().zip(q.iter().rev()).all(|(x,y)|x.distance(*y)<0.1)))
        }

        fn manipulator(out:&egui::FullOutput)->Vec<Vec<egui::Pos2>>{
            use egui::epaint::ColorMode;
            let colors=[Color32::from_rgb(235,62,62),Color32::from_rgb(66,205,105),Color32::from_rgb(76,145,255)];
            fn collect(s:&egui::Shape,c:&[Color32],out:&mut Vec<Vec<egui::Pos2>>){
                match s{
                    egui::Shape::LineSegment{points,stroke} if c.contains(&stroke.color)=>out.push(points.to_vec()),
                    egui::Shape::Path(path) if c.contains(&path.fill)||c.iter().any(|color|path.stroke.color==ColorMode::Solid(*color))=>out.push(path.points.clone()),
                    egui::Shape::Rect(r) if c.contains(&r.fill)=>out.push(vec![r.rect.min,r.rect.max]),
                    egui::Shape::Vec(shapes)=>for shape in shapes{collect(shape,c,out)},_=>{}
                }
            }
            let mut v=vec![];for s in &out.shapes{collect(&s.shape,&colors,&mut v);}v
        }
        fn same_manipulator(a:&[Vec<egui::Pos2>],b:&[Vec<egui::Pos2>])->bool{
            a.len()==b.len()&&a.iter().zip(b).all(|(p,q)|p.len()==q.len()&&p.iter().zip(q).all(|(x,y)|x.distance(*y)<0.1))
        }
        let selected=|out:&egui::FullOutput|lines(out,Color32::LIGHT_BLUE,1.5);
        let bounds=|out:&egui::FullOutput|lines(out,Color32::from_white_alpha(100),1.);
        let grid_color=s.ux.prefs.guide_appearance.thirds_stroke().color;
        let grid=|out:&egui::FullOutput|lines(out,grid_color,1.);
        let guides=|out:&egui::FullOutput|lines(out,Color32::from_rgb(70,210,225),1.);
        let install=|s:&mut Studio,frame:i64|{
            let snap=s.session.snapshot();s.shown=Some((snap.session_id,snap.revision,frame));s.preview_composition=Some(snap.document.composition().id.clone());
            s.texture=Some(ctx.load_texture("actual held preview during native playback",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
        };
        for layout in [true,false] {
            s.set_viewport_layout(layout);s.select_layer(&owner);s.frame=0;s.playing=false;s.cache_intent=preview::CacheIntent::Idle;
            s.toggle_realtime_preview();assert!(s.playing);assert_eq!(s.cache_intent,preview::CacheIntent::Idle);
            install(&mut s,0);let _=draw(&mut s,vec![]);let exact=draw(&mut s,vec![]);
            assert_eq!(safe_labels(&exact),2);assert_eq!(grid(&exact).len(),4);assert_eq!(guides(&exact).len(),2);
            assert!(!selected(&exact).is_empty(),"actual 3D MoGraph selected cage");
            // Render latency: playhead moves while the last committed frame
            // is still displayed, then the next real texture commit arrives.
            s.frame=12;let pending=draw(&mut s,vec![]);
            assert_eq!(safe_labels(&pending),2,"safe guides must not flash on pending playback");
            assert!(same_segments(grid(&pending),grid(&exact)));assert!(same_segments(guides(&pending),guides(&exact)));
            assert!(cage_is_present(selected(&pending),selected(&exact)),"held texture uses its displayed moGraph frame, not future requested time: held={:?} exact={:?} shown={:?} route={:?}",selected(&pending),selected(&exact),s.shown,s.preview_composition);
            install(&mut s,12);let fresh=draw(&mut s,vec![]);
            assert_ne!(selected(&fresh),selected(&exact),"fixture truly animates");
            s.frame=18;let next_pending=draw(&mut s,vec![]);assert!(cage_is_present(selected(&next_pending),selected(&fresh)));
            s.deselect_layers();let pending_deselected=draw(&mut s,vec![]);assert!(!bounds(&pending_deselected).is_empty());
            s.frame=12;let exact_deselected=draw(&mut s,vec![]);assert!(same_segments(bounds(&pending_deselected),bounds(&exact_deselected)));
            // Visibility toggles stay honored while pending, including
            // selected bounds intentionally independent of global cage toggle.
            s.frame=18;s.ux.prefs.show_layer_bounds=false;s.pen.safe=false;s.pen.thirds=false;s.authoring.guides.visible=false;
            let off=draw(&mut s,vec![]);assert!(bounds(&off).is_empty());assert_eq!(safe_labels(&off),0);assert!(grid(&off).is_empty());assert!(guides(&off).is_empty());
            s.select_layer(&owner);assert!(cage_is_present(selected(&draw(&mut s,vec![])),selected(&fresh)));
            s.ux.prefs.show_layer_bounds=true;s.pen.safe=true;s.pen.thirds=true;s.authoring.guides.visible=true;
            // Cold startup has no completed image yet, but static guides and
            // noninteractive selected/deselected cages must still appear.
            s.texture=None;s.shown=None;s.preview_composition=None;let cold=draw(&mut s,vec![]);
            assert_eq!(safe_labels(&cold),2);assert_eq!(grid(&cold).len(),4);assert_eq!(guides(&cold).len(),2);assert!(!selected(&cold).is_empty());
            s.playing=false;s.cache_intent=preview::CacheIntent::Idle;
        }
        // Actual colored Move, Rotate, Scale and Universal geometry, not
        // merely the selected-object bounding cage, must survive the held
        // image. Native clickable handles stay read-only in this path.
        for layout in [true,false]{for mode in 0..4{
            s.set_viewport_layout(layout);s.select_layer(&owner);s.set_gizmo_mode(mode);s.frame=0;s.playing=true;
            install(&mut s,0);let _=draw(&mut s,vec![]);let exact=manipulator(&draw(&mut s,vec![]));
            assert!(!exact.is_empty(),"mode {mode} has genuine colored geometry");
            s.frame=12;let held=manipulator(&draw(&mut s,vec![]));
            assert!(same_manipulator(&held,&exact),"mode {mode} layout {layout} changed held geometry {} vs {}", held.len(),exact.len());
            let at=held[0][held[0].len()/2];let pointer=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            let before=s.session.snapshot();
            let _=draw(&mut s,vec![egui::Event::PointerMoved(at),pointer(at,true)]);
            let end=at+egui::vec2(35.,13.);let _=draw(&mut s,vec![egui::Event::PointerMoved(end)]);
            let _=draw(&mut s,vec![pointer(end,false),egui::Event::PointerGone]);
            assert!(!s.gizmo_active());assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.document(),&before.document);
            install(&mut s,12);let fresh=manipulator(&draw(&mut s,vec![]));assert!(!same_manipulator(&fresh,&exact));
            s.frame=18;assert!(same_manipulator(&manipulator(&draw(&mut s,vec![])),&fresh));
            s.deselect_layers();assert!(manipulator(&draw(&mut s,vec![])).is_empty());
            s.select_layer(&owner);s.texture=None;s.shown=None;s.preview_composition=None;
            assert!(!manipulator(&draw(&mut s,vec![])).is_empty(),"cold mode {mode}");
            s.playing=false;s.cache_intent=preview::CacheIntent::Idle;
        }}
        // Old document revision differs from displayed texture: static guides
        // remain, but never paint/pick new geometry on mismatched old pixels.
        s.frame=0;install(&mut s,0);
        let mut changed=s.session.document().clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().opacity=0.8;
        s.session.apply(s.session.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();
        let before=s.session.snapshot();let stale=draw(&mut s,vec![]);
        assert_eq!(safe_labels(&stale),2);assert_eq!(grid(&stale).len(),4);assert_eq!(guides(&stale).len(),2);assert!(selected(&stale).is_empty());
        let at=s.ux.viewer_rect.unwrap().center()+egui::vec2(37.,31.);let pointer=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let _=draw(&mut s,vec![egui::Event::PointerMoved(at),pointer(true)]);let _=draw(&mut s,vec![pointer(false)]);
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        // Ctrl-0's authored cached mode already uses exact displayed frames.
        // It must keep the same guide/cage painting after this change.
        s.session=Session::new(doc.clone()).unwrap();s.frame=0;install(&mut s,0);s.cache_intent=preview::CacheIntent::RamPlayCached{first:0,last:12};s.playing=true;
        let cached=draw(&mut s,vec![]);assert_eq!(safe_labels(&cached),2);assert_eq!(grid(&cached).len(),4);assert_eq!(guides(&cached).len(),2);
        assert_eq!(s.session.document(),&doc);
    }

    #[test]
    fn composition_area_light_marker_deselection_rotation_extent_and_pending(){
        use aetherflow_headless::scene_lights::{self,Kind};
        let (mut doc,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
        let c=doc.composition_mut();c.width=640;c.height=360;
        let l=c.layers.iter_mut().find(|l|l.id==id).unwrap();
        let transform=l.object_transform.as_mut().unwrap();transform.position=[320.,180.,100.];transform.rotation=[0.,0.,0.];
        let source=l.light.as_mut().unwrap();source.area_width=120.;source.area_height=60.;
        doc.validate().unwrap();
        let mut s=studio();s.session=Session::new(doc.clone()).unwrap();s.alpha.item_view=false;s.authoring.views.enabled=false;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.ux.prefs.show_layer_bounds=true;
        let ctx=egui::Context::default();
        let clock=std::cell::Cell::new(0.);
        let draw=|s:&mut Studio|{
            clock.set(clock.get()+0.05);
            let snap=s.session.snapshot();
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,590.))),time:Some(clock.get()),..Default::default()},
                |ui|s.composition_contents(ui,&ctx,&snap.document));
            out.textures_delta.clear();out
        };
        let install=|s:&mut Studio|{
            let snap=s.session.snapshot();s.shown=Some((snap.session_id,snap.revision,0));s.preview_composition=Some(snap.document.composition().id.clone());
            s.texture=Some(ctx.load_texture("held area light pixels",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
        };
        fn marker(out:&egui::FullOutput,selected:bool)->Vec<[egui::Pos2;2]>{
            let color=if selected{Color32::LIGHT_BLUE}else{Color32::from_rgb(235,195,111)};
            let width=if selected{2.}else{1.35};
            out.shapes.iter().filter_map(|shape|match &shape.shape{
                egui::Shape::LineSegment{points,stroke} if stroke.color==color&&(stroke.width-width).abs()<0.001=>Some(*points),_=>None
            }).collect()
        }
        let eq=|a:&[[egui::Pos2;2]],b:&[[egui::Pos2;2]]|a.len()==b.len() && a.iter().zip(b).all(|(p,q)|p.iter().zip(q).all(|(x,y)|x.distance(*y)<0.01));
        install(&mut s);s.select_layer(&id);let _=draw(&mut s);
        let blue=marker(&draw(&mut s),true);assert_eq!(blue.len(),5);
        s.deselect_layers();let amber=marker(&draw(&mut s),false);assert!(eq(&blue,&amber));
        s.frame=12;assert!(eq(&amber,&marker(&draw(&mut s),false)));s.frame=0;
        s.ux.prefs.show_layer_bounds=false;assert!(marker(&draw(&mut s),false).is_empty());
        s.select_layer(&id);assert!(eq(&blue,&marker(&draw(&mut s),true)));
        s.ux.prefs.show_layer_bounds=true;
        // Real Rotation inspector drafting must replace the committed marker
        // while the ordinary generic transform cage is intentionally skipped.
        let field=egui::Id::new("light rotation draft");
        assert!(s.stage_inspector_object_drag(field,"Rotation",[20.,45.,35.]));
        let raw=egui::RawInput::default();let origin=egui::Pos2::ZERO;
        let body=Rect::from_min_size(origin,egui::vec2(900.,590.));
        let preview=ctx.run_ui(raw,|ui|s.paint_selected_3d_bounds_at(ui.painter(),s.session.document(),origin,1.,body,s.time(),true,Some(&ctx)));
        let target=ctx.run_ui(egui::RawInput::default(),|ui|{
            let layer=s.gizmo_candidate(&s.layer().unwrap(),&ctx);
            four_views::light_marker(&layer,s.time(),|p|aetherflow_headless::scene3d::project_point(s.session.document(),p,s.time()).ok().flatten().map(|q|egui::pos2(q[0] as f32,q[1] as f32))).unwrap().paint(ui.painter(),true);
        });
        assert_eq!(marker(&preview,true).len(),5);assert!(eq(&marker(&preview,true),&marker(&target,true)));
        s.finish_inspector_object_drag(Some(field));
        install(&mut s);let rotated=marker(&draw(&mut s),true);assert!(!eq(&blue,&rotated));
        let mut edited=s.session.document().clone();
        let l=edited.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let source=l.light.as_mut().unwrap();source.area_width=180.;source.area_height=90.;
        s.replace_project(edited);install(&mut s);s.deselect_layers();let resized=marker(&draw(&mut s),false);
        assert_eq!(resized.len(),5);assert!(!eq(&rotated,&resized));
        let mut disk=s.session.document().clone();
        editor::feature(&mut disk,scene_lights::AREA_SHAPES_FEATURE);
        disk.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().area_shape=scene_lights::AreaShape::Disk;
        s.replace_project(disk);install(&mut s);let disk_amber=marker(&draw(&mut s),false);
        assert_eq!(disk_amber.len(),49);
        s.select_layer(&id);let disk_blue=marker(&draw(&mut s),true);assert!(eq(&disk_amber,&disk_blue));
        s.deselect_layers();
        let mut hidden=s.session.document().clone();hidden.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;
        s.replace_project(hidden);install(&mut s);assert!(marker(&draw(&mut s),false).is_empty());
    }

    #[test]
    fn composition_light_first_click_visible_outline_picks_exact_pending_and_cold_without_drag(){
        use aetherflow_headless::scene_lights::{self,Kind,AreaShape};
        use aetherflow_headless::document::{Key,Track};
        let (mut doc,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
        let c=doc.composition_mut();c.width=640;c.height=360;
        let l=c.layers.iter_mut().find(|l|l.id==id).unwrap();
        let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,180.,100.];tr.rotation=[0.;3];
        let source=l.light.as_mut().unwrap();source.area_width=220.;source.area_height=160.;
        l.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(320.),tangents:None},
            Key{time:Time::new(1,1).unwrap(),value:serde_json::json!(440.),tangents:None}]});
        editor::feature(&mut doc,"animated-3d.v1");editor::feature(&mut doc,"linear-tracks.v1");
        doc.validate().unwrap();
        let mut s=studio();s.session=Session::new(doc.clone()).unwrap();s.alpha.item_view=false;s.authoring.views.enabled=false;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.ux.prefs.show_layer_bounds=true;s.deselect_layers();
        let ctx=egui::Context::default();let tick=std::cell::Cell::new(0.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            tick.set(tick.get()+0.15);let snap=s.session.snapshot();
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,590.))),
                time:Some(tick.get()),events,..Default::default()},|ui|s.composition_contents(ui,&ctx,&snap.document));
            out.textures_delta.clear();out
        };
        let click=|s:&mut Studio,p:egui::Pos2|{
            let pressed=|down|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:down,modifiers:egui::Modifiers::NONE};
            let _=draw(s,vec![egui::Event::PointerMoved(p),pressed(true)]);
            let _=draw(s,vec![pressed(false)]);
            // Distinct physical clicks, not egui double-click state.
            for _ in 0..3{let _=draw(s,vec![]);}
        };
        fn amber(out:&egui::FullOutput)->Vec<[egui::Pos2;2]>{
            out.shapes.iter().filter_map(|shape|match &shape.shape{
                egui::Shape::LineSegment{points,stroke} if stroke.color==Color32::from_rgb(235,195,111)&&(stroke.width-1.35).abs()<0.001=>Some(*points),_=>None
            }).collect()
        }
        let install=|s:&mut Studio,frame:i64|{
            let snap=s.session.snapshot();s.shown=Some((snap.session_id,snap.revision,frame));s.preview_composition=Some(snap.document.composition().id.clone());
            s.texture=Some(ctx.load_texture("actual visible light outline",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
        };
        install(&mut s,0);let _=draw(&mut s,vec![]);let contour=amber(&draw(&mut s,vec![]));assert_eq!(contour.len(),5);
        let mid=|pair:[egui::Pos2;2]|pair[0]+(pair[1]-pair[0])*0.5;
        let edge=mid(contour[0]);let interior=contour[0][0]+(contour[2][0]-contour[0][0])*0.25;
        let before=s.session.snapshot();click(&mut s,edge);
        assert_eq!(s.selected,id,"first visible rectangle edge click selects emitter, not blue artwork beneath");
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        assert!(s.drag_origin.is_none()&&s.drag.is_none()&&!s.gizmo_active());
        s.deselect_layers();click(&mut s,interior);assert_eq!(s.selected,"solid-blue","empty wide emitter area cannot steal artwork");
        s.deselect_layers();s.ux.prefs.show_layer_bounds=false;click(&mut s,edge);assert_eq!(s.selected,"solid-blue");
        s.ux.prefs.show_layer_bounds=true;s.deselect_layers();s.frame=12;s.playing=true;
        let held=amber(&draw(&mut s,vec![]));assert_eq!(held,contour);
        click(&mut s,edge);assert_eq!(s.selected,id,"held same-revision frame marker is selectable without waiting");assert!(!s.playing);
        assert!(s.drag_origin.is_none()&&s.drag.is_none());assert_eq!(s.session.revision(),before.revision);
        s.deselect_layers();install(&mut s,12);let fresh=amber(&draw(&mut s,vec![]));assert_ne!(fresh,contour);
        let mut changed=s.session.document().clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().opacity=0.8;
        s.session.apply(s.session.revision(),&[Command::ReplaceDocument{document:changed}]).unwrap();
        let stale_revision=s.session.revision();click(&mut s,mid(fresh[0]));
        assert!(s.selected.is_empty(),"an old document texture must not acquire a current marker click");
        assert_eq!(s.session.revision(),stale_revision);
        s.texture=None;s.shown=None;s.preview_composition=None;
        let cold=amber(&draw(&mut s,vec![]));assert_eq!(cold.len(),5);
        click(&mut s,mid(cold[0]));assert_eq!(s.selected,id,"cold visible marker selects first click");
        assert_eq!(s.session.revision(),stale_revision);
        // Disk outline uses the same screen stroke picking; zoom changes
        // neither tolerance nor the ability to select distant perimeter.
        let mut disk=s.session.document().clone();editor::feature(&mut disk,scene_lights::AREA_SHAPES_FEATURE);
        disk.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().area_shape=AreaShape::Disk;
        s.replace_project(disk);install(&mut s,12);s.deselect_layers();s.zoom=0.8;
        let disk=amber(&draw(&mut s,vec![]));assert_eq!(disk.len(),49);
        click(&mut s,mid(disk[10])+egui::vec2(3.,0.));assert_eq!(s.selected,id);
    }

    #[test]
    fn composition_solo_bounds_and_selected_gizmo_match_render_scope() {
        use aetherflow_headless::{primitives, scene3d};
        let mut doc = editor::blank();
        {
            let c=doc.composition_mut();
            c.width=640;c.height=480;c.layers.clear();c.layer_order.clear();
        }
        let (doc, left)=primitives::add(&doc,"cube").unwrap();
        let (mut doc, right)=primitives::add(&doc,"cube").unwrap();
        for (id,x) in [(&left,180.),(&right,460.)] {
            let object=doc.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
            object.position=[x,240.,0.];object.scale=[0.3;3];
        }
        let mut studio=studio();
        studio.session=Session::new(doc.clone()).unwrap();
        studio.deselect_layers();
        studio.ux.prefs.show_layer_bounds=true;
        let time=studio.time();
        let ctx=egui::Context::default();
        let origin=egui::pos2(0.,0.);
        let draw=|studio:&Studio,doc:&Document|{
            let mut out=ctx.run_ui(egui::RawInput::default(),|ui|studio.paint_layer_bounds(ui.painter(),doc,origin,1.));
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s|match s.shape {
                egui::Shape::LineSegment{points,stroke} if stroke.color==Color32::from_white_alpha(100)=>Some(points),
                _=>None
            }).collect::<Vec<_>>()
        };
        let both=draw(&studio,&doc);
        assert!(!both.is_empty());
        let mut solo=doc.clone();
        solo.composition_mut().layers.iter_mut().find(|l|l.id==left).unwrap().solo=true;
        let mut hidden=doc.clone();
        hidden.composition_mut().layers.iter_mut().find(|l|l.id==right).unwrap().visible=false;
        let visible=draw(&studio,&solo);
        assert!(!visible.is_empty() && visible.len()<both.len());
        assert_eq!(visible,draw(&studio,&hidden),"Solo must paint exactly the same cages as hiding non-solo artwork");
        assert_eq!(both,draw(&studio,&doc),"Disabling Solo must restore all enabled bounds");
        let right_layer=solo.composition().layers.iter().find(|l|l.id==right).unwrap();
        let (_,_,pivot)=scene3d::selection_geometry(&solo,right_layer,time).unwrap();
        let point=scene3d::project_point(&solo,pivot,time).unwrap().unwrap();
        assert!(studio.hit_layer(&doc,right_layer,point));
        assert!(!studio.hit_layer(&solo,right_layer,point),"Non-solo object must not intercept canvas clicks");
        // Admit the saved solo state through the ordinary command rather than
        // constructing an unsupported feature-bearing Session.
        studio.select_layer(&right);
        studio.apply(vec![Command::Solo{layer:left.clone(),value:true}]);
        let before=studio.session.snapshot();
        assert!(before.document.composition().layers.iter().any(|l|l.id==left && l.solo));
        studio.set_gizmo_mode(0);
        let mut output=ctx.run_ui(egui::RawInput::default(),|ui|{
            assert!(!studio.projected_gizmo(ui,&ctx,&before.document,origin,1.,ui.max_rect(),0,&|p|
                scene3d::project_point(&before.document,p,time).ok().flatten().map(|q|egui::pos2(q[0]as f32,q[1]as f32))));
        });
        output.textures_delta.clear();
        assert!(!output.shapes.iter().any(|s|matches!(s.shape,egui::Shape::LineSegment{..})),"Selected hidden object must not paint a gizmo");
        assert_eq!(studio.session.snapshot().document,before.document);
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
        studio.ux.prefs.show_layer_bounds = false;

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
                matches!(&shape.shape, egui::Shape::LineSegment { points, .. }
                    if points.contains(&(origin + egui::vec2(off_frame as f32, 12.))))
            })
        };
        assert!(!has_off_frame_outline(draw(&studio)));
        studio.ux.prefs.show_layer_bounds = true;
        assert!(has_off_frame_outline(draw(&studio)));
    }

    #[test]
    fn actual_viewers_share_single_clock_row_and_full_width_ruler() {
        for width in [305., 900.] {
            for kind in ["Composition", "Image", "Node"] {
                let mut s = studio();
                // The Image entry can inspect a composition as a source without disk media.
                s.project_selection = s.session.snapshot().document.composition().id.clone();
                let ctx = egui::Context::default();
                let mut output = None;
                for _ in 0..2 {
                    let mut frame = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 440.))),
                        ..Default::default()
                    }, |ui| match kind {
                        "Composition" => s.composition_viewer_controls(ui),
                        "Image" => s.item_viewer(ui, &ctx),
                        _ => s.node_canvas_viewer(ui),
                    });
                    frame.textures_delta.clear();
                    output = Some(frame.shapes);
                }
                let shapes = output.unwrap();
                let ruler = shapes.iter().find_map(|p| match &p.shape {
                    egui::Shape::Rect(r) if r.fill == Color32::from_rgb(20, 23, 29) => Some(r.rect),
                    _ => None,
                }).unwrap_or_else(|| panic!("{kind} ruler missing at width {width}"));
                assert!(ruler.width() >= width - 15. && ruler.top() >= 410., "{kind} {ruler:?}");
                let clock = shapes.iter().find_map(|p| match &p.shape {
                    egui::Shape::Text(t) if t.galley.text() == "00:00:00:00" => Some(t.pos),
                    _ => None,
                }).expect("fixed clock row");
                let bare_frame = shapes.iter().find_map(|p| match &p.shape {
                    egui::Shape::Text(t) if t.galley.text() == "0" && t.pos.y > 380. => Some(t.pos),
                    _ => None,
                }).expect("bare frame number on viewer row");
                assert!((clock.y - bare_frame.y).abs() < 3.);
                assert!(clock.y < ruler.top());
                assert!(shapes.iter().any(|p| p.clip_rect.left() >= width - 155.
                    && p.clip_rect.right() >= width - 8. && p.clip_rect.bottom() <= ruler.top() + 2.),
                    "{kind} right-anchored transport missing");
            }
        }
    }

    #[test]
    fn rendered_source_link_opens_exact_composition_and_refuses_wrong_project() {
        use aetherflow_headless::provenance;
        let mut s=studio();
        let initial=s.session.snapshot();
        s.session.saved(&initial);
        let root=std::env::temp_dir().join(format!("afs-source-link-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let original_path=root.join("Origin.afp");
        let mut doc=editor::new_project();
        let active=doc.composition().id.clone();
        let mut other=doc.composition().clone();
        other.id="rendered-comp".into();
        other.name="Rendered composition".into();
        other.layers.clear();
        other.layer_order.clear();
        doc.compositions.push(other);
        editor::feature(&mut doc,"composition-instances.v1");
        // Save with another composition active, then render the linked comp.
        let mut target=storage::SaveTarget::new(original_path.clone()).unwrap();
        target.save(&doc,storage::Fault::None).unwrap();
        assert_eq!(doc.composition().id,active);
        let mut rendered=doc.clone();
        rendered.active_composition=Some("rendered-comp".into());
        provenance::attach(&mut rendered,&original_path,true);
        let origin=provenance::get(&rendered).unwrap();
        let wrong=root.join("Wrong.afp");
        storage::SaveTarget::new(wrong.clone()).unwrap().save(&editor::new_project(),storage::Fault::None).unwrap();
        s.action(Action::OpenOrigin(wrong,origin.clone(),false),&egui::Context::default());
        assert_eq!(s.session.snapshot().session_id,initial.session_id);
        s.action(Action::OpenOrigin(original_path.clone(),origin,false),&egui::Context::default());
        assert_eq!(s.session.snapshot().document.composition().id,"rendered-comp");
        assert_eq!(storage::open(&original_path).unwrap().composition().id,active);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_canvas_defaults_to_hd_without_resizing_existing_work() {
        let mut s = studio();
        let initial = s.session.snapshot().document.composition().clone();
        s.open_composition_dialog(false);
        assert_eq!([s.settings.as_ref().unwrap().width, s.settings.as_ref().unwrap().height], [initial.width, initial.height]);
        s.new_composition();
        let doc = s.session.snapshot().document;
        assert_eq!([doc.composition().width, doc.composition().height], [1920, 1080]);
        let retained = doc.compositions.iter().find(|c| c.id == initial.id).unwrap();
        assert_eq!([retained.width, retained.height], [initial.width, initial.height]);
        let new = editor::new_project();
        assert_eq!([new.composition().width, new.composition().height], [1920, 1080]);
        let book = aetherflow_headless::workflows::read(&new).unwrap();
        assert_eq!([book.workflows[0].width, book.workflows[0].height], [1920, 1080]);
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
    fn quit_is_app_only_even_with_timeline_focus_and_modal_blockers_are_actionable(){
        let mut s=studio();s.show_splash=false;s.sync_comp_tabs();
        s.ux.selected_panel="Timeline".into();
        let before=s.session.snapshot();
        let tabs=s.ux.open_comps.clone();
        let ctx=egui::Context::default();
        let run=|s:&mut Studio,id:&str|{
            let mut output=ctx.run_ui(egui::RawInput{focused:true,..Default::default()},|_|s.dispatch(id,&ctx));
            output.textures_delta.clear();
            output.viewport_output.values().any(|v|v.commands.iter().any(|c|matches!(c,egui::ViewportCommand::Close)))
        };
        assert!(run(&mut s,"close"),"native Cmd+Q requests app/window close");
        assert_eq!(s.ux.open_comps,tabs);
        assert!(!s.composition_tab_suspended());
        assert!(s.session.current(&before),"request never discards edits; OS close handler owns save confirmation");
        // Modal must block quit specifically, not disappear or close a tab.
        s.open_settings();
        assert!(s.settings.is_some());
        assert!(!run(&mut s,"close"));
        assert!(s.status.contains("Finish or cancel the open dialog"));
        assert!(s.settings.is_some());assert_eq!(s.ux.open_comps,tabs);
        s.settings=None;
        s.authoring.live_layer=Some(s.selected.clone());
        assert!(!run(&mut s,"close"));
        assert!(s.status.contains("Finish or cancel the active text"));
        assert!(s.authoring.live_layer.is_some());assert_eq!(s.ux.open_comps,tabs);
        s.authoring.live_layer=None;
        // The distinct close-window action is still contextual Cmd+W.
        assert!(!run(&mut s,"close_window"));
        assert!(s.composition_tab_suspended());
        assert!(s.ux.open_comps.is_empty());
        assert!(s.session.current(&before));
    }
    #[test]
    fn cmd_w_native_route_uses_selected_timeline_not_hover_and_protects_text_modal_focus(){
        let mut s=studio();
        s.sync_comp_tabs();
        let before=s.session.snapshot();
        assert!(s.session.saved(&before));
        let ctx=egui::Context::default();
        let mut text=String::new();
        let mut run=|s:&mut Studio,focused:bool,edit:bool,focus_text:bool,invoke:bool|{
            let mut output=ctx.run_ui(egui::RawInput{
                focused,
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(500.,300.))),
                ..Default::default()
            },|ui|{
                if edit {
                    let response=ui.text_edit_singleline(&mut text);
                    if focus_text{response.request_focus();}
                }
                if invoke{s.dispatch("close_window",&ctx);}
            });
            output.textures_delta.clear();
            output
        };
        let close_sent=|o:&egui::FullOutput|o.viewport_output.get(&egui::ViewportId::ROOT)
            .is_some_and(|v|v.commands.iter().any(|c|matches!(c,egui::ViewportCommand::Close)));
        s.ux.selected_panel="Timeline".into();
        s.ux.hover_panel="Project".into(); // mouse movement is not focus
        s.ux.preferences_open=true;
        assert!(!close_sent(&run(&mut s,true,false,false,true)));
        assert!(!s.composition_tab_suspended());
        s.ux.preferences_open=false;
        assert!(!close_sent(&run(&mut s,false,false,false,true)));
        assert!(!s.composition_tab_suspended());
        let _=run(&mut s,true,true,true,false);
        assert!(!close_sent(&run(&mut s,true,true,false,true)));
        assert!(!s.composition_tab_suspended());
        // Blur text; a live in-composition text edit must also retain its own
        // keyboard context rather than closing the underlying tab.
        ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});
        s.authoring.live_layer=s.session.document().composition().layer_order.last().cloned();
        assert!(!close_sent(&run(&mut s,true,false,false,true)));
        assert!(!s.composition_tab_suspended());
        s.authoring.live_layer=None;
        assert!(!close_sent(&run(&mut s,true,false,false,true)));
        assert!(s.composition_tab_suspended()&&s.ux.open_comps.is_empty());
        assert!(s.session.current(&before)&&!s.session.dirty()&&!s.session.can_undo());
        assert!(!close_sent(&run(&mut s,true,false,false,true)),"Empty Timeline Cmd+W must not close the project");
        s.ux.selected_panel="Project".into();
        s.ux.hover_panel="Timeline".into();
        assert!(close_sent(&run(&mut s,true,false,false,true)),"Other focused panels retain the project/window close command");
        assert!(s.session.current(&before)&&!s.session.dirty());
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
    fn composition_settings_native_dispatch_shows_invalid_draft_blocker_without_losing_work(){
        let mut s=studio();s.show_splash=false;
        let ctx=egui::Context::default();
        let before=s.session.snapshot();
        s.size=[-1.,140.];
        // This is the native Cmd+K menu's exact action ID. The invalid
        // Inspector transaction failed, but now settings opens with a
        // recoverable explanation instead of silently returning.
        s.dispatch("settings",&ctx);
        assert!(s.settings.as_ref().unwrap().inspector_blocker.is_some());
        assert_eq!(s.size,[-1.,140.]);
        assert!(s.session.current(&before));
        let mut draft=s.settings.take().unwrap();
        assert!(s.commit_composition_dialog(&draft).is_err());
        assert!(s.session.current(&before));
        s.settings=Some(draft);
        let mut first=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(940.,720.))),
            ..Default::default()
        },|_|s.settings_ui(&ctx));
        first.textures_delta.clear();
        let mut output=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(940.,720.))),
            ..Default::default()
        },|_|s.settings_ui(&ctx));
        output.textures_delta.clear();
        fn collect(shape:&egui::Shape,labels:&mut Vec<String>){
            match shape{
                egui::Shape::Text(t)=>labels.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v)=>for shape in v{collect(shape,labels);},
                _=>()
            }
        }
        let mut labels=vec![];
        for shape in &output.shapes{collect(&shape.shape,&mut labels);}
        let text=labels.join(" ");
        assert!(text.contains("Composition Settings") && text.contains("blocking changes")
            && text.contains("Discard Inspector draft and continue"),"settled modal visible labels: {text}");
        assert!(s.session.current(&before));
        // Cancelling retains the invalid field draft and committed revision.
        s.settings=None;
        assert_eq!(s.size,[-1.,140.]);
        s.open_settings();
        draft=s.settings.take().unwrap();
        assert!(draft.inspector_blocker.is_some());
        // The dialog's explicit discard path restores committed fields only.
        s.discard_blocking_settings_inspector_draft(&mut draft);
        assert!(draft.inspector_blocker.is_none());
        assert_eq!(s.size,s.layer().unwrap().size);
        assert!(s.session.current(&before));
        draft.name="Settings after resolving Inspector".into();
        s.commit_composition_dialog(&draft).unwrap();
        assert_eq!(s.session.document().composition().name,"Settings after resolving Inspector");
        assert_eq!(s.session.revision(),before.revision+1);
    }
    #[test]
    fn combined_engine_dialog_keeps_manual_mute_while_restoring_optics(){
        use aetherflow_headless::{scene_render_settings::{self as rs,Engine},workflows as wf};
        let mut s=studio();
        let mut d=s.session.snapshot().document;
        let mut w=wf::new_workflow("combined-mute-ui","Combined Engine Mute");
        let mut effect=wf::new_node(&w,"effect:invert");effect.muted=true;let id=effect.id.clone();w.nodes.push(effect);
        let book=wf::Book{version:1,workflows:vec![w]};wf::store(&mut d,&book).unwrap();
        s.replace_project(d);
        s.open_settings();let mut authored=s.settings.take().unwrap();
        authored.render_engine.final_render.geometry_ao=true;authored.render_engine.final_render.lens.radius=8;
        s.commit_composition_dialog(&authored).unwrap();
        let advanced=s.session.snapshot().document;
        assert!(rs::effective(&advanced).geometry_ao);
        s.open_settings();let mut fast=s.settings.take().unwrap();fast.render_engine.engine=Engine::FastRaster;
        s.commit_composition_dialog(&fast).unwrap();
        let switched=s.session.snapshot().document;
        assert!(!rs::effective(&switched).geometry_ao);assert_eq!(wf::read(&switched).unwrap(),book);
        let reopened=aetherflow_headless::storage::parse_project(&switched.serialize().unwrap()).unwrap();
        s.replace_project(reopened);
        assert!(wf::read(s.session.document()).unwrap().workflows[0].nodes.iter().find(|n|n.id==id).unwrap().muted);
        s.open_settings();let mut back=s.settings.take().unwrap();back.render_engine.engine=Engine::Advanced3d;
        s.commit_composition_dialog(&back).unwrap();
        let restored=s.session.document();
        assert_eq!(restored.composition().render_engine,advanced.composition().render_engine);
        assert!(rs::effective(restored).geometry_ao);assert_eq!(wf::read(restored).unwrap(),book);
    }
    #[test]
    fn camera_properties_depth_of_field_pointer_reveal_and_preserve_values(){
        use aetherflow_headless::{scene3d,scene_render_settings::{self as rs,Engine}};
        let mut s=studio();
        let (d,camera)=scene3d::create_camera(&editor::blank()).unwrap();
        s.replace_project(d);s.selected=camera.clone();s.sync_fields();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,1200.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|s.object_controls(ui));
        });
        fn has(s:&egui::Shape,q:&str)->bool{match s{egui::Shape::Text(t)=>t.galley.text().contains(q),egui::Shape::Vec(v)=>v.iter().any(|s|has(s,q)),_=>false}}
        let clicked=|s:&mut Studio|{
            let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("camera-dof-toggle-test"))).unwrap().center();
            let evt=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            draw(s,vec![egui::Event::PointerMoved(pos),evt(true)]);draw(s,vec![evt(false)]);draw(s,vec![])
        };
        let first=draw(&mut s,vec![]);assert!(!first.shapes.iter().any(|v|has(&v.shape,"Aperture radius / Blur")));
        let enabled=clicked(&mut s);assert!(enabled.shapes.iter().any(|v|has(&v.shape,"Aperture radius / Blur")));
        assert!(enabled.shapes.iter().any(|v|has(&v.shape,"Focus distance")));
        let authored=s.session.document().composition().layers.iter().find(|l|l.id==camera).unwrap().camera.as_ref().unwrap().depth_of_field.unwrap();
        assert!(authored.enabled);assert!(authored.aperture_radius>0.);
        let hidden=clicked(&mut s);assert!(!hidden.shapes.iter().any(|v|has(&v.shape,"Aperture radius / Blur")));
        let off=s.session.document().composition().layers.iter().find(|l|l.id==camera).unwrap().camera.as_ref().unwrap().depth_of_field.unwrap();
        assert!(!off.enabled);assert_eq!(off.aperture_radius,authored.aperture_radius);assert_eq!(off.focus_distance,authored.focus_distance);
        clicked(&mut s);let before=s.session.snapshot().document;
        let mut fast=before.clone();editor::feature(&mut fast,"render-engine-properties.v1");editor::feature(&mut fast,rs::ENGINE_FEATURE);fast.composition_mut().render_engine.engine=Engine::FastRaster;
        s.replace_project(fast.clone());s.selected=camera.clone();s.sync_fields();
        let render=draw(&mut s,vec![]);assert!(render.shapes.iter().any(|v|has(&v.shape,"inactive in Fast Raster")));
        let _=clicked(&mut s);assert_eq!(s.session.document(),&fast);
    }
    #[test]
    fn camera_depth_of_field_method_real_dropdown_pointer_undo(){
        use aetherflow_headless::{scene3d,scene_render_settings::{self as rs,Engine,DepthOfFieldMethod}};
        let mut s=studio();let (mut d,camera)=scene3d::create_camera(&editor::blank()).unwrap();
        editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,rs::ENGINE_FEATURE);
        d.composition_mut().render_engine.engine=Engine::FastRaster;
        d.composition_mut().render_engine.final_render.lens.radius=20;
        s.replace_project(d);s.selected=camera.clone();s.sync_fields();
        let before=s.session.snapshot();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,1200.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|s.object_controls(ui));
        });
        let click=|s:&mut Studio,pos:egui::Pos2|{
            let evt=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            draw(s,vec![egui::Event::PointerMoved(pos),evt(true)]);draw(s,vec![evt(false)]);draw(s,vec![])
        };
        draw(&mut s,vec![]);
        let combo=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("camera-dof-method-test"))).unwrap().center();
        click(&mut s,combo);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("camera-dof-method-option","Hardware Depth Blur")))).unwrap().center();
        let frame=click(&mut s,option);
        let current=s.session.snapshot();assert_eq!(current.revision,before.revision+1);
        let lens=current.document.composition().layers.iter().find(|l|l.id==camera).unwrap().camera.as_ref().unwrap().depth_of_field.unwrap();
        assert_eq!(lens.method,DepthOfFieldMethod::HardwareDepthBlur);assert!(lens.enabled);assert_eq!(lens.aperture_radius,20.);
        fn has(s:&egui::Shape,q:&str)->bool{match s{egui::Shape::Text(t)=>t.galley.text().contains(q),egui::Shape::Vec(v)=>v.iter().any(|s|has(s,q)),_=>false}}
        assert!(frame.shapes.iter().any(|v|has(&v.shape,"Approximate GPU depth-map blur")));
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
        s.session.redo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&current.document);
    }
    #[test]
    fn engine_dialog_commit_history_reopen_restores_authored_passes(){
        use aetherflow_headless::scene_render_settings::Engine;
        let mut s=studio();
        s.open_settings();let mut authored=s.settings.take().unwrap();
        authored.render_engine.final_render.diffuse_bounce=true;authored.render_engine.preview.lens.radius=8;
        s.commit_composition_dialog(&authored).unwrap();
        let advanced=s.session.snapshot().document;
        s.open_settings();let mut fast=s.settings.take().unwrap();fast.render_engine.engine=Engine::FastRaster;
        s.commit_composition_dialog(&fast).unwrap();let switched=s.session.snapshot().document;
        assert_eq!(switched.composition().render_engine.engine,Engine::FastRaster);
        assert_eq!(switched.composition().render_engine.final_render,advanced.composition().render_engine.final_render);
        assert_eq!(switched.composition().render_engine.preview,advanced.composition().render_engine.preview);
        assert_eq!(aetherflow_headless::storage::parse_project(&switched.serialize().unwrap()).unwrap(),switched);
        s.history(false);assert_eq!(s.session.snapshot().document,advanced);
        s.history(true);assert_eq!(s.session.snapshot().document,switched);
        s.open_settings();let mut back=s.settings.take().unwrap();back.render_engine.engine=Engine::Advanced3d;
        s.commit_composition_dialog(&back).unwrap();assert_eq!(s.session.document().composition().render_engine,advanced.composition().render_engine);
    }
    #[test]
    fn composition_settings_hd_to_uhd_preserves_native_camera_and_undo(){
        let mut s=studio();
        let mut d=s.session.snapshot().document;
        d.composition_mut().width=1920;d.composition_mut().height=1080;
        let (mut d,id)=aetherflow_headless::scene3d::create_camera(&d).unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().camera.as_mut().unwrap().projection_offset=[34.,-19.];
        s.replace_project(d);
        let before=s.session.snapshot().document;
        s.open_settings();let mut draft=s.settings.take().unwrap();draft.width=3840;draft.height=2160;
        s.commit_composition_dialog(&draft).unwrap();
        let after=s.session.snapshot().document;
        let old=before.composition().layers.iter().find(|l|l.id==id).unwrap();
        let new=after.composition().layers.iter().find(|l|l.id==id).unwrap();
        assert_eq!(old.object_transform,new.object_transform);
        assert_eq!(new.camera.as_ref().unwrap().zoom,old.camera.as_ref().unwrap().zoom*2.);
        assert_eq!(new.camera.as_ref().unwrap().projection_offset,[68.,-38.]);
        let point=[1100.,440.,0.];let t=Time::new(0,1).unwrap();
        let a=aetherflow_headless::scene3d::project_point(&before,point,t).unwrap().unwrap();
        let b=aetherflow_headless::scene3d::project_point(&after,point,t).unwrap().unwrap();
        assert!((a[0]*2.-b[0]).abs()<1e-8&&(a[1]*2.-b[1]).abs()<1e-8);
        assert_eq!(aetherflow_headless::storage::parse_project(&after.serialize().unwrap()).unwrap(),after);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
        s.history(true);assert_eq!(s.session.snapshot().document,after);
    }
    #[test]
    fn optics_pass_dialog_commit_history_and_reopen(){
        let mut s=studio();
        let original=s.session.snapshot().document;
        s.open_settings();
        let mut draft=s.settings.take().unwrap();
        draft.render_engine.final_render.lens=aetherflow_headless::scene_render_settings::Lens{radius:12,focus_distance:220,samples:8};
        draft.render_engine.final_render.diffuse_bounce=true;
        draft.render_engine.final_render.diffuse_bounce_depth=3;
        draft.render_engine.preview.diffuse_bounce_depth=2;
        draft.render_engine.preview.lens.radius=0;
        draft.render_engine.preview.diffuse_bounce=false;
        s.commit_composition_dialog(&draft).unwrap();
        let edited=s.session.snapshot().document;
        assert_eq!(edited.composition().render_engine,draft.render_engine);
        assert_eq!(aetherflow_headless::storage::parse_project(&edited.serialize().unwrap()).unwrap(),edited);
        s.history(false);
        assert_eq!(s.session.snapshot().document,original);
        s.history(true);
        assert_eq!(s.session.snapshot().document,edited);
    }
    #[test]
    fn composition_settings_expansion_stays_bounded_and_reopen_resets_sections(){
        let mut s=studio();s.show_splash=false;
        let ctx=egui::Context::default();
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,420.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(screen),events,..Default::default()
            },|_|s.settings_ui(&ctx));
            out.textures_delta.clear();
            let modal=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("composition-settings-modal-test"))).unwrap();
            let body=ctx.data(|d|d.get_temp::<(Rect,egui::Vec2,f32)>(egui::Id::new("composition-settings-body-test"))).unwrap();
            let footer=ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new("composition-settings-footer-test"))).unwrap();
            (modal,body,footer)
        };
        s.open_settings();
        s.settings.as_mut().unwrap().advanced=true;
        draw(&mut s,vec![]);
        let (modal,(body,_,offset),footer)=draw(&mut s,vec![]);
        assert!(screen.expand(1.).contains_rect(modal),"{modal:?}");
        assert!(footer.y+30.<=screen.bottom(),"{footer:?}");
        assert_eq!(offset,0.);
        assert_eq!(s.settings.as_ref().unwrap().render_sections,[false;7]);
        let first=ctx.data(|d|d.get_temp::<(egui::Pos2,bool)>(
            egui::Id::new(("plume-header","Renderer / Quality",false)))).unwrap();
        assert!(body.contains(first.0) && !first.1);
        let click=|pressed|egui::Event::PointerButton{pos:first.0,
            button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut s,vec![egui::Event::PointerMoved(first.0),click(true)]);
        draw(&mut s,vec![click(false)]);
        assert!(s.settings.as_ref().unwrap().render_sections[0]);
        s.settings.as_mut().unwrap().render_sections=[true;7];
        s.settings.as_mut().unwrap().motion_section=true;
        draw(&mut s,vec![]);
        let (expanded,(expanded_body,content,_),footer)=draw(&mut s,vec![]);
        assert!((expanded.height()-modal.height()).abs()<=2.,"{modal:?} vs {expanded:?}");
        assert!(content.y>expanded_body.height()*2.);
        assert!(footer.y+30.<=screen.bottom());
        let old=s.session.snapshot();
        s.settings.as_mut().unwrap().name="".into();
        let draft=s.settings.take().unwrap();
        let err=s.commit_composition_dialog(&draft).unwrap_err().to_string();
        s.settings=Some(draft);
        s.settings.as_mut().unwrap().error=err.clone();
        s.status="Unrelated viewport update".into();
        draw(&mut s,vec![]);
        let (_,_,footer)=draw(&mut s,vec![]);
        assert!(footer.y+30.<=screen.bottom());
        assert_eq!(s.settings.as_ref().unwrap().error,err);
        assert!(s.session.current(&old));
        // Cancel/reopen resets all local panel state and scroll, not values
        // in the real project or the independent Project Properties panel.
        s.settings=None;s.open_settings();
        s.settings.as_mut().unwrap().advanced=true;
        draw(&mut s,vec![]);
        let (reopen,(_,_,offset),footer)=draw(&mut s,vec![]);
        assert_eq!(s.settings.as_ref().unwrap().render_sections,[false;7]);
        assert!(!s.settings.as_ref().unwrap().motion_section);
        assert_eq!(offset,0.);
        assert!((reopen.height()-modal.height()).abs()<=2.);
        assert!(footer.y+30.<=screen.bottom());
        assert!(s.session.current(&old));
    }
    #[test]
    fn composition_settings_viewer_background_persists_without_changing_reference_alpha_or_toggle_undo(){
        let mut s=studio();
        let mut doc=Document::parse(include_bytes!("../../examples/two-solids.json")).unwrap();
        let id=doc.composition().id.clone();
        // Actual uncovered alpha in the source fixture.
        doc.composition_mut().layers[0].visible=false;
        s.session=Session::new(doc.clone()).unwrap();
        s.selected=doc.composition().layer_order[0].clone();s.sync_fields();
        let time=Time::new(0,1).unwrap();
        let rendered=render::at_time(&doc,time).unwrap();
        assert!(rendered.pixels.iter().any(|p|p[3]==0.));
        s.open_settings();let mut draft=s.settings.take().unwrap();
        assert!(draft.viewer_background.is_none());
        draft.viewer_background=Some([37,85,140]);
        s.commit_composition_dialog(&draft).unwrap();
        let changed=s.session.snapshot();
        assert_eq!(project_properties::background(&changed.document),Some([37,85,140]));
        let reopened=Document::parse(&serde_json::to_vec(&changed.document).unwrap()).unwrap();
        assert_eq!(project_properties::background_for(&reopened,&id),Some([37,85,140]));
        assert_eq!(render::at_time(&reopened,time).unwrap().pixels,rendered.pixels);
        // Toggle is strictly transient view state, not a document operation.
        s.viewer_checker=Some(true);s.viewer_checker=Some(false);
        assert!(s.session.current(&changed));
        s.open_settings();let draft=s.settings.take().unwrap();
        assert_eq!(draft.viewer_background,Some([37,85,140]));
        s.commit_composition_dialog(&draft).unwrap();
        assert!(s.session.current(&changed),"unchanged viewer backdrop is a no-op");
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(project_properties::background(s.session.document()),None);
    }
    #[test]
    fn composition_settings_valid_inspector_flush_and_unchanged_ok(){
        let mut s=studio();
        s.name="Pending valid inspector".into();
        s.open_settings();
        let draft=s.settings.take().unwrap();
        assert!(draft.inspector_blocker.is_none());
        assert_eq!(s.layer().unwrap().name,"Pending valid inspector");
        s.commit_composition_dialog(&draft).unwrap();
        s.open_settings();
        let unchanged=s.settings.take().unwrap();
        let before=s.session.snapshot();
        s.commit_composition_dialog(&unchanged).unwrap();
        assert!(s.session.current(&before),"unchanged OK is not an edit");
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

#[cfg(test)]
#[test]
fn actual_file_open_recent_menu_success_order_reload_and_missing_path() {
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("recent-project-test-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let history=root.join("recent-projects.json");
    let first=root.join("First Project.afp");
    let second=root.join("Second Project.afp");
    let (tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
    let mut s=Studio::from_parts(tx,rx,root.clone());
    s.ux.recent_projects_test_path=Some(history.clone());
    let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
    assert!(s.recent_projects().is_empty());
    assert!(s.save_project_to_new_path(first.clone()));
    assert!(s.save_project_to_new_path(second.clone()));
    assert!(s.save_project_to_new_path(first.clone()));
    assert_eq!(s.recent_projects(),&[first.clone(),second.clone()]);
    let bad=root.join("Not a Project.afp");std::fs::write(&bad,b"invalid project").unwrap();
    s.perform(Action::Open(bad),&ctx);
    assert_eq!(s.recent_projects(),&[first.clone(),second.clone()]);
    // Reload the local history in a wholly new Studio; the native File menu
    // must display its recent rows, and clicking the second must actually open
    // it through the usual dirty-session/SaveTarget action.
    let(tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
    let mut s=Studio::from_parts(tx,rx,root.clone());
    s.ux.recent_projects_test_path=Some(history.clone());
    s.session.saved(&s.session.snapshot());
    assert_eq!(s.recent_projects(),&[first.clone(),second.clone()]);
    let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(
        egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(960.,720.))),events,..Default::default()},
        |ui|{egui::CentralPanel::default().show(ui,|ui|egui::MenuBar::new().ui(ui,|ui|s.file_menu(ui,&ctx)));});
    fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{
        match shape{
            egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
            egui::Shape::Vec(v)=>v.iter().find_map(|x|find(x,label)),
            _=>None
        }
    }
    let at=|out:&egui::FullOutput,label:&str|out.shapes.iter().find_map(|x|find(&x.shape,label)).unwrap_or_else(||panic!("missing native File menu row: {label}"));
    let click=|s:&mut Studio,pos:egui::Pos2|{
        for pressed in [true,false] { draw(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]); }
        draw(s,vec![])
    };
    let choose=|s:&mut Studio,label:&str|{
        let out=draw(s,vec![]);
        let out=click(s,at(&out,"File"));
        let pos=at(&out,"Open Recent");
        draw(s,vec![egui::Event::PointerMoved(pos)]);
        let mut out=draw(s,vec![]);
        if out.shapes.iter().all(|x|find(&x.shape,label).is_none()) {
            out=click(s,pos);
        }
        click(s,at(&out,label))
    };
    choose(&mut s,"Second Project.afp");
    assert_eq!(PathBuf::from(&s.path),second);
    assert_eq!(s.recent_projects(),&[second.clone(),first.clone()]);
    let before=s.session.snapshot();let saved=std::fs::read(&second).unwrap();
    std::fs::remove_file(&first).unwrap();
    choose(&mut s,"First Project.afp");
    assert_eq!(s.session.snapshot().document,before.document);
    assert_eq!(s.session.session_id(),before.session_id);
    assert!(s.status.contains("Recent project is unavailable"));
    assert_eq!(std::fs::read(&second).unwrap(),saved);
    assert_eq!(s.recent_projects(),&[second.clone(),first]);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
#[test]
fn composition_zoom_percentage_is_readable_and_focusable_at_dock_widths(){
    for width in [180.,430.,1600.]{let (tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(editor::blank());s.show_splash=false;s.zoom=1.;let revision=s.session.revision();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,320.))),focused:true,events,..Default::default()},
                |ui|s.composition_viewer_controls(ui));
            out
        };
        let _=draw(&mut s,vec![]);let _=draw(&mut s,vec![]);
        let (r,clip,_)=ctx.data(|d|d.get_temp::<(Rect,Rect,egui::Id)>(egui::Id::new("composition-zoom-field-test"))).unwrap();
        assert!(r.width()>=72.&&clip.contains_rect(r),"Zoom field clipped at {width}: {r:?} in {clip:?}");
        let point=r.center();
        let event=|pressed|egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        // Number opens its exact-edit TextEdit on one click, just like
        // other native Properties fields. The focus handoff must complete
        // before sending a text event (no second click into the selection).
        let _=draw(&mut s,vec![egui::Event::PointerMoved(point),event(true)]);
        let _=draw(&mut s,vec![event(false)]);
        let _=draw(&mut s,vec![]);
        assert!(ctx.egui_wants_keyboard_input(),"Zoom did not focus numeric edit at {width}");
        let _=draw(&mut s,vec![egui::Event::Text("175".into())]);
        let _=draw(&mut s,vec![egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        assert!((s.zoom-1.75).abs()<0.0001,"Typed percentage did not update at {width}: {}",s.zoom);
        assert_eq!(s.session.revision(),revision);
    }
}

#[cfg(test)]
#[test]
fn composition_wireframe_toggle_is_independent_and_transient(){
    for mode in [0,1,2]{
        let (doc,cube)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let (tx,requests)=mpsc::sync_channel(8);let(results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(doc);s.select_layer(&cube);
        s.show_splash=false;s.ux.prefs=ux::Preferences::default();
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.ux.prefs.preview_divisor=1;
        if mode==1{s.set_viewport_hardware(true);}else if mode==2{s.set_viewport_layout(true);}
        let before=s.session.snapshot();let ctx=egui::Context::default();s.request_render(&ctx);
        loop{
            let work=requests.try_recv().unwrap();assert!(!aetherflow_headless::scene_render_settings::wireframe_requested(&work.doc));
            results.send(RenderResult{divisor:work.divisor,view:work.view.clone(),generation:work.generation,
                revision:work.revision,frame:work.frame,session:work.session,started:work.started,priority:work.priority,ticket:work.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::filled([4,4],Color32::GRAY),"existing beauty".into())}).unwrap();
            s.request_render(&ctx);
            if s.adaptive_viewport.stage==preview::AdaptiveStage::Authored{break;}
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
        }
        assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
        let shown=s.shown;let texture=s.viewer_preview_texture_id(&before.document).unwrap();
        let generation=s.preview_cache.generation;let scope=s.render_scope.clone();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,500.))),focused:true,events,..Default::default()},
                |ui|{ui.horizontal(|ui|s.composition_viewer_options(ui,None,None));});
            out.textures_delta.clear();
        };
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        for enabled in [true,false]{
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("composition-wireframe-icon-test"))).expect("actual wireframe control").center();
            let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(p),event(true)]);draw(&mut s,vec![event(false)]);
            assert_eq!(s.viewport_wireframe,enabled);s.request_render(&ctx);
            assert_eq!(s.shown,shown);assert_eq!(s.viewer_preview_texture_id(&before.document),Some(texture));
            assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
            assert_eq!(s.preview_cache.generation,generation);assert_eq!(s.render_scope,scope);
            assert!(requests.try_iter().all(|r|r.priority==RenderPriority::Background),"actual native icon must never submit a beauty rerender");
        }
        let four=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-icon-rect",String::from("FourViews"))))).unwrap();
        let thirds=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-icon-rect",String::from("Thirds"))))).unwrap();
        assert!(!four.intersects(thirds),"four-quadrant control must be distinct from thirds guide");
        let icon=|name:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-icon-rect",name.to_string())))).unwrap();
        let path=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("composition-path-toolbar-test"))).unwrap();
        assert_eq!(path,icon("MotionPath"));assert!(path.width()<=24.,"Motion Path is a compact icon, not a text label");
        let wire=icon("WireSphere");let region=icon("Region");let clear=icon("Transparency");let controls=icon("Controls3d");
        assert!(thirds.center().x<path.center().x&&path.center().x<wire.center().x&&wire.center().x<region.center().x
            &&region.center().x<clear.center().x&&clear.center().x<controls.center().x&&controls.center().x<four.center().x,"right-side review icon order");
        let views=s.authoring.views.enabled;let guides=s.pen.thirds;
        let click=|s:&mut Studio,p:egui::Pos2|{
            let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            draw(s,vec![egui::Event::PointerMoved(p),event(true)]);draw(s,vec![event(false)]);
        };
        let selection=s.selected_ids();assert!(selection.contains(&cube));let mut previous=s.viewport_3d_controls;
        for hidden in [true,false]{
            draw(&mut s,vec![]);
            let (r,clip)=ctx.data(|d|d.get_temp::<(Rect,Rect)>(egui::Id::new("controls-3d-actual-hit-test"))).unwrap();
            assert!(clip.contains_rect(r),"3D Controls clipped {r:?} in {clip:?}");
            click(&mut s,r.center());assert_eq!(s.viewport_3d_controls,!hidden);assert_ne!(s.viewport_3d_controls,previous);previous=s.viewport_3d_controls;
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,500.))),focused:true,..Default::default()},|ui|{
                let maybe=s.composition_gizmo_toolbar(ui,&before.document,Rect::from_min_size(egui::pos2(0.,100.),egui::vec2(400.,300.)),false);
                if hidden{assert!(!maybe);assert!(!s.composition_gizmo(ui,&ctx,&before.document,egui::pos2(0.,100.),1.,Rect::from_min_size(egui::pos2(0.,100.),egui::vec2(400.,300.))));}
            });
            assert_eq!(s.selected_ids(),selection);s.request_render(&ctx);
            assert_eq!(s.shown,shown);assert_eq!(s.preview_cache.generation,generation);assert_eq!(s.render_scope,scope);
            assert!(requests.try_iter().all(|r|r.priority==RenderPriority::Background));
        }
        draw(&mut s,vec![]);let path_before=s.authoring.spatial_path.enabled;click(&mut s,path.center());assert_eq!(s.authoring.spatial_path.enabled,!path_before);
        click(&mut s,thirds.center());assert_eq!(s.pen.thirds,!guides);assert_eq!(s.authoring.views.enabled,views);
        click(&mut s,four.center());assert_eq!(s.authoring.views.enabled,!views);assert_eq!(s.pen.thirds,!guides);
        assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.snapshot().document,before.document);
    }
}

#[cfg(test)]
#[test]
#[ignore="exclusive native GPU actual Studio owner accepted Half, Guide and dependency invalidation"]
fn native_studio_accepted_half_ordinary_worker_guide_and_media_witness(){native_studio_accepted_half_fixture(false,false,false);}
#[cfg(test)]
#[test]
#[ignore="exclusive GPU actual owner projected Half authored preview and Guide"]
fn native_studio_accepted_half_projected_worker_guide_and_media_witness(){native_studio_accepted_half_fixture(true,false,false);}
#[cfg(test)]
#[test]
#[ignore="exclusive GPU exact collected user rev50 source, no original writes"]
fn native_studio_accepted_rev50_projected_half_owner_preview(){native_studio_accepted_half_fixture(true,true,false);}
#[cfg(test)]
#[test]
#[ignore="exclusive GPU actual copied rev50 visible Exposure grade converts Auto native projection to compatibility ordinary Half"]
fn native_studio_accepted_rev50_grade_half_owner_preview(){native_studio_accepted_half_fixture(true,true,true);}
#[cfg(test)]
fn native_studio_accepted_half_fixture(projected:bool,rev50:bool,grade:bool){
    use aetherflow_headless as af;
    use af::capabilities::{control::{Endpoint,Request},dispatch::{Grant,Invocation},ipc::{Remote,Server}};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration,Instant};
    use serde_json::json;
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("accepted-studio-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let path=root.join("still.png");let write=|v|{
        use image::ImageEncoder as _;
        let pixels=image::RgbaImage::from_pixel(16,16,image::Rgba([v,40,60,255]));
        image::codecs::png::PngEncoder::new_with_quality(std::fs::File::create(&path).unwrap(),
            image::codecs::png::CompressionType::Uncompressed,image::codecs::png::FilterType::NoFilter)
            .write_image(pixels.as_raw(),16,16,image::ExtendedColorType::Rgba8).unwrap();
    };write(120u8);
    let mut d=editor::blank();let c=d.composition_mut();c.width=160;c.height=96;c.layers.clear();c.layer_order.clear();
    let mut art=af::creative::solid("media-art".into(),"Actual still".into(),[80.,48.],[10.,10.],[1.;4],None);art.source=Some("still".into());
    let mut guide=af::creative::solid("reference-guide".into(),"Editor Guide".into(),[16.,16.],[0.,0.],[0.,1.,0.,1.],None);guide.guide_layer=true;
    c.layer_order=vec![art.id.clone(),guide.id.clone()];c.layers=vec![art,guide];
    d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"still".into(),name:"Still".into(),kind:"image".into(),size:[16.;2],color_linear:[1.;4]});
    for f in ["project-items.v1","media-sources.v1","transform-2d.v1",af::guide_layer::FEATURE]{editor::feature(&mut d,f);}
    if rev50{
        let actual=std::path::PathBuf::from(std::env::var_os("AF_ACCEPTED_REV50").expect("authorized read-only collected rev50 fixture"));
        let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").expect("exact stock fixture"));
        af::plugin_api::configure_external_effects(stock,["com.aetherflow.builtin.fractal-noise","com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.gradient","studio.aetherflow.levels","studio.aetherflow.exposure"].into_iter().map(str::to_owned).collect()).unwrap();
        let copy_root=root.join("copied-rev50");std::fs::create_dir(&copy_root).unwrap();
        let copy_project=copy_root.join("WAYOBIKAL-BRB.afp");std::fs::copy(&actual,&copy_project).unwrap();
        let media=copy_root.join("Media");std::fs::create_dir(&media).unwrap();
        for entry in std::fs::read_dir(actual.parent().unwrap().join("Media")).unwrap(){
            let entry=entry.unwrap();assert!(entry.file_type().unwrap().is_file());std::fs::copy(entry.path(),media.join(entry.file_name())).unwrap();
        }
        d=af::storage::open(&copy_project).unwrap();
        // Disposable copied project and in-memory Guide visibility only;
        // original project/media are never written.
        d.composition_mut().layers.iter_mut().find(|l|l.guide_layer).unwrap().visible=true;
    }
    d.validate().unwrap();
    let(tx,queued)=mpsc::sync_channel(12);let(studio_results,rx)=mpsc::sync_channel(12);
    let mut s=Studio::from_parts(tx,rx,root.clone());s.replace_project(d);s.ux.prefs=ux::Preferences::default();s.ux.prefs.preview_divisor=2;s.frame=0;
    // Actual native egui GPU texture registration/presentation without a
    // physical OS window. Signed window proof is a separate acceptance gate.
    let gpu=af::gpu_context::shared().unwrap();let backends=af::gpu_backend::selected_backends().unwrap();
    let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
    let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
    let target_format=wgpu::TextureFormat::Rgba8Unorm;
    let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
    s.gpu_render_state=Some(eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),
        queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),
        renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY});
    let ctx=egui::Context::default();let comp=s.session.document().composition().id.clone();
    let sid=s.session.session_id();let rev=s.session.revision();
    let compositions=s.session.document().compositions.iter().map(|c|c.id.clone()).collect::<Vec<_>>();
    let assets=s.session.document().assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>();
    let mut g=Grant::read_only(&s.session,&compositions).unwrap();g.allow_persistent_previews(&s.session).unwrap();
    g.allow_asset_sources(&s.session,&assets).unwrap();
    g.allow_creative(&s.session,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s.session).unwrap();
    s.capability_tools.host.set_view(&s.session,0,vec![],None);s.capability_tools.host.set_authored_viewer(&s.session,0,2,true);
    let client=s.capability_tools.host.connect(&s.session,g).unwrap();let ep=root.join("connection.json");
    let server=Server::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();let(tx,rx)=mpsc::channel();
    let task=std::thread::spawn(move||{
        let cancel=AtomicBool::new(false);
        let req=|cap:&str,args:serde_json::Value,p|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args},preview:p};
        let operation=if grade{json!({"kind":"layerEffect","layer":"solid-55","effectId":"r78-visible-grade-proof","effectKind":"exposure","amount":-0.65})}
            else if rev50{json!({"kind":"transform3d","layer":"solid-51","position":[1642.,500.,155.],"rotation":[0.,0.,0.],"scale":[1.,1.,1.]})}
            else if projected{json!({"kind":"workflowEdit","edit":{"workflowId":"native","createName":"Native cube","actions":[{"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},{"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[100,0]},{"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}]}})}
            else{json!({"kind":"shape","id":"accepted-shape","name":"Accepted shape","size":[55.,24.],"position":[68.,28.],"color":[0.1,0.2,0.9,1.]})};
        let p=remote.execute(&req("creative.edit",json!({"compositionId":comp,"operation":operation}),None),&cancel).unwrap().value["previewId"].as_u64().unwrap();
        remote.execute(&req("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&cancel).unwrap();
        if projected{
            let wrong=Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:4};
            assert_eq!(remote.execute(&wrong,&cancel).err().unwrap().code,"VIEWER_DEMAND_MISMATCH");
        }
        let request=if projected{Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:2}}
            else{Request::RenderArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:2}};
        let rendered=remote.execute(&request,&cancel).unwrap();
        if projected{assert_eq!(rendered.value["viewerRoute"],if grade{"auto-authored-ordinary-fallback"}else{"auto-authored-native"});assert_eq!(rendered.value["commitEvidence"],true);assert_eq!(rendered.value["rawFrameRetainedForOwnerViewer"],true,"actual authored source witness/admission must retain raw frame");}
        let png=af::capabilities::preview_artifact::decode(rendered.value["artifact"].clone(),&cancel).unwrap();
        remote.execute(&Request::Commit{session:sid,revision:rev,preview:p,label:"Accepted actual Half".into()},&cancel).unwrap();tx.send((png,Instant::now())).unwrap();
    });
    let started=Instant::now();let(png,committed_at)=loop{
        s.capability_tools.host.poll_mut(&mut s.session);
        match rx.try_recv(){Ok(p)=>break p,Err(mpsc::TryRecvError::Empty)=>{assert!(started.elapsed()<Duration::from_secs(120));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}
    };task.join().unwrap();assert_eq!(s.session.revision(),rev+1);
    s.request_render(&ctx);let mut request=queued.try_recv().unwrap();assert_eq!(request.divisor,2);assert!(request.guide_overlay);
    let witness=request.accepted.clone().expect("matching exact Half accepted in actual Studio scheduler");
    assert_eq!(request.doc.extensions.contains_key("org.aetherflow.adaptive-native-viewport"),projected);
    if projected{assert_eq!(render::adaptive_native_3d_supported(&request.doc),!grade,"actual staged Exposure must use ordinary fallback; ordinary geometry remains projected");}
    let time=evaluate::frame_time(request.doc.composition(),0).unwrap();
    let expected_extent=request.display_extent;
    let expected_doc=request.doc.as_ref().clone();
    let studio_ticket=request.ticket;
    let (senders,results,epochs)=worker(ctx.clone());request.ticket=epochs.ticket();
    let submit=Instant::now();assert!(senders.try_send(request));
    let mut result=loop{match results.try_recv(){Ok(r)=>break r,Err(mpsc::TryRecvError::Empty)=>{assert!(submit.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};
    let RenderOutcome::ReadyGpu(display,backend,raw,Some(adopted))=&result.result else{panic!("actual native accepted worker did not adopt");};
    let adopted=adopted.clone();let retained_raw=raw.clone();let retained_display=display.clone();
    assert!(backend.contains("accepted exact native source"));assert!(backend.contains("resident source frame reused"));
    let adopted_latency=submit.elapsed().as_secs_f64()*1000.;
    result.ticket=studio_ticket;studio_results.send(result).unwrap();s.request_render(&ctx);
    let commit_to_registered=committed_at.elapsed().as_secs_f64()*1000.;
    assert_eq!(s.shown,Some((sid,rev+1,0)));assert_eq!(s.native_preview_key,Some((sid,rev+1,0)));
    assert!(!s.preview_cache.contains(0),"adopted image is not a generic RAM cache entry");
    assert!(s.resident_preview_frame.as_ref().and_then(|v|v.accepted.as_ref()).is_some());
    // Only after the accepted source is registered do we execute one fresh
    // renderer oracle. The measured commit path above cannot be accidentally
    // warmed or delayed by an extra scene raster.
    let fresh_started=Instant::now();
    let (oracle,_,direct)=render_preview_worker_frame_with_guide(&expected_doc,time,2,expected_extent,None,false,true,&||false).unwrap();
    let fresh_ms=fresh_started.elapsed().as_secs_f64()*1000.;
    assert_eq!(retained_raw.readback_image().unwrap().pixels,direct.readback_image().unwrap().pixels);
    let expected=af::export::gpu_image_bytes_profile_tone(&retained_raw,af::export::ImageFormat::Png8,af::color_finishing::OutputProfile::Legacy,expected_doc.composition().render_engine.tone_mapping,None,&AtomicBool::new(false)).unwrap();assert_eq!(expected,png);
    let guide=af::guide_layer::overlay(&expected_doc,time,2,&retained_raw,&||false).unwrap();
    assert_ne!(guide.readback_image().unwrap().pixels,retained_raw.readback_image().unwrap().pixels);
    let read=|output:&af::gpu_display::GpuDisplayTexture|{
        let context=af::gpu_context::shared().unwrap();let bytes=output.width()*4;let pitch=bytes.div_ceil(256)*256;
        let buffer=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("Accepted actual Guide oracle"),size:u64::from(pitch)*u64::from(output.height()),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut encoder=context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:output.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(pitch),rows_per_image:Some(output.height())}},wgpu::Extent3d{width:output.width(),height:output.height(),depth_or_array_layers:1});
        let submission=context.queue.submit([encoder.finish()]);let(tx,rx)=mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read,move|v|{let _=tx.send(v);});
        context.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();
        rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        let data=buffer.slice(..).get_mapped_range().unwrap();let result=data.chunks_exact(pitch as usize).flat_map(|row|row[..bytes as usize].iter().copied()).collect::<Vec<_>>();drop(data);buffer.unmap();result
    };
    assert_eq!(read(&retained_display),read(&oracle),"actual adopted editor Guide/tone display must equal fresh native worker");
    assert_eq!(read(&s.native_preview.as_ref().unwrap().output),read(&oracle));
    eprintln!("accepted authored Half exact raw, registered native Guide display; worker {:.3}ms, commit ack→offscreen registered {:.3}ms, fresh native worker {:.3}ms",adopted_latency,commit_to_registered,fresh_ms);
    assert!(witness.frame_if_current(&expected_doc,sid,rev+1,0,2,&||false).is_some());
    assert!(!witness.matches_owner(&s.session,0,4));
    assert!(!witness.matches_owner(&s.session,1,2));
    assert!(!witness.still_current(&expected_doc,sid+1,rev+1,0,2,&||false));
    assert!(!witness.still_current(&expected_doc,sid,rev+2,0,2,&||false));
    assert!(!witness.still_current(&expected_doc,sid,rev+1,0,2,&||true));
    let mut changed=expected_doc.clone();let old_ao=changed.composition().render_engine.preview.geometry_ao;changed.composition_mut().render_engine.preview.geometry_ao=!old_ao;
    assert!(!witness.still_current(&changed,sid,rev+1,0,2,&||false));
    let mut changed=expected_doc.clone();changed.composition_mut().layers.iter_mut().find(|l|l.guide_layer).unwrap().visible=false;
    assert!(!witness.still_current(&changed,sid,rev+1,0,2,&||false));
    // Actual same-path mutation after adoption: worker must refuse bytes and
    // background metadata witness wakes owner before any subsequent reuse.
    if !rev50{
        let before=std::fs::metadata(&path).unwrap();let modified=before.modified().unwrap();
        write(165u8);
        let file=std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(modified)).unwrap();drop(file);
        let after=std::fs::metadata(&path).unwrap();
        assert_eq!(before.len(),after.len(),"same-size mutation fixture");
        assert_eq!(modified,after.modified().unwrap(),"mtime restored; bytes nevertheless changed");
        let timeout=Instant::now();while !adopted.invalidated(){assert!(timeout.elapsed()<Duration::from_secs(4));std::thread::sleep(Duration::from_millis(25));}
        assert!(adopted.frame_if_current(&expected_doc,sid,rev+1,0,2,&||false).is_none());
        s.request_render(&ctx);assert!(s.resident_preview_frame.as_ref().and_then(|v|v.accepted.as_ref()).is_none());
        assert!(s.native_preview_key.is_none(),"invalid accepted presentation must be retired");
    }else{
        let current=s.session.document().clone();s.toggle_ram_preview(&current);s.request_render(&ctx);
        assert!(s.resident_preview_frame.as_ref().and_then(|v|v.accepted.as_ref()).is_none(),"RAM transport never reuses accepted raw shortcut");
        assert!(adopted.invalidated(),"display lease retirement cancels monitor despite retained worker/test Arcs");
    }
    drop(server);drop(adopted);drop(witness);drop(senders);std::fs::remove_dir_all(root).unwrap();
}
#[cfg(test)]
mod dense_startup_paint_maintenance_test {
    use super::*;
    #[test]
    #[ignore="bounded offscreen native Studio dock paint, exact saved project, no GPU renderer worker"]
    fn actual_rev16_default_docked_workspace_paints_and_accepts_input(){
        let project=std::env::var_os("AF_DENSE_STARTUP_FIXTURE").unwrap();
        let bytes=std::fs::read(&project).unwrap();
        let mut doc=aetherflow_headless::storage::open(std::path::Path::new(&project)).unwrap();
        doc.active_composition=Some("comp-001".into());
        let selected=doc.composition().layers.iter().find(|l|l.id=="junction-west-mapped-0").expect("actual native city object").id.clone();
        let (tx,_requests)=mpsc::sync_channel(1);let (_results,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_document_parts(tx,rx,std::env::temp_dir(),doc,selected.clone(),"CPU dock paint benchmark".into());
        s.ux.prefs=ux::Preferences::default();let show_bounds=std::env::var_os("AF_DENSE_BOUNDS_OFF").is_none();s.ux.prefs.show_layer_bounds=show_bounds;
        let ctx=egui::Context::default();let ax=std::env::var_os("AF_DENSE_ACCESSKIT").is_some();if ax{ctx.enable_accesskit();}let unvirtualized=std::env::var_os("AF_DENSE_NO_VIRTUALIZATION").is_some();if unvirtualized{ctx.data_mut(|d|d.insert_temp(egui::Id::new("dense-timeline-disable-virtualization"),true));}let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,900.));
        let mut measured=Vec::new();let mut last_shapes=0;let mut input_point=None;let mut ax_max=0;
        for k in 0..5 {
            let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();let t=Instant::now();
            let output=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|{
                s.docked_workspace(ui,&ctx,&d,frames);
            });
            let ui_ms=t.elapsed().as_secs_f64()*1000.;
            if ax{let update=output.platform_output.accesskit_update.as_ref().expect("actual AccessKit tree");let t=Instant::now();let mut nodes=0;let mut edges=0;let mut label_bytes=0;for (_id,node) in &update.nodes{std::hint::black_box(node.role());nodes+=1;edges+=node.children().len();label_bytes+=node.label().map_or(0,|v|v.len());}std::hint::black_box((edges,label_bytes));ax_max=ax_max.max(nodes);eprintln!("accesskit_nodes={nodes} child_edges={edges} label_bytes={label_bytes} traversal_ms={:.3}",t.elapsed().as_secs_f64()*1000.);}
            if k==4{let ruler=s.ux.timeline_ruler.expect("actual default dock timeline");let colors:Vec<_>=d.composition().layers.iter().map(|l|workspace::layer_color(&d,&l.id).gamma_multiply(if l.visible{0.65}else{0.25})).collect();input_point=output.shapes.iter().filter_map(|paint|{
                let egui::Shape::Rect(rect)=&paint.shape else{return None};let center=rect.rect.center();
                ((rect.rect.height()-(timeline_columns::ROW_HEIGHT-6.)).abs()<0.01&&rect.rect.width()>20.&&colors.contains(&rect.fill)&&center.x>=ruler.left()&&center.x<=ruler.right()&&center.y>ruler.bottom()&&paint.clip_rect.contains(center)).then_some(center)
            }).min_by(|a,b|a.y.total_cmp(&b.y));}
            last_shapes=output.shapes.len();let t=Instant::now();let primitives=ctx.tessellate(output.shapes,output.pixels_per_point);let tess_ms=t.elapsed().as_secs_f64()*1000.;
            eprintln!("dock_frame={k} ui_ms={ui_ms:.3} tess_ms={tess_ms:.3} shapes={last_shapes} primitives={}",primitives.len());
            measured.push(ui_ms+tess_ms);
        }
        assert!(last_shapes>0 && s.ux.prefs.show_layer_bounds==show_bounds);
        let skipped=ctx.data(|d|d.get_temp::<usize>(egui::Id::new("dense-timeline-skipped"))).expect("actual timeline virtualization telemetry");eprintln!("offscreen collapsed spacers={skipped}");if !unvirtualized{assert!(skipped>300);}
        assert_eq!(s.session.revision(),0);assert_eq!(s.selected,selected);
        let p=input_point.expect("native visible dock timeline duration bar");
        for pressed in [true,false]{
            let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();let t=Instant::now();
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events:vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}],..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));
            eprintln!("actual pointer pressed={pressed} ui_ms={:.3}",t.elapsed().as_secs_f64()*1000.);
        }
        assert_ne!(s.selected,selected,"actual visible timeline pointer selects another layer");assert_eq!(s.session.revision(),0);
        type Witness=(f32,f32,Vec<(String,Rect,bool)>);
        let witness=||ctx.data(|d|d.get_temp::<Witness>(egui::Id::new("dense-timeline-layout-witness"))).unwrap();
        let old=witness();
        let scroll_point=p;
        let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events:vec![egui::Event::PointerMoved(scroll_point),egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,phase:egui::TouchPhase::Move,delta:egui::vec2(0.,-620.),modifiers:egui::Modifiers::NONE}],..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));
        for _ in 0..4 {let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));}
        let new=witness();assert!(new.1>old.1+1.,"actual mouse wheel advances the timeline scroll");
        assert_eq!(new.2.len(),old.2.len(),"whole authored header sequence preserved");
        assert!((new.0-old.0).abs()<0.75,"scroll content extent remains fixed: {} vs {}",old.0,new.0);
        eprintln!("scroll_content_px={:.3} offset_before={:.3} after={:.3}",new.0,old.1,new.1);
        // Toggle the actual unvirtualized reference on the exact same owner
        // and same scroll state, preserving all selected/expanded controls.
        let scroll_id=ctx.data(|d|d.get_temp::<egui::Id>(egui::Id::new("dense-timeline-scroll-id"))).unwrap();
        let freeze_offset=|offset:f32|{let mut state=egui::scroll_area::State::default();state.offset.y=offset;state.store(&ctx,scroll_id);};
        if !unvirtualized{
            freeze_offset(new.1);
            ctx.data_mut(|d|d.insert_temp(egui::Id::new("dense-timeline-disable-virtualization"),true));
            let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));
            let oracle=witness();
            assert!((oracle.0-new.0).abs()<0.75,"exact full timeline scroll extent differs: {} vs {}",new.0,oracle.0);
            // ScrollArea may continue its wheel animation across frames;
            // compare absolute content coordinates, not two different
            // instantaneous viewport offsets. Native hit positions in each
            // viewport equal content position minus that frame's offset.
            eprintln!("oracle_offset={:.3} virtual_offset={:.3}",oracle.1,new.1);
            assert!(oracle.1.is_finite()&&oracle.1>=0.&&oracle.1<=oracle.0);
            // State.offset is updated *after* the ScrollArea's paint closure;
            // the first actual authored header is the content-origin witness
            // in each returned paint. This avoids comparing prepaint geometry
            // against a postpaint animated offset, while demanding the real
            // row order and exact relative positions.
            let virtual_origin=new.2[0].1.top();let oracle_origin=oracle.2[0].1.top();
            for ((id,r,real),(oid,o,_)) in new.2.iter().zip(&oracle.2){
               assert_eq!(id,oid);if *real && r.is_positive(){let delta=(r.top()-virtual_origin)-(o.top()-oracle_origin);assert!(delta.abs()<0.75,"native visible row {id} changed content-relative y by {delta}: {:?} vs {:?}",r,o);}
            }
            // Expand the actually selected row; preserve complete dynamic
            // controls while other offscreen collapsed rows stay virtualized.
            let expanded=s.selected.clone();s.expand_layer_selection(&expanded,true);
            ctx.data_mut(|d|d.insert_temp(egui::Id::new("dense-timeline-disable-virtualization"),false));
            freeze_offset(new.1);
            let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));
            let expanded_virtual=witness();let skipped=ctx.data(|d|d.get_temp::<usize>(egui::Id::new("dense-timeline-skipped"))).unwrap();
            assert!(expanded_virtual.0>new.0&&skipped>300,"expanded native controls coexist with collapsed spacers");
            ctx.data_mut(|d|d.insert_temp(egui::Id::new("dense-timeline-disable-virtualization"),true));freeze_offset(expanded_virtual.1);
            let d=s.session.shared_document();let frames=editor::timeline_frames(&d).unwrap();
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|s.docked_workspace(ui,&ctx,&d,frames));
            let expanded_oracle=witness();assert!((expanded_virtual.0-expanded_oracle.0).abs()<0.75,"expanded exact scroll extent");
        }
        if ax{assert!(ax_max>0);eprintln!("max_accesskit_nodes={ax_max}");}
        assert_eq!(std::fs::read(&project).unwrap(),bytes);
        measured.sort_by(|a,b|a.total_cmp(b));eprintln!("actual dense default dock paint median={:.3} ms",measured[2]);
    }
}
