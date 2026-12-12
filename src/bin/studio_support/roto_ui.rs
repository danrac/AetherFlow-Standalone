use super::*;

use aetherflow_headless::{media, roto, roto_runtime};

type RuntimeInstallReporter =
    Box<dyn Fn(aetherflow_headless::runtime_locations::InstallProgress) + Send + Sync>;

/// The installer retains its worker until cancellation/transaction cleanup has
/// completed. Dropping a receiver or JoinHandle alone would detach downloads.
struct OwnedRuntimeTask {
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl OwnedRuntimeTask {
    fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    fn finish(mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Drop for OwnedRuntimeTask {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.cancel();
            // Never detach an active installer. Backend child owners kill/reap
            // during cancellation before this join returns.
            let _ = thread.join();
        }
    }
}

fn runtime_component_copy(
    platform: runtime_catalog::HostPlatform,
    id: aetherflow_headless::runtime_locations::ComponentId,
) -> (&'static str, &'static str) {
    use aetherflow_headless::runtime_locations::{ComponentId, FLUX_REQUIREMENTS};
    let windows = platform == runtime_catalog::HostPlatform::Windows;
    match id {
        ComponentId::RotoSamSmall => (
            "SAM 2.1 Small",
            "Roto Brush · segmentation checkpoint · Apache 2.0",
        ),
        ComponentId::Flux2KleinModel if windows => (
            "FLUX.2 Klein 4B (CUDA)",
            "NVIDIA CUDA · enrolled Windows runtime and model required",
        ),
        ComponentId::MfluxRuntime if windows => (
            "FLUX CUDA runtime",
            "Private Windows CUDA runtime · separate from Apple MLX packages",
        ),
        ComponentId::Flux2KleinModel => ("FLUX.2 Klein 4B", FLUX_REQUIREMENTS),
        ComponentId::MfluxRuntime => (
            "MFLUX runtime",
            "Apple silicon · macOS 26.2+ · portable FLUX runtime",
        ),
        ComponentId::CaptionPackage => (
            "Speech & translation",
            "Captions · Whisper Tiny · OPUS English to Spanish",
        ),
        ComponentId::ZImageModel => (
            "Z-Image Turbo",
            "Separate image runtime and Qwen3 text encoder required",
        ),
    }
}
fn runtime_install_unavailable(
    platform: runtime_catalog::HostPlatform,
    id: aetherflow_headless::runtime_locations::ComponentId,
) -> &'static str {
    use aetherflow_headless::runtime_locations::ComponentId;
    match (platform, id) {
        (runtime_catalog::HostPlatform::Windows, ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime) => "No enrolled Windows CUDA install is available in this build. Apple MLX packages cannot run on Windows.",
        (_, ComponentId::CaptionPackage) => "No verified caption install source is available for this platform in this build.",
        _ => "Automatic installation is not available for this platform in this build.",
    }
}
fn runtime_connect_available(
    platform: runtime_catalog::HostPlatform,
    automatic_available: bool,
) -> bool {
    platform == runtime_catalog::HostPlatform::MacOs || automatic_available
}
fn runtime_family_matches(query: &str, name: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || name.to_lowercase().contains(&query)
}
fn additional_family_names() -> &'static [&'static str] {
    &[
        "Qwen2.5-Coder 7B · Storyboard planning",
        "Local storyboard workflow",
        "FLUX.2 Klein 4B · Storyboard illustrations",
        "LTX-Video 2B · Storyboard motion",
        "T5 XXL · LTX prompt encoder",
        "RIFE Metal · Frame interpolation",
        "Z-Image Turbo · image generation",
        "Qwen3 · Z-Image text encoder",
        "HDRI · prompt panorama research model",
        "WAN 2.1 VACE 1.3B · video",
        "WAN FastMetal 5B · video",
        "One-to-All 1.3B · video",
        "SDXL · inpainting pilot",
        "SD 1.5 · line art pilot",
    ]
}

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

fn runtime_install_name(id: aetherflow_headless::runtime_locations::ComponentId) -> &'static str {
    use aetherflow_headless::runtime_locations::ComponentId;
    match id {
        ComponentId::RotoSamSmall => "SAM 2.1 Small",
        ComponentId::Flux2KleinModel => "FLUX image generator",
        ComponentId::MfluxRuntime if cfg!(target_os = "windows") => "FLUX CUDA runtime",
        ComponentId::MfluxRuntime => "MFLUX runtime",
        ComponentId::CaptionPackage => "Speech & translation",
        ComponentId::ZImageModel => "Legacy image model",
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
        result
            .as_ref()
            .is_ok_and(aetherflow_headless::roto_broker::capability_is_qualified)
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
fn platform_roto_availability(
    platform: runtime_catalog::HostPlatform,
    policy: aetherflow_headless::plugin_api::PluginExecutionPolicy,
    helper_ready: bool,
    runtime_present: bool,
    model_valid: bool,
) -> RuntimeAvailability {
    if platform == runtime_catalog::HostPlatform::Windows {
        if helper_ready && model_valid {
            RuntimeAvailability::Ready
        } else if model_valid || runtime_present {
            RuntimeAvailability::Partial
        } else {
            RuntimeAvailability::Missing
        }
    } else {
        roto_runtime_availability(policy, helper_ready, runtime_present, model_valid)
    }
}
enum Outcome {
    Model(String),
    Exported(String),
    New(roto::Object),
    Analysis(roto_runtime::Completed),
    Frozen(roto::Object),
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
    pub manager_open: bool,
    active: String,
    init_key: Option<(u64, u64, String)>,
    scrub_attempt: Option<(u64, String, u64, i64)>,
    job: Option<Job>,
    #[cfg(test)]
    texture: Option<egui::TextureHandle>,
    preview_key: String,
    shown_key: String,
    preview: Option<PendingRotoPreview>,
    preview_cancel: Option<Arc<AtomicBool>>,
    native_texture: Option<egui::TextureId>,
    native_size: [usize; 2],
    navigation: view_navigation::Navigation,
    stroke: Option<roto::Stroke>,
    stroke_key: String,
    mode: usize,
    view: usize,
    radius: f64,
    device: String,
    debounce: Option<(Instant, String, i64, u64, u64)>,
    capability_check_started: bool,
    capability_check:
        Option<mpsc::Receiver<Result<aetherflow_headless::roto_broker::HelperCapability, String>>>,
    capability_task: Option<OwnedRuntimeTask>,
    capability: Option<Result<aetherflow_headless::roto_broker::HelperCapability, String>>,
    caption_package: Option<aetherflow_headless::caption_runtime::PackageStatus>,
    caption_package_check:
        Option<mpsc::Receiver<aetherflow_headless::caption_runtime::PackageStatus>>,
    caption_package_operation: Option<mpsc::Receiver<Result<String, String>>>,
    caption_operation_task: Option<OwnedRuntimeTask>,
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
    runtime_locations_error: Option<String>,
    runtime_locations_check:
        Option<mpsc::Receiver<Result<aetherflow_headless::runtime_locations::Snapshot, String>>>,
    runtime_locations_operation:
        Option<mpsc::Receiver<Result<aetherflow_headless::runtime_locations::Snapshot, String>>>,
    runtime_locations_task: Option<OwnedRuntimeTask>,
    runtime_locations_busy: Option<String>,
    runtime_locations_force_check: bool,
    runtime_search: String,
    runtime_install_component: Option<aetherflow_headless::runtime_locations::ComponentId>,
    runtime_install_cancel: Option<Arc<AtomicBool>>,
    runtime_install_progress:
        Option<Arc<std::sync::Mutex<aetherflow_headless::runtime_locations::InstallProgress>>>,
    runtime_install_status: Option<String>,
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
                if let Some(task) = self.roto.runtime_locations_task.take() {
                    task.finish();
                }
                self.roto.runtime_locations_busy = None;
                let completed_install = self.roto.runtime_install_component.is_some();
                if let Some(id) = self.roto.runtime_install_component.take() {
                    self.roto.runtime_install_status = Some(match &result {
                        Ok(_) => format!(
                            "{} installed and connected. Component readiness is shown below.",
                            runtime_install_name(id)
                        ),
                        Err(error) => format!(
                            "{} installation did not finish: {error}",
                            runtime_install_name(id)
                        ),
                    });
                    self.roto.runtime_install_cancel = None;
                    self.roto.runtime_install_progress = None;
                    self.roto.caption_package = None;
                }
                match result {
                    Ok(snapshot) => {
                        self.roto.runtime_locations = Some(snapshot);
                        self.roto.runtime_locations_error = None;
                    }
                    Err(error) => {
                        self.roto.runtime_locations_error = Some(error);
                        if completed_install {
                            // A grouped install may have finished one component before
                            // cancellation or failure. Refresh authoritative receipts.
                            self.roto.runtime_locations = None;
                            self.roto.runtime_locations_force_check = true;
                        }
                    }
                }
                invalidate_library_snapshot(
                    &mut self.roto.library_snapshot,
                    &mut self.roto.library_force_check,
                );
                ctx.request_repaint();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.roto.runtime_locations_operation = None;
                if let Some(task) = self.roto.runtime_locations_task.take() {
                    task.finish();
                }
                self.roto.runtime_locations_busy = None;
                if self.roto.runtime_install_component.take().is_some() {
                    self.roto.runtime_locations = None;
                    self.roto.runtime_locations_force_check = true;
                }
                self.roto.runtime_install_cancel = None;
                self.roto.runtime_install_progress = None;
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

    fn start_runtime_install(
        &mut self,
        ctx: &egui::Context,
        id: aetherflow_headless::runtime_locations::ComponentId,
    ) {
        self.start_runtime_install_with(ctx, id, |id, cancel, progress| {
            aetherflow_headless::runtime_locations::install_model_with_progress(
                id, cancel, progress,
            )
        });
    }

    fn start_runtime_install_with(
        &mut self,
        ctx: &egui::Context,
        id: aetherflow_headless::runtime_locations::ComponentId,
        operation: impl FnOnce(
                aetherflow_headless::runtime_locations::ComponentId,
                Arc<AtomicBool>,
                RuntimeInstallReporter,
            ) -> Result<aetherflow_headless::runtime_locations::Snapshot, String>
            + Send
            + 'static,
    ) {
        if self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.library_check.is_some()
            || self.roto.backup_job.is_some()
            || self.roto.caption_package_busy
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(std::sync::Mutex::new(
            aetherflow_headless::runtime_locations::InstallProgress {
                phase: "Preparing installation…".into(),
                bytes_done: 0,
                bytes_total: None,
            },
        ));
        self.roto.runtime_install_component = Some(id);
        self.roto.runtime_install_cancel = Some(cancel.clone());
        self.roto.runtime_install_progress = Some(progress.clone());
        self.roto.runtime_install_status = None;
        let repaint = ctx.clone();
        self.start_runtime_locations_operation(
            ctx,
            format!("Installing {}…", runtime_install_name(id)),
            move || {
                let report: RuntimeInstallReporter = Box::new(move |update| {
                    *progress.lock().unwrap_or_else(|error| error.into_inner()) = update;
                    repaint.request_repaint();
                });
                operation(id, cancel, report)
            },
        );
    }

    fn start_runtime_locations_operation(
        &mut self,
        ctx: &egui::Context,
        label: impl Into<String>,
        operation: impl FnOnce() -> Result<aetherflow_headless::runtime_locations::Snapshot, String>
            + Send
            + 'static,
    ) {
        self.start_runtime_locations_operation_with_cancel(ctx, label, move |_| operation());
    }

    fn start_runtime_locations_operation_with_cancel(
        &mut self,
        ctx: &egui::Context,
        label: impl Into<String>,
        operation: impl FnOnce(
                Arc<AtomicBool>,
            ) -> Result<aetherflow_headless::runtime_locations::Snapshot, String>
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
        let cancel = self
            .roto
            .runtime_install_cancel
            .clone()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let worker_cancel = cancel.clone();
        let thread = std::thread::spawn(move || {
            let result = operation(worker_cancel);
            repaint.request_repaint();
            let _ = tx.send(result);
        });
        self.roto.runtime_locations_task = Some(OwnedRuntimeTask {
            cancel,
            thread: Some(thread),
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
                            if cfg!(target_os = "windows") { "FLUX CUDA runtime" } else { "MFLUX runtime · Python environment" },
                        ),
                        (ComponentId::CaptionPackage, "Caption package"),
                        (ComponentId::RotoSamSmall, "SAM 2.1 Small · Roto Brush"),
                    ] {
                        let consumer_available = !matches!(id, ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime)
                            || runtime_connect_available(runtime_catalog::HostPlatform::current(), aetherflow_headless::runtime_locations::automatic_install_available(id));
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
                                library_available && snapshot.models_root.is_some() && consumer_available,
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
                                        !busy && bound_path.is_some() && consumer_available,
                                        egui::Button::new("Verify"),
                                    )
                                    .clicked()
                            {
                                self.start_runtime_locations_operation_with_cancel(
                                    ctx,
                                    format!("Verifying {label}…"),
                                    move |cancel| {
                                        aetherflow_headless::runtime_locations::verify_component_with_cancel(id, &cancel)
                                    },
                                );
                            }
                            if id != ComponentId::ZImageModel {
                                if let Some(component) = library_component {
                                    let mut enabled = component.enabled;
                                    let response =
                                        component_enabled_checkbox(ui, id, &mut enabled, busy || !consumer_available);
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

    pub(super) fn cancel_roto_gpu_preview(&mut self) {
        if let Some(cancel) = self.roto.preview_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.roto.preview = None;
        self.roto.preview_key.clear();
        self.roto.shown_key.clear();
        self.roto.native_texture = None;
    }

    fn start_roto_capability_check_with(
        &mut self,
        ctx: &egui::Context,
        operation: impl FnOnce(
                Arc<AtomicBool>,
            )
                -> Result<aetherflow_headless::roto_broker::HelperCapability, String>
            + Send
            + 'static,
    ) {
        if self.roto.capability_check_started {
            return;
        }
        self.roto.capability_check_started = true;
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.capability_check = Some(rx);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("roto-capability-check".into())
            .spawn(move || {
                let result = operation(worker_cancel);
                ctx.request_repaint();
                let _ = tx.send(result);
            }) {
            Ok(thread) => {
                self.roto.capability_task = Some(OwnedRuntimeTask {
                    cancel,
                    thread: Some(thread),
                })
            }
            Err(error) => {
                self.roto.capability_check = None;
                self.roto.capability = Some(Err(format!(
                    "Could not start the Roto GPU runtime check: {error}"
                )));
            }
        }
    }

    fn ensure_roto_capability_check(&mut self, ctx: &egui::Context) {
        self.start_roto_capability_check_with(ctx, |cancel| {
            aetherflow_headless::roto_broker::capability_status_with_cancel(&cancel)
                .map_err(|error| error.to_string())
        });
        if self.roto.capability.is_none() {
            let received = self
                .roto
                .capability_check
                .as_ref()
                .map(mpsc::Receiver::try_recv);
            if let Some(received) = received {
                match received {
                    Ok(result) => {
                        if let Some(task) = self.roto.capability_task.take() {
                            task.finish();
                        }
                        self.roto.capability = Some(result);
                        self.roto.capability_check = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(200));
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if let Some(task) = self.roto.capability_task.take() {
                            task.finish();
                        }
                        self.roto.capability =
                            Some(Err("The Roto GPU runtime check did not complete".into()));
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
            None if cfg!(target_os = "windows") => "Checking the Windows Roto GPU runtime…".into(),
            None => "Checking the signed MPS Roto helper…".into(),
            Some(Ok(capability)) if capability_ready(self.roto.capability.as_ref()) => {
                format!(
                    "{} inference · GPU source prep and matte refinement · {} · {}",
                    if cfg!(target_os = "windows") { capability.gpu_device.as_str() } else { "MPS" },
                    capability.bundle_identifier,
                    &capability.helper_sha256[..12]
                )
            }
            Some(Ok(_)) if cfg!(target_os = "windows") => "The Roto runtime has no accepted Windows GPU inference qualification.".into(),
            Some(Ok(_)) => {
                "GPU Roto unavailable: requires the signed MPS helper, MPS mps:0, Torch 2.5.1, and operator fallback disabled."
                    .into()
            }
            Some(Err(reason)) if cfg!(target_os = "windows") => format!("GPU Roto unavailable: {reason}. Check the Windows GPU runtime; CPU analysis is not available."),
            Some(Err(reason)) => {
                format!("GPU Roto unavailable: {reason}. Install or update the signed MPS Roto helper; CPU analysis is not available.")
            }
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
        self.roto.manager_open = open;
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
        let local_store_root = self
            .roto
            .runtime_locations
            .as_ref()
            .and_then(|s| s.models_root.clone())
            .or_else(|| {
                self.roto
                    .library_snapshot
                    .as_ref()
                    .and_then(|s| s.library_root.clone())
            })
            .unwrap_or_default();
        let pilot_root = runtime_catalog::pilot_root(
            (!local_store_root.as_os_str().is_empty()).then(|| local_store_root.clone()),
        );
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
        let (legacy_image_available, hdri_model_available) = generation_location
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
        let hdri_model_installed = hdri_model_available;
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
            platform_roto_availability(
                runtime_catalog::HostPlatform::current(),
                aetherflow_headless::plugin_api::plugin_execution_policy(),
                helper_ready,
                location.is_ok(),
                if cfg!(target_os = "windows") || aetherflow_headless::plugin_api::plugin_execution_policy()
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
                                runtime_component_copy(runtime_catalog::HostPlatform::current(), aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime).0,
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
                    if ui
                        .add_enabled(runtime_catalog::HostPlatform::current() == runtime_catalog::HostPlatform::MacOs, egui::Button::new("Select Legacy Package…"))
                        .on_hover_text("Choose a verified package for this computer.")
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
                    ui.add_enabled_ui(cfg!(target_os = "macos") && catalog.storyboard_open_available, |ui| {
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
        self.runtime_install_cards_with_launcher(ui, ctx, Self::start_runtime_install);
    }

    fn runtime_install_cards_with_launcher(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        launch: impl FnMut(
            &mut Self,
            &egui::Context,
            aetherflow_headless::runtime_locations::ComponentId,
        ),
    ) {
        self.runtime_install_cards_with_support(
            ui,
            ctx,
            runtime_catalog::HostPlatform::current(),
            aetherflow_headless::runtime_locations::automatic_install_available,
            launch,
        );
    }

    fn runtime_install_cards_with_support(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        platform: runtime_catalog::HostPlatform,
        available: impl Fn(aetherflow_headless::runtime_locations::ComponentId) -> bool,
        mut launch: impl FnMut(
            &mut Self,
            &egui::Context,
            aetherflow_headless::runtime_locations::ComponentId,
        ),
    ) {
        use aetherflow_headless::runtime_locations::{self, ComponentId, ComponentStatus};
        let locations = self.roto.runtime_locations.clone();
        let busy = self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.library_check.is_some()
            || self.roto.backup_job.is_some()
            || self.roto.caption_package_busy;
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
            ComponentId::RotoSamSmall,
            ComponentId::Flux2KleinModel,
            ComponentId::CaptionPackage,
            ComponentId::MfluxRuntime,
        ]
        .map(|id| {
            let (title, detail) = runtime_component_copy(platform, id);
            (id, title, detail)
        });
        let visible = cards
            .into_iter()
            .filter(|(id, name, detail)| {
                query.is_empty()
                    || self.roto.runtime_install_component == Some(*id)
                    || format!("{name} {detail}").to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        if visible.is_empty()
            && !additional_family_names()
                .iter()
                .any(|name| runtime_family_matches(&query, name))
        {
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
                        let install_available = available(id);
                        if let Some(bytes) = runtime_locations::install_download_bytes(id).filter(|_| install_available) {
                            let size = if bytes >= 1_073_741_824 { format!("{:.1} GiB", bytes as f64 / 1_073_741_824.) } else { format!("{:.0} MiB", bytes as f64 / 1_048_576.) };
                            ui.small(format!("Download up to {size}"));
                        }
                        if let Some(component) = component
                            .filter(|component| component.status != ComponentStatus::Missing)
                        {
                            ui.small(runtime_location_status_label(component.status));
                        }
                        if id == ComponentId::CaptionPackage {
                            if let Some(snapshot) = &locations {
                                for (operation, status) in [("Transcribe", snapshot.caption_transcribe), ("Translate", snapshot.caption_translate)] {
                                    let state = if status == ComponentStatus::Missing { "Not installed" } else { runtime_location_status_label(status) };
                                    ui.small(format!("{operation}: {state}"));
                                }
                            }
                        }
                        ui.add_space(4.);
                        let install_label = match id {
                            ComponentId::RotoSamSmall => "Install model",
                            ComponentId::Flux2KleinModel => "Install image generator",
                            ComponentId::MfluxRuntime => "Install runtime",
                            ComponentId::CaptionPackage => "Install speech & translation",
                            ComponentId::ZImageModel => unreachable!(),
                        };
                        let caption_in_use = id == ComponentId::CaptionPackage
                            && aetherflow_headless::language::caption_jobs_active();
                        if self.roto.runtime_install_component == Some(id) {
                            self.runtime_install_feedback(ui);
                        } else if runtime_install_button(ui, install_label, install_available && !busy && !caption_in_use).clicked() {
                            launch(self, ctx, id);
                        }
                        if !install_available { ui.small(runtime_install_unavailable(platform, id)); }
                        match id {
                            ComponentId::RotoSamSmall => {
                                ui.small("Downloads, verifies and connects the model automatically.");
                                ui.small(if platform == runtime_catalog::HostPlatform::Windows { "Checkpoint verification does not establish Roto readiness. Processing requires a verified Windows GPU runtime." } else { "Roto processing also requires the signed Roto helper." });
                            }
                            ComponentId::Flux2KleinModel => {
                                ui.small("Downloads and connects the runtime and model together.");
                                ui.small("GPU qualification runs before the generator is selected.");
                            }
                            ComponentId::CaptionPackage => {
                                ui.small("Installs the caption runtime, Whisper Tiny and translation models.");
                                if caption_in_use { ui.small("Finish the active caption job before installing."); }
                            }
                            ComponentId::MfluxRuntime => {
                                ui.small("Downloads a verified runtime without changing your system Python.");
                            }
                            ComponentId::ZImageModel => {}
                        }
                        if matches!(id, ComponentId::Flux2KleinModel | ComponentId::MfluxRuntime)
                            && ui.horizontal(|ui| ui.add_enabled(!busy && runtime_connect_available(platform, install_available), egui::Button::new("Connect existing folder…").small())).inner.clicked() {
                            if let Some(path) = rfd::FileDialog::new().set_title(format!("Connect {title}")).pick_folder() {
                                self.start_runtime_locations_operation(ctx, format!("Connecting {title}…"), move || {
                                    runtime_locations::ensure_models_root()?;
                                    runtime_locations::bind_component(id, &path)
                                });
                            }
                        }
                    });
                }
            });
            ui.add_space(8.);
        }
        self.additional_runtime_families(ui, &query, platform);
        if runtime_catalog::loading() {
            ui.small("Checking local model catalog…");
        }
        if self.roto.runtime_install_component.is_none() {
            if let Some(label) = &self.roto.runtime_locations_busy {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
        }
        if let Some(status) = &self.roto.runtime_install_status {
            ui.label(status);
        }
        if let Some(error) = &self.roto.runtime_locations_error {
            ui.colored_label(Color32::from_rgb(240, 178, 93), error);
        }
    }

    fn additional_runtime_families(
        &self,
        ui: &mut egui::Ui,
        query: &str,
        platform: runtime_catalog::HostPlatform,
    ) {
        let names = additional_family_names()
            .iter()
            .filter(|name| runtime_family_matches(query, name))
            .collect::<Vec<_>>();
        if names.is_empty() {
            return;
        }
        let catalog = self
            .roto
            .runtime_locations
            .as_ref()
            .and_then(|s| s.models_root.as_deref())
            .and_then(runtime_catalog::cached_for);
        let rows = catalog
            .as_ref()
            .map(|c| {
                let mut rows = vec![
                    &c.planner_model,
                    &c.planner_workflow,
                    &c.flux,
                    &c.ltx,
                    &c.t5,
                    &c.rife,
                ];
                rows.extend(c.additional_families.iter());
                rows
            })
            .unwrap_or_default();
        egui::CollapsingHeader::new("Additional model families")
            .open((!query.is_empty()).then_some(true))
            .show(ui, |ui| {
                ui.small("Discovery only. Files and adapters are not GPU inference qualification.");
                for name in names {
                    let row = rows.iter().find(|row| row.name == *name);
                    let label = row.map_or("Checking known paths", |row| row.status.label());
                    egui::Frame::new().fill(theme::CARD).stroke(egui::Stroke::new(1., theme::BORDER)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| { ui.strong(*name); ui.weak(label); });
                        if name.starts_with("Qwen3") {
                            ui.small("This is the Z-Image text encoder, not the Qwen2.5 Storyboard planner.");
                        }
                        if platform == runtime_catalog::HostPlatform::Windows && (name.contains("Storyboard") || *name == "Local storyboard workflow") {
                            ui.small("No Windows Storyboard consumer is connected in this build. Ollama discovery does not enable it.");
                        } else {
                            ui.small("No automatic install action for this recipe. Operation availability comes from its compatible generation runtime.");
                        }
                        if let Some(row) = row {
                            egui::CollapsingHeader::new("Locations").id_salt(("family-paths", *name)).show(ui, |ui| {
                                for path in &row.details { ui.add(egui::Label::new(egui::RichText::new(path.display().to_string()).small().weak()).wrap()); }
                            });
                        }
                    });
                    ui.add_space(5.);
                }
            });
    }

    fn runtime_install_feedback(&self, ui: &mut egui::Ui) {
        if let Some(label) = &self.roto.runtime_locations_busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(label);
                if let Some(cancel) = &self.roto.runtime_install_cancel {
                    let requested = cancel.load(Ordering::Acquire);
                    if ui
                        .add_enabled(
                            !requested,
                            egui::Button::new(if requested {
                                "Cancelling…"
                            } else {
                                "Cancel install"
                            }),
                        )
                        .clicked()
                    {
                        cancel.store(true, Ordering::Release);
                    }
                }
            });
        }
        if let Some(progress) = &self.roto.runtime_install_progress {
            let progress = progress.lock().unwrap_or_else(|error| error.into_inner());
            ui.label(&progress.phase);
            if let Some(total) = progress.bytes_total.filter(|total| *total > 0) {
                let fraction = (progress.bytes_done as f64 / total as f64).clamp(0., 1.) as f32;
                ui.add(egui::ProgressBar::new(fraction).text(format!(
                    "{:.1} / {:.1} MiB",
                    progress.bytes_done as f64 / 1_048_576.,
                    total as f64 / 1_048_576.
                )));
            } else if progress.bytes_done > 0 {
                ui.small(format!(
                    "{:.1} MiB downloaded",
                    progress.bytes_done as f64 / 1_048_576.
                ));
            }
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
        let busy = self.roto.caption_package_busy
            || self.roto.runtime_locations_busy.is_some()
            || self.roto.library_busy.is_some()
            || self.roto.backup_job.is_some()
            || aetherflow_headless::language::caption_jobs_active();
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
        if self
            .roto
            .caption_component_operation
            .is_some_and(|(_, install)| install)
        {
            if let Some(task) = &self.roto.caption_operation_task {
                let requested = task.cancel.load(Ordering::Acquire);
                if ui
                    .add_enabled(
                        !requested,
                        egui::Button::new(if requested {
                            "Cancelling…"
                        } else {
                            "Cancel caption install"
                        }),
                    )
                    .clicked()
                {
                    task.cancel();
                }
            }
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
                    if let Some(task) = self.roto.caption_operation_task.take() {
                        task.finish();
                    }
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
                    if let Some(task) = self.roto.caption_operation_task.take() {
                        task.finish();
                    }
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
        if self.roto.caption_package_busy
            || self.roto.runtime_locations_busy.is_some()
            || aetherflow_headless::language::caption_jobs_active()
        {
            return;
        }
        self.roto.caption_package_busy = true;
        self.roto.caption_component_operation = Some((component, install));
        self.roto.caption_package = None;
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.caption_package_operation = Some(rx);
        let repaint = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let thread = std::thread::spawn(move || {
            let component_label = match component {
                aetherflow_headless::caption_runtime::CaptionComponent::Transcribe => "Transcribe",
                aetherflow_headless::caption_runtime::CaptionComponent::Translate => "Translate",
            };
            let result = if install {
                aetherflow_headless::language::install_caption_component_with_progress(
                    component,
                    worker_cancel,
                    |_| {},
                )
                .map(|bytes| {
                    format!(
                        "{component_label} component installed · {:.0} MiB",
                        bytes as f64 / 1_048_576.
                    )
                })
            } else {
                aetherflow_headless::language::remove_caption_component(component)
                    .map(|()| format!("{component_label} component removed"))
            };
            repaint.request_repaint();
            let _ = tx.send(result);
        });
        self.roto.caption_operation_task = Some(OwnedRuntimeTask {
            cancel,
            thread: Some(thread),
        });
    }

    fn start_caption_repair(&mut self, ctx: &egui::Context) {
        if self.roto.caption_package_busy
            || self.roto.runtime_locations_busy.is_some()
            || aetherflow_headless::language::caption_jobs_active()
        {
            return;
        }
        self.roto.caption_package_busy = true;
        self.roto.caption_component_operation = None;
        self.roto.caption_repair_operation = true;
        self.roto.caption_package = None;
        let (tx, rx) = mpsc::sync_channel(1);
        self.roto.caption_package_operation = Some(rx);
        let repaint = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn(move || {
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
            repaint.request_repaint();
            let _ = tx.send(result);
        });
        self.roto.caption_operation_task = Some(OwnedRuntimeTask {
            cancel,
            thread: Some(thread),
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
    pub(super) fn poll_roto(&mut self, ctx: &egui::Context) {
        self.ensure_roto_capability_check(ctx);
        if self.roto.job.is_none() {
            if let Some((at, id, frame, session, revision)) = self.roto.debounce.clone() {
                ctx.request_repaint_after(Duration::from_millis(50));
                if at.elapsed() > Duration::from_millis(350) {
                    self.roto.debounce = None;
                    let snap = self.session.snapshot();
                    if snap.session_id == session && snap.revision == revision {
                        if let Some(o) = roto::read(&snap.document).into_iter().find(|o| o.id == id)
                        {
                            if let Some((first, last, seed, reverse)) = propagation_range(&o, frame)
                            {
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
            match job.rx.try_recv() {
                Ok(result) => {
                    self.roto.job = None;
                    if let Ok(Outcome::Exported(message)) = &result {
                        self.status = message.clone();
                        return;
                    }
                    if let Ok(Outcome::Model(message)) = &result {
                        self.status = message.clone();
                        return;
                    }
                    if stale {
                        if let Ok(Outcome::Analysis(done)) = result {
                            for a in done.assets {
                                if let Some(p) = a.path {
                                    let _ = std::fs::remove_file(p);
                                }
                            }
                        }
                        self.status = "Obsolete roto result discarded".into();
                        return;
                    }
                    match result {
                        Ok(result) => {
                            let mut doc = self.session.snapshot().document;
                            let mut all = roto::read(&doc);
                            let old_mattes: std::collections::BTreeSet<_> = all
                                .iter()
                                .flat_map(|o| &o.frames)
                                .flat_map(|f| [f.alpha.clone(), f.segmentation.clone()])
                                .collect();
                            let object = match result {
                                Outcome::Model(_) | Outcome::Exported(_) => unreachable!(),
                                Outcome::New(o) | Outcome::Frozen(o) => o,
                                Outcome::Analysis(done) => {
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
                                }
                                Err(e) => self.status = e.to_string(),
                            }
                        }
                        Err(e) => self.status = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.roto.job = None;
                    self.status = "Roto worker disconnected".into()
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
                                    Err(error) => self.status = error,
                                }
                            }
                            Err(e) => self.status = e,
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.roto.preview = None;
                    self.roto.preview_cancel = None;
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(30)),
            }
        }
    }
    fn queue_roto_analysis(&mut self) {
        self.roto.debounce = Some((
            Instant::now(),
            self.roto.active.clone(),
            self.roto_frame(),
            self.session.snapshot().session_id,
            self.session.revision(),
        ));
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
        ui.label(format!("{} · {} · Layer", comp.name, layer.name));
        if self.roto.radius == 0. {
            self.roto.radius = 12.;
        }
        self.roto.device = "mps".into();
        let Some(mut o) = self.viewer_roto_object() else {
            let init_key = (snap.session_id, snap.revision, layer_id.clone());
            ui.label("Preparing Roto Brush source…");
            if self.roto.init_key.as_ref() == Some(&init_key) && self.roto.job.is_none() {
                ui.label(&self.status);
                if ui.button("Retry source initialization").clicked() {
                    self.roto.init_key = None;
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
            ui.label("Source or timing changed. Reset subject in Effect Controls before painting.");
            return true;
        }
        if !effect.enabled {
            ui.weak("Roto Brush is bypassed in the composition.");
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("roto-brush-mode")
                .selected_text(
                    [
                        "Foreground",
                        "Background",
                        "Refine Edge / Unknown",
                        "Known foreground",
                        "Known background",
                    ][self.roto.mode],
                )
                .show_ui(ui, |ui| {
                    for (i, name) in [
                        "Foreground",
                        "Background",
                        "Refine Edge / Unknown",
                        "Known foreground",
                        "Known background",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut self.roto.mode, i, *name);
                    }
                });
            ui.label("Radius");
            ui.add(icons::Number::new(&mut self.roto.radius).range(0.5..=512.))
                .on_hover_text("Brush radius in source pixels · [ smaller · ] larger");
            ui.small("px");
            egui::ComboBox::from_id_salt("roto-view-mode")
                .selected_text(
                    ["Source", "Selection", "Segmentation", "Alpha", "Composite"][self.roto.view],
                )
                .show_ui(ui, |ui| {
                    for (i, name) in ["Source", "Selection", "Segmentation", "Alpha", "Composite"]
                        .iter()
                        .enumerate()
                    {
                        ui.selectable_value(&mut self.roto.view, i, *name);
                    }
                });
        });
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
        let last = (comp.duration.seconds() * comp.fps.seconds()).ceil() as i64 - 1;
        self.alpha.item_frame = self.alpha.item_frame.clamp(0, last.max(0));
        egui::Panel::bottom(ui.id().with("roto-layer-time"))
            .exact_size(62.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let frozen = o
                        .frames
                        .iter()
                        .filter(|f| f.frame >= o.first && f.frame <= o.last && f.frozen)
                        .count();
                    ui.small(format!("{frozen}/{} frozen", o.last - o.first + 1));
                    if ui
                        .add_enabled(
                            self.roto.job.is_none(),
                            egui::Button::new(if frozen > 0 { "Unfreeze" } else { "Freeze" }),
                        )
                        .on_hover_text(
                            "Keep approved mattes for rendering; Unfreeze to paint corrections",
                        )
                        .clicked()
                    {
                        if frozen > 0 {
                            for f in &mut o.frames {
                                if f.frame >= o.first && f.frame <= o.last {
                                    f.frozen = false;
                                }
                            }
                            let first = o.first;
                            roto::invalidate_forward(&mut o, first);
                            self.commit_roto(o.clone());
                        } else {
                            self.freeze_roto(ctx, o.clone());
                        }
                    }
                    if ui
                        .add_enabled(self.roto.job.is_none(), egui::Button::new("Cache span"))
                        .on_hover_text("Analyze the selected span; review before Freeze")
                        .clicked()
                    {
                        self.analyze_roto(ctx, o.clone(), o.first, o.last, o.seed, false);
                    }
                    if let Some(job) = &self.roto.job {
                        ui.spinner();
                        ui.small(job.progress.lock().unwrap().clone());
                        if ui.small_button("Stop").clicked() {
                            job.cancel.store(true, Ordering::Release);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(
                        icons::Number::new(&mut self.alpha.item_frame)
                            .range(0..=last.max(0))
                            .prefix("Frame "),
                    );
                    let (r, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width().max(24.), 22.),
                        egui::Sense::click_and_drag(),
                    );
                    ui.painter()
                        .rect_filled(r, 2., Color32::from_rgb(20, 23, 29));
                    for f in &o.frames {
                        let x = r.left() + r.width() * f.frame as f32 / last.max(1) as f32;
                        ui.painter().hline(
                            x..=(x + r.width() / (last + 1).max(1) as f32).min(r.right()),
                            r.top() + 2.,
                            egui::Stroke::new(
                                2.,
                                if f.frozen {
                                    Color32::LIGHT_BLUE
                                } else if f.revision == o.revision {
                                    Color32::LIGHT_GREEN
                                } else {
                                    Color32::GRAY
                                },
                            ),
                        );
                    }
                    for stroke in &o.strokes {
                        let x = r.left() + r.width() * stroke.frame as f32 / last.max(1) as f32;
                        let y = r.center().y;
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![egui::pos2(x, y-4.), egui::pos2(x+4., y), egui::pos2(x,y+4.), egui::pos2(x-4.,y)],
                            Color32::from_rgb(245, 180, 113), egui::Stroke::NONE));
                    }
                    if response.clicked() || response.dragged() {
                        if let Some(p) = response.interact_pointer_pos() {
                            self.alpha.item_frame = (((p.x - r.left()) / r.width()).clamp(0., 1.)
                                * last.max(0) as f32)
                                .round() as i64;
                        }
                    }
                    let x =
                        r.left() + r.width() * self.alpha.item_frame as f32 / last.max(1) as f32;
                    ui.painter().vline(
                        x,
                        r.y_range(),
                        egui::Stroke::new(1.5, Color32::from_rgb(245, 180, 113)),
                    );
                    ui.painter().add(egui::Shape::convex_polygon(vec![egui::pos2(x-5.,r.top()),egui::pos2(x+5.,r.top()),egui::pos2(x,r.top()+7.)],Color32::from_rgb(245,180,113),egui::Stroke::NONE));

                    response.on_hover_text(
                        "Scrub layer time · diamonds: painted correction frames · blue: frozen · green: draft · gray: stale",
                    );
                });
            });
        ui.small(
            match o.frames.iter().find(|f| f.frame == self.alpha.item_frame) {
                Some(f) if f.frozen => "Frozen · Unfreeze to paint",
                Some(f) if f.revision == o.revision => "Draft matte · review before Freeze",
                Some(_) => "Stale matte · previous result retained",
                None => "Unprocessed · paint to select your subject",
            },
        );
        let attempt = (
            self.session.snapshot().session_id,
            o.id.clone(),
            o.revision,
            self.alpha.item_frame,
        );
        let needs_analysis = !o
            .frames
            .iter()
            .any(|f| f.frame == self.alpha.item_frame && (f.frozen || f.revision == o.revision));
        if needs_analysis
            && self.roto.job.is_none()
            && self.roto.debounce.is_none()
            && self.roto.scrub_attempt.as_ref() != Some(&attempt)
            && propagation_range(&o, self.alpha.item_frame).is_some()
        {
            self.roto.scrub_attempt = Some(attempt);
            self.queue_roto_analysis();
        }
        self.roto_source(ui, ctx, &o);
        true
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
        self.ensure_roto_capability_check(ctx);
        if !self.gpu_roto_available() {
            self.status = self.gpu_roto_status();
            return;
        }
        let directory = media::media_directory(&self.path);
        let device = self.roto.device.clone();
        self.start_roto_job(ctx, move |mut doc, cancel, progress| {
            doc.active_composition = Some(o.composition.clone());
            roto_runtime::analyze(
                &doc,
                o,
                roto_runtime::Analysis {
                    first,
                    last,
                    seed,
                    reverse,
                    device: &device,
                    assets_dir: &directory,
                },
                cancel,
                |s| *progress.lock().unwrap() = s,
            )
            .map(Outcome::Analysis)
        });
    }
    pub(super) fn roto_effect_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layer: &Layer,
    ) {
        self.ensure_roto_capability_check(ctx);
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
        egui::CollapsingHeader::new("Advanced · offline runtime").show(ui, |ui| {
            self.runtime_manager(ui, ctx);
        });
        ui.label(self.gpu_roto_status());
        let snap = self.session.snapshot();
        let Some(mut o) = roto::read(&snap.document)
            .into_iter()
            .find(|o| o.layer == layer.id)
        else {
            ui.label("Double-click this layer to paint in its Item Viewer.");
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
   ui.horizontal(|ui|{ui.text_edit_singleline(&mut o.name);ui.label(if cfg!(target_os = "windows") { "Roto GPU runtime qualification required" } else { "MPS inference · GPU source prep and matte refinement" }).on_hover_text(if cfg!(target_os = "windows") { "Checkpoint verification is separate from Windows GPU runtime qualification. CPU pixel inference is not a fallback." } else { "Roto analysis requires the signed MPS helper. Source preparation and matte refinement run through GPU processing; CPU and CUDA analysis routes are unavailable." });});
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
                    Instant::now(),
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
        self.roto.preview_key = key.clone();
        if self.gpu_device_lost.is_none()
            && self.roto.shown_key != key
            && self.roto.preview.is_none()
        {
            let object = o.clone();
            let frame = self.roto_frame();
            let view = self.roto.view;
            let (tx, rx) = mpsc::sync_channel(1);
            self.roto.preview = Some(rx);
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
                        if let Some(f) = object.frames.iter().find(|f| f.frame == frame) {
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
                    let display = aetherflow_headless::gpu_display::prepare_roto_resident(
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
        let native_texture = self
            .roto
            .native_texture
            .filter(|_| self.roto.shown_key == key);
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
            ui.spinner();
            return;
        };
        let (viewport, _) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::click_and_drag(),
        );
        let nav = &mut self.roto.navigation;
        let navigating = nav.interact(ui, viewport, alpha::Tool::Select);
        let size = egui::vec2(texture_size[0] as f32, texture_size[1] as f32);
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(viewport.center() + nav.pan, size * fit * nav.zoom);
        let painter = ui
            .painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()));
        painter.image(
            texture_id,
            target,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        let scale = target.width() / o.source_size[0] as f32;
        let to_view = |p: [f64; 2]| target.min + egui::vec2(p[0] as f32, p[1] as f32) * scale;
        // Authored corrections remain in the document; only the live gesture overlays the plate.
        if let Some(stroke) = &self.roto.stroke {
            let color = match stroke.mode.as_str() {
                "foreground" => Color32::LIGHT_GREEN,
                "background" => Color32::LIGHT_RED,
                _ => Color32::LIGHT_BLUE,
            };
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
        if self.roto.shown_key == key && !navigating && !frozen && !cancelled_gesture {
            if let Some(pointer) = ctx
                .pointer_hover_pos()
                .filter(|p| viewport.contains(*p) && target.contains(*p))
            {
                painter.circle_stroke(
                    pointer,
                    self.roto.radius as f32 * scale,
                    egui::Stroke::new(1., Color32::WHITE),
                );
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
                        let mode = if modifiers.alt {
                            "background"
                        } else {
                            [
                                "foreground",
                                "background",
                                "unknown",
                                "known_foreground",
                                "known_background",
                            ][self.roto.mode]
                        };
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
                    object.strokes.push(stroke);
                    roto::invalidate_forward(&mut object, self.roto_frame());
                    self.commit_roto(object);
                    self.queue_roto_analysis();
                    ctx.request_repaint_after(Duration::from_millis(50));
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
        for task in [
            &self.runtime_locations_task,
            &self.caption_operation_task,
            &self.capability_task,
        ]
        .into_iter()
        .flatten()
        {
            task.cancel();
        }
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
        drop(self.runtime_locations_task.take());
        drop(self.caption_operation_task.take());
        drop(self.capability_task.take());
        roto_runtime::shutdown();
    }
}

impl State {
    pub(super) fn is_running(&self) -> bool {
        self.job.is_some()
            || self.runtime_locations_task.is_some()
            || self.caption_operation_task.is_some()
            || self.library_busy.is_some()
            || self.backup_job.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_runtime_actions_follow_the_enrolled_catalog_and_search_all_families() {
        use aetherflow_headless::runtime_locations::ComponentId;
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.);
        let dispatched = std::cell::RefCell::new(Vec::new());
        let draw = |studio: &mut Studio, events: Vec<egui::Event>, captions: bool, width: f32| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1800.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        studio.runtime_install_cards_with_support(
                            ui,
                            &context,
                            runtime_catalog::HostPlatform::Windows,
                            |id| {
                                id == ComponentId::RotoSamSmall
                                    || (captions && id == ComponentId::CaptionPackage)
                            },
                            |_, _, id| dispatched.borrow_mut().push(id),
                        );
                    });
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some((
                            t.galley.text().to_string(),
                            t.pos + t.galley.rect.center().to_vec2(),
                        ))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            output.textures_delta.clear();
            labels
        };
        let click = |position, pressed| {
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        let labels = draw(&mut studio, vec![], false, 1000.);
        assert!(labels.iter().any(|(s, _)| s == "FLUX CUDA runtime"));
        assert!(!labels
            .iter()
            .any(|(s, _)| s.contains("Apple silicon") || s == "MFLUX runtime"));
        for label in [
            "Install image generator",
            "Install speech & translation",
            "Install model",
        ] {
            let position = labels.iter().find(|(s, _)| s == label).unwrap().1;
            draw(&mut studio, click(position, true), false, 1000.);
            draw(&mut studio, click(position, false), false, 1000.);
        }
        assert_eq!(*dispatched.borrow(), vec![ComponentId::RotoSamSmall]);
        let labels = draw(&mut studio, vec![], true, 1000.);
        let position = labels
            .iter()
            .find(|(s, _)| s == "Install speech & translation")
            .unwrap()
            .1;
        draw(&mut studio, click(position, true), true, 1000.);
        draw(&mut studio, click(position, false), true, 1000.);
        assert_eq!(
            *dispatched.borrow(),
            vec![ComponentId::RotoSamSmall, ComponentId::CaptionPackage]
        );
        for width in [360., 1000.] {
            studio.roto.runtime_search = "qwen".into();
            let labels = draw(&mut studio, vec![], false, width);
            assert!(labels.iter().any(|(s, _)| s.starts_with("Qwen2.5-Coder")));
            assert!(labels.iter().any(|(s, _)| s.starts_with("Qwen3")));
            assert!(!labels.iter().any(|(s, _)| s == "No matching components."));
        }
        assert_eq!(
            dispatched.borrow().len(),
            2,
            "search/discovery must never launch a worker"
        );
    }

    #[test]
    fn windows_checkpoint_and_executable_presence_do_not_qualify_roto() {
        use aetherflow_headless::plugin_api::PluginExecutionPolicy;
        assert_eq!(
            platform_roto_availability(
                runtime_catalog::HostPlatform::Windows,
                PluginExecutionPolicy::LegacyUnrestricted,
                false,
                true,
                true
            ),
            RuntimeAvailability::Partial
        );
        assert_eq!(
            platform_roto_availability(
                runtime_catalog::HostPlatform::Windows,
                PluginExecutionPolicy::LegacyUnrestricted,
                false,
                false,
                false
            ),
            RuntimeAvailability::Missing
        );
        assert!(!runtime_connect_available(
            runtime_catalog::HostPlatform::Windows,
            false
        ));
        assert!(runtime_connect_available(
            runtime_catalog::HostPlatform::Windows,
            true
        ));
        assert!(runtime_connect_available(
            runtime_catalog::HostPlatform::MacOs,
            false
        ));
    }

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
        assert_eq!(
            capability_ready(Some(&capability)),
            cfg!(target_os = "macos")
        );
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
        for (width, installing) in [
            (1000u32, false),
            (360u32, false),
            (1000u32, true),
            (360u32, true),
        ] {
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
            if installing {
                studio.roto.runtime_locations_busy =
                    Some("Installing FLUX image generator…".into());
                studio.roto.runtime_install_component = Some(ComponentId::Flux2KleinModel);
                studio.roto.runtime_install_cancel = Some(Arc::new(AtomicBool::new(false)));
                studio.roto.runtime_install_progress = Some(Arc::new(std::sync::Mutex::new(
                    aetherflow_headless::runtime_locations::InstallProgress {
                        phase: "Downloading FLUX model".into(),
                        bytes_done: 1_610_612_736,
                        bytes_total: Some(3_221_225_472),
                    },
                )));
            }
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
            let suffix = if installing { "-installing" } else { "" };
            let path = out.join(format!("runtime-manager-{width}{suffix}.png"));
            super::super::property_ui_capture::render_full_output_to_png(
                &context, output, width, height, &path,
            );
            eprintln!("captured {}", path.display());
        }
    }

    #[cfg(unix)]
    #[test]
    fn runtime_background_tasks_manual_cancel_and_studio_drop_wait_for_real_child_cleanup() {
        use aetherflow_headless::runtime_locations::{
            ComponentId, ComponentStatus, ImageProvider, Snapshot,
        };
        fn child_operation(
            cancel: Arc<AtomicBool>,
            ready: mpsc::SyncSender<u32>,
            observed: Arc<AtomicBool>,
            cleaned: Arc<AtomicBool>,
        ) -> Result<Snapshot, String> {
            let mut child = aetherflow_headless::language::Job::spawn(
                std::path::Path::new("/bin/sh"),
                &[
                    PathBuf::from("-c"),
                    PathBuf::from(r#"printf '{"fixture_pid":%s}\n' "$$"; exec /bin/sleep 60"#),
                ],
                &serde_json::json!({"fixture":true}),
            )?;
            let deadline = Instant::now() + Duration::from_secs(5);
            let pid = loop {
                if let Some(event) = child.poll() {
                    if let Some(pid) = event["fixture_pid"].as_u64() {
                        break pid as u32;
                    }
                    if let Some(error) = event.get("error") {
                        return Err(error.to_string());
                    }
                }
                if Instant::now() > deadline {
                    return Err("Fixture child did not start".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            ready.send(pid).map_err(|e| e.to_string())?;
            while !cancel.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            observed.store(cancel.load(Ordering::Acquire), Ordering::Release);
            // Production inference transport owns this actual process group;
            // installer ownership must wait for its Drop kill/wait to finish.
            drop(child);
            cleaned.store(true, Ordering::Release);
            Err("Fixture installation cancelled".into())
        }
        fn cancel_button(
            studio: &Studio,
            context: &egui::Context,
            events: Vec<egui::Event>,
        ) -> egui::Pos2 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 160.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default()
                        .show(root, |ui| studio.runtime_install_feedback(ui));
                },
            );
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Cancel install"
                        || text.galley.text() == "Cancelling…" =>
                {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            });
            output.textures_delta.clear();
            position.expect("active install cancellation button")
        }
        for mode in [
            "manual",
            "studio-drop",
            "caption-slot-drop",
            "startup-capability-drop",
        ] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
            studio.roto.runtime_locations = Some(Snapshot {
                models_root: Some(PathBuf::from("/fixture/Models")),
                image_provider: ImageProvider::Flux2Klein,
                components: Vec::new(),
                caption_transcribe: ComponentStatus::Missing,
                caption_translate: ComponentStatus::Missing,
            });
            let context = egui::Context::default();
            let observed = Arc::new(AtomicBool::new(false));
            let cleaned = Arc::new(AtomicBool::new(false));
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            if mode == "caption-slot-drop" {
                let cancel = Arc::new(AtomicBool::new(false));
                let worker_cancel = cancel.clone();
                let observed = observed.clone();
                let cleaned = cleaned.clone();
                let thread = std::thread::spawn(move || {
                    let _ = child_operation(worker_cancel, ready_tx, observed, cleaned);
                });
                studio.roto.caption_operation_task = Some(OwnedRuntimeTask {
                    cancel,
                    thread: Some(thread),
                });
            } else if mode == "startup-capability-drop" {
                let observed = observed.clone();
                let cleaned = cleaned.clone();
                studio.start_roto_capability_check_with(&context, move |cancel| {
                    child_operation(cancel, ready_tx, observed, cleaned)?;
                    Err("Fixture capability check cancelled".into())
                });
            } else {
                let observed = observed.clone();
                let cleaned = cleaned.clone();
                studio.start_runtime_install_with(
                    &context,
                    ComponentId::RotoSamSmall,
                    move |_, cancel, _| child_operation(cancel, ready_tx, observed, cleaned),
                );
            }
            let pid = ready_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("real fixture child PID");
            let start = Instant::now();
            if mode == "manual" {
                let position = cancel_button(&studio, &context, vec![]);
                let click = |pressed| egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                cancel_button(
                    &studio,
                    &context,
                    vec![egui::Event::PointerMoved(position), click(true)],
                );
                cancel_button(&studio, &context, vec![click(false)]);
                while studio.roto.runtime_locations_operation.is_some() {
                    studio.poll_runtime_locations(&context);
                    assert!(
                        start.elapsed() < Duration::from_secs(5),
                        "manual cancellation must finish cleanup"
                    );
                    std::thread::yield_now();
                }
                assert!(studio.roto.runtime_locations_task.is_none());
            }
            drop(studio);
            assert!(
                observed.load(Ordering::Acquire),
                "{mode} must signal cancellation"
            );
            assert!(
                cleaned.load(Ordering::Acquire),
                "{mode} must join after child cleanup"
            );
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "shutdown must not wait for the 60-second child to finish naturally"
            );
            let mut status = 0;
            let waited = unsafe { libc::waitpid(pid as i32, &mut status, libc::WNOHANG) };
            let error = std::io::Error::last_os_error().raw_os_error();
            if waited == 0 {
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                    libc::waitpid(pid as i32, &mut status, 0);
                }
            }
            assert_eq!(
                waited, -1,
                "{mode} must have reaped the child before returning"
            );
            assert_eq!(error, Some(libc::ECHILD));
        }
    }

    #[test]
    fn runtime_manager_install_clicks_dispatch_async_progress_completion_and_cancel() {
        use aetherflow_headless::runtime_locations::{
            ComponentId, ComponentResolution, ComponentStatus, ImageProvider, InstallProgress,
            Snapshot,
        };
        fn draw(
            studio: &mut Studio,
            context: &egui::Context,
            events: Vec<egui::Event>,
            launch: &mut dyn FnMut(&mut Studio, &egui::Context, ComponentId),
        ) -> std::collections::BTreeMap<String, egui::Pos2> {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 1300.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        studio.runtime_install_cards_with_support(
                            ui,
                            context,
                            runtime_catalog::HostPlatform::MacOs,
                            |_| true,
                            &mut *launch,
                        );
                    });
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_string(),
                        text.pos + text.galley.rect.center().to_vec2(),
                    )),
                    _ => None,
                })
                .collect();
            output.textures_delta.clear();
            labels
        }
        let click = |position, pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for (id, button, should_cancel) in [
            (
                ComponentId::Flux2KleinModel,
                "Install image generator",
                false,
            ),
            (ComponentId::MfluxRuntime, "Install runtime", false),
            (
                ComponentId::CaptionPackage,
                "Install speech & translation",
                false,
            ),
            (ComponentId::RotoSamSmall, "Install model", true),
        ] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
            let mut expected = Snapshot {
                models_root: Some(PathBuf::from("/fixture/AetherFlow/Models")),
                image_provider: ImageProvider::Flux2Klein,
                components: vec![ComponentResolution {
                    id,
                    path: None,
                    status: ComponentStatus::Missing,
                    bytes: None,
                    detail: String::new(),
                }],
                caption_transcribe: ComponentStatus::Missing,
                caption_translate: ComponentStatus::Missing,
            };
            studio.roto.runtime_locations = Some(expected.clone());
            studio.roto.caption_package = Some(caption_package_absent());
            expected.components[0].status = ComponentStatus::Verified;
            let revision = studio.session.revision();
            let context = egui::Context::default();
            let dispatched = Arc::new(std::sync::Mutex::new(Vec::new()));
            let recorded = dispatched.clone();
            let (started_tx, started_rx) = mpsc::sync_channel(1);
            let (finish_tx, finish_rx) = mpsc::sync_channel(1);
            let mut finish_rx = Some(finish_rx);
            let mut launch = |studio: &mut Studio, ctx: &egui::Context, requested_id| {
                recorded.lock().unwrap().push(requested_id);
                let finish = finish_rx
                    .take()
                    .expect("one explicit click must start exactly one worker");
                let started = started_tx.clone();
                let completed = expected.clone();
                studio.start_runtime_install_with(
                    ctx,
                    requested_id,
                    move |actual_id, cancel, report| {
                        report(InstallProgress {
                            phase: "Downloading fixture model".into(),
                            bytes_done: 512,
                            bytes_total: Some(1024),
                        });
                        started.send(actual_id).unwrap();
                        finish
                            .recv_timeout(Duration::from_secs(5))
                            .expect("test releases installer worker");
                        if cancel.load(Ordering::Acquire) {
                            Err("Installation cancelled; existing files preserved".into())
                        } else {
                            Ok(completed)
                        }
                    },
                );
            };
            let labels = draw(&mut studio, &context, vec![], &mut launch);
            let position = labels[button];
            draw(
                &mut studio,
                &context,
                vec![egui::Event::PointerMoved(position), click(position, true)],
                &mut launch,
            );
            draw(
                &mut studio,
                &context,
                vec![click(position, false)],
                &mut launch,
            );
            assert_eq!(started_rx.recv_timeout(Duration::from_secs(5)).unwrap(), id);
            assert_eq!(*dispatched.lock().unwrap(), [id]);
            assert!(studio.roto.runtime_locations_busy.is_some());
            let progress = studio
                .roto
                .runtime_install_progress
                .as_ref()
                .unwrap()
                .lock()
                .unwrap();
            assert_eq!(progress.phase, "Downloading fixture model");
            assert_eq!(progress.bytes_done, 512);
            drop(progress);
            let labels = draw(&mut studio, &context, vec![], &mut launch);
            assert!(labels.contains_key("Downloading fixture model"));
            assert!(labels.contains_key("Cancel install"));
            // An active install disables another install action.
            draw(
                &mut studio,
                &context,
                vec![egui::Event::PointerMoved(position), click(position, true)],
                &mut launch,
            );
            draw(
                &mut studio,
                &context,
                vec![click(position, false)],
                &mut launch,
            );
            assert_eq!(dispatched.lock().unwrap().len(), 1);
            studio.roto.runtime_search = "unrelated search".into();
            let labels = draw(&mut studio, &context, vec![], &mut launch);
            assert!(
                labels.contains_key("Cancel install"),
                "the active card remains available when search changes"
            );
            if should_cancel {
                let position = labels["Cancel install"];
                draw(
                    &mut studio,
                    &context,
                    vec![egui::Event::PointerMoved(position), click(position, true)],
                    &mut launch,
                );
                draw(
                    &mut studio,
                    &context,
                    vec![click(position, false)],
                    &mut launch,
                );
                assert!(studio
                    .roto
                    .runtime_install_cancel
                    .as_ref()
                    .unwrap()
                    .load(Ordering::Acquire));
                assert!(
                    studio.roto.runtime_locations_busy.is_some(),
                    "cancellation waits for worker cleanup"
                );
            }
            finish_tx.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while studio.roto.runtime_locations_operation.is_some() {
                studio.poll_runtime_locations(&context);
                assert!(
                    Instant::now() < deadline,
                    "background result must reach the UI"
                );
                std::thread::yield_now();
            }
            assert!(studio.roto.runtime_locations_busy.is_none());
            assert!(studio.roto.runtime_install_cancel.is_none());
            assert!(studio.roto.runtime_install_progress.is_none());
            if should_cancel {
                assert!(studio
                    .roto
                    .runtime_locations_error
                    .as_ref()
                    .unwrap()
                    .contains("cancelled"));
                assert!(studio.roto.runtime_locations.is_none(), "cancelled grouped installs refresh receipts rather than retaining stale readiness");
                assert!(studio.roto.runtime_locations_force_check);
            } else {
                assert_eq!(
                    studio.roto.runtime_locations.as_ref().unwrap().components[0].status,
                    ComponentStatus::Verified
                );
                assert!(studio
                    .roto
                    .runtime_install_status
                    .as_ref()
                    .unwrap()
                    .contains("installed and connected"));
            }
            assert_eq!(studio.session.revision(), revision);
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
                    "/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/flux2-klein-4b-4bit",
                ),
                std::path::PathBuf::from(
                    "/Volumes/FrameFusion_C/AetherFlow-Local-AI/runtime/flux2-klein-4b/bin/python",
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
        let point = authored[0].strokes[0].points[0];
        assert!((point[0] - 16.).abs() < 0.1 && (point[1] - 16.).abs() < 0.1);
        s.session.undo(s.session.revision()).unwrap();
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
        assert_eq!(s.frame, 2);
        let source = s.project_selection.clone();
        s.open_source_view();
        assert!(s.alpha.item_layer.is_none());
        assert_eq!(s.project_selection, source);
        assert!(!s.roto_viewer_focused());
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
