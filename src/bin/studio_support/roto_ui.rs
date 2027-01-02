use super::*;

use aetherflow_headless::{media, roto, roto_runtime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuntimeAvailability {
    Ready,
    Partial,
    Missing,
    Disabled,
    Checking,
}

fn runtime_availability(available: usize, required: usize) -> RuntimeAvailability {
    if required > 0 && available >= required {
        RuntimeAvailability::Ready
    } else if available > 0 {
        RuntimeAvailability::Partial
    } else {
        RuntimeAvailability::Missing
    }
}

fn enabled_availability(
    available: RuntimeAvailability,
    enabled: Option<bool>,
) -> RuntimeAvailability {
    match enabled {
        Some(true) => available,
        Some(false) => RuntimeAvailability::Disabled,
        None => RuntimeAvailability::Checking,
    }
}

fn invalidate_library_snapshot(
    snapshot: &mut Option<aetherflow_headless::model_library::LibrarySnapshot>,
    force_check: &mut bool,
) {
    *snapshot = None;
    *force_check = true;
}

fn library_root_status(
    snapshot: Option<&aetherflow_headless::model_library::LibrarySnapshot>,
) -> &'static str {
    match snapshot {
        None => "Checking library settings…",
        Some(snapshot) if snapshot.library_root.is_none() => {
            "Unavailable · choose a library folder"
        }
        Some(snapshot) if !snapshot.library_available => "Unavailable · folder not mounted",
        Some(_) => "Library available",
    }
}

fn backup_roots_available(
    snapshot: Option<&aetherflow_headless::model_library::LibrarySnapshot>,
) -> bool {
    snapshot.is_some_and(|snapshot| snapshot.library_available && snapshot.backup_available)
}

fn model_writes_available(
    snapshot: Option<&aetherflow_headless::model_library::LibrarySnapshot>,
) -> bool {
    snapshot.is_some_and(|snapshot| snapshot.library_available)
}

fn model_write_button(
    ui: &mut egui::Ui,
    label: &str,
    library_available: bool,
    busy: bool,
) -> egui::Response {
    let response = ui.add_enabled(library_available && !busy, egui::Button::new(label));
    if !library_available {
        response.on_hover_text("Choose an available Standalone library folder first")
    } else if busy {
        response.on_hover_text("Finish the active model operation first")
    } else {
        response
    }
}

fn runtime_location_status_label(
    status: aetherflow_headless::runtime_locations::ComponentStatus,
) -> &'static str {
    use aetherflow_headless::runtime_locations::ComponentStatus;
    match status {
        ComponentStatus::Missing => "Not bound",
        ComponentStatus::Detected => "Detected · not verified",
        ComponentStatus::Verified => "Verified · inference unverified",
        ComponentStatus::Qualified => "Qualified",
        ComponentStatus::RuntimeMissing => "Runtime missing",
    }
}

impl RuntimeAvailability {
    fn label(self) -> &'static str {
        match self {
            Self::Ready => "READY",
            Self::Partial => "PARTIAL",
            Self::Missing => "MISSING",
            Self::Disabled => "DISABLED",
            Self::Checking => "CHECKING",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Ready => Color32::from_rgb(105, 199, 182),
            Self::Partial => Color32::from_rgb(242, 190, 105),
            Self::Missing => Color32::from_rgb(240, 178, 93),
            Self::Disabled => Color32::from_rgb(160, 168, 180),
            Self::Checking => Color32::from_rgb(185, 190, 199),
        }
    }
}

fn runtime_install_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_enabled(
            enabled,
            egui::Button::new(egui::RichText::new(label).color(Color32::from_rgb(16, 18, 21)))
                .fill(Color32::from_rgb(105, 199, 182))
                .min_size(egui::vec2(0., 24.)),
        )
    })
    .inner
}

fn runtime_card(
    ui: &mut egui::Ui,
    title: &str,
    status: RuntimeAvailability,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    runtime_labeled_card(ui, title, status, status.label(), body)
}

fn runtime_labeled_card(
    ui: &mut egui::Ui,
    title: &str,
    status: RuntimeAvailability,
    label: &str,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    egui::Frame::new()
        .fill(Color32::from_rgb(43, 47, 53))
        .stroke(egui::Stroke::new(
            1.,
            if matches!(
                status,
                RuntimeAvailability::Missing
                    | RuntimeAvailability::Checking
                    | RuntimeAvailability::Disabled
            ) {
                Color32::from_rgb(58, 64, 72)
            } else {
                status.color().gamma_multiply(0.65)
            },
        ))
        .corner_radius(6.)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.small(egui::RichText::new(label).color(Color32::from_rgb(174, 182, 194)));
            ui.strong(title);
            ui.add_space(4.);
            body(ui);
        })
        .response
}

#[cfg(test)]
fn runtime_component_row(ui: &mut egui::Ui, name: &str, available: bool, detail: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(
                if available {
                    Color32::from_rgb(119, 205, 157)
                } else {
                    Color32::from_rgb(239, 126, 126)
                },
                if available { "Available" } else { "Missing" },
            );
        });
    });
    if !detail.is_empty() {
        ui.small(detail);
    }
}

fn runtime_component_gpu_row(
    ui: &mut egui::Ui,
    name: &str,
    installed: bool,
    gpu_ready: bool,
    detail: &str,
) {
    let (label, color, tooltip) = if gpu_ready {
        (
            "Available",
            Color32::from_rgb(119, 205, 157),
            "This operation is accepted by the selected generation package.",
        )
    } else if installed {
        (
            "Update required",
            Color32::from_rgb(235, 190, 92),
            "The model is installed, but this package has no accepted GPU capability for this operation.",
        )
    } else {
        (
            "Missing",
            Color32::from_rgb(239, 126, 126),
            "Install the model and select a compatible generation package.",
        )
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(color, label).on_hover_text(tooltip);
        });
    });
    if !detail.is_empty() {
        ui.small(detail);
    }
}

fn runtime_component_status_row(
    ui: &mut egui::Ui,
    name: &str,
    status: aetherflow_headless::runtime_locations::ComponentStatus,
    bound: bool,
    enabled: Option<bool>,
) {
    let label = if enabled == Some(false) {
        "Disabled · new jobs blocked"
    } else if enabled.is_none() {
        "Checking enabled state"
    } else if !bound && status == aetherflow_headless::runtime_locations::ComponentStatus::Missing {
        "Not bound"
    } else if bound && status == aetherflow_headless::runtime_locations::ComponentStatus::Missing {
        "Unavailable"
    } else {
        runtime_location_status_label(status)
    };
    let color = if enabled == Some(false) {
        Color32::from_rgb(160, 168, 180)
    } else if enabled.is_none() {
        Color32::from_rgb(185, 190, 199)
    } else {
        match status {
            aetherflow_headless::runtime_locations::ComponentStatus::Verified
            | aetherflow_headless::runtime_locations::ComponentStatus::Qualified => {
                Color32::from_rgb(119, 205, 157)
            }
            _ => Color32::from_rgb(235, 190, 92),
        }
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        ui.colored_label(color, label);
    });
}

fn runtime_component_enabled_row(
    ui: &mut egui::Ui,
    name: &str,
    available: bool,
    enabled: Option<bool>,
) {
    let (label, color) = if enabled == Some(false) {
        (
            "Disabled · new jobs blocked",
            Color32::from_rgb(160, 168, 180),
        )
    } else if enabled.is_none() {
        ("Checking enabled state", Color32::from_rgb(185, 190, 199))
    } else if available {
        ("Available", Color32::from_rgb(119, 205, 157))
    } else {
        ("Missing", Color32::from_rgb(239, 126, 126))
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(color, label);
        });
    });
}

fn runtime_catalog_row(ui: &mut egui::Ui, row: &runtime_catalog::RuntimeRow) -> egui::Rect {
    let header = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        ui.make_persistent_id(("runtime-catalog", row.name)),
        false,
    )
    .show_header(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(row.name);
            ui.weak(row.status.label());
        });
    });
    let (_, header_response, _) = header.body_unindented(|ui| {
        for path in &row.details {
            ui.small(path.display().to_string());
        }
    });
    header_response.response.rect
}

fn backup_progress_label(
    progress: &aetherflow_headless::model_library::BackupProgress,
    active: bool,
) -> String {
    use aetherflow_headless::model_library::BackupPhase;
    match progress.phase {
        BackupPhase::Scanning => "Scanning model library…".into(),
        BackupPhase::Copying => format!(
            "Copying {} / {} files · {:.1} / {:.1} MiB{}",
            progress.files_done,
            progress.files_total,
            progress.bytes_done as f64 / 1_048_576.,
            progress.bytes_total as f64 / 1_048_576.,
            if active { "" } else { " · stopped" }
        ),
        BackupPhase::Verifying => "Verifying backup manifest…".into(),
        BackupPhase::Complete => format!(
            "Verified backup complete · {} files · {:.1} MiB",
            progress.files_done,
            progress.bytes_done as f64 / 1_048_576.
        ),
        BackupPhase::Cancelled => "Backup cancelled · source preserved".into(),
        BackupPhase::Failed => "Backup failed · source preserved".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LibraryPathAction {
    Browse,
    Set(String),
}

fn library_path_controls(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    browse_label: &str,
    hover_text: &str,
    enabled: bool,
) -> (Option<LibraryPathAction>, [egui::Rect; 3]) {
    let field_width = (ui.available_width() - 165.).clamp(72., 410.);
    let ((field_rect, browse_rect, set_rect), action) = ui
        .horizontal_wrapped(|ui| {
            ui.label(label);
            let field = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.add_sized(
                        [field_width, 22.],
                        egui::TextEdit::singleline(value)
                            .id(egui::Id::new(("model-library-path", label)))
                            .hint_text(hint),
                    )
                })
                .inner
                .on_hover_text(hover_text);
            let apply_enter =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let browse = ui.add_enabled(enabled, egui::Button::new(browse_label));
            let set = ui.add_enabled(enabled, egui::Button::new("Set"));
            let action = if browse.clicked() {
                Some(LibraryPathAction::Browse)
            } else if set.clicked() || apply_enter {
                Some(LibraryPathAction::Set(value.trim().to_string()))
            } else {
                None
            };
            ((field.rect, browse.rect, set.rect), action)
        })
        .inner;
    (action, [field_rect, browse_rect, set_rect])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackupAction {
    Start,
    Cancel,
}

fn backup_action_control(
    ui: &mut egui::Ui,
    active: bool,
    can_start: bool,
) -> (Option<BackupAction>, egui::Rect) {
    let response = ui.add_enabled(
        active || can_start,
        egui::Button::new(if active {
            "Cancel backup"
        } else {
            "Create verified backup"
        }),
    );
    let action = if response.clicked() {
        Some(if active {
            BackupAction::Cancel
        } else {
            BackupAction::Start
        })
    } else {
        None
    };
    (action, response.rect)
}

fn component_enabled_checkbox(
    ui: &mut egui::Ui,
    id: aetherflow_headless::runtime_locations::ComponentId,
    enabled: &mut bool,
    busy: bool,
) -> egui::Response {
    let supported = id != aetherflow_headless::runtime_locations::ComponentId::ZImageModel;
    ui.add_enabled(!busy && supported, egui::Checkbox::new(enabled, "Enabled"))
        .on_hover_text(
            "Allows new jobs to use this component. It does not load or unload model memory.",
        )
}

fn capability_ready(
    result: Option<&Result<aetherflow_headless::roto_broker::HelperCapability, String>>,
) -> bool {
    result.is_some_and(|result| {
        result.as_ref().is_ok_and(|capability| {
            capability.gpu_device == "mps:0"
                && capability.torch_version == "2.5.1"
                && capability.fallback_disabled
        })
    })
}

fn flux_image_available(
    model: aetherflow_headless::runtime_locations::ComponentStatus,
    runtime: aetherflow_headless::runtime_locations::ComponentStatus,
) -> bool {
    use aetherflow_headless::runtime_locations::ComponentStatus;
    model == ComponentStatus::Qualified
        && matches!(
            runtime,
            ComponentStatus::Verified | ComponentStatus::Qualified
        )
}

fn roto_runtime_availability(
    policy: aetherflow_headless::plugin_api::PluginExecutionPolicy,
    helper_ready: bool,
    legacy_runtime_ready: bool,
    valid_legacy_model: bool,
) -> RuntimeAvailability {
    use aetherflow_headless::plugin_api::PluginExecutionPolicy;
    if policy == PluginExecutionPolicy::MacOsSandboxRequired {
        // The helper probe proves its runtime, independently of the separately
        // installed and verified checkpoint.
        if helper_ready && valid_legacy_model {
            RuntimeAvailability::Ready
        } else {
            RuntimeAvailability::Partial
        }
    } else if valid_legacy_model && legacy_runtime_ready {
        RuntimeAvailability::Ready
    } else if valid_legacy_model {
        RuntimeAvailability::Partial
    } else {
        RuntimeAvailability::Missing
    }
}
enum Outcome {
    Model(String),
    Exported(String),
    New(roto::Object),
    Analysis(roto_runtime::Completed),
    Frozen(roto::Object),
}
type RotoAttempt = (u64, String, u64, i64);

#[derive(Debug, PartialEq, Eq)]
enum PendingRotoAction { Keep, Start, Discard, Fail }

fn pending_roto_action(current: bool, debounced: bool, ready: Option<bool>) -> PendingRotoAction {
    if !current {
        PendingRotoAction::Discard
    } else {
        match ready {
            Some(false) => PendingRotoAction::Fail,
            Some(true) if debounced => PendingRotoAction::Start,
            _ => PendingRotoAction::Keep,
        }
    }
}

#[test]
fn latest_roto_stroke_survives_probe_but_never_replays_stale_context() {
    use PendingRotoAction::*;
    assert_eq!(pending_roto_action(true, false, Some(true)), Keep);
    assert_eq!(pending_roto_action(true, true, None), Keep);
    assert_eq!(pending_roto_action(true, true, Some(true)), Start);
    assert_eq!(pending_roto_action(false, true, Some(true)), Discard);
    assert_eq!(pending_roto_action(true, true, Some(false)), Fail);
}

type Overlay = Arc<roto_runtime::ProvisionalOverlay>;
type OverlaySlot = Arc<std::sync::Mutex<Option<Overlay>>>;

/// The preview cannot outlive a gesture or be revived after leaving its view.
struct ProvisionalStroke {
    session: u64,
    revision: u64,
    binding: (String, String),
    frame: i64,
    stroke_id: String,
    captured: Instant,
    slot: OverlaySlot,
    visible: Option<Overlay>,
    displayed: Option<egui::TextureId>,
    reported: bool,
}

impl ProvisionalStroke {
    fn matches(&self, session: u64, revision: u64, binding: Option<&(String, String)>, frame: i64) -> bool {
        self.session == session && self.revision == revision
            && binding == Some(&self.binding) && self.frame == frame
    }
}

struct ViewerFramePrime {
    frame: i64,
    cancel: Arc<AtomicBool>,
}
impl Drop for ViewerFramePrime {
    fn drop(&mut self) { self.cancel.store(true, Ordering::Release); }
}

struct Job {
    session: u64,
    revision: u64,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Outcome, String>>,
    progress: Arc<std::sync::Mutex<String>>,
}
type PendingRotoPreview = mpsc::Receiver<(
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;

#[derive(Default)]
pub struct State {
    provisional: Option<ProvisionalStroke>,
    final_display: Option<(u64, u64, (String, String), i64, Instant)>,
    entry_attempt: Option<((u64, String, String, String), Instant)>,
    entry_prewarm: Option<((u64, String, String, String), aetherflow_headless::roto_broker::StudioRotoWarmLease, std::time::Instant)>,
    viewer_prime_attempted: bool,
    viewer_prime: Option<ViewerFramePrime>,
    entry_visible_logged: bool,
    entry_stroke_logged: bool,
    pub manager_open: bool,
    active: String,
    init_key: Option<(u64, u64, String)>,
    scrub_attempt: Option<RotoAttempt>,
    analysis_attempt: Option<RotoAttempt>,
    analysis_failure: Option<(RotoAttempt, String)>,
    job: Option<Job>,
    #[cfg(test)]
    texture: Option<egui::TextureHandle>,
    preview_key: String,
    shown_key: String,
    // Stamp only an exact, actually painted matte. Never retain a source-only or provisional image.
    painted_matte: Option<(String, u64, String, String, u64, usize, i64)>,
    preview: Option<PendingRotoPreview>,
    preview_request_key: Option<String>,
    preview_cancel: Option<Arc<AtomicBool>>,
    native_texture: Option<egui::TextureId>,
    native_size: [usize; 2],
    navigation: view_navigation::Navigation,
    stroke: Option<roto::Stroke>,
    stroke_key: String,
    mode: usize,
    view: usize,
    view_chosen: bool,
    transport_scope: Option<(u64, String, String)>,
    transport_review_only: bool,
    transport_active: bool,
    transport_matte_job: Option<RotoAttempt>,
    radius: f64,
    device: String,
    debounce: Option<(Instant, String, i64, u64, u64)>,
    capability_check_started: bool,
    capability_check:
        Option<mpsc::Receiver<Result<aetherflow_headless::roto_broker::HelperCapability, String>>>,
    capability: Option<Result<aetherflow_headless::roto_broker::HelperCapability, String>>,
    caption_package: Option<aetherflow_headless::caption_runtime::PackageStatus>,
    caption_package_check:
        Option<mpsc::Receiver<aetherflow_headless::caption_runtime::PackageStatus>>,
    caption_package_operation: Option<mpsc::Receiver<Result<String, String>>>,
    caption_package_busy: bool,
    caption_component_operation:
        Option<(aetherflow_headless::caption_runtime::CaptionComponent, bool)>,
    caption_repair_operation: bool,
    library_snapshot: Option<aetherflow_headless::model_library::LibrarySnapshot>,
    library_error: Option<String>,
    library_check:
        Option<mpsc::Receiver<Result<aetherflow_headless::model_library::LibrarySnapshot, String>>>,
    library_operation:
        Option<mpsc::Receiver<Result<aetherflow_headless::model_library::LibrarySnapshot, String>>>,
    library_busy: Option<String>,
    library_force_check: bool,
    library_root_text: String,
    backup_root_text: String,
    backup_job: Option<aetherflow_headless::model_library::BackupJob>,
    backup_progress: Option<aetherflow_headless::model_library::BackupProgress>,
    backup_error: Option<String>,
    runtime_locations: Option<aetherflow_headless::runtime_locations::Snapshot>,
    creative_model_install: Option<(
        Arc<aetherflow_headless::runtime_locations::creative_models::AssistantInstallControl>,
        u64,
        u64,
    )>,
    creative_default_started: bool,
    creative_default_rx: Option<mpsc::Receiver<(u64, Result<Option<PathBuf>, String>)>>,
    creative_model_preflight_pending: Option<(PathBuf, u64)>,
    runtime_locations_error: Option<String>,
    runtime_locations_check:
        Option<mpsc::Receiver<Result<aetherflow_headless::runtime_locations::Snapshot, String>>>,
    runtime_locations_operation:
        Option<mpsc::Receiver<Result<aetherflow_headless::runtime_locations::Snapshot, String>>>,
    runtime_locations_busy: Option<String>,
    runtime_locations_force_check: bool,
    runtime_search: String,
}
// Propagate from an actual painted foreground anchor, never invent a prompt on a new frame.
fn propagation_range(o: &roto::Object, frame: i64) -> Option<(i64, i64, i64, bool)> {
    if frame < o.first || frame > o.last {
        return None;
    }
    let seed = o
        .strokes
        .iter()
        .filter(|s| s.mode == "foreground")
        .map(|s| s.frame)
        .filter(|f| *f >= o.first && *f <= o.last)
        .min_by_key(|f| (frame - *f).abs())?;
    let first = frame.min(seed);
    let last = frame.max(seed);
    if last - first >= roto::MAX_SPAN {
        return None;
    }
    Some((first, last, seed, frame < seed))
}
// The signed worker installs prompts for the whole request *before* propagation.
// Speculative playback must not feed later corrections into the current frame,
// or compute an extra frame from a different anchor than its own exact request.
fn playback_batch_last(
    o: &roto::Object,
    current: (i64, i64, i64, bool),
    last_in_viewer: i64,
    matte_ready: impl Fn(i64) -> bool,
) -> i64 {
    let (first, last, anchor, reverse) = current;
    if reverse {
        return last;
    }
    let end = last.saturating_add(3)
        .min(last_in_viewer).min(first.saturating_add(roto::MAX_SPAN - 1));
    let mut next = last;
    while next < end {
        let candidate = next + 1;
        if matte_ready(candidate)
            || o.strokes.iter().any(|stroke| stroke.frame == candidate)
            || propagation_range(o, candidate) != Some((first, candidate, anchor, false))
        {
            break;
        }
        next = candidate;
    }
    next
}

impl Studio {
    pub(super) fn poll_runtime_locations(&mut self, ctx: &egui::Context) {
        if self.roto.runtime_locations.is_none()
            && self.roto.runtime_locations_check.is_none()
            && self.roto.runtime_locations_busy.is_none()
            && self.roto.library_busy.is_none()
            && self.roto.backup_job.is_none()
            && (self.roto.runtime_locations_error.is_none()
                || self.roto.runtime_locations_force_check)
        {
            self.roto.runtime_locations_force_check = false;
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.runtime_locations_check = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(aetherflow_headless::runtime_locations::snapshot());
                repaint.request_repaint();
            });
        }
        let check = self
            .roto
            .runtime_locations_check
            .as_ref()
            .map(mpsc::Receiver::try_recv);
        match check {
            Some(Ok(result)) => {
                self.roto.runtime_locations_check = None;
                match result {
                    Ok(snapshot) => {
                        self.roto.runtime_locations = Some(snapshot);
                        self.roto.runtime_locations_error = None;
                    }
                    Err(error) => self.roto.runtime_locations_error = Some(error),
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.roto.runtime_locations_check = None;
                self.roto.runtime_locations_error =
                    Some("Runtime settings could not be loaded".into());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            None => {}
        }
        let operation = self
            .roto
            .runtime_locations_operation
            .as_ref()
            .map(mpsc::Receiver::try_recv);
        match operation {
            Some(Ok(result)) => {
                self.roto.runtime_locations_operation = None;
                self.roto.runtime_locations_busy = None;
                let creative = self.roto.creative_model_install.take();
                match result {
                    Ok(snapshot) => {
                        if let Some((control, _, session)) = creative {
                            if !control.is_cancelled() {
                                self.roto.creative_model_preflight_pending = snapshot.models_root.clone()
                                    .map(|library| (library, session));
                            }
                        }
                        self.roto.runtime_locations = Some(snapshot);
                        self.roto.runtime_locations_error = None;
                    }
                    Err(error) => self.roto.runtime_locations_error = Some(error),
                }
                invalidate_library_snapshot(
                    &mut self.roto.library_snapshot,
                    &mut self.roto.library_force_check,
                );
                let root = self
                    .roto
                    .runtime_locations
                    .as_ref()
                    .and_then(|s| s.models_root.clone());
                runtime_catalog::refresh(
                    ctx,
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")),
                    runtime_catalog::pilot_root(root.clone()),
                    root.unwrap_or_default(),
                );
                ctx.request_repaint();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.roto.creative_model_install = None;
                self.roto.runtime_locations_operation = None;
                self.roto.runtime_locations_busy = None;
                self.roto.runtime_locations_error =
                    Some("Runtime settings operation did not complete".into());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            None => {}
        }
    }

    fn poll_model_library(&mut self, ctx: &egui::Context) {
        if (self.roto.library_snapshot.is_none() || self.roto.library_force_check)
            && self.roto.library_check.is_none()
            && self.roto.library_busy.is_none()
            && self.roto.runtime_locations_busy.is_none()
            && self.roto.backup_job.is_none()
            && (self.roto.library_error.is_none() || self.roto.library_force_check)
        {
            self.roto.library_force_check = false;
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.library_check = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(aetherflow_headless::model_library::snapshot());
                repaint.request_repaint();
            });
        }
        let check = self
            .roto
            .library_check
            .as_ref()
            .map(mpsc::Receiver::try_recv);
        match check {
            Some(Ok(result)) => {
                self.roto.library_check = None;
                self.accept_model_library_result(result, ctx, true);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.roto.library_check = None;
                self.roto.library_error = Some("Model library settings could not be loaded".into());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            None => {}
        }

        let operation = self
            .roto
            .library_operation
            .as_ref()
            .map(mpsc::Receiver::try_recv);
        match operation {
            Some(Ok(result)) => {
                self.roto.library_operation = None;
                self.roto.library_busy = None;
                self.accept_model_library_result(result, ctx, false);
                self.roto.runtime_locations = None;
                self.roto.runtime_locations_force_check = true;
                ctx.request_repaint();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.roto.library_operation = None;
                self.roto.library_busy = None;
                self.roto.library_error = Some("Model library operation did not complete".into());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            None => {}
        }

        let progress = self.roto.backup_job.as_mut().map(|job| job.poll());
        if let Some(progress) = progress {
            let terminal = matches!(
                progress.phase,
                aetherflow_headless::model_library::BackupPhase::Complete
                    | aetherflow_headless::model_library::BackupPhase::Cancelled
                    | aetherflow_headless::model_library::BackupPhase::Failed
            );
            self.roto.backup_progress = Some(progress);
            if terminal {
                self.roto.backup_job = None;
                self.roto.library_snapshot = None;
                self.roto.library_force_check = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
    }

    fn accept_model_library_result(
        &mut self,
        result: Result<aetherflow_headless::model_library::LibrarySnapshot, String>,
        ctx: &egui::Context,
        from_check: bool,
    ) {
        match result {
            Ok(snapshot) => {
                let root_id = egui::Id::new(("model-library-path", "Folder"));
                let backup_id = egui::Id::new(("model-library-path", "Destination"));
                if !ctx.memory(|memory| memory.has_focus(root_id)) {
                    self.roto.library_root_text = snapshot
                        .library_root
                        .as_ref()
                        .map_or_else(String::new, |path| path.display().to_string());
                }
                if !ctx.memory(|memory| memory.has_focus(backup_id)) {
                    self.roto.backup_root_text = snapshot
                        .backup_root
                        .as_ref()
                        .map_or_else(String::new, |path| path.display().to_string());
                }
                self.roto.library_snapshot = Some(snapshot);
                self.roto.library_error = None;
            }
            Err(error) => {
                self.roto.library_error = Some(error);
                if from_check {
                    self.roto.library_snapshot = None;
                }
            }
        }
    }

    fn start_model_library_operation(
        &mut self,
        ctx: &egui::Context,
        label: impl Into<String>,
        operation: impl FnOnce() -> Result<aetherflow_headless::model_library::LibrarySnapshot, String>
            + Send
            + 'static,
    ) {
        if self.roto.library_busy.is_some()
            || self.roto.runtime_locations_busy.is_some()
            || self.roto.runtime_locations_check.is_some()
            || self.roto.backup_job.is_some()
        {
            return;
        }
        self.roto.library_error = None;
        self.roto.library_check = None;
        self.roto.library_force_check = false;
        self.roto.library_busy = Some(label.into());
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.library_operation = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(operation());
            repaint.request_repaint();
        });
    }

    pub(super) fn cached_runtime_locations_snapshot(
        &self,
    ) -> Option<&aetherflow_headless::runtime_locations::Snapshot> {
        self.roto.runtime_locations.as_ref()
    }

    fn start_runtime_locations_operation(
        &mut self,
        ctx: &egui::Context,
        label: impl Into<String>,
        operation: impl FnOnce() -> Result<aetherflow_headless::runtime_locations::Snapshot, String>
            + Send
            + 'static,
    ) {
        if self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.library_check.is_some()
            || self.roto.backup_job.is_some()
        {
            return;
        }
        self.roto.runtime_locations_check = None;
        self.roto.runtime_locations_error = None;
        self.roto.runtime_locations_busy = Some(label.into());
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.runtime_locations_operation = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(operation());
            repaint.request_repaint();
        });
    }

    fn model_library_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use aetherflow_headless::model_library::BackupProgress;

        let library = self.roto.library_snapshot.clone();
        let busy = self.roto.library_busy.is_some()
            || self.roto.runtime_locations_busy.is_some()
            || self.roto.backup_job.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Model library");
            if ui
                .add_enabled(
                    !busy
                        && self.roto.library_check.is_none()
                        && self.roto.runtime_locations_check.is_none(),
                    egui::Button::new("Refresh library & bindings"),
                )
                .clicked()
            {
                self.roto.library_error = None;
                self.roto.runtime_locations_error = None;
                self.roto.library_snapshot = None;
                self.roto.runtime_locations = None;
                self.roto.library_force_check = true;
                self.roto.runtime_locations_force_check = true;
            }
        });
        let root_exists = library
            .as_ref()
            .and_then(|snapshot| snapshot.library_root.as_ref())
            .is_some();
        let root_hover = library
            .as_ref()
            .and_then(|snapshot| snapshot.library_root.as_ref())
            .map_or(
                "No Standalone library folder is configured".to_string(),
                |path| path.display().to_string(),
            );
        let (root_action, _) = library_path_controls(
            ui,
            "Folder",
            &mut self.roto.library_root_text,
            "Choose an external models folder",
            if root_exists {
                "Change…"
            } else {
                "Browse…"
            },
            &root_hover,
            !busy,
        );
        match root_action {
            Some(LibraryPathAction::Browse) => {
                let mut picker =
                    rfd::FileDialog::new().set_title("Choose Standalone Model Library");
                if let Some(root) = library
                    .as_ref()
                    .and_then(|snapshot| snapshot.library_root.as_ref())
                {
                    picker = picker.set_directory(root);
                }
                if let Some(path) = picker.pick_folder() {
                    self.roto.library_root_text = path.display().to_string();
                    self.start_model_library_operation(
                        ctx,
                        "Saving library folder…",
                        move || aetherflow_headless::model_library::choose_root(&path),
                    );
                }
            }
            Some(LibraryPathAction::Set(value)) if !value.is_empty() => {
                let path = std::path::PathBuf::from(value);
                self.start_model_library_operation(ctx, "Saving library folder…", move || {
                    aetherflow_headless::model_library::choose_root(&path)
                });
            }
            Some(LibraryPathAction::Set(_)) => {
                self.roto.library_error = Some("Enter or choose a library folder".into());
            }
            None => {}
        }
        let root_status = library_root_status(library.as_ref());
        ui.weak(root_status);
        if let Some(label) = &self.roto.library_busy {
            ui.weak(label);
        }
        if let Some(error) = &self.roto.library_error {
            ui.colored_label(Color32::from_rgb(255, 160, 120), error);
            if ui
                .add_enabled(!busy, egui::Button::new("Retry library settings"))
                .clicked()
            {
                self.roto.library_snapshot = None;
                self.roto.library_force_check = true;
            }
        }
        if let Some(snapshot) = &library {
            if let Some(root) = &snapshot.library_root {
                let outside_count = snapshot
                    .components
                    .iter()
                    .filter(|component| {
                        component
                            .path
                            .as_ref()
                            .is_some_and(|path| !path.starts_with(root))
                    })
                    .count();
                if outside_count > 0 {
                    ui.weak(format!(
                        "{outside_count} bound component(s) outside this folder · excluded from backup"
                    ));
                }
            }
        }

        egui::CollapsingHeader::new("Backups")
            .default_open(false)
            .show(ui, |ui| {
                ui.small("Optional verified copy of the selected library folder. Changing either folder does not copy or move files.");
                let backup_hover = library
                    .as_ref()
                    .and_then(|snapshot| snapshot.backup_root.as_ref())
                    .map_or("No backup destination is configured".to_string(), |path| {
                        path.display().to_string()
                    });
                let (backup_action, _) = library_path_controls(
                    ui,
                    "Destination",
                    &mut self.roto.backup_root_text,
                    "Optional backup folder",
                    "Browse…",
                    &backup_hover,
                    !busy,
                );
                match backup_action {
                    Some(LibraryPathAction::Browse) => {
                        let mut picker =
                            rfd::FileDialog::new().set_title("Choose Model Backup Folder");
                        if let Some(root) =
                            library.as_ref().and_then(|snapshot| snapshot.backup_root.as_ref())
                        {
                            picker = picker.set_directory(root);
                        }
                        if let Some(path) = picker.pick_folder() {
                            self.roto.backup_root_text = path.display().to_string();
                            self.start_model_library_operation(ctx, "Saving backup folder…", move || {
                                aetherflow_headless::model_library::choose_backup_root(&path)
                            });
                        }
                    }
                    Some(LibraryPathAction::Set(value)) if !value.is_empty() => {
                        let path = std::path::PathBuf::from(value);
                        self.start_model_library_operation(ctx, "Saving backup folder…", move || {
                            aetherflow_headless::model_library::choose_backup_root(&path)
                        });
                    }
                    Some(LibraryPathAction::Set(_)) => {
                        self.roto.library_error = Some("Enter or choose a backup folder".into());
                    }
                    None => {}
                }

                let configured = backup_roots_available(library.as_ref());
                let (action, _) = backup_action_control(
                    ui,
                    self.roto.backup_job.is_some(),
                    configured && !busy,
                );
                match action {
                    Some(BackupAction::Cancel) => {
                        if let Some(job) = &self.roto.backup_job {
                            job.cancel();
                        }
                    }
                    Some(BackupAction::Start) => {
                        match aetherflow_headless::model_library::BackupJob::start() {
                            Ok(job) => {
                                self.roto.backup_error = None;
                                self.roto.backup_progress = Some(BackupProgress::default());
                                self.roto.backup_job = Some(job);
                            }
                            Err(error) => self.roto.backup_error = Some(error),
                        }
                    }
                    None => {}
                }

                if let Some(progress) = &self.roto.backup_progress {
                    let active = self.roto.backup_job.is_some();
                    ui.weak(backup_progress_label(progress, active));
                    if progress.files_total > 0 {
                        let fraction = (progress.bytes_done as f64 / progress.bytes_total.max(1) as f64)
                            .clamp(0.0, 1.0) as f32;
                        ui.add(egui::ProgressBar::new(fraction).show_percentage());
                    }
                    egui::CollapsingHeader::new("Backup details")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.small(progress.detail.as_str());
                            if let Some(path) = &progress.destination {
                                ui.small(path.display().to_string());
                            }
                            if let Some(digest) = &progress.manifest_sha256 {
                                ui.small(format!("Manifest SHA-256: {digest}"));
                            }
                        });
                }
                if let Some(error) = &self.roto.backup_error {
                    ui.colored_label(Color32::from_rgb(255, 160, 120), error);
                }
                if let Some(snapshot) = &library {
                    egui::CollapsingHeader::new("Library paths")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.small(format!(
                                "Library: {}",
                                snapshot.library_root.as_ref().map_or_else(
                                    || "Unavailable".into(),
                                    |path| path.display().to_string()
                                )
                            ));
                            ui.small(format!(
                                "Backup: {}",
                                snapshot.backup_root.as_ref().map_or_else(
                                    || "Not configured".into(),
                                    |path| path.display().to_string()
                                )
                            ));
                        });
                }
            });
    }

    fn runtime_locations_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use aetherflow_headless::runtime_locations::{ComponentId, ComponentStatus, ImageProvider};

        let locations = self.roto.runtime_locations.clone();
        let library = self.roto.library_snapshot.clone();
        let library_available = model_writes_available(library.as_ref());
        let busy = self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.backup_job.is_some();
        if ui
            .add_enabled(!busy, egui::Button::new("Refresh bindings"))
            .clicked()
        {
            self.roto.runtime_locations = None;
            self.roto.runtime_locations_force_check = true;
        }
        egui::CollapsingHeader::new("Components and providers")
            .default_open(false)
            .show(ui, |ui| {
                if let Some(snapshot) = &locations {
                    egui::CollapsingHeader::new("Models root details")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.small(
                                library
                                    .as_ref()
                                    .and_then(|snapshot| snapshot.library_root.as_ref())
                                    .map_or_else(
                                        || "No models folder selected".to_string(),
                                        |path| path.display().to_string(),
                                    ),
                            );
                        });

                    ui.separator();
                    ui.strong("Image provider");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!busy, egui::Button::new("Use Legacy Generator"))
                            .clicked()
                        {
                            self.start_runtime_locations_operation(
                                ctx,
                                "Selecting image provider…",
                                || {
                                    aetherflow_headless::runtime_locations::select_image_provider(
                                        ImageProvider::LegacySelectedPackage,
                                    )
                                },
                            );
                        }
                        if ui
                            .add_enabled(!busy, egui::Button::new("Use FLUX Image Generator"))
                            .clicked()
                        {
                            self.start_runtime_locations_operation(
                                ctx,
                                "Selecting image provider…",
                                || {
                                    aetherflow_headless::runtime_locations::select_image_provider(
                                        ImageProvider::Flux2Klein,
                                    )
                                },
                            );
                        }
                        ui.weak(match snapshot.image_provider {
                            ImageProvider::LegacySelectedPackage => "Legacy package selected",
                            ImageProvider::Flux2Klein => "FLUX Image Generator selected",
                        });
                    });

                    ui.separator();
                    ui.strong("Bound components");
                    for (id, label) in [
                        (
                            ComponentId::Flux2KleinModel,
                            "FLUX.2 Klein 4B · image model",
                        ),
                        (
                            ComponentId::MfluxRuntime,
                            "MFLUX runtime · Python environment",
                        ),
                        (ComponentId::CaptionPackage, "Caption package"),
                        (ComponentId::RotoSamSmall, "SAM 2.1 Small · Roto Brush"),
                    ] {
                        let resolution = snapshot
                            .components
                            .iter()
                            .find(|component| component.id == id);
                        let status = resolution
                            .map_or(ComponentStatus::Missing, |component| component.status);
                        let bound_path = resolution.and_then(|component| component.path.clone());
                        let library_component = library.as_ref().and_then(|library| {
                            library
                                .components
                                .iter()
                                .find(|component| component.id == id)
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(label);
                            ui.weak(
                                if bound_path.is_some() && status == ComponentStatus::Missing {
                                    "Unavailable"
                                } else {
                                    runtime_location_status_label(status)
                                },
                            );
                            let bind_label = if bound_path.is_some() {
                                "Rebind…"
                            } else {
                                "Bind…"
                            };
                            if model_write_button(
                                ui,
                                bind_label,
                                library_available && snapshot.models_root.is_some(),
                                busy,
                            )
                            .clicked()
                            {
                                let mut picker =
                                    rfd::FileDialog::new().set_title(format!("Bind {label}"));
                                if let Some(root) = &snapshot.models_root {
                                    picker = picker.set_directory(root);
                                }
                                let path = if id == ComponentId::RotoSamSmall {
                                    picker.pick_file()
                                } else {
                                    picker.pick_folder()
                                };
                                if let Some(path) = path {
                                    self.start_runtime_locations_operation(
                                        ctx,
                                        format!("Binding {label}…"),
                                        move || {
                                            aetherflow_headless::runtime_locations::bind_component(
                                                id, &path,
                                            )
                                        },
                                    );
                                }
                            }
                            if ui
                                .add_enabled(
                                    !busy && bound_path.is_some(),
                                    egui::Button::new("Unbind"),
                                )
                                .clicked()
                            {
                                self.start_runtime_locations_operation(
                                    ctx,
                                    format!("Unbinding {label}…"),
                                    move || {
                                        aetherflow_headless::runtime_locations::unbind_component(id)
                                    },
                                );
                            }
                            if id != ComponentId::ZImageModel
                                && ui
                                    .add_enabled(
                                        !busy && bound_path.is_some(),
                                        egui::Button::new("Verify"),
                                    )
                                    .clicked()
                            {
                                self.start_runtime_locations_operation(
                                    ctx,
                                    format!("Verifying {label}…"),
                                    move || {
                                        aetherflow_headless::runtime_locations::verify_component(id)
                                    },
                                );
                            }
                            if id != ComponentId::ZImageModel {
                                if let Some(component) = library_component {
                                    let mut enabled = component.enabled;
                                    let response =
                                        component_enabled_checkbox(ui, id, &mut enabled, busy);
                                    if response.changed() {
                                        self.start_model_library_operation(
                                            ctx,
                                            format!("Updating {}…", label),
                                            move || {
                                                aetherflow_headless::model_library::set_enabled(
                                                    id, enabled,
                                                )
                                            },
                                        );
                                    }
                                }
                            }
                        });
                        egui::CollapsingHeader::new(format!("{label} details"))
                            .id_salt(("runtime-component-details", format!("{id:?}")))
                            .default_open(false)
                            .show(ui, |ui| {
                                if let Some(component) = snapshot
                                    .components
                                    .iter()
                                    .find(|component| component.id == id)
                                {
                                    ui.small(component.detail.as_str());
                                    if let Some(path) = &component.path {
                                        ui.small(path.display().to_string());
                                        if library
                                            .as_ref()
                                            .and_then(|library| library.library_root.as_ref())
                                            .is_some_and(|root| !path.starts_with(root))
                                        {
                                            ui.weak(
                                                "Outside selected library · not included in backup",
                                            );
                                        }
                                    }
                                    if let Some(bytes) = component.bytes {
                                        ui.small(format!(
                                            "Reported size: {:.1} MiB",
                                            bytes as f64 / 1_048_576.
                                        ));
                                    }
                                } else {
                                    ui.small("No binding");
                                }
                            });
                    }
                    egui::CollapsingHeader::new("Legacy Z-Image model details")
                        .default_open(false)
                        .show(ui, |ui| {
                            if let Some(component) = snapshot
                                .components
                                .iter()
                                .find(|component| component.id == ComponentId::ZImageModel)
                            {
                                ui.weak(
                                    if component.path.is_some()
                                        && component.status == ComponentStatus::Missing
                                    {
                                        "Unavailable"
                                    } else {
                                        runtime_location_status_label(component.status)
                                    },
                                );
                                ui.small(
                                    "Legacy Image Generator is controlled by its accepted package.",
                                );
                                ui.small(component.detail.as_str());
                                if let Some(path) = &component.path {
                                    ui.small(path.display().to_string());
                                }
                            }
                        });
                    ui.separator();
                    ui.strong("Caption operations");
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Transcribe");
                        ui.weak(runtime_location_status_label(snapshot.caption_transcribe));
                        ui.label("Translate");
                        ui.weak(runtime_location_status_label(snapshot.caption_translate));
                    });
                } else if self.roto.runtime_locations_error.is_none() {
                    ui.weak("Loading profile bindings…");
                }
            });
        if let Some(label) = &self.roto.runtime_locations_busy {
            ui.weak(label);
        }
        if let Some(error) = &self.roto.runtime_locations_error {
            ui.colored_label(Color32::from_rgb(255, 160, 120), error);
            if ui
                .add_enabled(!busy, egui::Button::new("Retry settings check"))
                .clicked()
            {
                self.roto.runtime_locations = None;
                self.roto.runtime_locations_force_check = true;
            }
        }
    }

    fn warm_view_key(&self) -> Option<(u64, String, String, String)> {
        let (comp,layer)=self.alpha.item_layer.as_ref()?;
        let snap=self.session.snapshot();
        if self.tracking.viewing || (!self.alpha.item_view && !self.alpha.item_window && !self.ux.split_item) {
            return None;
        }
        let layer_ref=snap.document.compositions.iter().find(|c|&c.id==comp)?
            .layers.iter().find(|l|&l.id==layer)?;
        if !layer_ref.effects.iter().any(|effect| effect.kind=="roto_brush" && effect.enabled) { return None; }
        let source=layer_ref.source.clone()?;
        Some((snap.session_id,comp.clone(),layer.clone(),source))
    }
    pub(super) fn prewarm_explicit_roto_entry(&mut self) {
        self.request_roto_entry_prewarm(false);
    }
    fn request_roto_entry_prewarm(&mut self, brush_down: bool) {
        let Some(key) = self.warm_view_key() else { return; };
        let same_attempt = self.roto.entry_attempt.as_ref().filter(|(old, _)| old == &key);
        let lease_live = self.roto.entry_prewarm.as_ref().is_some_and(|(old, lease, _)| {
            old == &key && lease.is_live()
        });
        if lease_live || same_attempt.is_some_and(|(_, at)| {
            !brush_down || at.elapsed() < Duration::from_millis(750)
        }) {
            return;
        }
        if same_attempt.is_none() {
            self.roto.viewer_prime_attempted = false;
            self.roto.viewer_prime.take();
        }
        self.roto.entry_prewarm.take();
        let entered = Instant::now();
        self.roto.entry_attempt = Some((key.clone(), entered));
        self.roto.entry_visible_logged = false;
        self.roto.entry_stroke_logged = false;
        self.roto.entry_prewarm = aetherflow_headless::roto_broker::prewarm_studio_roto()
            .map(|lease| (key, lease, entered));
    }

    pub(super) fn reset_roto_for_detached_layer(&mut self, composition: &str, layer: &str) {
        if !self.alpha.item_layer.as_ref().is_some_and(|(c, l)| c == composition && l == layer) {
            return;
        }
        self.end_roto_viewer_transport();
        self.pause_roto_viewer();
        self.cancel_roto_gpu_preview();
        self.discard_provisional_roto();
        self.roto.init_key = None;
        self.roto.debounce = None;
        self.roto.scrub_attempt = None;
        self.roto.analysis_failure = None;
        self.roto.stroke = None;
        self.roto.stroke_key.clear();
        self.roto.active.clear();
        self.roto.entry_attempt = None;
        self.roto.entry_prewarm.take();
        self.roto.viewer_prime_attempted = false;
        self.roto.viewer_prime.take();
        // Keep the worker receiver until it is drained: poll_roto rejects
        // old document revisions and can clean any uncommitted result files.
        if let Some(job) = &self.roto.job {
            if job.revision != self.session.revision() {
                job.cancel.store(true, Ordering::Release);
            }
        }
    }

    pub(super) fn cancel_roto_gpu_preview(&mut self) {
        if let Some(cancel) = self.roto.preview_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.roto.preview = None;
                    self.roto.preview_request_key = None;
        self.roto.preview_key.clear();
        self.roto.shown_key.clear();
        self.roto.painted_matte = None;
        self.roto.native_texture = None;
    }

    fn ensure_roto_capability_check(&mut self, ctx: &egui::Context) {
        if !self.roto.capability_check_started {
            self.roto.capability_check_started = true;
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.capability_check = Some(rx);
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name("roto-capability-check".into())
                .spawn(move || {
                    let result = aetherflow_headless::roto_broker::capability_status()
                        .map_err(|error| error.to_string());
                    let _ = tx.send(result);
                    ctx.request_repaint();
                })
                .ok();
        }
        self.poll_roto_capability_result(ctx);
    }

    fn poll_roto_capability_result(&mut self, ctx: &egui::Context) {
        if self.roto.capability.is_none() {
            let received = self
                .roto
                .capability_check
                .as_ref()
                .map(mpsc::Receiver::try_recv);
            if let Some(received) = received {
                match received {
                    Ok(result) => {
                        self.roto.capability = Some(result);
                        self.roto.capability_check = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(200));
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.roto.capability =
                            Some(Err("The signed MPS helper check did not complete".into()));
                        self.roto.capability_check = None;
                    }
                }
            }
        }
    }

    fn gpu_roto_available(&self) -> bool {
        capability_ready(self.roto.capability.as_ref())
    }

    fn gpu_roto_status(&self) -> String {
        match &self.roto.capability {
            None => "Checking the signed MPS Roto helper…".into(),
            Some(Ok(capability)) if capability_ready(self.roto.capability.as_ref()) => {
                format!(
                    "MPS inference · GPU source prep and matte refinement · {} · {}",
                    capability.bundle_identifier,
                    &capability.helper_sha256[..12]
                )
            }
            Some(Ok(_)) => {
                "GPU Roto unavailable: requires the signed MPS helper, MPS mps:0, Torch 2.5.1, and operator fallback disabled."
                    .into()
            }
            Some(Err(reason)) => {
                format!("GPU Roto unavailable: {reason}. Install or update the signed MPS Roto helper; CPU analysis is not available.")
            }
        }
    }

    pub(super) fn default_creative_model_check_running(&self) -> bool {
        self.roto.creative_default_rx.is_some()
    }

    pub(super) fn retry_default_creative_model(&mut self) {
        if !self.default_creative_model_check_running() {
            self.roto.creative_default_started=false;
        }
    }

    pub(super) fn poll_default_creative_model(&mut self, ctx: &egui::Context, eligible: bool) -> Option<Result<(PathBuf,u64),String>> {
        if let Some(rx)=&self.roto.creative_default_rx {
            // A busy UI or temporarily closed panel may delay consumption.
            // Don't lose a verified offline result just because one poll can't launch.
            if !eligible {
                return None;
            }
            match rx.try_recv() {
                Ok((session, result)) => {
                    self.roto.creative_default_rx=None;
                    if session!=self.session.session_id() {
                        self.roto.creative_default_started=false;
                        ctx.request_repaint();
                        return None;
                    }
                    return Some(result.and_then(|root| root.map(|path|(path,session))
                        .ok_or_else(||"Local model or bundled runtime is missing. Open Setup to check what’s installed.".into())));
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(_) => {
                    self.roto.creative_default_rx=None;
                    return Some(Err("The local model verification didn’t finish.".into()));
                }
            }
            return None;
        }
        if !eligible || self.roto.creative_default_started || self.roto.creative_model_install.is_some()
            || self.roto.runtime_locations_busy.is_some() {
            return None;
        }
        self.roto.creative_default_started=true;
        let session=self.session.session_id();
        let (tx,rx)=mpsc::sync_channel(1);
        self.roto.creative_default_rx=Some(rx);
        let repaint=ctx.clone();
        std::thread::spawn(move || {
            let control=aetherflow_headless::runtime_locations::creative_models::AssistantInstallControl::default();
            let result=aetherflow_headless::agents::qwen::LocalQwen::prepare_bundled_default(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")), &control);
            let _=tx.send((session,result));
            repaint.request_repaint();
        });
        None
    }

    pub(super) fn take_creative_model_preflight(&mut self) -> Option<(PathBuf, u64)> {
        self.roto.creative_model_preflight_pending.take()
    }

    pub(super) fn open_creative_chat_from_runtime_manager(&mut self) {
        self.enter_ready_creative_chat();
        self.roto.manager_open = false;
    }

    pub(super) fn creative_model_setup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, from_manager: bool) {
        use aetherflow_headless::runtime_locations::creative_models as models;
        use std::path::Path;

        ui.strong("Qwen 3.5 9B · Creative Assistant");
        if self.creative_model_check_running() {
            ui.spinner();
            ui.small("Running a short local readiness check with no project data.");
            if ui.small_button("Cancel readiness check").clicked() {
                self.cancel_creative_model_check();
            }
            return;
        }
        if let Some((control, total, _)) = &self.roto.creative_model_install {
            let verified = control.verified_bytes();
            ui.add(
                egui::ProgressBar::new(verified as f32 / *total as f32)
                    .text(format!("{verified} of {total} bytes verified")),
            );
            if control.is_cancelled() {
                ui.label("Cancelling model setup…");
            } else {
                ui.label("Checking or downloading the current file.");
                if ui.button("Cancel model setup").clicked() {
                    control.cancel();
                }
            }
            return;
        }
        if self.roto.creative_model_preflight_pending.is_some() {
            ui.label("Model files verified. Waiting for the current task before checking readiness.");
            return;
        }
        let ready = self.creative_model_ready();
        if ready && from_manager && ui.button("Open Creative Assistant").clicked() {
            self.open_creative_chat_from_runtime_manager();
        }
        let offer = match models::assistant_install_offer() {
            Ok(offer) => offer,
            Err(error) => {
                ui.label(error);
                if !from_manager && ui.button("Open Runtime Manager").clicked() {
                    self.roto.manager_open = true;
                }
                return;
            }
        };
        ui.small(format!(
            "Model files: {} bytes · estimated download: {} bytes · destination: {}",
            offer.artifact_bytes,
            offer.download_bytes,
            offer.library.display()
        ));
        ui.small("Apple Silicon Mac · 12 GiB of available memory for reasoning · download space plus 2 GiB reserve");
        ui.small("Source: Ollama registry · pinned manifest and SHA-256 verification · license included in the model package");
        let mut python =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tooling/generation/venv/bin/python");
        if cfg!(debug_assertions) {
            if let Some(path) = std::env::var_os("AETHERFLOW_LOCAL_AGENT_PYTHON") {
                python = path.into();
            }
        }
        let runtime_available = aetherflow_headless::agents::qwen::LocalQwen::runtime_present(
            Path::new(env!("CARGO_MANIFEST_DIR")),
            &python,
            models::MODEL,
        );
        let disk_available = offer.available_bytes >= offer.required_bytes;
        if !runtime_available {
            ui.label("This build is missing the bundled local runtime. Use an Apple Silicon Studio package that includes the Creative Assistant runtime. Existing model files stay in your library.");
        }
        let detected = offer.manifest_present && offer.download_bytes == 0;
        if !disk_available && !detected {
            ui.label("Free space or select another folder in Runtime Manager → Library folder & backups.");
        }
        if detected {
            ui.small("Model files detected. Verify & Use checks them and runs a short local readiness request without downloading.");
        }
        let busy = self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.library_check.is_some()
            || self.roto.backup_job.is_some()
            || self.capability_agent_busy();
        if ui
            .add_enabled(
                runtime_available && (disk_available || detected) && !busy,
                egui::Button::new(if ready && detected {
                    "Recheck local readiness"
                } else if detected {
                    "Verify & Use"
                } else {
                    "Download & Use"
                }),
            )
            .clicked()
        {
            self.roto.creative_model_preflight_pending = None;
            let session = self.session.session_id();
            let control = Arc::new(models::AssistantInstallControl::default());
            let worker_control = control.clone();
            let library = offer.library;
            self.start_runtime_locations_operation(
                ctx,
                "Preparing Creative Assistant model",
                move || {
                    aetherflow_headless::agents::qwen::LocalQwen::verify_setup_runtime(
                        Path::new(env!("CARGO_MANIFEST_DIR")), &python, models::MODEL,
                        worker_control.cancellation(),
                    )?;
                    models::install_assistant_model(&library, &worker_control, !detected)
                },
            );
            if self.roto.runtime_locations_busy.is_some() {
                self.roto.creative_model_install = Some((control, offer.artifact_bytes, session));
            }
        }
        if let Some(error) = &self.roto.runtime_locations_error {
            ui.label(error);
        }
        if from_manager && !self.creative_model_readiness_status().is_empty() {
            ui.small(self.creative_model_readiness_status());
        }
    }

    pub(super) fn runtime_manager_window(&mut self, ctx: &egui::Context) {
        self.poll_runtime_locations(ctx);
        self.poll_model_library(ctx);
        if !self.roto.manager_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Runtime Manager")
            .vscroll(true)
            .open(&mut open)
            .default_width(1000.)
            .default_height(740.)
            .show(ctx, |ui| {
                self.runtime_manager(ui, ctx);
            });
        self.roto.manager_open &= open;
    }
    pub(super) fn runtime_manager(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let previous_style = ui.style().clone();
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.));
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.));
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.));
        self.ensure_roto_capability_check(ctx);
        self.poll_caption_package(ctx);
        let project_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let pilot_root = runtime_catalog::pilot_root(
            self.roto
                .library_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.library_root.clone()),
        );
        let local_store_root = self
            .roto
            .library_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.library_root.clone())
            .unwrap_or_default();
        let catalog = runtime_catalog::snapshot(
            ctx,
            project_root.clone(),
            pilot_root.clone(),
            local_store_root.clone(),
        );
        let location = roto_runtime::location();
        let copies = roto_runtime::model_copies();
        let language_status = aetherflow_headless::language::runtime_status();
        let language_bytes =
            language_status.transcription_bytes + language_status.translation_bytes;
        let speech_model_available =
            language_status.available(aetherflow_headless::language::Operation::Transcribe);
        let translation_model_available =
            language_status.available(aetherflow_headless::language::Operation::Translate);
        let generation_location = aetherflow_headless::generation::location();
        let (legacy_image_available, _legacy_hdri_available) = generation_location
            .as_ref()
            .ok()
            .map(|(worker, _)| {
                let accepted_root = worker.parent().and_then(std::path::Path::parent);
                (
                    accepted_root.is_some_and(|root| {
                        aetherflow_headless::generation::operation_available(root, "image_generate")
                    }),
                    accepted_root.is_some_and(|root| {
                        aetherflow_headless::generation::operation_available(root, "hdri_generate")
                    }),
                )
            })
            .unwrap_or((false, false));
        let hdri_status=aetherflow_headless::generation::hdri_runtime::status();
        let hdri_model_available=hdri_status.ready;
        if hdri_status.message.starts_with("Checking"){ctx.request_repaint_after(std::time::Duration::from_millis(200));}
        let locations = self.roto.runtime_locations.clone();
        let library = self.roto.library_snapshot.clone();
        let enabled_status = |id| {
            library.as_ref().and_then(|snapshot| {
                snapshot
                    .components
                    .iter()
                    .find(|component| component.id == id)
                    .map(|component| component.enabled)
            })
        };
        let flux_enabled =
            enabled_status(aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel)
                .zip(enabled_status(
                    aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime,
                ))
                .map(|(model, runtime)| model && runtime);
        let captions_enabled =
            enabled_status(aetherflow_headless::runtime_locations::ComponentId::CaptionPackage);
        let roto_enabled =
            enabled_status(aetherflow_headless::runtime_locations::ComponentId::RotoSamSmall);
        let selected_image_provider = locations
            .as_ref()
            .map(|snapshot| snapshot.image_provider)
            .unwrap_or_default();
        let component_status = |id| {
            locations
                .as_ref()
                .and_then(|snapshot| {
                    snapshot
                        .components
                        .iter()
                        .find(|component| component.id == id)
                })
                .map_or(
                    aetherflow_headless::runtime_locations::ComponentStatus::Missing,
                    |component| component.status,
                )
        };
        let flux_image_available = flux_image_available(
            component_status(aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel),
            component_status(aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime),
        );
        let image_model_available = match selected_image_provider {
            aetherflow_headless::runtime_locations::ImageProvider::LegacySelectedPackage => {
                legacy_image_available
            }
            aetherflow_headless::runtime_locations::ImageProvider::Flux2Klein => {
                flux_image_available && flux_enabled == Some(true)
            }
        };
        let hdri_model_installed = hdri_status.installed;
        let captions_status = enabled_availability(
            runtime_availability(
                usize::from(language_status.worker_available)
                    + usize::from(speech_model_available)
                    + usize::from(translation_model_available),
                3,
            ),
            captions_enabled,
        );
        let helper_ready = capability_ready(self.roto.capability.as_ref());
        let valid_legacy_model = copies
            .as_ref()
            .is_ok_and(|copies| copies.iter().any(|copy| copy.bytes == 184_416_285));
        let roto_status = enabled_availability(
            roto_runtime_availability(
                aetherflow_headless::plugin_api::plugin_execution_policy(),
                helper_ready,
                location.is_ok(),
                if aetherflow_headless::plugin_api::plugin_execution_policy()
                    == aetherflow_headless::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired
                {
                    matches!(
                        component_status(
                            aetherflow_headless::runtime_locations::ComponentId::RotoSamSmall
                        ),
                        aetherflow_headless::runtime_locations::ComponentStatus::Verified
                            | aetherflow_headless::runtime_locations::ComponentStatus::Qualified
                    )
                } else {
                    valid_legacy_model
                },
            ),
            roto_enabled,
        );
        let generation_status = if selected_image_provider
            == aetherflow_headless::runtime_locations::ImageProvider::Flux2Klein
        {
            match flux_enabled {
                Some(false) => {
                    if hdri_model_available {
                        RuntimeAvailability::Partial
                    } else {
                        RuntimeAvailability::Disabled
                    }
                }
                None => RuntimeAvailability::Checking,
                Some(true) => runtime_availability(
                    usize::from(image_model_available) + usize::from(hdri_model_available),
                    2,
                ),
            }
        } else {
            runtime_availability(
                usize::from(image_model_available) + usize::from(hdri_model_available),
                2,
            )
        };
        let bytes = copies
            .as_ref()
            .map(|copies| copies.iter().map(|copy| copy.bytes).sum::<u64>());
        let ready_count = [captions_status, roto_status, generation_status]
            .iter()
            .filter(|status| **status == RuntimeAvailability::Ready)
            .count();
        let storage = bytes
            .as_ref()
            .map(|n| format!("{:.1} MiB", (*n + language_bytes) as f64 / 1048576.))
            .unwrap_or_else(|_| "Unavailable".into());
        let ready = format!("{ready_count} / 3 managed ready");
        let ready_status = if ready_count == 3 {
            RuntimeAvailability::Ready
        } else if ready_count > 0 {
            RuntimeAvailability::Partial
        } else {
            RuntimeAvailability::Missing
        };
        let tile_columns = if ui.available_width() >= 600. { 4 } else { 2 };
        let tile_width =
            (ui.available_width() - (tile_columns - 1) as f32 * 8.).max(0.) / tile_columns as f32;
        ui.columns(tile_columns, |columns| {
            for (index, (title, value, status)) in [
                (
                    "AETHERFLOW",
                    include_str!("../../../APP_VERSION").trim(),
                    None,
                ),
                ("SAM & CAPTION FILES", storage.as_str(), None),
                ("MANAGED GROUPS", ready.as_str(), Some(ready_status)),
                ("PROCESSING", "Offline · on demand", None),
            ]
            .into_iter()
            .enumerate()
            {
                let column = &mut columns[index % tile_columns];
                egui::Frame::new()
                    .fill(Color32::from_rgb(43, 47, 53))
                    .stroke(egui::Stroke::new(1., Color32::from_rgb(58, 64, 73)))
                    .corner_radius(7.)
                    .inner_margin(egui::Margin::symmetric(7, 8))
                    .show(column, |ui| {
                        ui.set_min_width((tile_width - 14.).max(0.));
                        ui.vertical(|ui| {
                            ui.small(egui::RichText::new(title).weak());
                            if let Some(status) = status {
                                ui.colored_label(
                                    status.color(),
                                    egui::RichText::new(value).strong(),
                                );
                            } else {
                                ui.strong(value);
                            }
                        });
                    });
            }
        });
        ui.add_space(8.);
        self.runtime_install_cards(ui, ctx);
        egui::CollapsingHeader::new("Creative Assistant local model")
            .default_open(true)
            .show(ui, |ui| self.creative_model_setup(ui, ctx, true));
        ui.add_space(12.);
        egui::CollapsingHeader::new("Library folder & backups")
            .default_open(false)
            .show(ui, |ui| self.model_library_controls(ui, ctx));
        egui::CollapsingHeader::new("Advanced · providers, bindings & verification")
            .default_open(false)
            .show(ui, |ui| self.runtime_locations_controls(ui, ctx));
        ui.add_space(8.);
        egui::CollapsingHeader::new("Image & HDRI")
            .default_open(false)
            .show(ui, |ui| {
                runtime_card(ui, "Image Generation", generation_status, |ui| {
                    match selected_image_provider {
                        aetherflow_headless::runtime_locations::ImageProvider::Flux2Klein => {
                            runtime_component_status_row(
                                ui,
                                "Selected · FLUX.2 Klein model",
                                component_status(aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel),
                                locations.as_ref().is_some_and(|snapshot| snapshot.components.iter().any(|component| component.id == aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel && component.path.is_some())),
                                enabled_status(aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel),
                            );
                            runtime_component_status_row(
                                ui,
                                "MFLUX runtime",
                                component_status(aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime),
                                locations.as_ref().is_some_and(|snapshot| snapshot.components.iter().any(|component| component.id == aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime && component.path.is_some())),
                                enabled_status(aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime),
                            );
                            ui.weak("Verified files do not imply an inference run.");
                        }
                        aetherflow_headless::runtime_locations::ImageProvider::LegacySelectedPackage => {
                            runtime_component_gpu_row(
                                ui,
                                "Selected · Legacy Image Generator package",
                                legacy_image_available,
                                legacy_image_available,
                                "Package acceptance is separate from model folder discovery.",
                            );
                        }
                    }
                    runtime_component_gpu_row(
                        ui,
                        "HDRI Generator",
                        hdri_model_installed,
                        hdri_model_available,
                        "Separate from the selected image provider.",
                    );
                    ui.small(&hdri_status.message);
                    if ui
                        .button("Select Legacy Package…")
                        .on_hover_text("Choose a verified package already on this Mac.")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.status = match aetherflow_headless::generation::select(&path) {
                                Ok(()) => "Generation package selected".into(),
                                Err(e) => e,
                            };
                        }
                    }
                    ui.small("Find both nodes in the Generation library.");
                });
                ui.separator();
                ui.strong("Storyboard image model");
                if let Some(catalog) = &catalog {
                    runtime_catalog_row(ui, &catalog.flux);
                    ui.add_enabled_ui(catalog.storyboard_open_available, |ui| {
                        if ui.button("Open Storyboard…").clicked() {
                            #[cfg(target_os = "macos")]
                            {
                                self.storyboard.open = true;
                            }
                        }
                    });
                } else {
                    ui.weak("Checking Storyboard image model…");
                }
            });
        egui::CollapsingHeader::new("Storyboard & Video")
            .default_open(false)
            .show(ui, |ui| {
                ui.strong("Storyboard pilot models");
                ui.separator();
                if let Some(catalog) = &catalog {
                    runtime_catalog_row(ui, &catalog.creative_model);
                    if ui.add_enabled(self.roto.runtime_locations_busy.is_none() && self.roto.library_busy.is_none() && self.roto.library_check.is_none() && self.roto.backup_job.is_none() && !local_store_root.as_os_str().is_empty(),egui::Button::new("Install / verify Qwen3.5 9B")).clicked(){
                        self.start_runtime_locations_operation(ctx,"Installing / verifying Qwen3.5 9B (6.6GB)",aetherflow_headless::runtime_locations::creative_models::install_configured);
                    }
                    runtime_catalog_row(ui, &catalog.mistral_model);
                    if ui.add_enabled(self.roto.runtime_locations_busy.is_none() && self.roto.library_busy.is_none() && self.roto.library_check.is_none() && self.roto.backup_job.is_none() && !local_store_root.as_os_str().is_empty(), egui::Button::new("Install / verify Mistral Small 3.2 24B")).clicked() {
                        self.start_runtime_locations_operation(ctx, "Installing / verifying Mistral Small 3.2 24B (15.2GB)", || aetherflow_headless::runtime_locations::creative_models::install_configured_model(aetherflow_headless::runtime_locations::creative_models::MISTRAL_MODEL));
                    }
                    ui.small("Explicit download into the selected model library; verifies pinned files. No model is loaded or selected automatically.");
                    runtime_catalog_row(ui, &catalog.planner_model);
                    runtime_catalog_row(ui, &catalog.planner_workflow);
                    runtime_catalog_row(ui, &catalog.ltx);
                    runtime_catalog_row(ui, &catalog.t5);
                    runtime_catalog_row(ui, &catalog.rife);
                } else {
                    ui.weak("Scanning known local paths…");
                }
                ui.small("File and adapter checks only; inference has not been verified here.");
            });
        egui::CollapsingHeader::new("Other local models")
            .default_open(false)
            .show(ui, |ui| {
                if let Some(catalog) = &catalog {
                    let store = &catalog.local_store;
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{} entries", store.models.len()));
                        ui.weak(store.status);
                    });
                    if store.models.is_empty() {
                        ui.small("No top-level model entries were detected.");
                    }
                    for model in &store.models {
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            ui.make_persistent_id(("local-model", &model.path)),
                            false,
                        )
                        .show_header(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&model.name);
                                ui.weak(model.status);
                            });
                        })
                        .body_unindented(|ui| {
                                ui.small(model.path.display().to_string());
                                if let Some(resolved) = &model.resolved_path {
                                    ui.small(format!("Target: {}", resolved.display()));
                                }
                            });
                    }
                    if store.truncated {
                        ui.small("List limited to 128 top-level entries.");
                    }
                    if !store.root.as_os_str().is_empty() {
                        egui::CollapsingHeader::new("Store path")
                            .default_open(false)
                            .show(ui, |ui| ui.small(store.root.display().to_string()));
                    }
                    ui.small("Discovery is read-only. Enabled components allow new jobs; they are not kept loaded in memory.");
                } else {
                    ui.weak("Scanning the bounded local model catalog…");
                }
            });
        egui::CollapsingHeader::new("Captions")
            .default_open(false)
            .show(ui, |ui| {
                runtime_card(ui, "Speech & translation", captions_status, |ui| {
                    runtime_component_enabled_row(
                        ui,
                        "Speech · Whisper Tiny",
                        speech_model_available,
                        captions_enabled,
                    );
                    runtime_component_enabled_row(
                        ui,
                        "Translation · OPUS English to Spanish",
                        translation_model_available,
                        captions_enabled,
                    );
                    if captions_enabled == Some(true) {
                        ui.small(format!(
                            "Whisper {:.1} MiB · OPUS {:.1} MiB",
                            language_status.transcription_bytes as f64 / 1_048_576.,
                            language_status.translation_bytes as f64 / 1_048_576.
                        ));
                    }
                    self.caption_runtime_controls(ui, ctx, language_status);
                });
            });
        egui::CollapsingHeader::new("Roto Brush")
            .default_open(false)
            .show(ui, |ui| {
                runtime_card(ui, "SAM 2.1 Small", roto_status, |ui| {
                    let sandbox_required = aetherflow_headless::plugin_api::plugin_execution_policy()
                        == aetherflow_headless::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired;
                    ui.horizontal(|ui| {
                        if roto_enabled == Some(false) {
                            ui.colored_label(Color32::from_rgb(160, 168, 180), "Disabled · new jobs blocked");
                        } else if roto_enabled.is_none() {
                            ui.weak("Checking enabled state…");
                        }
                        if sandbox_required {
                            let helper_label = match self.roto.capability.as_ref() {
                                Some(Ok(_)) if helper_ready => "Signed helper runtime: Ready",
                                Some(_) => "Signed helper runtime: Unavailable",
                                None => "Signed helper runtime: Checking",
                            };
                            ui.label(helper_label);
                        } else {
                            ui.label(if valid_legacy_model {
                                "Legacy SAM model: Valid file detected"
                            } else {
                                "Legacy SAM model: Unavailable"
                            });
                        }
                        ui.weak(format!(
                            "Legacy worker {}",
                            if location.is_ok() { "ready" } else { "unavailable" }
                        ));
                    });
                    if sandbox_required {
                        ui.small("The signed helper uses the verified SAM checkpoint connected above. Install model downloads and connects it automatically.");
                    }
                    if let Some(Err(error)) = &self.roto.capability {
                        ui.weak(format!("Helper check: {error}"));
                    }
                    if !copies.as_ref().is_ok_and(|copies| !copies.is_empty()) {
                        ui.small(if sandbox_required {
                            "No separate legacy model copy is configured."
                        } else {
                            "No valid SAM model file is installed."
                        });
                    }
                    if let Ok(copies) = &copies {
                        if !copies.is_empty() {
                            egui::CollapsingHeader::new("Legacy model copies")
                                .default_open(false)
                                .show(ui, |ui| {
                                    for copy in copies {
                                        ui.horizontal(|ui| {
                                            ui.label(if copy.active {
                                                "SAM 2.1 Small · legacy active"
                                            } else {
                                                "SAM 2.1 Small · legacy"
                                            });
                                            ui.weak(format!(
                                                "{:.1} MiB",
                                                copy.bytes as f64 / 1_048_576.
                                            ));
                                            if copy.removable
                                                && ui
                                                    .add_enabled(
                                                        self.roto.job.is_none(),
                                                        egui::Button::new("Uninstall"),
                                                    )
                                                    .clicked()
                                            {
                                                self.start_roto_job(ctx, |_, _, _| {
                                                    roto_runtime::remove_imported_model()?;
                                                    Ok(Outcome::Model(
                                                        "Imported model removed".into(),
                                                    ))
                                                });
                                            }
                                        });
                                    }
                                });
                        }
                    }
                    let library_available = model_writes_available(self.roto.library_snapshot.as_ref());
                    if model_write_button(
                        ui,
                        "Install legacy model…",
                        library_available,
                        self.roto.job.is_some(),
                    )
                        .on_hover_text("For current signed builds, use Install model in the model cards above.")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Select SAM 2.1 Small package")
                            .pick_folder()
                        {
                            self.start_roto_job(ctx, move |_, _, _| {
                                roto_runtime::import_model(&path)?;
                                Ok(Outcome::Model("SAM 2.1 Small installed".into()))
                            });
                        }
                    }
                    if roto_runtime::process_status() == "Running"
                        && ui
                            .add_enabled(self.roto.job.is_none(), egui::Button::new("Stop worker"))
                            .clicked()
                    {
                        roto_runtime::shutdown();
                        self.status = "Roto worker stopped".into();
                    }
                    ui.small("Frozen mattes remain available without the model.");
                });
            });
        ui.set_style(previous_style);
    }

    fn runtime_install_cards(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use aetherflow_headless::runtime_locations::{self, ComponentId, ComponentStatus};
        let locations = self.roto.runtime_locations.clone();
        let busy = self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.library_check.is_some()
            || self.roto.backup_job.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.roto.runtime_search)
                    .hint_text("Search components")
                    .desired_width(230.),
            );
            if ui
                .add_enabled(!busy, egui::Button::new("Refresh status"))
                .clicked()
            {
                self.roto.runtime_locations = None;
                self.roto.runtime_locations_force_check = true;
                self.roto.library_snapshot = None;
                self.roto.library_force_check = true;
                let root = locations
                    .as_ref()
                    .and_then(|snapshot| snapshot.models_root.clone());
                runtime_catalog::refresh(
                    ctx,
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")),
                    runtime_catalog::pilot_root(root.clone()),
                    root.unwrap_or_default(),
                );
            }
        });
        if let Some(root) = locations
            .as_ref()
            .and_then(|snapshot| snapshot.models_root.as_ref())
        {
            ui.horizontal_wrapped(|ui| {
                ui.small("MODEL FOLDER");
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(root.display().to_string())
                            .small()
                            .weak(),
                    )
                    .wrap(),
                );
                if ui.small_button("Copy path").clicked() {
                    ctx.copy_text(root.display().to_string());
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Change…").small())
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Choose AetherFlow Model Library")
                        .set_directory(root)
                        .pick_folder()
                    {
                        self.start_model_library_operation(
                            ctx,
                            "Saving library folder…",
                            move || aetherflow_headless::model_library::choose_root(&path),
                        );
                    }
                }
            });
        }
        ui.small(
            "Choose a model below. Downloads stay in your AetherFlow library between app updates.",
        );
        ui.add_space(10.);
        ui.colored_label(
            Color32::from_rgb(174, 182, 194),
            egui::RichText::new("−   AI MODELS & RUNTIMES")
                .small()
                .strong(),
        );
        ui.add_space(6.);
        let query = self.roto.runtime_search.trim().to_lowercase();
        let cards = [
            (
                ComponentId::RotoSamSmall,
                "SAM 2.1 Small",
                "Roto Brush · segmentation · 176 MiB download · Apache 2.0",
            ),
            (
                ComponentId::Flux2KleinModel,
                "FLUX.2 Klein 4B",
                "Image generation · requires a compatible MFLUX runtime",
            ),
            (
                ComponentId::CaptionPackage,
                "Speech & translation",
                "Whisper Tiny · OPUS English to Spanish",
            ),
            (
                ComponentId::MfluxRuntime,
                "MFLUX runtime",
                "Python environment for FLUX image generation",
            ),
        ];
        let visible = cards
            .into_iter()
            .filter(|(_, name, detail)| {
                query.is_empty() || format!("{name} {detail}").to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        if visible.is_empty() {
            ui.weak("No matching components.");
        }
        let column_count = if ui.available_width() >= 620. { 2 } else { 1 };
        for row in visible.chunks(column_count) {
            ui.columns(column_count, |columns| {
                for (column, (id, title, detail)) in columns.iter_mut().zip(row.iter().copied()) {
                    let component = locations.as_ref().and_then(|snapshot| {
                        snapshot
                            .components
                            .iter()
                            .find(|component| component.id == id)
                    });
                    let availability = match component.map(|component| component.status) {
                        Some(ComponentStatus::Verified | ComponentStatus::Qualified) => {
                            RuntimeAvailability::Ready
                        }
                        Some(ComponentStatus::Detected) => RuntimeAvailability::Partial,
                        Some(_) => RuntimeAvailability::Missing,
                        None => RuntimeAvailability::Checking,
                    };
                    let label = match component.map(|component| component.status) {
                        Some(ComponentStatus::Verified) => "VERIFIED FILES",
                        Some(ComponentStatus::Qualified) => "QUALIFIED",
                        Some(ComponentStatus::Detected) => "DETECTED",
                        Some(ComponentStatus::RuntimeMissing) => "RUNTIME REQUIRED",
                        Some(ComponentStatus::Missing) => "NOT INSTALLED",
                        None => "CHECKING",
                    };
                    runtime_labeled_card(column, title, availability, label, |ui| {
                        ui.set_min_height(72.);
                        ui.label(egui::RichText::new(detail).small().weak());
                        if let Some(component) = component
                            .filter(|component| component.status != ComponentStatus::Missing)
                        {
                            ui.small(runtime_location_status_label(component.status));
                        }
                        ui.add_space(4.);
                        if id == ComponentId::RotoSamSmall {
                            if runtime_install_button(ui, "Install model", !busy).clicked() {
                                self.start_runtime_locations_operation(
                                    ctx,
                                    "Downloading & verifying SAM 2.1 Small…",
                                    || runtime_locations::install_model(ComponentId::RotoSamSmall),
                                );
                            }
                            ui.small("Downloads, verifies and connects the model automatically.");
                            ui.small("Roto processing also requires the signed Roto helper.");
                        } else if id == ComponentId::CaptionPackage {
                            self.caption_runtime_controls(
                                ui,
                                ctx,
                                aetherflow_headless::language::runtime_status(),
                            );
                            if self
                                .roto
                                .caption_package
                                .as_ref()
                                .is_some_and(|package| !package.payload_available)
                            {
                                ui.small("Install source unavailable in this app build.");
                            }
                        } else {
                            if runtime_install_button(ui, "Connect existing folder…", !busy)
                                .clicked()
                            {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title(format!("Connect {title}"))
                                    .pick_folder()
                                {
                                    self.start_runtime_locations_operation(
                                        ctx,
                                        format!("Connecting {title}…"),
                                        move || {
                                            runtime_locations::ensure_models_root()?;
                                            runtime_locations::bind_component(id, &path)
                                        },
                                    );
                                }
                            }
                            ui.small("Automatic download is not yet available for this component.");
                        }
                    });
                }
            });
            ui.add_space(8.);
        }
        if runtime_catalog::loading() {
            ui.small("Checking local model catalog…");
        }
        if let Some(label) = &self.roto.runtime_locations_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(label);
            });
        }
        if let Some(error) = &self.roto.runtime_locations_error {
            ui.colored_label(Color32::from_rgb(240, 178, 93), error);
        }
    }

    fn caption_runtime_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        runtime: aetherflow_headless::language::RuntimeStatus,
    ) {
        // Own this small snapshot so button callbacks can mutate `self` while
        // the row closures still read a consistent package status.
        let package = self.roto.caption_package.clone();
        let library_available = model_writes_available(self.roto.library_snapshot.as_ref());
        let payload_available = package
            .as_ref()
            .is_some_and(|status| status.payload_available);
        let package_state = package.as_ref().map(|status| status.managed.clone());
        let busy =
            self.roto.caption_package_busy || aetherflow_headless::language::caption_jobs_active();
        let damaged = matches!(
            package_state.as_ref(),
            Some(aetherflow_headless::caption_runtime::ManagedState::Damaged)
        );
        let repairable = matches!(
            package_state.as_ref(),
            Some(aetherflow_headless::caption_runtime::ManagedState::Repairable { .. })
        );
        for (component, label, operation, bytes) in [
            (
                aetherflow_headless::caption_runtime::CaptionComponent::Transcribe,
                "Transcribe · Whisper Tiny",
                aetherflow_headless::language::Operation::Transcribe,
                runtime.transcription_bytes,
            ),
            (
                aetherflow_headless::caption_runtime::CaptionComponent::Translate,
                "Translate · OPUS English to Spanish",
                aetherflow_headless::language::Operation::Translate,
                runtime.translation_bytes,
            ),
        ] {
            let installed = package
                .as_ref()
                .is_some_and(|status| status.has_component(component));
            let active_operation = self.roto.caption_component_operation;
            let status_text = match active_operation {
                Some((active, true)) if active == component => "Installing…".to_string(),
                Some((active, false)) if active == component => "Removing…".to_string(),
                _ if self.roto.caption_repair_operation => "Repairing…".to_string(),
                _ if package.is_none() => "Checking…".to_string(),
                _ if damaged => "Needs attention".to_string(),
                _ if repairable => "Needs repair".to_string(),
                _ if installed => format!("Installed · {:.0} MiB", bytes as f64 / 1_048_576.),
                _ if runtime.available(operation) => "Ready".to_string(),
                _ if payload_available => "Not installed".to_string(),
                _ if package
                    .as_ref()
                    .is_some_and(|status| status.payload_present) =>
                {
                    "Package unavailable".to_string()
                }
                _ => "Not included".to_string(),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                ui.small(status_text);
                if installed && !damaged && !repairable {
                    if ui.add_enabled(!busy, egui::Button::new("Remove")).clicked() {
                        self.start_caption_component_operation(ctx, component, false);
                    }
                } else if payload_available
                    && !damaged
                    && !repairable
                    && model_write_button(ui, "Install", library_available, busy).clicked()
                {
                    self.start_caption_component_operation(ctx, component, true);
                }
            });
        }
        if repairable {
            ui.horizontal_wrapped(|ui| {
                if model_write_button(ui, "Repair", library_available, busy).clicked() {
                    self.start_caption_repair(ctx);
                }
            });
        }
    }

    fn poll_caption_package(&mut self, ctx: &egui::Context) {
        let mut invalidate_runtime_readiness = false;
        if self.roto.caption_package.is_none()
            && self.roto.caption_package_check.is_none()
            && !self.roto.caption_package_busy
        {
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.caption_package_check = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(aetherflow_headless::language::caption_package_status());
                repaint.request_repaint();
            });
        }
        if let Some(rx) = &self.roto.caption_package_check {
            match rx.try_recv() {
                Ok(status) => {
                    self.roto.caption_package = Some(status);
                    self.roto.caption_package_check = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150))
                }
                Err(mpsc::TryRecvError::Disconnected) => self.roto.caption_package_check = None,
            }
        }
        if let Some(rx) = &self.roto.caption_package_operation {
            match rx.try_recv() {
                Ok(result) => {
                    self.roto.caption_package_operation = None;
                    self.roto.caption_package_busy = false;
                    self.roto.caption_component_operation = None;
                    self.roto.caption_repair_operation = false;
                    self.roto.caption_package = None;
                    self.status = result.unwrap_or_else(|error| error);
                    invalidate_runtime_readiness = true;
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.roto.caption_package_operation = None;
                    self.roto.caption_package_busy = false;
                    self.roto.caption_component_operation = None;
                    self.roto.caption_repair_operation = false;
                    self.roto.caption_package = None;
                    self.status = "Caption package operation did not complete".into();
                    invalidate_runtime_readiness = true;
                }
            }
        }
        if invalidate_runtime_readiness {
            self.invalidate_caption_runtime_readiness();
        }
    }

    fn start_caption_component_operation(
        &mut self,
        ctx: &egui::Context,
        component: aetherflow_headless::caption_runtime::CaptionComponent,
        install: bool,
    ) {
        if self.roto.caption_package_busy || aetherflow_headless::language::caption_jobs_active() {
            return;
        }
        self.roto.caption_package_busy = true;
        self.roto.caption_component_operation = Some((component, install));
        self.roto.caption_package = None;
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.caption_package_operation = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let component_label = match component {
                aetherflow_headless::caption_runtime::CaptionComponent::Transcribe => "Transcribe",
                aetherflow_headless::caption_runtime::CaptionComponent::Translate => "Translate",
            };
            let result = if install {
                aetherflow_headless::language::install_caption_component(component).map(|bytes| {
                    format!(
                        "{component_label} component installed · {:.0} MiB",
                        bytes as f64 / 1_048_576.
                    )
                })
            } else {
                aetherflow_headless::language::remove_caption_component(component)
                    .map(|()| format!("{component_label} component removed"))
            };
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn start_caption_repair(&mut self, ctx: &egui::Context) {
        if self.roto.caption_package_busy || aetherflow_headless::language::caption_jobs_active() {
            return;
        }
        self.roto.caption_package_busy = true;
        self.roto.caption_component_operation = None;
        self.roto.caption_repair_operation = true;
        self.roto.caption_package = None;
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.caption_package_operation = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = aetherflow_headless::language::repair_caption_package().map(|outcome| {
                if outcome.previous_copy_retained {
                    format!(
                        "Caption package repaired · {:.0} MiB · remaining archived files preserved",
                        outcome.bytes as f64 / 1_048_576.
                    )
                } else {
                    format!(
                        "Caption package repaired · {:.0} MiB",
                        outcome.bytes as f64 / 1_048_576.
                    )
                }
            });
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    pub(super) fn delete_roto_stroke(&mut self) {
        if let Some(o) = self.viewer_roto_object() {
            self.roto.active = o.id;
        }
        if let Some(mut o) = roto::read(&self.session.snapshot().document)
            .into_iter()
            .find(|o| o.id == self.roto.active)
        {
            if o.frames
                .iter()
                .any(|f| f.frame == self.roto_frame() && f.frozen)
            {
                self.status = "Unfreeze this frame before editing strokes".into();
                return;
            }
            if let Some(i) = o.strokes.iter().rposition(|s| s.frame == self.roto_frame()) {
                o.strokes.remove(i);
                roto::invalidate_forward(&mut o, self.roto_frame());
                self.commit_roto(o);
                self.queue_roto_analysis();
            }
        }
    }

    fn start_roto_job(
        &mut self,
        ctx: &egui::Context,
        run: impl FnOnce(
                Document,
                Arc<AtomicBool>,
                Arc<std::sync::Mutex<String>>,
            ) -> Result<Outcome, String>
            + Send
            + 'static,
    ) {
        if self.roto.job.is_some() {
            return;
        }
        let snap = self.session.snapshot();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(std::sync::Mutex::new("Starting".into()));
        let (c, p) = (cancel.clone(), progress.clone());
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = run(snap.document, c, p);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.roto.job = Some(Job {
            session: snap.session_id,
            revision: snap.revision,
            cancel,
            rx,
            progress,
        });
    }
    pub(super) fn discard_provisional_roto(&mut self) {
        self.roto.provisional = None;
        self.roto.final_display = None;
        // Free only on the next UI poll; this frame may already reference it.
    }

    pub(super) fn poll_roto(&mut self, ctx: &egui::Context) {
        if self.roto.provisional.as_ref().is_some_and(|pending| {
            let snapshot = self.session.snapshot();
            !pending.matches(snapshot.session_id, snapshot.revision, self.alpha.item_layer.as_ref(), self.roto_frame())
                || self.roto.job.as_ref().is_some_and(|job| job.cancel.load(Ordering::Acquire))
                || self.playing || self.roto.transport_active || self.gpu_device_lost.is_some()
                || !(self.alpha.item_view || self.ux.split_item || self.alpha.item_window)
                || pending.visible.as_ref().is_some_and(|overlay| !overlay.source_is_current())
        }) {
            self.discard_provisional_roto();
        }
        if self.roto.provisional.is_none() {
            self.clear_roto_provisional_gpu();
        }

        if self.roto.entry_attempt.as_ref().is_some_and(|(key, _)| {
            self.warm_view_key().as_ref() != Some(key)
        }) {
            self.roto.entry_attempt = None;
            self.roto.entry_prewarm.take();
            self.roto.viewer_prime_attempted = false;
            self.roto.viewer_prime.take();
        }
        if self.roto.viewer_prime.as_ref().is_some_and(|prime| {
            self.roto_frame() != prime.frame || self.playing || self.roto.transport_active
                || self.gpu_device_lost.is_some()
        }) {
            self.roto.viewer_prime.take();
        }
        // A project can open several minutes before the artist uses Roto.
        // Don't start a PyTorch device probe just because the editor is idle.
        self.poll_roto_capability_result(ctx);
        if self.roto.job.is_none() {
            if let Some((at, id, frame, session, revision)) = self.roto.debounce.clone() {
                let snap = self.session.snapshot();
                let current = snap.session_id == session && snap.revision == revision
                    && !self.roto.transport_active
                    && !(self.playing && self.alpha.item_layer.as_ref()
                        .is_some_and(|(comp, _)| comp == &snap.document.composition().id))
                    && self.roto_frame() == frame
                    && self.viewer_roto_object().is_some_and(|o| o.id == id);
                let ready = self.roto.capability.as_ref().map(|_| self.gpu_roto_available());
                match pending_roto_action(current, Instant::now() >= at, ready) {
                    PendingRotoAction::Keep => ctx.request_repaint_after(Duration::from_millis(50)),
                    PendingRotoAction::Discard => self.roto.debounce = None,
                    PendingRotoAction::Fail => {
                        self.roto.debounce = None;
                        if let Some(object) = self.viewer_roto_object() {
                            self.roto.analysis_failure = Some(((session, id, object.revision, frame), self.gpu_roto_status()));
                        }
                    }
                    PendingRotoAction::Start => {
                        self.roto.debounce = None;
                        if let Some(o) = self.viewer_roto_object() {
                            if let Some((first, last, seed, reverse)) = propagation_range(&o, frame) {
                                self.analyze_roto(ctx, o, first, last, seed, reverse);
                            }
                        }
                    }
                }
            }
        }

        if let Some(job) = &self.roto.job {
            let stale = job.session != self.session.snapshot().session_id
                || job.revision != self.session.revision();
            if stale {
                job.cancel.store(true, Ordering::Release);
            }
            let cancelled = job.cancel.load(Ordering::Acquire);
            match job.rx.try_recv() {
                Ok(result) => {
                    self.roto.job = None;
                    let finished_stroke = self.roto.provisional.take();
                    self.clear_roto_provisional_gpu();
                    let attempt = self.roto.analysis_attempt.take();
                    if let Ok(Outcome::Exported(message)) = &result {
                        self.status = message.clone();
                        return;
                    }
                    if let Ok(Outcome::Model(message)) = &result {
                        self.status = message.clone();
                        return;
                    }
                    if stale || cancelled {
                        // A canceled worker can finish before learning about Stop.
                        // Even then its staged files and matte must not be accepted.
                        if let Ok(Outcome::Analysis(done)) = result {
                            for a in done.assets {
                                if let Some(p) = a.path {
                                    let _ = std::fs::remove_file(p);
                                }
                            }
                        }
                        if self.roto.transport_matte_job == attempt {
                            self.roto.transport_matte_job = None;
                        }
                        self.status = if stale {
                            "Roto stopped because the project changed. The old result was discarded."
                        } else {
                            "Roto analysis stopped. No new matte was applied."
                        }.into();
                        return;
                    }
                    match result {
                        Ok(result) => {
                            let roi = self.session.snapshot();
                            let accepted_analysis_binding = match (&result, &attempt) {
                                (Outcome::Analysis(done), Some((session, _, _, _))) => Some((
                                    *session, done.object.composition.clone(), done.object.layer.clone(),
                                    done.object.source.clone(),
                                )),
                                _ => None,
                            };
                            let mut doc = roi.document;
                            let mut all = roto::read(&doc);
                            let old_mattes: std::collections::BTreeSet<_> = all
                                .iter()
                                .flat_map(|o| &o.frames)
                                .flat_map(|f| [f.alpha.clone(), f.segmentation.clone()])
                                .collect();
                            let object = match result {
                                Outcome::Model(_) | Outcome::Exported(_) => unreachable!(),
                                Outcome::New(o) | Outcome::Frozen(o) => o,
                                Outcome::Analysis(mut done) => {
                                    if attempt.is_some() && attempt == self.roto.transport_matte_job {
                                        if let Some(previous) = all.iter().find(|o| o.id == done.object.id) {
                                            for old in previous.frames.iter().filter(|f| f.frozen || f.revision == previous.revision) {
                                                done.object.frames.retain(|f| f.frame != old.frame);
                                                done.object.frames.push(old.clone());
                                            }
                                            done.object.frames.sort_by_key(|f| f.frame);
                                            let keep: std::collections::BTreeSet<_> = done.object.frames.iter()
                                                .flat_map(|f| [&f.alpha, &f.segmentation]).collect();
                                            done.assets.retain(|a| {
                                                if keep.contains(&a.id) { return true; }
                                                if let Some(path) = &a.path { let _ = std::fs::remove_file(path); }
                                                false
                                            });
                                        }
                                    }
                                    self.status = done.message;
                                    doc.assets.extend(done.assets);
                                    done.object
                                }
                            };
                            self.roto.active = object.id.clone();
                            all.retain(|o| o.id != object.id);
                            all.push(object);
                            let keep: std::collections::BTreeSet<_> = all
                                .iter()
                                .flat_map(|o| &o.frames)
                                .flat_map(|f| [f.alpha.clone(), f.segmentation.clone()])
                                .collect();
                            doc.assets
                                .retain(|a| !old_mattes.contains(&a.id) || keep.contains(&a.id));
                            match roto::store(&mut doc, &all).and_then(|_| doc.validate()) {
                                Ok(()) => {
                                    self.replace_project(doc);
                                    if accepted_analysis_binding.as_ref().is_some_and(|binding| {
                                        self.warm_view_key().as_ref() == Some(binding)
                                    }) && self.gpu_device_lost.is_none()
                                        && aetherflow_headless::roto_broker::studio_roto_completed_budget_requires_handoff()
                                    {
                                        // The old child is already reaped. Only a current
                                        // Roto viewer can claim this one opportunistic handoff.
                                        // Failed/cancelled analyses never reach this branch.
                                        self.request_roto_entry_prewarm(true);
                                    }
                                    if let Some(stroke) = finished_stroke {
                                        let updated = self.session.snapshot();
                                        self.roto.final_display = Some((updated.session_id, updated.revision,
                                            stroke.binding, stroke.frame, stroke.captured));
                                    }
                                }
                                Err(e) => {
                                    let message = e.to_string();
                                    self.roto.analysis_failure = attempt.map(|attempt| (attempt, message.clone()));
                                    self.status = message;
                                }
                            }
                        }
                        Err(e) => {
                            self.roto.analysis_failure = attempt.map(|attempt| (attempt, e.clone()));
                            self.status = e;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.roto.job = None;
                    self.discard_provisional_roto();
                    self.status = "Roto worker disconnected".into();
                    self.roto.analysis_failure = self.roto.analysis_attempt.take().map(|attempt| (attempt, self.status.clone()));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        if let Some(rx) = &self.roto.preview {
            match rx.try_recv() {
                Ok((key, result)) => {
                    self.roto.preview = None;
                    self.roto.preview_request_key = None;
                    self.roto.preview_cancel = None;
                    if key == self.roto.preview_key && self.gpu_device_lost.is_none() {
                        match result {
                            Ok(output) => {
                                let size = [output.width() as usize, output.height() as usize];
                                match self.present_roto_preview_gpu(output) {
                                    Ok(texture) => {
                                        self.roto.native_texture = Some(texture);
                                        self.roto.native_size = size;
                                        self.roto.shown_key = key;
                                    }
                                    Err(error) => {
                                        self.pause_roto_viewer();
                                        self.status = format!("Could not display Roto matte: {error}");
                                    }
                                }
                            }
                            Err(e) => {
                                self.pause_roto_viewer();
                                self.status = format!("Could not display Roto matte: {e}");
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pause_roto_viewer();
                    self.status = "Roto preview worker disconnected".into();
                    self.roto.preview = None;
                    self.roto.preview_request_key = None;
                    self.roto.preview_cancel = None;
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(30)),
            }
        }
    }
    fn queue_roto_analysis(&mut self) {
        self.queue_roto_analysis_after(Duration::from_millis(350));
    }
    fn queue_roto_analysis_after(&mut self, settle:Duration) {
        let snap = self.session.snapshot();
        let id = self.roto.active.clone();
        let frame = self.roto_frame();
        self.roto.scrub_attempt = self.viewer_roto_object()
            .filter(|object| object.id == id)
            .map(|object| (snap.session_id, id.clone(), object.revision, frame));
        self.roto.analysis_failure = None;
        self.roto.debounce = Some((Instant::now()+settle, id, frame, snap.session_id, snap.revision));
    }
    fn roto_frame(&self) -> i64 {
        if self.alpha.item_layer.is_some() {
            self.alpha.item_frame
        } else {
            self.frame
        }
    }
    fn viewer_roto_object(&self) -> Option<roto::Object> {
        let (comp, layer) = self.alpha.item_layer.as_ref()?;
        let doc = self.session.snapshot().document;
        if !doc
            .compositions
            .iter()
            .find(|c| &c.id == comp)
            .and_then(|c| c.layers.iter().find(|l| &l.id == layer))
            .is_some_and(|l| l.effects.iter().any(|e| e.kind == "roto_brush"))
        {
            return None;
        }
        roto::read(&doc)
            .into_iter()
            .find(|o| &o.composition == comp && &o.layer == layer)
    }
    pub(super) fn roto_viewer_focused(&self) -> bool {
        self.alpha.item_layer.is_some()
            && (self.ux.hover_panel == "Item viewer"
                || (self.ux.hover_panel == "Composition" && self.alpha.item_view))
            && self.viewer_roto_object().is_some()
    }
    fn freeze_roto(&mut self, ctx: &egui::Context, object: roto::Object) {
        self.start_roto_job(ctx, move |doc, _, _| {
            let mut object = object;
            roto::freeze(&doc, &mut object).map_err(|e| e.to_string())?;
            Ok(Outcome::Frozen(object))
        });
    }
    fn cancel_roto_transport_job(&mut self) {
        if let Some(owned) = self.roto.transport_matte_job.take() {
            if self.roto.analysis_attempt.as_ref() == Some(&owned) {
                if let Some(job) = &self.roto.job {
                    job.cancel.store(true, Ordering::Release);
                }
            }
        }
    }

    pub(super) fn yield_roto_viewer_to_timeline(&mut self) {
        if self.roto.transport_scope.is_some() {
            self.cancel_roto_transport_job();
            self.pause_roto_viewer();
            self.roto.stroke = None;
            self.roto.transport_review_only = true;
        }
    }

    pub(super) fn end_roto_viewer_transport(&mut self) {
        if self.roto.transport_scope.take().is_some() {
            self.cancel_roto_transport_job();
            self.pause_roto_viewer();
            self.roto.transport_active = false;
            self.roto.transport_review_only = false;
        }
    }

    pub(super) fn roto_layer_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let Some((comp_id, layer_id)) = self.alpha.item_layer.clone() else {
            return false;
        };
        let snap = self.session.snapshot();
        let Some(comp) = snap.document.compositions.iter().find(|c| c.id == comp_id) else {
            self.alpha.item_layer = None;
            return false;
        };
        let Some(layer) = comp.layers.iter().find(|l| l.id == layer_id) else {
            self.alpha.item_layer = None;
            return false;
        };
        let Some(effect) = layer.effects.iter().find(|e| e.kind == "roto_brush") else {
            return false;
        };
        // This also catches the restored, already-open Layer Viewer without
        // waiting for an explicit double-click or first paint result.
        if effect.enabled {
            self.prewarm_explicit_roto_entry();
        }
        self.mark_roto_viewer_playback_target(ui);
        let scope = (snap.session_id, comp_id.clone(), layer_id.clone());
        if self.roto.transport_scope.as_ref() != Some(&scope) {
            self.cancel_roto_transport_job();
            self.pause_roto_viewer();
            self.roto.transport_scope = Some(scope);
            self.roto.transport_active = false;
            self.roto.transport_review_only = false;
            self.roto.view = 0;
            self.roto.view_chosen = false;
        }
        let Some(bounds) = alpha::ViewerTransportRange::for_layer(comp, layer) else {
            if let Some(source) = layer.source.as_deref() {
                let disabled = alpha::ViewerTransportRange { first: 0, last: 0, source_origin: Time { num: 0, den: 1 } };
                let old = self.alpha.item_frame;
                let tools = self.viewer_transport(ui, source, disabled, comp.fps, project_properties::timecode(&snap.document), false, false, false, true, true, &[]);
                self.alpha.item_frame = old;
                self.roto_bottom_tools(ui, tools, |_, ui| { ui.small("No visible frames in this layer."); });
            }
            return true;
        };
        let same_composition = snap.document.composition().id == comp_id;
        let follow_composition = self.playing && same_composition;
        let mut outside_layer = same_composition && !(bounds.first..=bounds.last).contains(&self.frame);
        let mapped = if same_composition { self.frame } else { self.alpha.item_frame }
            .clamp(bounds.first, bounds.last);
        if self.alpha.item_frame != mapped || follow_composition || outside_layer {
            self.yield_roto_viewer_to_timeline();
        }
        self.alpha.item_frame = mapped;
        if self.roto.radius == 0. { self.roto.radius = 12.; }
        self.roto.device = "mps".into();
        self.ensure_roto_capability_check(ctx);
        let Some(mut o) = self.viewer_roto_object() else {
            let init_key = (snap.session_id, snap.revision, layer_id.clone());
            let failed = self.roto.init_key.as_ref() == Some(&init_key) && self.roto.job.is_none();
            if let Some(source) = layer.source.as_deref() {
                let tools = self.viewer_transport(ui, source, bounds, comp.fps, project_properties::timecode(&snap.document), false, follow_composition, false, true, true, &[]);
                self.roto_bottom_tools(ui, tools, |s, ui| {
                    ui.small(if failed { "Couldn’t open Roto source" } else { "Preparing Roto source…" });
                    if failed && ui.small_button("Retry").clicked() {
                        s.roto.init_key = None;
                    }
                });
                if same_composition && self.alpha.item_frame != mapped && !follow_composition {
                    self.frame = self.alpha.item_frame;
                    self.request_render(ctx);
                }
            }
            if self.roto.job.is_none() && self.roto.init_key.as_ref() != Some(&init_key) {
                self.roto.init_key = Some(init_key);
                let frame = self.alpha.item_frame;
                self.start_roto_job(ctx, move |mut doc, _, _| {
                    doc.active_composition = Some(comp_id);
                    roto::new(&doc, &layer_id, frame)
                        .map(Outcome::New)
                        .map_err(|e| e.to_string())
                });
            }
            return true;
        };
        self.roto.active = o.id.clone();
        if layer.source.as_deref() != Some(o.source.as_str())
            || layer.timing != o.timing
            || comp.fps != o.fps
        {
            self.cancel_roto_transport_job();
            self.pause_roto_viewer();
            let tools = self.viewer_transport(ui, &o.source, bounds, comp.fps, project_properties::timecode(&snap.document), false, follow_composition, false, true, true, &[]);
            self.roto_bottom_tools(ui, tools, |_, ui| { ui.small("Source changed. Reset Roto in Effect Controls."); });
            return true;
        }
        if self.roto_viewer_focused() && !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::OpenBracket)) {
                self.roto.radius = (self.roto.radius / 1.2).max(0.5);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::CloseBracket)) {
                self.roto.radius = (self.roto.radius * 1.2).min(512.);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::B)) {
                self.roto.mode = 0;
            }
        }
        let expected_preview = format!("{}:{}:{}:{}:{}",
            snap.session_id, snap.revision, self.roto_frame(), o.id, self.roto.view);
        let matte_ready = |frame| o.frames.iter()
            .any(|f| f.frame == frame && (f.frozen || f.revision == o.revision));
        let can_advance = matte_ready(self.alpha.item_frame)
            && self.roto.shown_key == expected_preview && self.roto.preview.is_none()
            && self.roto.painted_matte.as_ref().is_some_and(|(key, ..)| key == &expected_preview);
        let current_frames: Vec<_> = o.frames.iter()
            .filter(|frame| frame.frozen || frame.revision == o.revision)
            .map(|frame| frame.frame).collect();
        let frame_before_transport = self.alpha.item_frame;
        let was_playing = self.roto_viewer_is_playing();
        if self.roto.job.is_none() {
            if let Some(attempt) = self.roto.transport_matte_job.take() {
                if !matte_ready(attempt.3) && self.roto.analysis_failure.is_none() {
                    self.roto.analysis_failure = Some((attempt, "No current matte was returned for this frame.".into()));
                }
            }
        }
        let owned = self.roto.transport_matte_job.as_ref();
        if owned.is_some_and(|(session, id, revision, frame)|
            *session != snap.session_id || id != &o.id || *revision != o.revision
                || *frame != self.alpha.item_frame)
        {
            self.cancel_roto_transport_job();
            self.pause_roto_viewer();
        }
        let propagation_bounds = alpha::ViewerTransportRange {
            last: bounds.last.min(o.last).max(bounds.first),
            ..bounds
        };
        let tools = self.viewer_transport(
            ui, &o.source, if self.roto_viewer_is_playing() { propagation_bounds } else { bounds },
            comp.fps, project_properties::timecode(&snap.document),
            !outside_layer, follow_composition, can_advance, true, true, &current_frames,
        );
        let frame = self.alpha.item_frame;
        if same_composition && !self.playing && frame != frame_before_transport {
            self.frame = frame;
            outside_layer = false;
            self.request_render(ctx);
        }
        let mut notice = if outside_layer { Some("Playhead outside this clip") } else { None };
        let playing = self.roto_viewer_is_playing() && !follow_composition;
        if playing && !was_playing && self.roto.view == 0 {
            self.roto.view = 1;
        }
        if !playing {
            self.cancel_roto_transport_job();
        } else if frame < o.first || frame > o.last {
            self.pause_roto_viewer();
            notice = Some("Move inside the Roto span");
        } else if !matte_ready(frame) {
            let attempt = (snap.session_id, o.id.clone(), o.revision, frame);
            if self.roto.analysis_failure.as_ref().is_some_and(|(failed, _)| failed == &attempt) {
                notice = Some("Couldn’t process matte");
                self.pause_roto_viewer();
            } else if let Some((first, last, seed, reverse)) = propagation_range(&o, frame) {
                notice = Some("Processing mattes…");
                if self.roto.job.is_none() && self.roto.debounce.is_none() {
                    if self.gpu_roto_available() {
                        // Amortize a forward solve without moving the playhead: future
                        // frames still present individually only after exact preview readiness.
                        let batch_last = playback_batch_last(
                            &o, (first, last, seed, reverse), propagation_bounds.last, matte_ready,
                        );
                        self.analyze_roto_scoped(ctx, o.clone(), first, batch_last, seed, reverse, true);
                        self.roto.transport_matte_job = self.roto.analysis_attempt.clone();
                    } else if self.roto.capability.as_ref().is_some_and(Result::is_err) {
                        self.pause_roto_viewer();
                    }
                }
            } else {
                self.pause_roto_viewer();
                notice = Some("Paint a foreground stroke first");
            }
        }
        self.roto.transport_active = outside_layer || self.roto_viewer_is_playing() || (follow_composition && self.playing);
        if self.roto.transport_active || was_playing {
            self.roto.transport_review_only = true;
            self.roto.stroke = None;
        } else if self.alpha.item_frame != frame_before_transport && !follow_composition {
            self.roto.transport_review_only = false;
        }
        let needs_analysis = !matte_ready(frame);
        self.roto_bottom_tools(ui, tools, |s, ui| {
            s.roto_brush_toolbar(ui);
            s.roto_action_toolbar(ui, ctx, &mut o, outside_layer);
            s.viewer_clip_tools(ui, &o.source, bounds, comp.fps);
            if outside_layer && !follow_composition && ui.small_button("Go to nearest clip frame").clicked() {
                s.frame = mapped;
                s.request_render(ctx);
            }
            if s.roto.capability.as_ref().is_some_and(Result::is_err) {
                if ui.small_button("Retry Roto").on_hover_text("Roto couldn’t start. Retry its local runtime check.").clicked() {
                    s.roto.capability = None;
                    s.roto.capability_check_started = false;
                }
            }
            let status = notice.or_else(|| (!effect.enabled).then_some("Roto is bypassed"))
                .or_else(|| (s.roto.job.is_some() || s.roto.debounce.is_some()).then_some("Preparing matte…"));
            if let Some(status) = status { ui.small(status); }
        });
        let attempt = (snap.session_id, o.id.clone(), o.revision, self.alpha.item_frame);
        if needs_analysis
            && !self.roto.transport_review_only
            && !self.roto.transport_active
            && self.roto.job.is_none()
            && self.roto.debounce.is_none()
            && self.roto.scrub_attempt.as_ref() != Some(&attempt)
            && propagation_range(&o, self.alpha.item_frame).is_some()
        {
            self.roto.scrub_attempt = Some(attempt);
            self.queue_roto_analysis();
        }
        if self.roto.provisional.as_ref().is_some_and(|pending| {
            !pending.matches(snap.session_id, snap.revision, self.alpha.item_layer.as_ref(), self.alpha.item_frame)
                || self.roto.transport_active || follow_composition
        }) {
            self.discard_provisional_roto();
        }
        self.roto_source(ui, ctx, &o);
        true
    }
    fn roto_bottom_tools(
        &mut self, parent: &mut egui::Ui, rect: Option<Rect>,
        contents: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let Some(rect) = rect else { return };
        let mut ui = parent.new_child(egui::UiBuilder::new().id_salt("roto-bottom-tools").max_rect(rect));
        ui.set_clip_rect(rect);
        ui.painter().rect_filled(rect, 0., ui.visuals().panel_fill);
        super::transport::inline_viewer_tools(&mut ui, |ui| contents(self, ui));
    }

    fn roto_brush_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::viewer_tool_button(ui, icons::Icon::Fit, false, "Fit image").clicked() {
                self.roto.navigation = Default::default();
            }
            ui.add_sized([39., 21.], icons::Number::new(&mut self.roto.navigation.zoom).fixed_width(39.).range(0.1..=8.).suffix("×"))
                .on_hover_text("Viewer zoom");
            super::transport::source_display_buttons(ui, &mut self.authoring.guides.rulers, &mut self.pen.thirds);
            let bg=view_navigation::source_background(self.session.document(),None);
            view_navigation::backdrop_button(ui,&mut self.viewer_checker,bg);
            egui::ComboBox::from_id_salt("roto-brush-mode").width(40.).truncate()
                .selected_text(["Add", "Sub", "Edge", "Keep", "Drop"][self.roto.mode])
                .show_ui(ui, |ui| {
                    for (i, name) in [
                        "Foreground",
                        "Subtract",
                        "Refine Edge",
                        "Known foreground",
                        "Known background",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut self.roto.mode, i, *name);
                    }
                }).response.on_hover_text("Brush mode · Foreground, Subtract, Refine Edge and constraints");
            ui.add_sized([48., 21.], icons::Number::new(&mut self.roto.radius).fixed_width(48.).range(0.5..=512.).suffix(" px"))
                .on_hover_text("Brush radius in source pixels · [ smaller · ] larger");
            egui::ComboBox::from_id_salt("roto-view-mode").width(41.).truncate()
                .selected_text(
                    ["Src", "Sel", "Seg", "α", "Comp"][self.roto.view],
                )
                .show_ui(ui, |ui| {
                    for (i, name) in ["Source", "Selection", "Segmentation", "Alpha", "Composite"]
                        .iter()
                        .enumerate()
                    {
                        if ui.selectable_value(&mut self.roto.view, i, *name).clicked() {
                            self.roto.view_chosen = true;
                        }
                    }
                }).response.on_hover_text("Display mode · Source, Selection, Segmentation, Alpha or Composite");
        });
    }

    fn roto_action_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, o: &mut roto::Object, outside: bool) {
        ui.horizontal(|ui| {
            let has_frozen = o.frames.iter().any(|f| (o.first..=o.last).contains(&f.frame) && f.frozen);
            let editable = self.roto.job.is_none() && !self.roto.transport_active && !outside;
            if ui.add_enabled_ui(editable, |ui| icons::viewer_tool_button(ui, icons::Icon::FreezeMatte, has_frozen,
                if has_frozen { "Unfreeze matte to paint corrections" } else { "Freeze reviewed matte" })).inner.clicked()
            {
                if has_frozen {
                    for frame in &mut o.frames {
                        if (o.first..=o.last).contains(&frame.frame) { frame.frozen = false; }
                    }
                    let first = o.first;
                    roto::invalidate_forward(o, first);
                    self.commit_roto(o.clone());
                } else {
                    self.freeze_roto(ctx, o.clone());
                }
            }
            if ui.add_enabled_ui(editable, |ui| icons::viewer_tool_button(ui, icons::Icon::PropagateMatte, false,
                "Propagate span · Analyze the selected span before Freeze")).inner.clicked()
            {
                self.analyze_roto(ctx, o.clone(), o.first, o.last, o.seed, false);
            }
            if let Some(job) = &self.roto.job {
                if ui.small_button("Stop").clicked() {
                    job.cancel.store(true, Ordering::Release);
                    self.pause_roto_viewer();
                }
            }
            let attempt = (self.session.snapshot().session_id, o.id.clone(), o.revision, self.alpha.item_frame);
            if self.roto.analysis_failure.as_ref().is_some_and(|(failed, _)| failed == &attempt)
                && ui.add_enabled(editable, egui::Button::new("Retry matte")).clicked()
            {
                self.queue_roto_analysis();
            }
        });
    }

    fn commit_roto(&mut self, object: roto::Object) {
        let mut doc = self.session.snapshot().document;
        let mut all = roto::read(&doc);
        all.retain(|o| o.id != object.id);
        all.push(object);
        match roto::store(&mut doc, &all) {
            Ok(()) => {
                self.replace_project(doc);
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn analyze_roto(
        &mut self,
        ctx: &egui::Context,
        o: roto::Object,
        first: i64,
        last: i64,
        seed: i64,
        reverse: bool,
    ) {
        self.analyze_roto_scoped(ctx, o, first, last, seed, reverse, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn analyze_roto_scoped(
        &mut self,
        ctx: &egui::Context,
        o: roto::Object,
        first: i64,
        last: i64,
        seed: i64,
        reverse: bool,
        playback: bool,
    ) {
        if self.roto.job.is_some() {
            return;
        }
        self.ensure_roto_capability_check(ctx);
        if !self.gpu_roto_available() {
            self.status = self.gpu_roto_status();
            return;
        }
        let snap = self.session.snapshot();
        self.roto.analysis_attempt = Some((snap.session_id, o.id.clone(), o.revision, self.roto_frame()));
        self.roto.analysis_failure = None;
        let directory = media::media_directory(&self.path);
        let device = self.roto.device.clone();
        let observer: Option<roto_runtime::ProvisionalObserver> = self.roto.provisional.as_ref()
            .filter(|pending| pending.matches(snap.session_id, snap.revision, self.alpha.item_layer.as_ref(), seed)
                && o.strokes.iter().rev().find(|stroke| stroke.frame == seed)
                    .is_some_and(|stroke| stroke.id == pending.stroke_id))
            .map(|pending| {
                let slot = pending.slot.clone();
                let ctx = ctx.clone();
                Box::new(move |overlay| {
                    // The UI only clones the slot's Arc under this short lock.
                    // No GPU registration/polling or scene mutation under it.
                    if let Ok(mut value) = slot.lock() {
                        let previous = std::mem::replace(&mut *value, overlay);
                        drop(value);
                        drop(previous);
                    }
                    ctx.request_repaint();
                }) as roto_runtime::ProvisionalObserver
            });
        self.start_roto_job(ctx, move |mut doc, cancel, progress| {
            doc.active_composition = Some(o.composition.clone());
            let request = roto_runtime::Analysis {
                first, last, seed, reverse, device: &device, assets_dir: &directory,
            };
            let update = |s| *progress.lock().unwrap() = s;
            if playback {
                roto_runtime::analyze_playback(&doc, o, request, cancel, update, snap.session_id)
            } else {
                roto_runtime::analyze_with_provisional(&doc, o, request, cancel, update, observer)
            }.map(Outcome::Analysis)
        });
    }
    pub(super) fn roto_effect_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layer: &Layer,
    ) {
        let frame = if self
            .alpha
            .item_layer
            .as_ref()
            .is_some_and(|(_, id)| id == &layer.id)
        {
            self.alpha.item_frame
        } else {
            self.frame
        };
        if self.roto.radius == 0. {
            self.roto.radius = 12.;
        }
        self.roto.device = "mps".into();
        let snap = self.session.snapshot();
        let Some(mut o) = roto::read(&snap.document)
            .into_iter()
            .find(|o| o.layer == layer.id)
        else {
            ui.label("Open this footage in Layer Viewer to paint and propagate.");
            return;
        };
        self.roto.active = o.id.clone();
        egui::CollapsingHeader::new("Subject actions").show(ui, |ui| {
        if ui.add_enabled(self.roto.job.is_none(), egui::Button::new("Reset subject"))
            .on_hover_text("Start again from this layer's current source. Clears strokes and matte results; Undo restores them.").clicked() {
            let old = o.clone();
            self.start_roto_job(ctx, move |mut doc, _, _| {
                doc.active_composition = Some(old.composition.clone());
                let mut all = roto::read(&doc);all.retain(|o|o.id != old.id);
                roto::store(&mut doc,&all).map_err(|e|e.to_string())?;
                let mut next=roto::new(&doc,&old.layer,frame).map_err(|e|e.to_string())?;
                next.id=old.id;next.revision=old.revision.wrapping_add(1);
                Ok(Outcome::New(next))
            });
        }

        if ui
            .add_enabled(
                self.roto.job.is_none(),
                egui::Button::new("Export frozen matte sequence…"),
            )
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("New matte sequence directory")
                .set_file_name("Roto Matte")
                .save_file()
            {
                let object = o.clone();
                self.start_roto_job(ctx, move |doc, cancel, progress| {
                    let report = export::matte_sequence(&doc, &object, &path, &cancel, |f| {
                        *progress.lock().unwrap() = format!("Export matte {f}")
                    })
                    .map_err(|e| e.to_string())?;
                    Ok(Outcome::Exported(format!(
                        "Matte export: {} · {}",
                        report.status,
                        report.error.unwrap_or_default()
                    )))
                });
            }
        }
        ui.horizontal(|ui| {
            let absent = o.frames.iter().any(|f| f.frame == frame && f.absent);
            let frozen = o.frames.iter().any(|f| f.frame == frame && f.frozen);
            if ui
                .add_enabled(
                    !frozen && self.roto.job.is_none(),
                    egui::Button::new(if absent {
                        "Clear authored absence"
                    } else {
                        "Subject absent on this frame"
                    }),
                )
                .clicked()
            {
                if absent {
                    o.frames.retain(|f| f.frame != frame);
                    roto::invalidate_forward(&mut o, frame);
                    self.commit_roto(o.clone());
                } else {
                    let object = o.clone();
                    let directory = media::media_directory(&self.path);
                    self.start_roto_job(ctx, move |doc, _, _| {
                        roto_runtime::mark_absent(&doc, object, frame, &directory)
                            .map(Outcome::Analysis)
                    });
                }
            }
        });
        });
        let before = o.clone();
        let mut analyze = None;
        let mut freeze = false;
        egui::CollapsingHeader::new("Analysis and span").show(ui,|ui|{
   self.ensure_roto_capability_check(ctx);
   ui.horizontal(|ui|{ui.text_edit_singleline(&mut o.name);ui.label("MPS inference · GPU source prep and matte refinement").on_hover_text("Roto analysis requires the signed MPS helper. Source preparation and matte refinement run through GPU processing; CPU and CUDA analysis routes are unavailable.");});
   let analysis_enabled = self.roto.job.is_none() && self.gpu_roto_available();
    icons::property_row(ui,"Span start",|ui|ui.add(icons::Number::new(&mut o.first).range(0..=frame.max(o.last))));
    icons::property_row(ui,"Span end",|ui|ui.add(icons::Number::new(&mut o.last).range(o.first..=o.first+47)));
    icons::property_row(ui,"Base frame",|ui|ui.add(icons::Number::new(&mut o.seed).range(o.first..=o.last)));
    ui.small("48 frames maximum");
   ui.horizontal_wrapped(|ui|{for (label,action) in [("Analyze frame",0),("Propagate →",1),("Propagate ←",2),("Step →",3),("Step ←",4)]{if ui.add_enabled(analysis_enabled,egui::Button::new(label)).clicked(){analyze=Some(action);}}
    if ui.add_enabled(self.roto.job.is_none(),egui::Button::new("Freeze")).clicked(){freeze=true;}
    if ui.button("Unfreeze span").clicked(){let mut changed=false;for f in &mut o.frames{if f.frame>=o.first&&f.frame<=o.last&&f.frozen{f.frozen=false;changed=true;}}if changed {let first=o.first;roto::invalidate_forward(&mut o,first);}}
   });
   let count=o.frames.iter().filter(|f|f.frame>=o.first&&f.frame<=o.last&&f.frozen).count();ui.small(format!("{count}/{} frozen · 512 px maximum refinement · Refine/constraint strokes are frame-local",o.last-o.first+1));
  });
        icons::property_row(ui, "Unknown edge band · source px", |ui| {
            if ui
                .add_enabled(
                    !o.frames
                        .iter()
                        .any(|f| f.frame >= o.first && f.frame <= o.last && f.frozen),
                    icons::Number::new(&mut o.band).range(1. ..=32.),
                )
                .changed()
            {
                let first = o.first;
                roto::invalidate_forward(&mut o, first);
            }
        });
        egui::CollapsingHeader::new("Matte finishing")
            .default_open(false)
            .show(ui, |ui| {
                let draw_finish_controls = |ui: &mut egui::Ui, o: &mut roto::Object| {
                    icons::property_row(ui, "Edge expansion", |ui| {
                        ui.add(icons::Number::new(&mut o.finish.shift).range(-16..=16))
                    });
                    icons::property_row(ui, "Feather", |ui| {
                        ui.add(icons::Number::new(&mut o.finish.feather).range(0..=16))
                    });
                    icons::property_row(ui, "Gamma", |ui| {
                        ui.add(icons::Number::new(&mut o.finish.gamma).range(0.1..=5.))
                    });
                    icons::property_row(ui, "Contrast", |ui| {
                        ui.add(icons::Number::new(&mut o.finish.contrast).range(0.1..=5.))
                    });
                    icons::property_row(ui, "Amount", |ui| {
                        ui.add(icons::Number::new(&mut o.finish.amount).range(0. ..=1.))
                    });
                    ui.checkbox(&mut o.finish.invert, "Invert");
                };
                draw_finish_controls(ui, &mut o);
                ui.small(
                "Shift/feather are refined-image pixels; finishing does not rerun segmentation.",
            );
            });
        let status = match o.frames.iter().find(|f| f.frame == frame) {
            Some(f) if f.frozen => "Frozen",
            Some(f) if f.absent => "Subject absent · explicitly authored",
            Some(f) if f.revision == o.revision => "Draft refined matte · review before Freeze",
            Some(_) => "STALE · prior result retained; analyze correction",
            None => "UNPROCESSED · source shown; export blocked in active span",
        };
        ui.colored_label(Color32::LIGHT_YELLOW, status);
        egui::CollapsingHeader::new("Authored strokes").show(ui, |ui| {
            let mut remove = None;
            egui::ScrollArea::vertical().max_height(90.).show(ui, |ui| {
                for (i, stroke) in o.strokes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} · frame {}", stroke.mode, stroke.frame));
                        if ui
                            .add_enabled(
                                !o.frames.iter().any(|f| f.frame == stroke.frame && f.frozen),
                                egui::Button::new("×"),
                            )
                            .on_hover_text("Delete this stroke")
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                let frame = o.strokes.remove(i).frame;
                roto::invalidate_forward(&mut o, frame);
                self.queue_roto_analysis();
            }
        });
        if o != before {
            self.commit_roto(o.clone());
            if self.roto.debounce.is_some() {
                self.roto.debounce = Some((
                    Instant::now()+Duration::from_millis(350),
                    o.id.clone(),
                    frame,
                    self.session.snapshot().session_id,
                    self.session.revision(),
                ));
            }
        }
        if freeze {
            let object = o.clone();
            self.start_roto_job(ctx, move |doc, _, _| {
                let mut object = object;
                roto::freeze(&doc, &mut object).map_err(|e| e.to_string())?;
                Ok(Outcome::Frozen(object))
            });
        }
        if let Some(action) = analyze {
            let (first, last, seed, reverse) = match action {
                0 => (frame, frame, frame, false),
                1 => (o.first, o.last, o.seed, false),
                2 => (o.first, o.last, o.seed, true),
                3 => (frame, (frame + 1).min(o.last), frame, false),
                _ => (frame.saturating_sub(1).max(o.first), frame, frame, true),
            };
            self.analyze_roto(ctx, o.clone(), first, last, seed, reverse);
            self.roto.debounce = None;
        }
    }
    fn roto_source(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, o: &roto::Object) {
        let mut snap = self.session.snapshot();
        snap.document.active_composition = Some(o.composition.clone());
        let key = format!(
            "{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            self.roto_frame(),
            o.id,
            self.roto.view
        );
        if self.roto.stroke.is_some() && self.roto.stroke_key != key {
            self.roto.stroke = None;
        }
        if self.roto.shown_key == key && self.roto.entry_attempt.is_some()
            && !self.roto.viewer_prime_attempted && self.roto.job.is_none()
            && self.gpu_roto_available() && !self.playing && !self.roto.transport_active
        {
            self.roto.viewer_prime_attempted = true;
            let frame = self.roto_frame();
            let source = snap.document.assets.iter().find(|item| item.id == o.source).cloned();
            let time = aetherflow_headless::tracking::source_time(&snap.document, &o.layer, frame);
            if let (Some(source), Ok(time)) = (source, time) {
                let cancel = Arc::new(AtomicBool::new(false));
                self.roto.viewer_prime = Some(ViewerFramePrime { frame, cancel: cancel.clone() });
                let expected_fingerprint = o.fingerprint.clone();
                let expected_size = o.source_size;
                let _ = std::thread::Builder::new().name("roto-viewer-frame-prime".into())
                    .spawn(move || roto_runtime::prime_roto_viewer_analysis_frame(
                        &source, time, &expected_fingerprint, expected_size, &cancel,
                    ));
            }
        }
        let current_frame = self.roto_frame();
        let exact_matte = o.frames.iter().any(|f| f.frame == current_frame
            && (f.frozen || f.revision == o.revision));
        let matte_playback = self.roto_viewer_is_playing();
        let held_frame = if matte_playback && self.roto.shown_key != key {
            self.roto.painted_matte.as_ref().and_then(|(shown, session, id, fingerprint, revision, view, frame)| {
                (shown == &self.roto.shown_key && *session == snap.session_id && id == &o.id
                    && fingerprint == &o.fingerprint && *revision == o.revision && *view == self.roto.view)
                    .then_some(*frame)
            })
        } else { None };
        self.roto.preview_key = key.clone();
        if self.gpu_device_lost.is_none()
            && self.roto.shown_key != key
            && (!matte_playback || exact_matte)
            && self.roto.preview.is_none()
        {
            let object = o.clone();
            let frame = self.roto_frame();
            let view = self.roto.view;
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.preview = Some(rx);
            self.roto.preview_request_key = Some(key.clone());
            let cancel = Arc::new(AtomicBool::new(false));
            self.roto.preview_cancel = Some(cancel.clone());
            let ctx = ctx.clone();
            let key = key.clone();
            std::thread::spawn(move || {
                let cancelled = || cancel.load(Ordering::Acquire);
                let result = (|| -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
                    let source = snap
                        .document
                        .assets
                        .iter()
                        .find(|a| a.id == object.source)
                        .ok_or("Footage missing")?;
                    let time = aetherflow_headless::tracking::source_time(
                        &snap.document,
                        &object.layer,
                        frame,
                    )
                    .map_err(|e| e.to_string())?;
                    let path = source.path.as_deref().ok_or("Footage path is missing")?;
                    let path = std::path::Path::new(path);
                    let depth = aetherflow_headless::precision::depth(&snap.document) as u8;
                    let hdr = aetherflow_headless::precision::hdr(&snap.document);
                    let source_frame = (if source.kind == "video" {
                        let (decoded, source_key) =
                            media::decode_gpu_video_source_with_key_cancelable(
                                path, time, &cancelled,
                            )
                            .map_err(|e| e.to_string())?;
                        aetherflow_headless::gpu_media::upload_video_frame_cached(
                            &source_key,
                            &decoded,
                            decoded.display_size[0],
                            decoded.display_size[1],
                            time,
                            depth,
                            hdr,
                            &cancelled,
                        )
                    } else if source.kind == "image" {
                        if cancelled() {
                            return Err("Roto source preview cancelled".into());
                        }
                        let (decoded, source_key) =
                            media::decode_gpu_source_with_key(path).map_err(|e| e.to_string())?;
                        if cancelled() {
                            return Err("Roto source preview cancelled".into());
                        }
                        aetherflow_headless::gpu_media::upload_static_decoded_cached(
                            &source_key,
                            &decoded,
                            decoded.width,
                            decoded.height,
                            time,
                            depth,
                            hdr,
                        )
                    } else {
                        return Err("Roto source preview requires an image or video asset".into());
                    })
                    .map_err(|e| e.to_string())?;
                    let mut matte = None;
                    if view != 0 {
                        if let Some(f) = object.frames.iter().find(|f| {
                            f.frame == frame && (f.frozen || f.revision == object.revision)
                        }) {
                            let loaded = if view == 2 {
                                aetherflow_headless::gpu_roto_matte::load_segmentation(
                                    &snap.document,
                                    f,
                                    &cancelled,
                                )
                            } else {
                                aetherflow_headless::gpu_roto_matte::load(
                                    &snap.document,
                                    f,
                                    &object.finish,
                                    &cancelled,
                                )
                            }
                            .map_err(|e| e.to_string())?;
                            matte = Some(loaded);
                        }
                    }
                    let display_view = if matte.is_some() { view } else { 0 };
                    let display = aetherflow_headless::gpu_display::prepare_roto_resident_viewer(
                        &source_frame,
                        matte.as_ref(),
                        display_view as u8,
                        &cancelled,
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(Arc::new(display))
                })();
                let _ = tx.send((key, result));
                ctx.request_repaint();
            });
        }
        let render_pending = self.roto.preview.is_some()
            && self.roto.preview_request_key.as_ref() == Some(&key) && self.roto.preview_cancel.as_ref()
            .is_some_and(|c|!c.load(Ordering::Acquire));
        let native_texture = self
            .roto
            .native_texture
            .filter(|_| self.roto.shown_key == key || held_frame.is_some());
        #[cfg(test)]
        let test_texture = self.roto.texture.clone();
        let Some((texture_id, texture_size)) = native_texture
            .map(|texture| (texture, self.roto.native_size))
            .or({
                #[cfg(test)]
                {
                    test_texture.map(|texture| {
                        let size = texture.size_vec2();
                        (texture.id(), [size.x as usize, size.y as usize])
                    })
                }
                #[cfg(not(test))]
                {
                    None
                }
            })
        else {
            super::transport::viewer_render_activity(ui.painter(),ui.available_rect_before_wrap(),render_pending);
            if matte_playback && !render_pending { ui.small("Preparing the first exact matte…"); }
            return;
        };
        if let Some((_,_,entered))=self.roto.entry_prewarm.as_ref() {
            if !self.roto.entry_visible_logged {
                self.roto.entry_visible_logged=true;
                aetherflow_headless::roto_broker::studio_roto_warm_event(true,entered.elapsed());
            }
        }
        let outer = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = super::rulers::content(outer, self.authoring.guides.rulers);
        ui.allocate_rect(outer, egui::Sense::hover());
        let nav = &mut self.roto.navigation;
        let navigating = nav.interact_for(ui, viewport, alpha::Tool::Select,"layer-roto",view_navigation::HandTap::Item);
        let size = egui::vec2(texture_size[0] as f32, texture_size[1] as f32);
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(viewport.center() + nav.pan, size * fit * nav.zoom);
        let painter = ui
            .painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()));
        view_navigation::paint_backdrop(&painter,target,view_navigation::backdrop(self.viewer_checker,view_navigation::source_background(self.session.document(),None)));
        painter.image(
            texture_id,
            target,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        super::transport::viewer_render_activity(&painter,viewport,render_pending);
        self.paint_rulers(ui, outer, viewport, target.min, target.width() / texture_size[0] as f32);
        super::transport::viewer_thirds(ui, viewport, target, self.pen.thirds, self.ux.prefs.guide_appearance.thirds_stroke());
        if let Some(held) = held_frame {
            let label = format!("Showing frame {held} · preparing frame {current_frame}");
            let pos = viewport.min + egui::vec2(10., 10.);
            let text = painter.layout_no_wrap(label, egui::FontId::proportional(13.), Color32::WHITE);
            painter.rect_filled(Rect::from_min_size(pos, text.size() + egui::vec2(12., 8.)), 3., Color32::from_black_alpha(200));
            painter.galley(pos + egui::vec2(6., 4.), text, Color32::WHITE);
            return; // No strokes, provisional overlay or paint hits on a held image.
        }
        if exact_matte && self.roto.shown_key == key {
            self.roto.painted_matte = Some((key.clone(), snap.session_id, o.id.clone(),
                o.fingerprint.clone(), o.revision, self.roto.view, current_frame));
        }
        let scale = target.width() / o.source_size[0] as f32;
        let to_view = |p: [f64; 2]| target.min + egui::vec2(p[0] as f32, p[1] as f32) * scale;
        let selected_mode = self.roto.mode;
        let brush_mode = |alt: bool| {
            if alt {
                "background"
            } else {
                ["foreground", "background", "unknown", "known_foreground", "known_background"]
                    [selected_mode]
            }
        };
        let mode_color = |mode: &str| match mode {
            "foreground" | "known_foreground" => Color32::LIGHT_GREEN,
            "background" | "known_background" => Color32::LIGHT_RED,
            _ => Color32::LIGHT_BLUE,
        };
        let current_matte = o.frames.iter().any(|frame| frame.frame == self.roto_frame()
            && (frame.frozen || frame.revision == o.revision));
        if self.roto.provisional.as_ref().is_some_and(|pending| {
            !pending.matches(snap.session_id, snap.revision, self.alpha.item_layer.as_ref(), current_frame)
                || self.playing || self.roto.transport_active
                || self.gpu_device_lost.is_some()
                || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                || self.roto.job.as_ref().is_some_and(|job| job.cancel.load(Ordering::Acquire))
        }) {
            self.discard_provisional_roto();
        }
        let starts_stroke = ctx.input(|i| i.pointer.primary_pressed());
        if !current_matte && matches!(self.roto.view, 1 | 2)
            && self.roto.stroke.is_none() && !starts_stroke
        {
            let selected = self.roto.provisional.as_ref().and_then(|pending| {
                pending.slot.lock().ok().and_then(|slot| slot.clone())
            }).filter(|overlay| overlay.source_is_current());
            let changed = self.roto.provisional.as_ref().is_some_and(|pending| {
                match (&pending.visible, &selected) {
                    (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                    (None, None) => false,
                    _ => true,
                }
            });
            if changed {
                let id = selected.clone().and_then(|image| self.present_roto_provisional_gpu(image.texture.clone()).ok());
                if let Some(pending) = self.roto.provisional.as_mut() {
                    pending.visible = selected;
                    pending.displayed = id;
                }
            }
            if let Some(pending) = self.roto.provisional.as_mut() {
                if let Some(overlay) = pending.displayed {
                    painter.image(overlay, target,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), Color32::WHITE);
                    let label = "Provisional selection · refining final matte";
                    let pos = target.intersect(viewport).min + egui::vec2(8., 8.);
                    let text = painter.layout_no_wrap(label.into(), egui::FontId::proportional(13.), Color32::BLACK);
                    painter.rect_filled(Rect::from_min_size(pos, text.size() + egui::vec2(12., 8.)), 3., Color32::from_rgb(255, 194, 75));
                    painter.galley(pos + egui::vec2(6., 4.), text, Color32::BLACK);
                    if !pending.reported {
                        pending.reported = true;
                        aetherflow_headless::roto_broker::studio_roto_visible_timing(true, pending.captured.elapsed());
                    }
                }
            }
        } else if current_matte && self.roto.shown_key == key && self.roto.view != 0
            && o.frames.iter().any(|frame| frame.frame == current_frame && !frame.absent
                && frame.revision == o.revision)
        {
            if let Some((session, revision, binding, frame, captured)) = self.roto.final_display.take() {
                if session == snap.session_id && revision == snap.revision
                    && self.alpha.item_layer.as_ref() == Some(&binding) && frame == current_frame
                {
                    aetherflow_headless::roto_broker::studio_roto_visible_timing(false, captured.elapsed());
                }
            }
        }
        // Keep the accepted strokes visible after mouse-up until real results replace them.
        let pending_strokes = o.strokes.iter().filter(|stroke| !current_matte && stroke.frame == self.roto_frame());
        for stroke in pending_strokes.chain(self.roto.stroke.iter()) {
            let color = mode_color(&stroke.mode);
            for pair in stroke.points.windows(2) {
                painter.line_segment(
                    [to_view(pair[0]), to_view(pair[1])],
                    egui::Stroke::new(
                        (stroke.radius as f32 * scale * 2.).max(1.),
                        color.gamma_multiply(0.5),
                    ),
                );
            }
            if let Some(p) = stroke.points.last() {
                painter.circle_stroke(
                    to_view(*p),
                    stroke.radius as f32 * scale,
                    egui::Stroke::new(1., color),
                );
            }
        }
        let frozen = o
            .frames
            .iter()
            .any(|f| f.frame == self.roto_frame() && f.frozen);
        let cancelled_gesture = ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused);
        if cancelled_gesture {
            self.roto.stroke = None;
        }
        let mut finished = false;
        if !current_matte && self.roto.shown_key == key
            && !self.roto.transport_active && !navigating && !frozen && !cancelled_gesture
            && starts_stroke && ctx.pointer_hover_pos().is_some_and(|pos| {
                target.contains(pos) && viewport.contains(pos) && ui.clip_rect().contains(pos)
                    && ctx.layer_id_at(pos) == Some(ui.layer_id())
            })
        {
            // A very early or idle-expired entry can recover on deliberate
            // paint. Never keep restarting an idle worker on repaint.
            // The LRU retains work already completed. If preparation was
            // late, prioritize the actual incoming stroke over speculative GPU work.
            self.roto.viewer_prime.take();
            self.request_roto_entry_prewarm(true);
        }
        if self.roto.shown_key == key && !self.roto.transport_active
            && !navigating && !frozen && !cancelled_gesture {
            if let Some(pointer) = ctx
                .pointer_hover_pos()
                .filter(|p| viewport.contains(*p) && target.contains(*p))
            {
                let hover_mode = brush_mode(ctx.input(|i| i.modifiers.alt));
                let (mode, radius) = self.roto.stroke.as_ref().map_or(
                    (hover_mode, self.roto.radius),
                    |stroke| (stroke.mode.as_str(), stroke.radius),
                );
                let r = (radius as f32 * scale).max(3.);
                let color = mode_color(mode);
                painter.circle_stroke(pointer, r, egui::Stroke::new(3., Color32::BLACK));
                painter.circle_stroke(pointer, r, egui::Stroke::new(1.5, color));
                if mode != "unknown" {
                    painter.line_segment(
                        [pointer - egui::vec2(2., 0.), pointer + egui::vec2(2., 0.)],
                        egui::Stroke::new(1., color),
                    );
                    if matches!(mode, "foreground" | "known_foreground") {
                        painter.line_segment(
                            [pointer - egui::vec2(0., 2.), pointer + egui::vec2(0., 2.)],
                            egui::Stroke::new(1., color),
                        );
                    }
                }
            }
            // Preserve event order even when a complete fast stroke arrives in one repaint.
            // Widget drag thresholds can otherwise lose the press and intermediate samples.
            for event in ctx.input(|i| i.events.clone()) {
                match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers,
                    } if target.contains(pos)
                        && viewport.contains(pos)
                        && ui.clip_rect().contains(pos)
                        && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                    {
                        let point = (pos - target.min) / scale;
                        let mode = brush_mode(modifiers.alt);
                        self.roto.stroke_key = key.clone();
                        self.roto.stroke = Some(roto::Stroke {
                            id: format!("stroke-{}-{}", snap.revision, o.strokes.len()),
                            frame: self.roto_frame(),
                            mode: mode.into(),
                            radius: self.roto.radius,
                            points: vec![[point.x as f64, point.y as f64]],
                        });
                    }
                    egui::Event::PointerMoved(pos) if target.contains(pos) => {
                        if let Some(stroke) = &mut self.roto.stroke {
                            let p = (pos - target.min) / scale;
                            let point = [p.x as f64, p.y as f64];
                            if stroke.points.len() < 4096
                                && stroke
                                    .points
                                    .last()
                                    .is_none_or(|p| (p[0] - point[0]).hypot(p[1] - point[1]) > 1.)
                            {
                                stroke.points.push(point);
                            }
                        }
                    }
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    } => finished = true,
                    _ => (),
                }
            }
        }
        if !cancelled_gesture && finished {
            if let Some(stroke) = self.roto.stroke.take() {
                let mut object = o.clone();
                if object.strokes.len() < 256 && self.roto.stroke_key == key && !frozen {
                    if stroke.frame < object.first {
                        if stroke.mode != "foreground" || stroke.frame < 0
                            || object.last.saturating_sub(stroke.frame) >= roto::MAX_SPAN
                        {
                            self.status = "Paint foreground within a 48-frame Roto span, or adjust Span start first.".into();
                            ctx.request_repaint();
                            return;
                        }
                        // A fresh earlier foreground stroke is its own exact
                        // anchor. Extend bounds before dispatch, not only after
                        // propagation_range has silently rejected it.
                        object.first = stroke.frame;
                    }
                    if !self.roto.view_chosen && object.strokes.is_empty()
                        && matches!(stroke.mode.as_str(), "foreground" | "background")
                    {
                        self.roto.view = 1;
                    }
                    self.roto.transport_review_only = false;
                    if let Some((_,_,entered))=self.roto.entry_prewarm.as_ref() {
                        if !self.roto.entry_stroke_logged {
                            self.roto.entry_stroke_logged=true;
                            aetherflow_headless::roto_broker::studio_roto_warm_event(false,entered.elapsed());
                        }
                    }
                    let preview_stroke = matches!(stroke.mode.as_str(), "foreground" | "background")
                        .then(|| (stroke.id.clone(), stroke.frame, Instant::now()));
                    object.strokes.push(stroke);
                    roto::invalidate_forward(&mut object, self.roto_frame());
                    self.discard_provisional_roto();
                    self.commit_roto(object);
                    let updated = self.session.snapshot();
                    if updated.revision != snap.revision {
                        if let Some(((stroke_id, frame, captured), binding)) = preview_stroke.zip(self.alpha.item_layer.clone()) {
                            self.roto.provisional = Some(ProvisionalStroke {
                                session: updated.session_id, revision: updated.revision, binding, frame,
                                stroke_id, captured, slot: Arc::default(), visible: None,
                                displayed: None, reported: false,
                            });
                        }
                    }
                    // Mouse-up committed one complete stroke; only auto-scrub needs settling.
                    self.queue_roto_analysis_after(Duration::ZERO);
                    ctx.request_repaint();
                }
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.roto.stroke = None;
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
        roto_runtime::shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_analysis_gate_fails_closed_until_verified_helper_is_available() {
        assert!(!capability_ready(None));
        assert!(!capability_ready(Some(&Err("missing helper".into()))));
        let capability = Ok(aetherflow_headless::roto_broker::HelperCapability {
            bundle_identifier: "org.aetherflow.RotoSandbox".into(),
            helper_path: std::path::PathBuf::from("/fixture/helper"),
            helper_modified_unix_nanos: 42,
            helper_sha256: "a".repeat(64),
            gpu_device: "mps:0".into(),
            torch_version: "2.5.1".into(),
            fallback_disabled: true,
        });
        assert!(capability_ready(Some(&capability)));
        let mut wrong_device = capability.clone();
        wrong_device.as_mut().unwrap().gpu_device = "cpu".into();
        assert!(!capability_ready(Some(&wrong_device)));
        let mut wrong_torch = capability.clone();
        wrong_torch.as_mut().unwrap().torch_version = "2.6.0".into();
        assert!(!capability_ready(Some(&wrong_torch)));
        let mut fallback_enabled = capability.clone();
        fallback_enabled.as_mut().unwrap().fallback_disabled = false;
        assert!(!capability_ready(Some(&fallback_enabled)));
    }

    #[test]
    fn runtime_component_availability_requires_all_declared_parts() {
        assert_eq!(runtime_availability(3, 3), RuntimeAvailability::Ready);
        assert_eq!(runtime_availability(1, 3), RuntimeAvailability::Partial);
        assert_eq!(runtime_availability(0, 3), RuntimeAvailability::Missing);
        assert_eq!(runtime_availability(4, 3), RuntimeAvailability::Ready);
    }

    #[test]
    fn disabled_library_components_are_not_reported_as_missing_or_ready() {
        assert_eq!(
            enabled_availability(RuntimeAvailability::Ready, Some(false)),
            RuntimeAvailability::Disabled
        );
        assert_eq!(
            enabled_availability(RuntimeAvailability::Missing, Some(false)),
            RuntimeAvailability::Disabled
        );
        assert_eq!(
            enabled_availability(RuntimeAvailability::Ready, None),
            RuntimeAvailability::Checking
        );
        assert_eq!(
            enabled_availability(RuntimeAvailability::Ready, Some(true)),
            RuntimeAvailability::Ready
        );
    }

    #[test]
    fn successful_runtime_operation_invalidates_library_snapshot_for_refresh() {
        let mut snapshot = Some(aetherflow_headless::model_library::LibrarySnapshot {
            library_root: Some(std::path::PathBuf::from("/fixture/library")),
            library_available: true,
            backup_root: Some(std::path::PathBuf::from("/fixture/backup")),
            backup_available: true,
            components: Vec::new(),
        });
        let mut force_check = false;
        invalidate_library_snapshot(&mut snapshot, &mut force_check);
        assert!(snapshot.is_none(), "cached component bindings can be stale");
        assert!(
            force_check,
            "the next poll must refresh the library snapshot"
        );
    }

    #[test]
    fn unavailable_configured_library_and_backup_paths_are_preserved_but_not_usable() {
        let snapshot = aetherflow_headless::model_library::LibrarySnapshot {
            library_root: Some(std::path::PathBuf::from("/Volumes/missing/library")),
            library_available: false,
            backup_root: Some(std::path::PathBuf::from("/Volumes/missing/backup")),
            backup_available: false,
            components: Vec::new(),
        };
        assert_eq!(
            library_root_status(Some(&snapshot)),
            "Unavailable · folder not mounted"
        );
        assert!(!backup_roots_available(Some(&snapshot)));
        assert_eq!(
            snapshot.library_root.as_deref(),
            Some(std::path::Path::new("/Volumes/missing/library")),
            "a missing configured path must remain visible rather than falling back"
        );
        assert!(!model_writes_available(Some(&snapshot)));
    }

    #[test]
    fn model_mutation_buttons_do_not_dispatch_without_available_library() {
        fn click_action(label: &str, available: bool) -> bool {
            let ctx = egui::Context::default();
            let mut rect = Rect::NOTHING;
            let draw = |events: Vec<egui::Event>, rect_out: &mut Rect| {
                let mut clicked = false;
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 80.))),
                    ..Default::default()
                };
                input.events = events;
                let mut output = ctx.run_ui(input, |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let response = model_write_button(ui, label, available, false);
                        *rect_out = response.rect;
                        clicked = response.clicked();
                    });
                });
                output.textures_delta.clear();
                clicked
            };
            draw(vec![], &mut rect);
            let pointer = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let center = rect.center();
            draw(
                vec![egui::Event::PointerMoved(center), pointer(center, true)],
                &mut rect,
            );
            draw(vec![pointer(rect.center(), false)], &mut rect)
        }

        for action in ["Bind…", "Install", "Repair", "Import"] {
            assert!(
                !click_action(action, false),
                "{action} should not dispatch without an available library"
            );
            assert!(
                click_action(action, true),
                "{action} should dispatch when available"
            );
        }
    }

    #[test]
    fn roto_enable_toggle_dispatches_without_an_external_model_binding() {
        use aetherflow_headless::runtime_locations::ComponentId;

        let ctx = egui::Context::default();
        let mut enabled = false;
        let draw = |ctx: &egui::Context, enabled: &mut bool, events: Vec<egui::Event>| {
            let mut rect = Rect::NOTHING;
            let mut changed = false;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300., 80.))),
                ..Default::default()
            };
            input.events = events;
            let mut output = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let response =
                        component_enabled_checkbox(ui, ComponentId::RotoSamSmall, enabled, false);
                    rect = response.rect;
                    changed = response.changed();
                });
            });
            output.textures_delta.clear();
            (rect, changed)
        };

        let (rect, _) = draw(&ctx, &mut enabled, vec![]);
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(
            &ctx,
            &mut enabled,
            vec![
                egui::Event::PointerMoved(rect.center()),
                click(rect.center(), true),
            ],
        );
        let (_, changed) = draw(&ctx, &mut enabled, vec![click(rect.center(), false)]);
        assert!(
            changed,
            "the Roto enable action should dispatch without a binding"
        );
        assert!(enabled);
    }

    #[test]
    fn flux_image_requires_qualified_model_and_verified_runtime() {
        use aetherflow_headless::runtime_locations::ComponentStatus;
        assert!(!flux_image_available(
            ComponentStatus::Verified,
            ComponentStatus::Verified
        ));
        assert!(!flux_image_available(
            ComponentStatus::Qualified,
            ComponentStatus::Detected
        ));
        assert!(flux_image_available(
            ComponentStatus::Qualified,
            ComponentStatus::Verified
        ));
    }

    #[test]
    fn roto_status_uses_signed_helper_under_required_policy() {
        use aetherflow_headless::plugin_api::PluginExecutionPolicy;
        assert_eq!(
            roto_runtime_availability(
                PluginExecutionPolicy::MacOsSandboxRequired,
                true,
                false,
                true
            ),
            RuntimeAvailability::Ready
        );
        assert_eq!(
            roto_runtime_availability(
                PluginExecutionPolicy::MacOsSandboxRequired,
                true,
                false,
                false
            ),
            RuntimeAvailability::Partial
        );
        assert_eq!(
            roto_runtime_availability(
                PluginExecutionPolicy::MacOsSandboxRequired,
                false,
                false,
                true
            ),
            RuntimeAvailability::Partial
        );
    }

    #[test]
    fn roto_legacy_status_requires_valid_model_and_runtime() {
        use aetherflow_headless::plugin_api::PluginExecutionPolicy;
        assert_eq!(
            roto_runtime_availability(PluginExecutionPolicy::LegacyUnrestricted, true, true, false),
            RuntimeAvailability::Missing
        );
        assert_eq!(
            roto_runtime_availability(
                PluginExecutionPolicy::LegacyUnrestricted,
                false,
                false,
                true
            ),
            RuntimeAvailability::Partial
        );
        assert_eq!(
            roto_runtime_availability(PluginExecutionPolicy::LegacyUnrestricted, false, true, true),
            RuntimeAvailability::Ready
        );
    }

    fn caption_package_absent() -> aetherflow_headless::caption_runtime::PackageStatus {
        aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: false,
            payload_available: false,
            managed: aetherflow_headless::caption_runtime::ManagedState::Absent,
            installed_components: Vec::new(),
            busy: false,
        }
    }

    #[test]
    fn runtime_manager_inspection_needs_no_layer_and_does_not_start_a_job() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.roto.caption_package = Some(caption_package_absent());
        let before = studio.session.snapshot();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| studio.runtime_manager(ui, &ctx));
        });
        output.textures_delta.clear();
        studio.dispatch("runtime_manager", &ctx);
        let mut window = ctx.run_ui(egui::RawInput::default(), |_| {
            studio.runtime_manager_window(&ctx)
        });
        window.textures_delta.clear();
        assert!(studio.roto.manager_open);
        assert!(studio.roto.job.is_none());
        assert_eq!(studio.session.snapshot().document, before.document);
        assert_eq!(studio.session.revision(), before.revision);
    }

    #[test]
    fn runtime_manager_cards_fit_narrow_and_wide_viewports() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.roto.caption_package = Some(caption_package_absent());
        let ctx = egui::Context::default();
        for width in [280., 720.] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 800.),
                    )),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| studio.runtime_manager(ui, &ctx));
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            output.textures_delta.clear();
            assert!(labels.iter().any(|label| label == "SAM 2.1 Small"));
            assert!(labels.iter().any(|label| label == "Install model"));
            assert!(!labels
                .iter()
                .any(|label| label.contains("Package locations")));
            output.textures_delta.clear();
        }
        assert!(studio.roto.job.is_none());
    }

    #[test]
    #[ignore = "explicit native-Metal offscreen Runtime Manager screenshot"]
    fn capture_runtime_manager_cep_layout() {
        use aetherflow_headless::runtime_locations::{
            ComponentId, ComponentResolution, ComponentStatus, ImageProvider, Snapshot,
        };
        let out = std::env::var_os("AFS_PROPERTY_CAPTURE_DIR")
            .map(PathBuf::from)
            .expect("absolute capture directory");
        assert!(out.is_absolute());
        std::fs::create_dir_all(&out).unwrap();
        for width in [1000u32, 360u32] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
            studio.roto.capability_check_started = true;
            studio.roto.capability = Some(Err("Not installed in preview fixture".into()));
            studio.roto.caption_package = Some(caption_package_absent());
            studio.roto.runtime_locations = Some(Snapshot {
                models_root: Some(PathBuf::from(
                    "/Users/artist/Library/Application Support/AetherFlow/Models",
                )),
                image_provider: ImageProvider::Flux2Klein,
                legacy_image_available: false,
                flux_enabled: true,
                components: [
                    ComponentId::RotoSamSmall,
                    ComponentId::Flux2KleinModel,
                    ComponentId::MfluxRuntime,
                    ComponentId::CaptionPackage,
                ]
                .into_iter()
                .map(|id| ComponentResolution {
                    id,
                    path: None,
                    status: ComponentStatus::Missing,
                    bytes: None,
                    detail: String::new(),
                })
                .collect(),
                caption_transcribe: ComponentStatus::Missing,
                caption_translate: ComponentStatus::Missing,
            });
            let context = super::super::property_ui_capture::capture_context();
            context.all_styles_mut(theme::apply);
            let height = if width > 600 { 840 } else { 1300 };
            let output = context.run_ui(
                super::super::property_ui_capture::capture_raw_input(width, height, 1.),
                |root| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(14))
                        .show(root, |ui| {
                            ui.strong("RUNTIME MANAGER");
                            ui.add_space(8.);
                            studio.runtime_manager(ui, &context);
                        });
                },
            );
            let path = out.join(format!("runtime-manager-{width}.png"));
            super::super::property_ui_capture::render_full_output_to_png(
                &context, output, width, height, &path,
            );
            eprintln!("captured {}", path.display());
        }
    }

    #[test]
    fn runtime_install_search_keeps_verification_distinct_from_inference() {
        use aetherflow_headless::runtime_locations::{
            ComponentId, ComponentResolution, ComponentStatus, ImageProvider, Snapshot,
        };
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.roto.runtime_search = "sam".into();
        studio.roto.runtime_locations = Some(Snapshot {
            models_root: Some(PathBuf::from("/tmp/AetherFlow/Models")),
            image_provider: ImageProvider::Flux2Klein,
            legacy_image_available: false,
            flux_enabled: true,
            components: vec![ComponentResolution {
                id: ComponentId::RotoSamSmall,
                path: None,
                status: ComponentStatus::Verified,
                bytes: Some(184_416_285),
                detail: String::new(),
            }],
            caption_transcribe: ComponentStatus::Missing,
            caption_translate: ComponentStatus::Missing,
        });
        let before = studio.session.revision();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| studio.runtime_install_cards(ui, &ctx));
        });
        let text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        output.textures_delta.clear();
        assert!(text.iter().any(|text| text == "SAM 2.1 Small"));
        assert!(text.iter().any(|text| text == "Install model"));
        assert!(text.iter().any(|text| text == "VERIFIED FILES"));
        assert!(!text
            .iter()
            .any(|text| text == "READY" || text == "FLUX.2 Klein 4B"));
        assert!(studio.roto.runtime_locations_busy.is_none());
        assert_eq!(studio.session.revision(), before);
    }

    #[test]
    fn caption_manager_offers_per_operation_install_or_verified_remove() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let labels = |studio: &mut Studio| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    studio.caption_runtime_controls(
                        ui,
                        &ctx,
                        aetherflow_headless::language::RuntimeStatus::default(),
                    )
                });
            });
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            output.textures_delta.clear();
            labels
        };
        studio.roto.caption_package = Some(aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: aetherflow_headless::caption_runtime::ManagedState::Absent,
            installed_components: Vec::new(),
            busy: false,
        });
        let absent = labels(&mut studio);
        assert_eq!(absent.iter().filter(|label| *label == "Install").count(), 2);
        assert!(!absent.iter().any(|label| label == "Remove"));
        assert!(!absent.iter().any(|label| label == "Open Captions"));

        studio.roto.caption_package = Some(aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: aetherflow_headless::caption_runtime::ManagedState::Valid {
                bytes: 305 * 1024 * 1024,
            },
            installed_components: vec![
                aetherflow_headless::caption_runtime::CaptionComponent::Transcribe,
                aetherflow_headless::caption_runtime::CaptionComponent::Translate,
            ],
            busy: false,
        });
        let installed = labels(&mut studio);
        assert_eq!(
            installed.iter().filter(|label| *label == "Remove").count(),
            2
        );
        assert!(!installed.iter().any(|label| label == "Install"));

        studio.roto.caption_package = Some(aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: aetherflow_headless::caption_runtime::ManagedState::Empty,
            installed_components: Vec::new(),
            busy: false,
        });
        let removed = labels(&mut studio);
        assert_eq!(
            removed.iter().filter(|label| *label == "Install").count(),
            2
        );
        assert_eq!(
            removed
                .iter()
                .filter(|label| *label == "Not installed")
                .count(),
            2
        );
        assert!(!removed.iter().any(|label| label == "Remove"));

        studio.roto.caption_package = Some(aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: aetherflow_headless::caption_runtime::ManagedState::Repairable {
                bytes: 305 * 1024 * 1024,
                components: vec![
                    aetherflow_headless::caption_runtime::CaptionComponent::Transcribe,
                    aetherflow_headless::caption_runtime::CaptionComponent::Translate,
                ],
            },
            installed_components: vec![
                aetherflow_headless::caption_runtime::CaptionComponent::Transcribe,
                aetherflow_headless::caption_runtime::CaptionComponent::Translate,
            ],
            busy: false,
        });
        let repairable = labels(&mut studio);
        assert_eq!(
            repairable.iter().filter(|label| *label == "Repair").count(),
            1
        );
        assert!(!repairable
            .iter()
            .any(|label| label == "Install" || label == "Remove"));
        assert_eq!(
            repairable
                .iter()
                .filter(|label| *label == "Needs repair")
                .count(),
            2
        );

        studio.roto.caption_package = Some(aetherflow_headless::caption_runtime::PackageStatus {
            payload_present: true,
            payload_available: true,
            managed: aetherflow_headless::caption_runtime::ManagedState::Damaged,
            installed_components: Vec::new(),
            busy: false,
        });
        let unsafe_root = labels(&mut studio);
        assert!(!unsafe_root
            .iter()
            .any(|label| { label == "Repair" || label == "Install" || label == "Remove" }));
        assert_eq!(
            unsafe_root
                .iter()
                .filter(|label| *label == "Needs attention")
                .count(),
            2
        );
    }

    #[test]
    fn runtime_component_card_stays_within_narrow_and_wide_viewports() {
        let ctx = egui::Context::default();
        for width in [260., 720.] {
            let mut rect = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 500.),
                    )),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        rect = Some(
                            runtime_card(
                                ui,
                                "Captions · speech & translation",
                                RuntimeAvailability::Partial,
                                |ui| {
                                    runtime_component_row(
                                        ui,
                                        "Translation · OPUS English to Spanish",
                                        false,
                                        "Model files not found",
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        let _ = ui.button("Open Captions…");
                                        ui.weak("Loads only for analysis; no background worker.");
                                    });
                                },
                            )
                            .rect,
                        );
                    });
                },
            );
            output.textures_delta.clear();
            let rect = rect.expect("runtime card should be painted");
            assert!(
                rect.width() <= width,
                "card width {} exceeded viewport {width}",
                rect.width()
            );
            assert!(rect.min.x >= 0. && rect.max.x <= width);
        }
    }

    #[test]
    fn runtime_catalog_rows_wrap_within_narrow_and_wide_viewports() {
        let row = runtime_catalog::RuntimeRow {
            name: "FLUX.2 Klein 4B · Storyboard illustrations",
            status: runtime_catalog::ProbeStatus::AdapterWired,
            details: vec![
                std::path::PathBuf::from(
                    "C:/Example/AetherFlow/RuntimeManager/Models/LongRepresentativeModelLocation/weights-and-tokenizer",
                ),
                std::path::PathBuf::from(
                    "C:/Example/AetherFlow/RuntimeManager/Models/LongRepresentativeModelLocation/weights-and-tokenizer",
                ),
            ],
        };
        let ctx = egui::Context::default();
        for width in [260., 720.] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 500.),
                    )),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let header = runtime_catalog_row(ui, &row);
                        let clip = ui.clip_rect();
                        assert!(header.left() >= clip.left() - 1.0);
                        assert!(header.right() <= clip.right() + 1.0);
                    });
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(labels.iter().any(|label| label.contains("FLUX.2 Klein 4B")));
            assert!(labels
                .iter()
                .any(|label| label.contains("inference unverified")));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn library_path_controls_fit_narrow_widths_and_dispatch_set() {
        fn run(
            ctx: &egui::Context,
            width: f32,
            events: Vec<egui::Event>,
            path: &mut String,
        ) -> (Option<LibraryPathAction>, [Rect; 3], Rect) {
            let mut output_value = None;
            let mut rects = None;
            let mut clip = Rect::NOTHING;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 220.),
                )),
                ..Default::default()
            };
            input.events = events;
            let mut output = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    clip = ui.clip_rect();
                    let (action, widgets) = library_path_controls(
                        ui,
                        "Folder",
                        path,
                        "Choose a library folder",
                        "Browse…",
                        "/tmp/library",
                        true,
                    );
                    output_value = action;
                    rects = Some(widgets);
                });
            });
            output.textures_delta.clear();
            (output_value, rects.unwrap(), clip)
        }

        for width in [260., 360., 720.] {
            let ctx = egui::Context::default();
            let mut path = "/tmp/library".to_string();
            let (_, widgets, clip) = run(&ctx, width, vec![], &mut path);
            for rect in widgets {
                assert!(
                    rect.left() >= clip.left() - 1.0,
                    "{rect:?} escaped left at {width}px"
                );
                assert!(
                    rect.right() <= clip.right() + 1.0,
                    "{rect:?} escaped right at {width}px"
                );
            }
        }

        let ctx = egui::Context::default();
        let width = 260.;
        let mut path = "/tmp/library".to_string();
        let (_, widgets, _) = run(&ctx, width, vec![], &mut path);
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &ctx,
            width,
            vec![
                egui::Event::PointerMoved(widgets[2].center()),
                click(widgets[2].center(), true),
            ],
            &mut path,
        );
        let (action, _, _) = run(
            &ctx,
            width,
            vec![click(widgets[2].center(), false)],
            &mut path,
        );
        assert_eq!(action, Some(LibraryPathAction::Set("/tmp/library".into())));
    }

    #[test]
    fn backup_controls_dispatch_only_explicit_start_or_cancel() {
        fn draw_action(
            ctx: &egui::Context,
            active: bool,
            can_start: bool,
            events: Vec<egui::Event>,
        ) -> (Option<BackupAction>, Rect) {
            let mut action = None;
            let mut rect = Rect::NOTHING;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360., 120.),
                )),
                ..Default::default()
            };
            input.events = events;
            let mut output = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    (action, rect) = backup_action_control(ui, active, can_start);
                });
            });
            output.textures_delta.clear();
            (action, rect)
        }

        let ctx = egui::Context::default();
        let (action, disabled_rect) = draw_action(&ctx, false, false, vec![]);
        assert_eq!(action, None, "unconfigured backup must not start");
        assert!(disabled_rect.is_finite());
        assert_eq!(
            backup_progress_label(
                &aetherflow_headless::model_library::BackupProgress::default(),
                true
            ),
            "Scanning model library…"
        );

        let (action, cancel_rect) = draw_action(&ctx, true, false, vec![]);
        assert_eq!(
            action, None,
            "active progress must wait for an explicit cancel click"
        );
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw_action(
            &ctx,
            true,
            false,
            vec![
                egui::Event::PointerMoved(cancel_rect.center()),
                click(cancel_rect.center(), true),
            ],
        );
        let (action, _) = draw_action(&ctx, true, false, vec![click(cancel_rect.center(), false)]);
        assert_eq!(action, Some(BackupAction::Cancel));
        let cancelled = aetherflow_headless::model_library::BackupProgress {
            phase: aetherflow_headless::model_library::BackupPhase::Cancelled,
            ..Default::default()
        };
        assert!(backup_progress_label(&cancelled, false).contains("cancelled"));
    }

    fn fixture() -> (Studio, roto::Object, std::path::PathBuf) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "roto-ui-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.png");
        image::save_buffer(
            &path,
            &[255u8; 64 * 64 * 4],
            64,
            64,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, root.clone());
        let mut d = editor::blank();
        d.assets.push(aetherflow_headless::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            id: "plate".into(),
            name: "Plate".into(),
            kind: "image".into(),
            size: [64., 64.],
            path: Some(path.display().to_string()),
            color_linear: [1.; 4],
            duration: None,
            shape: None,
        });
        editor::feature(&mut d, "project-items.v1");
        editor::feature(&mut d, "media-sources.v1");
        let layer = d.composition_mut().layers.first_mut().unwrap();
        layer.source = Some("plate".into());
        let id = layer.id.clone();
        let o = roto::new(&d, &id, 0).unwrap();
        roto::store(&mut d, std::slice::from_ref(&o)).unwrap();
        s.session = Session::new(d).unwrap();
        s.roto.active = o.id.clone();
        s.roto.radius = 3.;
        (s, o, root)
    }
    fn draw(s: &mut Studio, o: &roto::Object, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 400.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                if s.alpha.item_layer.is_some() {
                    assert!(s.roto_layer_view(ui, ctx));
                } else {
                    s.roto_source(ui, ctx, o);
                }
            },
        );
        out.textures_delta.clear();
    }
    #[test]
    fn default_assistant_verification_is_retained_when_busy_and_reports_failure() {
        let (mut s, _, root)=fixture();
        let ctx=egui::Context::default();
        let (tx,rx)=mpsc::sync_channel(1);
        s.roto.creative_default_rx=Some(rx);
        let session=s.session.session_id();
        tx.send((session,Ok(Some(root.clone())))).unwrap();
        assert!(s.poll_default_creative_model(&ctx,false).is_none());
        assert!(s.default_creative_model_check_running());
        assert_eq!(s.poll_default_creative_model(&ctx,true).unwrap().unwrap(),(root.clone(),session));
        assert!(!s.default_creative_model_check_running());
        let (tx,rx)=mpsc::sync_channel(1);
        s.roto.creative_default_rx=Some(rx);
        tx.send((session,Err("Bundled verification failed".into()))).unwrap();
        assert_eq!(s.poll_default_creative_model(&ctx,true).unwrap().unwrap_err(),"Bundled verification failed");
        s.roto.creative_default_started=true;
        s.retry_default_creative_model();
        assert!(!s.roto.creative_default_started);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_project_and_folded_effect_dont_probe_device_but_explicit_roto_view_does() {
        let (mut s, object, root) = fixture();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            s.poll_roto(&ctx);
            assert!(!s.roto.capability_check_started);
            assert!(s.roto.capability_check.is_none());
        }
        let snap = s.session.snapshot();
        let layer = snap.document.composition().layers.first().unwrap();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            s.roto_effect_controls(ui, &ctx, layer);
        });
        output.textures_delta.clear();
        assert!(!s.roto.capability_check_started, "a folded inspector must not run a device probe");
        s.alpha.item_layer = Some((object.composition.clone(), object.layer.clone()));
        s.alpha.item_view = true;
        s.roto.shown_key = format!("{}:{}:0:{}:0", snap.session_id, snap.revision, object.id);
        s.roto.texture = Some(ctx.load_texture("already-decoded-offscreen",
            egui::ColorImage::filled([64,64], Color32::WHITE), Default::default()));
        draw(&mut s, &object, &ctx, vec![]);
        assert!(s.roto.capability_check_started, "visible Roto view requests real readiness checks");
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelled_roto_analysis_is_not_a_codec_error_and_discards_late_results() {
        let (mut s, o, root) = fixture();
        s.roto.capability_check_started = true;
        let ctx = egui::Context::default();
        let staging = root.join("late-staging.alpha");
        std::fs::write(&staging, b"discard me").unwrap();
        let snap = s.session.snapshot();
        let mut asset = snap.document.assets.first().unwrap().clone();
        asset.id = "late-staging".into();
        asset.path = Some(staging.to_string_lossy().into_owned());
        let (tx, rx) = mpsc::sync_channel(1);
        let attempt = (snap.session_id, o.id.clone(), o.revision, 0);
        s.roto.analysis_attempt = Some(attempt.clone());
        s.roto.transport_matte_job = Some(attempt);
        s.roto.job = Some(Job { session: snap.session_id, revision: snap.revision,
            cancel: Arc::new(AtomicBool::new(true)), rx, progress: Arc::new(std::sync::Mutex::new(String::new())) });
        tx.send(Ok(Outcome::Analysis(roto_runtime::Completed { object: o,
            assets: vec![asset], message: "late result".into() }))).unwrap();
        s.poll_roto(&ctx);
        assert_eq!(s.session.snapshot().document, snap.document);
        assert!(!staging.exists());
        assert!(s.roto.job.is_none() && s.roto.analysis_failure.is_none() && s.roto.transport_matte_job.is_none());
        assert!(s.status.contains("analysis stopped"));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn provisional_roto_gesture_is_ephemeral_on_seek_cancel_and_completion() {
        let (mut s, o, root) = fixture();
        let ctx = egui::Context::default();
        s.roto.capability = Some(Err("offscreen test uses an inert broker".into()));
        s.roto.capability_check_started = true;
        s.open_layer_source(&o.layer);
        s.roto.texture = Some(ctx.load_texture("provisional-test-source",
            egui::ColorImage::filled([64, 64], Color32::WHITE), Default::default()));
        let draw_here = |s: &mut Studio, events: Vec<egui::Event>| {
            let snap = s.session.snapshot();
            s.roto.shown_key = format!("{}:{}:{}:{}:{}", snap.session_id, snap.revision,
                s.alpha.item_frame, o.id, s.roto.view);
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(600., 400.))), events, ..Default::default() },
                |ui| { assert!(s.roto_layer_view(ui, &ctx)); });
            output.textures_delta.clear();
            output
        };
        draw_here(&mut s, vec![]);
        let pos = s.roto.navigation.viewport.unwrap().0.center();
        let stroke = |s: &mut Studio| {
            draw_here(s, vec![egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                    pressed: true, modifiers: Default::default() },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                    pressed: false, modifiers: Default::default() }]);
            let snap = s.session.snapshot();
            let pending = s.roto.provisional.as_mut().expect("real mouse-up created a provisional ticket");
            assert_eq!(pending.revision, snap.revision);
            // Synthetic texture ID tests the drawing/label and state without a worker.
            pending.displayed = s.roto.texture.as_ref().map(|texture| texture.id());
            let (tx, rx) = mpsc::sync_channel(1);
            let cancel = Arc::new(AtomicBool::new(false));
            s.roto.job = Some(Job { session: snap.session_id, revision: snap.revision,
                cancel: cancel.clone(), rx, progress: Arc::new(std::sync::Mutex::new(String::new())) });
            (tx, cancel)
        };
        let (tx, cancel) = stroke(&mut s);
        let painted = s.session.snapshot().document;
        let output = draw_here(&mut s, vec![]);
        assert!(s.roto.provisional.as_ref().is_some_and(|value| value.reported));
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::epaint::Shape::Text(text) if text.galley.job.text.contains("Provisional selection"))));
        assert_eq!(s.session.snapshot().document, painted, "overlay authored no assets or matte");
        // In a ganged same-composition viewer the composition clock is
        // authoritative. Mutating only the mirror is not an artist seek.
        s.frame = 1;
        s.alpha.item_frame = 1;
        draw_here(&mut s, vec![]);
        assert!(s.roto.provisional.is_none());
        s.frame = 0;
        s.alpha.item_frame = 0;
        draw_here(&mut s, vec![]);
        assert!(s.roto.provisional.is_none(), "returning to seek frame must not revive the overlay");
        assert!(!cancel.load(Ordering::Acquire), "seeking does not alter final analysis");
        tx.send(Err("test completion".into())).unwrap();
        s.poll_roto(&ctx);

        let (tx, cancel) = stroke(&mut s);
        cancel.store(true, Ordering::Release);
        s.poll_roto(&ctx);
        assert!(s.roto.provisional.is_none());
        tx.send(Err("cancelled".into())).unwrap();
        s.poll_roto(&ctx);

        let (tx, _) = stroke(&mut s);
        let snap = s.session.snapshot();
        let object = roto::read(&snap.document).into_iter().next().unwrap();
        tx.send(Ok(Outcome::Analysis(roto_runtime::Completed {
            object, assets: vec![], message: "exact result handoff".into(),
        }))).unwrap();
        s.poll_roto(&ctx);
        assert!(s.roto.provisional.is_none());
        assert!(s.roto.final_display.is_some(), "only completion arms exact-draw logging");
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn foreground_before_initial_anchor_extends_and_queues_exact_frame() {
        let (mut s, mut o, root) = fixture();
        o.first = 3;
        o.seed = 3;
        o.last = 4;
        o.strokes.push(roto::Stroke {
            id: "initial".into(), frame: 3, mode: "foreground".into(),
            radius: 8.0, points: vec![[16.,16.]],
        });
        s.commit_roto(o.clone());
        let ctx = egui::Context::default();
        s.frame = 0;
        s.roto.texture = Some(ctx.load_texture(
            "before-anchor", egui::ColorImage::new([64,64], vec![Color32::WHITE;4096]),
            Default::default(),
        ));
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:0:{}:0",snap.session_id,snap.revision,o.id);
        draw(&mut s,&o,&ctx,vec![]);
        let pos = s.roto.navigation.viewport.unwrap().0.center();
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        };
        assert_eq!(propagation_range(&o, 0), None);
        draw(&mut s,&o,&ctx,vec![egui::Event::PointerMoved(pos),button(true),button(false)]);
        let updated = roto::read(&s.session.snapshot().document).remove(0);
        assert_eq!((updated.first,updated.seed,updated.last),(0,3,4));
        assert_eq!(updated.strokes.iter().map(|s| s.frame).collect::<Vec<_>>(),vec![3,0]);
        assert_eq!(propagation_range(&updated,0),Some((0,0,0,false)));
        assert_eq!(s.roto.debounce.as_ref().map(|row|row.2),Some(0));
        assert_eq!(propagation_range(&updated,2),Some((2,3,3,true)));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,snap.document);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brush_drag_is_one_undo_and_frame_change_discards_gesture() {
        let (mut s, o, root) = fixture();
        let ctx = egui::Context::default();
        s.roto.texture = Some(ctx.load_texture(
            "brush-test",
            egui::ColorImage::new([64, 64], vec![Color32::WHITE; 4096]),
            Default::default(),
        ));
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:0:{}:0", snap.session_id, snap.revision, o.id);
        draw(&mut s, &o, &ctx, vec![]);
        let viewport = s.roto.navigation.viewport.unwrap().0;
        let side = viewport.height().min(viewport.width());
        let target = Rect::from_center_size(viewport.center(), Vec2::splat(side));
        let p = target.min + target.size() * 0.25;
        let q = p + egui::vec2(30., 20.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(
            &mut s,
            &o,
            &ctx,
            vec![egui::Event::PointerMoved(p), button(p, true)],
        );
        draw(&mut s, &o, &ctx, vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(), snap.revision);
        draw(&mut s, &o, &ctx, vec![button(q, false)]);
        let authored = roto::read(&s.session.snapshot().document);
        assert_eq!(authored[0].strokes.len(), 1);
        let due=s.roto.debounce.as_ref().expect("brush mouse-up queued").0;
        assert!(due<=Instant::now(),"committed stroke must not wait for scrub settle");
        assert_eq!(s.roto.view, 1);
        let point = authored[0].strokes[0].points[0];
        assert!((point[0] - 16.).abs() < 0.1 && (point[1] - 16.).abs() < 0.1);
        s.session.undo(s.session.revision()).unwrap();
        s.roto.view = 0;
        assert_eq!(s.session.snapshot().document, snap.document);
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:0:{}:0", snap.session_id, snap.revision, o.id);
        draw(
            &mut s,
            &o,
            &ctx,
            vec![
                egui::Event::PointerMoved(p),
                button(p, true),
                egui::Event::PointerMoved(q),
                button(q, false),
            ],
        );
        let authored = roto::read(&s.session.snapshot().document);
        assert_eq!(authored[0].strokes[0].points.len(), 2);
        assert!((authored[0].strokes[0].points[0][0] - 16.).abs() < 0.1);
        s.session.undo(s.session.revision()).unwrap();
        s.roto.view = 0;
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:0:{}:0", snap.session_id, snap.revision, o.id);
        draw(
            &mut s,
            &o,
            &ctx,
            vec![egui::Event::PointerMoved(p), button(p, true)],
        );
        draw(&mut s, &o, &ctx, vec![egui::Event::PointerMoved(q)]);
        assert!(s.roto.stroke.is_some());
        s.frame = 1;
        draw(&mut s, &o, &ctx, vec![button(q, false)]);
        assert!(s.roto.stroke.is_none());
        assert!(roto::read(&s.session.snapshot().document)[0]
            .strokes
            .is_empty());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn layer_viewer_keeps_instance_and_frame_context_separate_from_project_source() {
        let (mut s, o, root) = fixture();
        s.frame = 2;
        s.open_layer_source(&o.layer);
        assert_eq!(
            s.alpha.item_layer,
            Some((o.composition.clone(), o.layer.clone()))
        );
        s.frame = 3;
        s.alpha.item_frame = 3;
        let ctx = egui::Context::default();
        s.roto.texture = Some(ctx.load_texture(
            "layer-brush-test",
            egui::ColorImage::new([64, 64], vec![Color32::WHITE; 4096]),
            Default::default(),
        ));
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:3:{}:0", snap.session_id, snap.revision, o.id);
        draw(&mut s, &o, &ctx, vec![]);
        let p = s.roto.navigation.viewport.unwrap().0.center();
        draw(
            &mut s,
            &o,
            &ctx,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        let authored = roto::read(&s.session.snapshot().document);
        assert_eq!(authored[0].strokes[0].frame, 3);
        assert_eq!(s.frame, 3);
        let source = s.project_selection.clone();
        s.open_source_view();
        assert!(s.alpha.item_layer.is_none());
        assert_eq!(s.project_selection, source);
        assert!(!s.roto_viewer_focused());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn roto_tools_are_inline_with_scroll_at_narrow_width() {
        let (mut s, o, root) = fixture();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.open_layer_source(&o.layer);
        let ctx = egui::Context::default();
        let paint = |s: &mut Studio, width, events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 440.))),
                events, ..Default::default()
            }, |ui| assert!(s.roto_layer_view(ui, &ctx)));
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) if shape.clip_rect.contains_rect(Rect::from_min_size(text.pos, text.galley.size())) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            }).collect::<Vec<_>>()
        };
        let wide = paint(&mut s, 1100., vec![]);
        for label in ["Add", "Src"] {
            let pos = wide.iter().find(|(t, _)| t == label).unwrap_or_else(|| panic!("missing {label} in {wide:?}")).1;
            assert!(pos.x >= 120. && pos.x <= 955. && (384. ..414.).contains(&pos.y), "{label}: {pos:?}");
        }
        assert!(!wide.iter().any(|(t, _)| t.contains("sandbox") || t.contains("Roto ▾") || t == "View"));
        let origin = wide.iter().find(|(t, _)| t == "Add").unwrap().1 + egui::vec2(16., 6.);
        let click = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
            pressed, modifiers: egui::Modifiers::NONE };
        paint(&mut s, 1100., vec![egui::Event::PointerMoved(origin), click(origin,true)]);
        paint(&mut s, 1100., vec![click(origin,false)]);
        let selector = paint(&mut s, 1100., vec![]);
        let subtract = selector.iter().find(|(t, _)| t == "Subtract").unwrap_or_else(|| panic!("brush selector missing: {selector:?}")).1 + egui::vec2(12.,6.);
        paint(&mut s, 1100., vec![egui::Event::PointerMoved(subtract), click(subtract,true)]);
        paint(&mut s, 1100., vec![click(subtract,false)]);
        assert_eq!(s.roto.mode, 1, "inline selector should activate Subtract");
        let inline_icons_visible = || [false, true].into_iter().all(|is_propagate| {
            ctx.data(|data| data.get_temp::<(Rect, Rect)>(egui::Id::new(("matte-inline-control", is_propagate))))
                .is_some_and(|(button, clip)| clip.contains_rect(button) && button.top() >= 380.)
        });
        let mut minimum = None;
        for width in 490..=555 {
            paint(&mut s, width as f32, vec![]);
            if inline_icons_visible() {
                minimum = Some(width);
                break;
            }
        }
        let minimum = minimum.expect("all requested inline Roto tools should fit by 1000px");
        eprintln!("minimum 1px sample with requested inline tools fully displayed: {minimum}");
        assert!(minimum <= 531, "required controls overflow the standard center pane");
        let narrow = paint(&mut s, 305., vec![]);
        assert!(!narrow.iter().any(|(t, _)| t == "View" || t == "Roto ▾"));
        let far_right_buttons = narrow.iter().filter(|(t, p)| t.is_empty() && p.x > 165. && p.y > 384.).count();
        assert!(far_right_buttons >= 5, "playback stays at the right edge when tools scroll");
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn roto_playback_keeps_last_exact_image_while_next_matte_is_pending() {
        let (mut s, mut o, root) = fixture();
        let ctx = egui::Context::default();
        s.alpha.item_layer = Some((o.composition.clone(), o.layer.clone()));
        s.roto.view = 1;
        let tex = egui::TextureId::User(4123);
        s.roto.native_texture = Some(tex);
        s.roto.native_size = [64, 64];
        let snap = s.session.snapshot();
        let key = |frame| format!("{}:{}:{frame}:{}:1", snap.session_id, snap.revision, o.id);
        let frame_zero_key = key(0);
        let frame_one_key = key(1);
        let frame = |frame| {
            let time = Time::new(frame, 24).unwrap();
            roto::Frame {
                frame, identity: media::FrameIdentity { requested: time, pts: time,
                    full_size: [64, 64], analysis_size: [64, 64], pixel_aspect: 1.,
                    fingerprint: o.fingerprint.clone() },
                alpha: "alpha".into(), segmentation: "seg".into(), alpha_hash: String::new(),
                segmentation_hash: String::new(), size: [64, 64], revision: o.revision,
                frozen: false, absent: false,
            }
        };
        let frame0 = frame(0);
        let frame1 = frame(1);
        o.frames.push(frame0);
        s.roto.shown_key = frame_zero_key.clone();
        s.set_roto_playback_for_test();
        let draw = |s: &mut Studio, o: &roto::Object| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| s.roto_source(ui, &ctx, o));
            output.textures_delta.clear();
            output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Mesh(mesh) if mesh.texture_id == tex))
        };
        assert!(draw(&mut s, &o));
        assert_eq!(s.roto.painted_matte.as_ref().unwrap().0, frame_zero_key);
        s.alpha.item_frame = 1;
        assert!(draw(&mut s, &o), "pending matte should keep the previous image visible");
        assert_eq!(s.roto.painted_matte.as_ref().unwrap().0, frame_zero_key);
        assert!(s.roto.preview.is_none(), "do not enqueue a source-only replacement during matte playback");
        o.frames.push(frame1);
        s.roto.shown_key = frame_one_key.clone();
        assert!(draw(&mut s, &o));
        assert_eq!(s.roto.painted_matte.as_ref().unwrap().0, frame_one_key);
        assert!(s.roto.stroke.is_none());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ganged_roto_playheads_use_trimmed_source_clock_and_leave_project_unchanged() {
        let (mut s, original, root) = fixture();
        let mut doc = s.session.snapshot().document;
        let rate = Time::new(30_000, 1001).unwrap();
        let timing = aetherflow_headless::document::LayerTiming {
            start: Time::new(1, 2).unwrap(),
            in_point: Time::new(1, 1).unwrap(),
            out_point: Time::new(3, 1).unwrap(),
        };
        doc.composition_mut().fps = rate;
        editor::feature(&mut doc, "layer-timing.v1");

        doc.composition_mut().layers[0].timing = Some(timing);
        roto::store(&mut doc, &[]).unwrap();

        let o = roto::new(&doc, &original.layer, 35).unwrap();
        roto::store(&mut doc, std::slice::from_ref(&o)).unwrap();
        s.session = Session::new(doc).unwrap();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.frame = 35;
        s.open_layer_source(&o.layer);
        let ctx = egui::Context::default();
        let bounds = alpha::ViewerTransportRange::for_layer(
            s.session.snapshot().document.composition(),
            &s.session.snapshot().document.composition().layers[0],
        ).unwrap();
        let baseline = s.session.snapshot().document;
        draw(&mut s, &o, &ctx, vec![]);
        s.reveal_composition_for_timeline_input();
        s.frame = 40; // Companion work-area test drives the actual pointer scrub.
        assert!(!s.alpha.item_view);
        s.alpha.item_view = true; // Explicit return to the existing Layer Viewer tab.
        draw(&mut s, &o, &ctx, vec![]);
        assert_eq!(s.alpha.item_frame, 40);
        assert_eq!(
            aetherflow_headless::tracking::source_time(&baseline, &o.layer, s.alpha.item_frame).unwrap(),
            Time::new(25040, 30000).unwrap(),
        );
        assert!(s.roto.debounce.is_none() && s.roto.job.is_none());
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 400.));
        let mut draw_controls = |events| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                assert!(s.roto_layer_view(ui, &ctx));
            });
            out.textures_delta.clear();
            out.shapes.into_iter().find_map(|shape| match shape.shape {
                egui::Shape::Rect(r) if r.fill == Color32::from_rgb(20, 23, 29) => Some(r.rect),
                _ => None,
            }).unwrap()
        };
        let scrub = draw_controls(vec![]);
        let p = egui::pos2(scrub.left() + scrub.width() * 0.7, scrub.top() + 5.);
        let pointer = |pressed| egui::Event::PointerButton {
            pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        draw_controls(vec![egui::Event::PointerMoved(p), pointer(true)]);
        draw_controls(vec![pointer(false)]);
        assert_ne!(s.frame, 40);
        assert_eq!(s.frame, s.alpha.item_frame);
        s.frame = bounds.first - 1;
        draw(&mut s, &o, &ctx, vec![]);
        assert_eq!(s.frame, bounds.first - 1);
        assert_eq!(s.alpha.item_frame, bounds.first);
        assert!(s.roto.transport_active && s.roto.stroke.is_none());
        assert_eq!(s.session.snapshot().document, baseline);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn roto_layer_space_without_seed_does_not_move_or_start_composition() {
        let (mut s, o, root) = fixture();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.open_layer_source(&o.layer);
        let ctx = egui::Context::default();
        s.roto.texture = Some(ctx.load_texture(
            "roto-local-space-test",
            egui::ColorImage::new([64, 64], vec![Color32::WHITE; 4096]),
            Default::default(),
        ));
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:0:{}:0", snap.session_id, snap.revision, o.id);
        draw(&mut s, &o, &ctx, vec![]);
        assert!(s.roto.navigation.viewport.unwrap().0.max.y < 355., "transport must reserve visible canvas space");
        let p = s.roto.navigation.viewport.unwrap().0.center();
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 400.))),
            events: vec![
                egui::Event::PointerMoved(p),
                egui::Event::Key {
                    key: egui::Key::Space, physical_key: Some(egui::Key::Space),
                    pressed: true, repeat: false, modifiers: Default::default(),
                },
            ],
            ..Default::default()
        }, |ui| {
            assert!(s.route_item_playback_space(&ctx));
            assert!(s.roto_layer_view(ui, &ctx));
        });
        output.textures_delta.clear();
        assert!(!s.roto_viewer_is_playing());
        std::thread::sleep(Duration::from_millis(65));
        draw(&mut s, &o, &ctx, vec![]);
        assert_eq!(s.alpha.item_frame, 0);
        assert_eq!(s.frame, 0);
        assert!(!s.playing && s.roto.debounce.is_none());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn roto_playback_follows_comp_without_implicit_paint_or_analysis() {
        let (mut s, mut o, root) = fixture();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.open_layer_source(&o.layer);
        o.strokes.push(roto::Stroke {
            id: "anchor".into(), frame: 0, mode: "foreground".into(),
            radius: 8., points: vec![[20., 20.]],
        });
        s.commit_roto(o.clone());
        s.playing = true;
        s.frame = 4;
        let ctx = egui::Context::default();
        s.roto.texture = Some(ctx.load_texture(
            "layer-brush-transport-test",
            egui::ColorImage::new([64, 64], vec![Color32::WHITE; 4096]),
            Default::default(),
        ));
        let snap = s.session.snapshot();
        s.roto.shown_key = format!("{}:{}:4:{}:0", snap.session_id, snap.revision, o.id);
        draw(&mut s, &o, &ctx, vec![]);
        assert_eq!(s.alpha.item_frame, 4);
        assert!(s.roto.transport_active && s.roto.transport_review_only);
        let p = s.roto.navigation.viewport.unwrap().0.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: p, button: egui::PointerButton::Primary, pressed,
            modifiers: Default::default(),
        };
        draw(&mut s, &o, &ctx, vec![egui::Event::PointerMoved(p), button(true), button(false)]);
        assert!(s.roto.debounce.is_none());
        assert_eq!(roto::read(&s.session.snapshot().document)[0].strokes.len(), 1);
        s.playing = false;
        draw(&mut s, &o, &ctx, vec![]);
        assert!(!s.roto.transport_active && s.roto.transport_review_only);
        assert!(s.roto.debounce.is_none());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn painted_anchors_drive_bounded_forward_and_backward_propagation() {
        let (s, mut o, root) = fixture();
        o.first = 0;
        o.last = 47;
        assert_eq!(propagation_range(&o, 4), None);
        o.strokes.push(roto::Stroke {
            id: "anchor".into(),
            frame: 3,
            mode: "foreground".into(),
            radius: 8.,
            points: vec![[20., 20.]],
        });
        assert_eq!(propagation_range(&o, 8), Some((3, 8, 3, false)));
        assert_eq!(propagation_range(&o, 1), Some((1, 3, 3, true)));
        assert_eq!(propagation_range(&o, 48), None);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn playback_lookahead_keeps_the_requested_anchor_and_skips_future_conditioning() {
        let (s, mut o, root) = fixture();
        o.first = 0;
        o.last = 47;
        o.strokes.clear();
        let stroke = |id: &str, frame, mode: &str| roto::Stroke {
            id: id.into(), frame, mode: mode.into(), radius: 8., points: vec![[20., 20.]],
        };
        o.strokes.push(stroke("anchor", 3, "foreground"));
        let current = propagation_range(&o, 6).unwrap();
        assert_eq!(playback_batch_last(&o, current, 47, |_| false), 9);
        assert_eq!(playback_batch_last(&o, current, 47, |f| f == 8), 7);
        assert_eq!(playback_batch_last(&o, current, 7, |_| false), 7);
        o.strokes.push(stroke("local-correction", 8, "background"));
        assert_eq!(playback_batch_last(&o, current, 47, |_| false), 7);
        o.strokes.pop();
        o.strokes.push(stroke("next-anchor", 12, "foreground"));
        assert_eq!(propagation_range(&o, 8), Some((8, 12, 12, true)));
        assert_eq!(playback_batch_last(&o, current, 47, |_| false), 7);
        assert_eq!(playback_batch_last(&o, (8, 12, 12, true), 47, |_| false), 12);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn roto_tool_opens_one_layer_without_duplicating_existing_effect_or_subject() {
        let (mut s, o, root) = fixture();
        s.alpha.tool = alpha::Tool::RotoBrush;
        let before = roto::read(&s.session.snapshot().document);
        s.open_layer_source(&o.layer);
        s.open_layer_source(&o.layer);
        assert_eq!(
            s.layer()
                .unwrap()
                .effects
                .iter()
                .filter(|e| e.kind == "roto_brush")
                .count(),
            1
        );
        assert_eq!(
            serde_json::to_value(before).unwrap(),
            serde_json::to_value(roto::read(&s.session.snapshot().document)).unwrap()
        );
        assert_eq!(s.alpha.item_layer, Some((o.composition, o.layer)));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn deleting_roto_effect_reopens_clean_and_undo_restores_authored_subject() {
        let (mut s, mut original, root) = fixture();
        let ctx = egui::Context::default();
        s.roto.capability_check_started = true;
        let mut doc = s.session.snapshot().document;
        let mut other_layer = doc.composition().layers[0].clone();
        other_layer.id = "untouched-roto-layer".into();
        doc.composition_mut().layer_order.push(other_layer.id.clone());
        doc.composition_mut().layers.push(other_layer.clone());
        let mut other = original.clone();
        other.id = "untouched-subject".into();
        other.layer = other_layer.id;
        original.strokes.push(roto::Stroke {
            id: "old-stroke".into(),
            frame: 0,
            mode: "foreground".into(),
            radius: 12.,
            points: vec![[10., 12.], [28., 35.]],
        });
        let alpha_path = root.join("retained-alpha.png");
        let seg_path = root.join("retained-selection.png");
        for (id, path) in [("original-alpha", &alpha_path), ("original-selection", &seg_path)] {
            std::fs::write(path, b"preexisting undoable asset").unwrap();
            let mut asset = doc.assets[0].clone();
            asset.id = id.into();
            asset.path = Some(path.display().to_string());
            doc.assets.push(asset);
        }
        let time = Time::new(0, 1).unwrap();
        original.frames.push(roto::Frame {
            frame: 0,
            identity: media::FrameIdentity {
                requested: time, pts: time, full_size: [64, 64], analysis_size: [64, 64],
                pixel_aspect: 1., fingerprint: original.fingerprint.clone(),
            },
            alpha: "original-alpha".into(), segmentation: "original-selection".into(),
            alpha_hash: roto::hash(&alpha_path).unwrap(),
            segmentation_hash: roto::hash(&seg_path).unwrap(),
            size: [64, 64], revision: original.revision, frozen: true, absent: false,
        });
        roto::store(&mut doc, &[original.clone(), other.clone()]).unwrap();
        s.session = Session::new(doc).unwrap();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.open_layer_source(&original.layer);

        let snap = s.session.snapshot();
        let staged = root.join("late-result.png");
        std::fs::write(&staged, b"abandoned result").unwrap();
        let mut late = snap.document.assets[0].clone();
        late.id = "late-result".into();
        late.path = Some(staged.display().to_string());
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        s.roto.job = Some(Job {
            session: snap.session_id, revision: snap.revision, cancel: cancel.clone(), rx,
            progress: Arc::new(std::sync::Mutex::new(String::new())),
        });

        s.authoring.effect_selection = [0].into_iter().collect();
        s.ux.hover_panel = "Effects".into();
        s.dispatch("delete", &ctx);
        assert_eq!(roto::read(s.session.document()), vec![other.clone()]);
        assert!(!s.layer().unwrap().effects.iter().any(|effect| effect.kind == "roto_brush"));
        assert!(s.session.document().assets.iter().any(|asset| asset.id == "plate"));
        assert!(cancel.load(Ordering::Acquire));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(*s.session.document(), snap.document, "one Undo restores original effect, strokes and frozen frame");
        s.session.redo(s.session.revision()).unwrap();

        // This is the same entry point used by a double-click with Roto selected.
        s.open_layer_source(&original.layer);
        assert!(s.layer().unwrap().effects.iter().any(|effect| effect.kind == "roto_brush"));
        assert!(s.viewer_roto_object().is_none());
        tx.send(Ok(Outcome::Analysis(roto_runtime::Completed {
            object: original.clone(), assets: vec![late], message: "old worker completed".into(),
        }))).unwrap();
        s.poll_roto(&ctx);
        assert!(!staged.exists() && s.viewer_roto_object().is_none());
        assert!(alpha_path.exists() && seg_path.exists() && root.join("source.png").exists());

        draw(&mut s, &original, &ctx, vec![]);
        for _ in 0..1000 {
            s.poll_roto(&ctx);
            if s.viewer_roto_object().is_some() { break; }
            std::thread::sleep(Duration::from_millis(2));
        }
        let fresh = s.viewer_roto_object().expect("new source initialization");
        assert_ne!(fresh.id, original.id);
        assert!(fresh.strokes.is_empty() && fresh.frames.is_empty());
        assert!(roto::read(s.session.document()).contains(&other));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reapplying_roto_effect_does_not_revive_orphaned_legacy_subject() {
        let (mut s, mut original, root) = fixture();
        original.strokes.push(roto::Stroke {
            id: "orphaned".into(), frame: 0, mode: "foreground".into(),
            radius: 12., points: vec![[10., 12.]],
        });
        let mut doc = s.session.snapshot().document;
        roto::store(&mut doc, std::slice::from_ref(&original)).unwrap();
        // Reproduce an older project's saved state: effect absent but its
        // authored object still present in the modern Roto extension.
        doc.composition_mut().layers[0].effects.clear();
        s.session = Session::new(doc).unwrap();
        s.alpha.tool = alpha::Tool::RotoBrush;
        s.open_layer_source(&original.layer);
        assert!(s.layer().unwrap().effects.iter().any(|effect| effect.kind == "roto_brush"));
        assert!(s.viewer_roto_object().is_none());
        assert!(roto::read(s.session.document()).is_empty());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn generic_roto_effect_stack_deletion_undo_and_bypass_preserve_distinct_semantics() {
        let (mut s, original, root) = fixture();
        let mut effects = s.session.document().composition().layers[0].effects.clone();
        effects[0].enabled = false;
        let update = |effects| Command::SetCreativeStack {
            composition: original.composition.clone(), layer: original.layer.clone(),
            masks: None, effects: Some(effects),
        };
        s.session.apply(s.session.revision(), &[update(effects)]).unwrap();
        let bypass = s.session.snapshot().document;
        assert_eq!(roto::read(&bypass), vec![original.clone()]);
        s.session.apply(s.session.revision(), &[update(vec![])]).unwrap();
        assert!(roto::read(s.session.document()).is_empty());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(*s.session.document(), bypass);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_result_is_discarded_and_delete_does_not_remove_layer() {
        let (mut s, mut o, root) = fixture();
        let ctx = egui::Context::default();
        o.strokes.push(roto::Stroke {
            id: "stroke".into(),
            frame: 0,
            mode: "foreground".into(),
            radius: 3.,
            points: vec![[20., 20.]],
        });
        s.commit_roto(o.clone());
        s.ux.hover_panel = "Item viewer".into();
        s.alpha.item_layer = Some((o.composition.clone(), o.layer.clone()));
        let layers = s.session.snapshot().document.composition().layers.len();
        s.dispatch("delete", &ctx);
        assert_eq!(
            s.session.snapshot().document.composition().layers.len(),
            layers
        );
        assert!(roto::read(&s.session.snapshot().document)[0]
            .strokes
            .is_empty());
        let snap = s.session.snapshot();
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        s.roto.job = Some(Job {
            session: snap.session_id,
            revision: snap.revision,
            cancel: cancel.clone(),
            rx,
            progress: Arc::new(std::sync::Mutex::new(String::new())),
        });
        s.session.undo(s.session.revision()).unwrap();
        let expected = s.session.snapshot().document;
        tx.send(Ok(Outcome::Analysis(roto_runtime::Completed {
            object: o,
            assets: vec![],
            message: "old result".into(),
        })))
        .unwrap();
        s.poll_roto(&ctx);
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(s.session.snapshot().document, expected);
        assert!(s.status.contains("discarded"));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
}
