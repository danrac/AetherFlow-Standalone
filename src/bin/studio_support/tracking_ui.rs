use super::*;
use aetherflow_headless::{camera_broker, camera_solve, media, tracking};

const CAMERA_SOLVER_PLUGIN_ID: &str = "com.aetherflow.builtin.camera-tracker";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CameraArtifactRoute {
    NotEnabled,
    HostGpuArtifacts,
    LegacyCustomWorker,
}

fn camera_artifact_route(
    id: &str,
    enabled: bool,
    capabilities: &[String],
) -> Result<CameraArtifactRoute, &'static str> {
    if !enabled {
        return Ok(CameraArtifactRoute::NotEnabled);
    }
    if id != CAMERA_SOLVER_PLUGIN_ID {
        return Ok(CameraArtifactRoute::LegacyCustomWorker);
    }
    if capabilities
        .iter()
        .any(|value| value == "camera.gpu-artifacts.v1")
    {
        Ok(CameraArtifactRoute::HostGpuArtifacts)
    } else {
        Err("The installed Camera Tracker package must be updated to use host GPU feature artifacts")
    }
}

fn camera_seed_pair_validation(
    sample_count: usize,
    seed_a: usize,
    seed_b: usize,
) -> Option<&'static str> {
    if sample_count < 2 || seed_a >= sample_count || seed_b >= sample_count {
        return Some("The selected camera seed frames are outside the sampled range");
    }
    if seed_a == seed_b {
        return Some("The initial seed pair must use two different sampled frames");
    }
    if seed_a.abs_diff(seed_b) > 32 {
        return Some("Camera seed frames must be no more than 32 sampled frames apart");
    }
    None
}

fn camera_analysis_enabled(
    policy: aetherflow_headless::plugin_api::PluginExecutionPolicy,
    busy: bool,
    can_solve_source: bool,
    runtime_available: bool,
) -> bool {
    camera_sandbox_unavailable_reason(policy, runtime_available).is_none()
        && !busy
        && can_solve_source
        && runtime_available
}

fn camera_sandbox_unavailable_reason(
    policy: aetherflow_headless::plugin_api::PluginExecutionPolicy,
    sandbox_runtime_available: bool,
) -> Option<&'static str> {
    (policy == aetherflow_headless::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired
        && !sandbox_runtime_available)
        .then_some("Camera tracking sandbox runtime unavailable")
}

fn feature_overlay_canvas_pos(
    pixel: [f64; 2],
    source_size: [u32; 2],
    layer_size: [f64; 2],
    position: [f64; 2],
    transform: &aetherflow_headless::document::Transform,
    canvas_origin: egui::Pos2,
    preview_scale: f32,
) -> Option<egui::Pos2> {
    if source_size.contains(&0)
        || layer_size
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.)
        || pixel.iter().any(|value| !value.is_finite())
        || !preview_scale.is_finite()
        || preview_scale <= 0.
    {
        return None;
    }
    let local = [
        pixel[0] * layer_size[0] / source_size[0] as f64,
        pixel[1] * layer_size[1] / source_size[1] as f64,
    ];
    let world = evaluate::world(local, position, transform);
    Some(canvas_origin + egui::vec2(world[0] as f32, world[1] as f32) * preview_scale)
}

fn bundled_openmvg_runtime() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let contents = executable.parent()?.parent()?;
    let root = contents.join("Resources/OpenMVG");
    camera_solve::openmvg::Toolchain::from_root(&root)
        .ok()
        .map(|_| root)
}

pub(super) fn has_saved_camera_solve(doc: &Document) -> bool {
    doc.extensions
        .get(camera_solve::EXT)
        .and_then(|value| value.as_array())
        .is_some_and(|solves| {
            solves.iter().any(|solve| {
                solve["composition"].as_str() == Some(doc.composition().id.as_str())
                    && solve["layer"].as_str().is_some_and(|layer| {
                        doc.composition()
                            .layers
                            .iter()
                            .any(|candidate| candidate.id == layer)
                    })
            })
        })
}

fn retained_camera_solve(doc: &Document, layer: &str) -> Option<camera_solve::Solve> {
    camera_solve::read(doc)
        .into_iter()
        .rev()
        .find(|solve| solve.composition == doc.composition().id && solve.layer == layer)
}

fn restorable_camera_solve(
    doc: &Document,
    layer: &str,
    session_revision: u64,
) -> Option<camera_solve::Solve> {
    let mut solve = retained_camera_solve(doc, layer)?;
    // Retain performs the canonical schema, active-composition, footage-layer,
    // and current-source-fingerprint checks. A saved solve may have been
    // analyzed in a prior Session, so its serialized source_revision is kept
    // as provenance and is not compared with this Session's revision.
    camera_solve::retain(doc, &solve).ok()?;
    if !solve.poses.iter().all(|pose| {
        aetherflow_headless::tracking::source_time(doc, layer, pose.frame)
            .is_ok_and(|time| time.compare(pose.source.requested).is_eq())
    }) {
        return None;
    }
    // Only this transient review copy is bound to the reopened/current Session.
    solve.source_revision = session_revision;
    Some(solve)
}

type CameraRestoreKey = (u64, u64, String, String);

fn camera_restore_key(
    snapshot: &aetherflow_headless::session::Snapshot,
    layer: &str,
) -> CameraRestoreKey {
    (
        snapshot.session_id,
        snapshot.revision,
        snapshot.document.composition().id.clone(),
        layer.to_owned(),
    )
}

struct CameraAnalysisSettings<'a> {
    layer_id: &'a str,
    source_revision: u64,
    runtime_root: &'a str,
    start: i64,
    end_exclusive: i64,
    step: u32,
    seed_a: usize,
    seed_b: usize,
    focal_pixels: f64,
    minimum_points: u32,
}

/// Prefer an explicitly trusted Camera Tracker analysis plugin when one is
/// installed. The host validates its serialized solve against the live
/// document before exposing it for review; `None` preserves the current
/// bundled OpenMVG path when no replacement is enabled.
fn run_external_camera_solver(
    doc: &Document,
    settings: &CameraAnalysisSettings<'_>,
    shot: &camera_solve::openmvg::ExtractedShot,
    work_dir: &std::path::Path,
    cancel: &AtomicBool,
    progress: &AtomicI64,
) -> Result<Option<camera_solve::Solve>, String> {
    use aetherflow_headless::plugin_api::{
        start_enabled_analysis_job, AnalysisJobEvent, AnalysisJobRequest,
    };
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == settings.layer_id)
        .ok_or("Camera Tracker source layer is missing")?;
    let source = layer
        .source
        .as_deref()
        .and_then(|id| doc.assets.iter().find(|item| item.id == id))
        .ok_or("Camera Tracker source footage is missing")?;
    let source_uri = source
        .path
        .clone()
        .ok_or("External Camera Tracker requires a file-backed source")?;
    let source_fingerprint = shot.fingerprint.clone();
    let frame_rate_num = u32::try_from(doc.composition().fps.num)
        .map_err(|_| "Composition frame-rate numerator is invalid")?;
    let frame_rate_den = u32::try_from(doc.composition().fps.den)
        .map_err(|_| "Composition frame-rate denominator is invalid")?;
    let artifact_route = aetherflow_headless::plugin_api::external_effect_plugins()
        .into_iter()
        .find(|(plugin, _)| plugin.manifest.id == CAMERA_SOLVER_PLUGIN_ID)
        .map(|(plugin, enabled)| {
            camera_artifact_route(&plugin.manifest.id, enabled, &plugin.manifest.capabilities)
        })
        .transpose()
        .map_err(str::to_owned)?
        .unwrap_or(CameraArtifactRoute::NotEnabled);
    let mut gpu_artifact_context = serde_json::Map::new();
    if artifact_route == CameraArtifactRoute::HostGpuArtifacts {
        if aetherflow_headless::plugin_api::plugin_execution_policy()
            == aetherflow_headless::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired
        {
            return Err(
                "Camera GPU artifact analysis is unavailable in required App Sandbox mode".into(),
            );
        }
        let options = camera_solve::openmvg::Options {
            seed_pair: [
                shot.views[settings.seed_a].name.clone(),
                shot.views[settings.seed_b].name.clone(),
            ],
            focal_pixels: settings.focal_pixels,
            sequence_overlap: settings.seed_a.abs_diff(settings.seed_b).clamp(4, 32) as u8,
        };
        let root = work_dir.join("camera-gpu-artifacts");
        let (_manifest, manifest_sha256) = camera_solve::openmvg::prepare_external_gpu_artifacts(
            &camera_solve::openmvg::Toolchain::from_root(settings.runtime_root)
                .map_err(|error| error.to_string())?,
            shot,
            &options,
            &root,
            cancel,
            progress,
        )
        .map_err(|error| error.to_string())?;
        gpu_artifact_context.insert("gpuArtifactRoot".into(), serde_json::json!(root));
        gpu_artifact_context.insert(
            "gpuArtifactManifestSha256".into(),
            serde_json::json!(manifest_sha256),
        );
        gpu_artifact_context.insert(
            "gpuArtifactCapability".into(),
            serde_json::json!("camera.gpu-artifacts.v1"),
        );
        gpu_artifact_context.insert(
            "gpuInputViews".into(),
            serde_json::json!(shot
                .views
                .iter()
                .map(|view| serde_json::json!({
                    "name": &view.name, "compositionFrame": view.comp_frame, "identity": &view.source
                }))
                .collect::<Vec<_>>()),
        );
    }
    let mut context = serde_json::json!({
        "runtimeRoot": settings.runtime_root,
        "layerId": settings.layer_id,
        "sourceRevision": settings.source_revision,
        "sampleStep": settings.step,
        "seedIndexA": settings.seed_a,
        "seedIndexB": settings.seed_b,
        "seedPair": [shot.views[settings.seed_a].name, shot.views[settings.seed_b].name],
        "sequenceOverlap": settings.seed_a.abs_diff(settings.seed_b).clamp(4, 32),
        "imagesDirectory": shot.images,
        "outputDirectory": work_dir.join("external-camera-solve"),
        "imageNames": shot.views.iter().map(|view| view.name.as_str()).collect::<Vec<_>>(),
        "imageSize": shot.size,
    });
    if let Some(object) = context.as_object_mut() {
        object.extend(gpu_artifact_context);
    }
    let request = AnalysisJobRequest {
        source_uri,
        source_fingerprint,
        start_frame: settings.start,
        end_frame: settings.end_exclusive,
        frame_rate_num,
        frame_rate_den,
        parameters: [
            (
                "focalPixels".into(),
                serde_json::json!(settings.focal_pixels),
            ),
            (
                "minimumPointsPerFrame".into(),
                serde_json::json!(settings.minimum_points),
            ),
        ]
        .into_iter()
        .collect(),
        context,
    };
    let Some(mut job) = start_enabled_analysis_job(CAMERA_SOLVER_PLUGIN_ID, request)
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let mut cancel_sent = false;
    loop {
        if cancel.load(Ordering::Acquire) && !cancel_sent {
            job.cancel().map_err(|error| error.to_string())?;
            cancel_sent = true;
        }
        match job.poll().map_err(|error| error.to_string())? {
            Some(AnalysisJobEvent::Progress { fraction, .. }) => {
                progress.store((fraction * 1000.).round() as i64, Ordering::Release);
            }
            Some(AnalysisJobEvent::Result(value)) => {
                let solve = camera_solve::openmvg::parse_scene_with_quality(
                    &value,
                    shot,
                    doc,
                    camera_solve::openmvg::SolveRequest {
                        source_revision: settings.source_revision,
                        layer: settings.layer_id.to_owned(),
                        name: "Camera Solve".into(),
                        requested_frames: shot.views.len() as u32,
                    },
                    camera_solve::openmvg::QualitySettings {
                        minimum_points_per_frame: settings.minimum_points,
                        ..camera_solve::openmvg::QualitySettings::default()
                    },
                )
                .map_err(|error| {
                    format!("Camera Tracker plugin returned an invalid solve: {error}")
                })?;
                if solve.source_revision != settings.source_revision
                    || solve.layer != settings.layer_id
                    || solve.composition != doc.composition().id
                {
                    return Err("Camera Tracker plugin result does not match the selected layer and revision".into());
                }
                camera_solve::retain(doc, &solve).map_err(|error| error.to_string())?;
                return Ok(Some(solve));
            }
            Some(AnalysisJobEvent::Failed(error)) => {
                return Err(format!("{}: {}", error.code, error.message));
            }
            Some(AnalysisJobEvent::Cancelled) => {
                return Err("Camera analysis cancelled".into());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(25)),
        }
    }
}
enum Outcome {
    New(tracking::Tracker),
    Analysis(tracking::Tracker),
    Preview(
        PreviewTicket,
        media::FrameIdentity,
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ),
    CameraSolve(camera_solve::Solve),
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewTicket {
    session: u64,
    revision: u64,
    tracker: String,
    source: String,
    source_fingerprint: String,
    frame: i64,
    requested: aetherflow_headless::document::Time,
    actual_pts: Option<aetherflow_headless::document::Time>,
    full_size: [u32; 2],
    analysis_size: [u32; 2],
}
impl PreviewTicket {
    fn same_request(&self, other: &Self) -> bool {
        self.session == other.session
            && self.revision == other.revision
            && self.tracker == other.tracker
            && self.source == other.source
            && self.source_fingerprint == other.source_fingerprint
            && self.frame == other.frame
            && self.requested == other.requested
            && self.full_size == other.full_size
            && self.analysis_size == other.analysis_size
    }

    fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}/{}:{}:{}x{}:{}x{}",
            self.session,
            self.revision,
            self.tracker,
            self.source,
            self.source_fingerprint,
            self.requested.num,
            self.requested.den,
            self.frame,
            self.full_size[0],
            self.full_size[1],
            self.analysis_size[0],
            self.analysis_size[1]
        )
    }
    fn matches_identity(&self, identity: &media::FrameIdentity) -> bool {
        identity.requested == self.requested
            && identity.pts.den > 0
            && identity.fingerprint == self.source_fingerprint
            && identity.full_size == self.full_size
            && identity.analysis_size == self.analysis_size
            && (identity.pixel_aspect - 1.).abs() <= 1e-6
    }
}
struct Job {
    session: u64,
    revision: u64,
    preview_ticket: Option<PreviewTicket>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicI64>,
    rx: mpsc::Receiver<Result<Outcome, String>>,
}
#[derive(Default)]
pub struct State {
    pub open: bool,
    pub viewing: bool,
    active: String,
    point: usize,
    job: Option<Job>,
    texture: Option<egui::TextureId>,
    preview_key: String,
    displayed: Option<PreviewTicket>,
    displayed_identity: Option<media::FrameIdentity>,
    draft: Option<(u64, u64, i64, tracking::Tracker)>,
    navigation: view_navigation::Navigation,
    drag: Option<(usize, String, egui::Pos2, tracking::Point)>,
    target: String,
    rotation: bool,
    scale: bool,
    replace: bool,
    camera_start: i64,
    camera_end: i64,
    camera_step: u32,
    pub(super) camera_focal: f64,
    pub(super) camera_min_points: u32,
    camera_seed_a: usize,
    camera_seed_b: usize,
    camera_scale_reference: bool,
    camera_scale_frame_a: i64,
    camera_scale_frame_b: i64,
    camera_scale_distance: f64,
    camera_origin_reference: bool,
    camera_origin_frame: i64,
    reveal_camera_solver: bool,
    camera_feature: Option<u64>,
    camera_additional_features: Vec<u64>,
    camera_feature_solve: Option<String>,
    camera_result: Option<(u64, camera_solve::Solve)>,
    camera_restore_attempt: Option<CameraRestoreKey>,
    camera_capability: Option<Result<camera_broker::HelperCapability, String>>,
    camera_capability_rx: Option<mpsc::Receiver<Result<camera_broker::HelperCapability, String>>>,
}
impl State {
    fn clear_preview_display(&mut self) {
        self.texture = None;
        self.displayed = None;
        self.displayed_identity = None;
    }

    fn clear_preview_state(&mut self) {
        if let Some(job) = self.job.as_ref().filter(|job| job.preview_ticket.is_some()) {
            job.cancel.store(true, Ordering::Release);
        }
        self.preview_key.clear();
        self.clear_preview_display();
    }

    fn invalidate_preview_for(&mut self, requested: &PreviewTicket) -> bool {
        let same_display = self
            .displayed
            .as_ref()
            .is_some_and(|displayed| displayed.same_request(requested));
        let same_pending = self.preview_key == requested.key();
        let changed = (!self.preview_key.is_empty() && !same_pending)
            || (self.displayed.is_some() && !same_display);
        if changed {
            self.clear_preview_state();
        }
        changed
    }
}
impl Studio {
    pub(super) fn cancel_tracking_gpu_preview(&mut self) {
        if let Some(job) = self
            .tracking
            .job
            .as_ref()
            .filter(|job| job.preview_ticket.is_some())
        {
            job.cancel.store(true, Ordering::Release);
        }
        self.tracking.clear_preview_state();
        self.clear_tracking_preview_gpu();
    }

    fn clear_tracking_display(&mut self) {
        self.tracking.clear_preview_state();
        self.clear_tracking_preview_gpu();
    }

    fn clear_tracking_preview_display(&mut self) {
        self.tracking.clear_preview_display();
        self.clear_tracking_preview_gpu();
    }

    fn camera_feature_markers(
        &self,
        doc: &Document,
        canvas_origin: egui::Pos2,
        preview_scale: f32,
        image_rect: egui::Rect,
    ) -> Vec<(u64, egui::Pos2)> {
        let Some((revision, solve)) = self.tracking.camera_result.as_ref() else {
            return Vec::new();
        };
        if *revision != self.session.revision()
            || solve.composition != doc.composition().id
            || self.selected != solve.layer
        {
            return Vec::new();
        }
        let features: Vec<_> = solve
            .features
            .iter()
            .filter_map(|feature| {
                let pixel = feature
                    .observations
                    .iter()
                    .find(|observation| observation.frame == self.frame)
                    .map(|observation| observation.pixel)
                    .or_else(|| {
                        (feature.reference_frame == self.frame).then_some(feature.reference_pixel)
                    })?;
                Some((feature, pixel))
            })
            .collect();
        if features.is_empty() {
            return Vec::new();
        }
        let Some(layer) = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == solve.layer)
        else {
            return Vec::new();
        };
        let Ok(time) = evaluate::frame_time(doc.composition(), self.frame) else {
            return Vec::new();
        };
        let Ok((position, _)) = evaluate::layer_values(layer, time) else {
            return Vec::new();
        };
        let Ok(transform) = evaluate::transform(layer, time) else {
            return Vec::new();
        };
        let Ok(parent_correction) = parenting::correction(doc, layer, time) else {
            return Vec::new();
        };
        let mut markers = Vec::new();
        for (feature, pixel) in features {
            let Some(point) = feature_overlay_canvas_pos(
                pixel,
                solve.source_size,
                evaluate::material(doc, layer).0,
                position,
                &transform,
                canvas_origin,
                preview_scale,
            ) else {
                continue;
            };
            let local = [
                (point.x - canvas_origin.x) as f64 / preview_scale as f64,
                (point.y - canvas_origin.y) as f64 / preview_scale as f64,
            ];
            let world = parenting::point(parent_correction, local);
            let marker =
                canvas_origin + egui::vec2(world[0] as f32, world[1] as f32) * preview_scale;
            if !image_rect.contains(marker) {
                continue;
            }
            markers.push((feature.id, marker));
        }
        markers
    }

    pub(super) fn paint_camera_feature_overlay(
        &self,
        ui: &egui::Ui,
        doc: &Document,
        canvas_origin: egui::Pos2,
        preview_scale: f32,
        image_rect: egui::Rect,
    ) {
        let painter = ui
            .painter()
            .with_clip_rect(image_rect.intersect(ui.clip_rect()));
        let markers = self.camera_feature_markers(doc, canvas_origin, preview_scale, image_rect);
        let selected_positions: Vec<_> = markers
            .iter()
            .filter_map(|(id, point)| {
                (self.tracking.camera_feature == Some(*id)
                    || self.tracking.camera_additional_features.contains(id))
                .then_some(*point)
            })
            .collect();
        if selected_positions.len() == 3 {
            painter.add(egui::Shape::closed_line(
                selected_positions,
                egui::Stroke::new(1., egui::Color32::YELLOW),
            ));
        }
        for (id, marker) in markers {
            let selected = self.tracking.camera_feature == Some(id)
                || self.tracking.camera_additional_features.contains(&id);
            let color = if selected {
                egui::Color32::YELLOW
            } else {
                egui::Color32::from_rgb(92, 255, 152)
            };
            painter.circle_filled(marker, if selected { 4.5 } else { 3. }, color);
            painter.circle_stroke(
                marker,
                if selected { 9. } else { 6. },
                egui::Stroke::new(1.25, egui::Color32::WHITE),
            );
            if selected {
                painter.text(
                    marker + egui::vec2(11., -10.),
                    egui::Align2::LEFT_BOTTOM,
                    format!("#{}", id),
                    egui::FontId::proportional(11.),
                    egui::Color32::WHITE,
                );
            }
        }
    }

    pub(super) fn pick_camera_feature(
        &mut self,
        doc: &Document,
        rect: egui::Rect,
        scale: f32,
        position: egui::Pos2,
        extend: bool,
    ) -> bool {
        let Some((id, _)) = self
            .camera_feature_markers(doc, rect.min, scale, rect)
            .into_iter()
            .filter(|(_, point)| point.distance(position) <= 9.)
            .min_by(|(_, a), (_, b)| a.distance_sq(position).total_cmp(&b.distance_sq(position)))
        else {
            return false;
        };
        if !extend {
            self.tracking.camera_feature = Some(id);
            self.tracking.camera_additional_features.clear();
        } else if self.tracking.camera_feature == Some(id) {
            self.tracking.camera_feature = self.tracking.camera_additional_features.pop();
        } else if let Some(index) = self
            .tracking
            .camera_additional_features
            .iter()
            .position(|item| *item == id)
        {
            self.tracking.camera_additional_features.remove(index);
        } else if self.tracking.camera_feature.is_none() {
            self.tracking.camera_feature = Some(id);
        } else if self.tracking.camera_additional_features.len() < 2 {
            self.tracking.camera_additional_features.push(id);
        }
        self.playing = false;
        true
    }

    fn camera_attachment_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some((revision, solve)) = self.tracking.camera_result.clone() else {
            return;
        };
        let ids: Vec<_> = self
            .tracking
            .camera_feature
            .into_iter()
            .chain(self.tracking.camera_additional_features.iter().copied())
            .collect();
        let all_visible = !ids.is_empty()
            && ids.iter().all(|id| {
                solve.features.iter().any(|point| {
                    point.id == *id
                        && (point.reference_frame == self.frame
                            || point
                                .observations
                                .iter()
                                .any(|sample| sample.frame == self.frame))
                })
            });
        ui.small("Click a track point in the viewer. Shift-click to select up to three points on the same surface.");
        let camera_created = solve.camera_layer.as_ref().is_some_and(|id| {
            self.session
                .snapshot()
                .document
                .composition()
                .layers
                .iter()
                .any(|layer| &layer.id == id && layer.camera.is_some())
        });
        let three_visible = all_visible && ids.len() == 3;
        if ui
            .add_enabled(
                three_visible && !camera_created,
                egui::Button::new("Set Ground Plane and Origin"),
            )
            .clicked()
        {
            let snapshot = self.session.snapshot();
            let result = self
                .calibrated_camera_solve(&solve)
                .and_then(|mut solve| {
                    solve.camera_layer = None;
                    camera_solve::with_ground_plane(&solve, self.frame, &ids)
                })
                .and_then(|solve| camera_solve::retain(&snapshot.document, &solve))
                .and_then(|document| {
                    self.session.apply_named(
                        revision,
                        &[aetherflow_headless::session::Command::ReplaceDocument { document }],
                        "Set Ground Plane and Origin",
                    )
                });
            match result {
                Ok(_) => {
                    self.tracking.camera_origin_reference = false;
                    self.restore_camera_result_if_needed(&self.session.snapshot(), &solve.layer);
                    self.status = "Ground plane set for this solve".into();
                }
                Err(error) => self.status = error.to_string(),
            }
        }
        if solve.ground.is_some() {
            ui.weak("Ground plane aligned");
        }
        ui.horizontal_wrapped(|ui| {
            for (label, kind, enabled) in [
                (
                    "Create Tracked Null",
                    camera_solve::AttachmentKind::Null,
                    all_visible,
                ),
                (
                    "Create Tracked Solid",
                    camera_solve::AttachmentKind::Solid,
                    three_visible,
                ),
                (
                    "Create Tracked Text",
                    camera_solve::AttachmentKind::Text,
                    three_visible,
                ),
                (
                    "Create Shadow Catcher and Light",
                    camera_solve::AttachmentKind::ShadowCatcher,
                    three_visible,
                ),
            ] {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    let calibrated = self.calibrated_camera_solve(&solve);
                    let mut document = self.session.snapshot().document;
                    let result = calibrated
                        .and_then(|solve| {
                            if kind == camera_solve::AttachmentKind::Text {
                                let source = super::authoring::build_text_asset(
                                    &mut document,
                                    &aetherflow_headless::text::TextSource {
                                        content: "Tracked Text".into(),
                                        ..Default::default()
                                    },
                                    &media::media_directory(&self.path),
                                )
                                .map_err(|error| {
                                    aetherflow_headless::error("CAMERA_SOLVE_ERROR", "text", &error)
                                })?;
                                camera_solve::create_attachment_with_text(
                                    &document,
                                    &solve,
                                    self.frame,
                                    &ids,
                                    kind,
                                    Some(&source),
                                )
                            } else {
                                camera_solve::create_attachment(
                                    &document, &solve, self.frame, &ids, kind,
                                )
                            }
                        })
                        .and_then(|(document, _)| {
                            self.session.apply_named(
                                revision,
                                &[aetherflow_headless::session::Command::ReplaceDocument {
                                    document,
                                }],
                                label,
                            )
                        });
                    match result {
                        Ok(_) => {
                            self.restore_camera_result_if_needed(
                                &self.session.snapshot(),
                                &solve.layer,
                            );
                            self.status = format!("{label} completed");
                            self.request_render(ctx);
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
            }
        });
    }

    fn calibrated_camera_solve(
        &self,
        solve: &camera_solve::Solve,
    ) -> aetherflow_headless::Result<camera_solve::Solve> {
        if solve.camera_layer.is_some() {
            return Ok(solve.clone());
        }
        let scaled = if self.tracking.camera_scale_reference {
            camera_solve::with_camera_travel_reference(
                solve,
                self.tracking.camera_scale_frame_a,
                self.tracking.camera_scale_frame_b,
                self.tracking.camera_scale_distance,
            )?
        } else {
            solve.clone()
        };
        if self.tracking.camera_origin_reference {
            camera_solve::with_origin_frame(&scaled, self.tracking.camera_origin_frame)
        } else {
            Ok(scaled)
        }
    }

    fn tracking_job(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(Document, Arc<AtomicBool>, Arc<AtomicI64>) -> Result<Outcome, String>
            + Send
            + 'static,
    ) {
        self.start_tracking_job(ctx, None, work);
    }

    fn tracking_preview_job(
        &mut self,
        ctx: &egui::Context,
        ticket: PreviewTicket,
        work: impl FnOnce(Document, Arc<AtomicBool>, Arc<AtomicI64>) -> Result<Outcome, String>
            + Send
            + 'static,
    ) {
        self.start_tracking_job(ctx, Some(ticket), work);
    }

    fn start_tracking_job(
        &mut self,
        ctx: &egui::Context,
        preview_ticket: Option<PreviewTicket>,
        work: impl FnOnce(Document, Arc<AtomicBool>, Arc<AtomicI64>) -> Result<Outcome, String>
            + Send
            + 'static,
    ) {
        if self.tracking.job.is_some() {
            return;
        }
        let snap = self.session.snapshot();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicI64::new(-1));
        let (c, p) = (cancel.clone(), progress.clone());
        let (tx, rx) = mpsc::sync_channel(1);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = work(snap.document, c, p);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        self.tracking.job = Some(Job {
            session: snap.session_id,
            revision: snap.revision,
            preview_ticket,
            cancel,
            progress,
            rx,
        });
    }
    pub(super) fn poll_tracking(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.tracking.job else {
            return;
        };
        let snap = self.session.snapshot();
        let stale = job.session != snap.session_id
            || job.revision != snap.revision
            || job.preview_ticket.as_ref().is_some_and(|ticket| {
                ticket.frame != self.frame || ticket.tracker != self.tracking.active
            });
        let cancelled = job.cancel.load(Ordering::Acquire);
        let preview_job = job.preview_ticket.is_some();
        if stale {
            job.cancel.store(true, Ordering::Release);
        }
        match job.rx.try_recv() {
            Ok(result) => {
                self.tracking.job = None;
                if stale || cancelled {
                    if preview_job {
                        self.clear_tracking_preview_display();
                    }
                    self.status = "Stale tracking result discarded".into();
                    return;
                }
                match result {
                    Ok(Outcome::New(t)) => {
                        self.tracking.active = t.id.clone();
                        let mut all = tracking::read(&snap.document);
                        let layer = t.layer.clone();
                        all.push(t);
                        let mut d = snap.document;
                        if let Err(e) = tracking::store(&mut d, &all) {
                            self.status = e.to_string();
                        } else {
                            self.replace_project(d);
                            self.open_tracking_source(&layer);
                        }
                    }
                    Ok(Outcome::Analysis(t)) => {
                        self.save_tracker(t);
                        self.status = "Analysis finished; inspect validity before baking".into();
                    }
                    Ok(Outcome::Preview(ticket, identity, display)) => {
                        if ticket.session != snap.session_id
                            || ticket.revision != snap.revision
                            || ticket.frame != self.frame
                            || ticket.tracker != self.tracking.active
                            || ticket.actual_pts != Some(identity.pts)
                            || !ticket.matches_identity(&identity)
                        {
                            self.clear_tracking_preview_display();
                            self.status = "Stale tracking preview discarded".into();
                            return;
                        }
                        match self.present_tracking_preview_gpu(display) {
                            Ok(texture) => {
                                self.tracking.displayed = Some(ticket);
                                self.tracking.displayed_identity = Some(identity);
                                self.tracking.texture = Some(texture);
                            }
                            Err(error) => {
                                self.clear_tracking_preview_display();
                                self.status = error;
                            }
                        }
                    }
                    Ok(Outcome::CameraSolve(result)) => {
                        self.retain_camera_result(snap, result);
                    }
                    Err(e) => {
                        if preview_job {
                            self.clear_tracking_preview_display();
                        }
                        self.status = e;
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.tracking.job = None;
                if preview_job {
                    self.clear_tracking_preview_display();
                }
                self.status = "Tracking worker stopped".into();
            }
            Err(_) => ctx.request_repaint_after(Duration::from_millis(50)),
        }
    }
    fn retain_camera_result(
        &mut self,
        analyzed: aetherflow_headless::session::Snapshot,
        mut result: camera_solve::Solve,
    ) {
        self.tracking.camera_result = None;
        let current = self.session.snapshot();
        if current.session_id != analyzed.session_id
            || current.revision != analyzed.revision
            || result.source_revision != analyzed.revision
        {
            self.tracking.camera_restore_attempt =
                Some(camera_restore_key(&current, &self.selected));
            self.status = "Stale Camera solve discarded".into();
            return;
        }
        if !result.poses.iter().all(|pose| {
            aetherflow_headless::tracking::source_time(
                &analyzed.document,
                &result.layer,
                pose.frame,
            )
            .is_ok_and(|time| time.compare(pose.source.requested).is_eq())
        }) {
            self.tracking.camera_restore_attempt =
                Some(camera_restore_key(&current, &result.layer));
            self.status = "Camera solve frame times no longer match the source layer".into();
            return;
        }
        self.tracking.camera_origin_frame = result.reference_frame;
        if let Some((a, b)) = camera_solve::openmvg::widest_camera_baseline_frames(&result.poses) {
            self.tracking.camera_scale_frame_a = a;
            self.tracking.camera_scale_frame_b = b;
            self.tracking.camera_scale_distance = result.diagnostics.maximum_baseline.max(1e-6);
        }
        match camera_solve::retain(&analyzed.document, &result) {
            Ok(document) => {
                self.replace_project(document);
                let retained = self.session.snapshot();
                if retained.session_id == analyzed.session_id
                    && retained.revision == analyzed.revision.saturating_add(1)
                {
                    // Retaining the solve is the one UI-owned revision change between
                    // analysis and Apply. Bind the transient review result to that
                    // retained revision; any later edit still invalidates it.
                    result.source_revision = retained.revision;
                    let layer = result.layer.clone();
                    self.tracking.camera_feature =
                        result.features.first().map(|feature| feature.id);
                    self.tracking.camera_additional_features.clear();
                    self.tracking.camera_feature_solve = Some(result.id.clone());
                    self.tracking.camera_result = Some((retained.revision, result));
                    self.tracking.camera_restore_attempt =
                        Some(camera_restore_key(&retained, &layer));
                    self.status = "Camera solve saved in project and ready for review".into();
                } else {
                    self.tracking.camera_result = None;
                    let current = self.session.snapshot();
                    self.tracking.camera_restore_attempt =
                        Some(camera_restore_key(&current, &self.selected));
                    self.status = "Camera solve could not be saved to the project".into();
                }
            }
            Err(error) => {
                self.tracking.camera_result = None;
                self.tracking.camera_restore_attempt =
                    Some(camera_restore_key(&current, &result.layer));
                self.status = error.to_string();
            }
        }
    }

    fn restore_camera_result_if_needed(
        &mut self,
        snapshot: &aetherflow_headless::session::Snapshot,
        layer: &str,
    ) -> bool {
        let key = camera_restore_key(snapshot, layer);
        if self.tracking.camera_restore_attempt.as_ref() == Some(&key) {
            return false;
        }
        self.tracking.camera_restore_attempt = Some(key);
        self.tracking.camera_result =
            restorable_camera_solve(&snapshot.document, layer, snapshot.revision)
                .map(|solve| (snapshot.revision, solve));
        true
    }

    fn save_tracker(&mut self, t: tracking::Tracker) {
        let mut d = self.session.snapshot().document;
        let mut all = tracking::read(&d);
        if let Some(old) = all.iter_mut().find(|old| old.id == t.id) {
            *old = t;
        }
        if let Err(e) = tracking::store(&mut d, &all) {
            self.status = e.to_string();
        } else {
            self.replace_project(d);
            self.tracking.draft = None;
        }
    }
    fn open_tracking_source(&mut self, layer: &str) {
        let doc = self.session.snapshot().document;
        let Some(source) = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .and_then(|l| l.source.clone())
        else {
            return;
        };
        self.project_selection = source;
        self.alpha.item_layer = Some((doc.composition().id.clone(), layer.into()));
        self.alpha.item_view = !(self.ux.split_item || self.alpha.item_window);
        self.ux.prefs.hidden_panels.remove("Composition");
        self.ux.prefs.hidden_panels.remove("Item viewer");
        self.tracking.viewing = true;
    }
    pub(super) fn tracking_item_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let doc = self.session.snapshot().document;
        let valid = self.tracking.viewing
            && tracking::read(&doc).iter().any(|t| {
                t.id == self.tracking.active
                    && t.composition == doc.composition().id
                    && self.alpha.item_layer.as_ref()
                        == Some(&(t.composition.clone(), t.layer.clone()))
                    && self.project_selection == t.source
            });
        if !valid {
            self.clear_tracking_display();
            return false;
        }
        ui.horizontal(|ui| {
            ui.label("Tracking · source before effects");
            if ui.button("Return to source").clicked() {
                self.tracking.viewing = false;
                self.clear_tracking_display();
            }
        });
        egui::Panel::bottom(ui.id().with("tracking-time"))
            .exact_size(28.)
            .show(ui, |ui| {
                let last = editor::timeline_frames(&doc).unwrap_or(1) - 1;
                if alpha::scrub_strip(
                    ui,
                    &mut self.frame,
                    last,
                    doc.composition().fps.seconds(),
                    project_properties::timecode(&doc),
                ) {
                    self.playing = false;
                    self.tracking.drag = None;
                    self.tracking.draft = None;
                    self.request_render(ctx);
                }
            });
        self.tracking_contents(ui, ctx, true);
        true
    }
    pub(super) fn tracking_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.tracking_contents(ui, ctx, false);
    }
    fn tracking_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, viewer: bool) {
        let snap = self.session.snapshot();
        let all = tracking::read(&snap.document);
        let busy = self.tracking.job.is_some();
        if !viewer {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("New tracker from selected footage"),
                    )
                    .clicked()
                {
                    let layer = self.selected.clone();
                    let frame = self.frame;
                    let rev = snap.revision;
                    self.tracking_job(ctx, move |d, _, _| {
                        tracking::new(&d, &layer, frame, rev)
                            .map(Outcome::New)
                            .map_err(|e| e.to_string())
                    });
                }
                egui::ComboBox::from_id_salt("tracker")
                    .selected_text(
                        all.iter()
                            .find(|t| t.id == self.tracking.active)
                            .map_or("Select tracker", |t| t.name.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        for t in all
                            .iter()
                            .filter(|t| t.composition == snap.document.composition().id)
                        {
                            if ui
                                .selectable_value(&mut self.tracking.active, t.id.clone(), &t.name)
                                .changed()
                            {
                                self.tracking.draft = None;
                                self.clear_tracking_display();
                            }
                        }
                    });
            });
        }
        if !viewer {
            self.camera_solve_panel(ui, ctx, busy);
        }
        if let Some(job) = &self.tracking.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!(
                    "Working · progress {}",
                    job.progress.load(Ordering::Acquire)
                ));
                if ui.button("Stop").clicked() {
                    job.cancel.store(true, Ordering::Release);
                }
            });
        }
        let Some(original) = all.iter().find(|t| {
            t.id == self.tracking.active && t.composition == snap.document.composition().id
        }) else {
            if !self.tracking.preview_key.is_empty() || self.tracking.displayed.is_some() {
                self.clear_tracking_display();
            }
            ui.label("Select a 2D footage layer, then create a tracker. Analysis reads its source before effects.");
            return;
        };
        let requested_time =
            match tracking::source_time(&snap.document, &original.layer, self.frame) {
                Ok(time) => time,
                Err(error) => {
                    self.clear_tracking_display();
                    self.status = error.to_string();
                    return;
                }
            };
        let ticket = PreviewTicket {
            session: snap.session_id,
            revision: snap.revision,
            tracker: original.id.clone(),
            source: original.source.clone(),
            source_fingerprint: original.source_fingerprint.clone(),
            frame: self.frame,
            requested: requested_time,
            actual_pts: None,
            full_size: original.full_size,
            analysis_size: original.analysis_size,
        };
        let key = ticket.key();
        if self.tracking.invalidate_preview_for(&ticket) {
            self.clear_tracking_display();
        }
        let preview_request = viewer && !busy && self.tracking.preview_key != key;
        if !self
            .tracking
            .draft
            .as_ref()
            .is_some_and(|(session, revision, frame, t)| {
                *session == snap.session_id
                    && *revision == snap.revision
                    && *frame == self.frame
                    && t.id == original.id
            })
        {
            self.tracking.drag = None;
            let mut t = original.clone();
            for p in &mut t.points {
                if let Some(s) = p.samples.iter().find(|s| s.frame == self.frame) {
                    p.center = s.center;
                    p.offset = s.offset;
                }
            }
            self.tracking.draft = Some((snap.session_id, snap.revision, self.frame, t));
        }
        let mut t = self.tracking.draft.as_ref().unwrap().3.clone();
        self.tracking.point = self.tracking.point.min(t.points.len() - 1);
        let mut save = false;
        let mut correct = false;
        let mut analyze = None;
        let mut bake = false;
        let mut delete = false;
        if !viewer {
            if ui.button("Open in Item Viewer").clicked() {
                self.open_tracking_source(&original.layer);
            }
            let mut settings = |ui: &mut egui::Ui| {
                egui::ScrollArea::vertical().show(ui,|ui|{
            ui.add(egui::TextEdit::singleline(&mut t.name).hint_text("Tracker name"));
            ui.small(format!("Source: {} · ZNCC v1",t.source));
            icons::property_row(ui,"Reference",|ui|{ui.add(icons::Number::new(&mut t.reference).range(0..=editor::timeline_frames(&snap.document).unwrap_or(1)-1));});
            icons::property_row(ui,"Range start",|ui|{ui.add(icons::Number::new(&mut t.first).range(0..=t.last));});
            icons::property_row(ui,"Range end",|ui|{ui.add(icons::Number::new(&mut t.last).range(t.first..=(editor::timeline_frames(&snap.document).unwrap_or(1)-1).min(t.first+999)));});
            if t.points.len()==2&&ui.button("Remove selected point").clicked(){t.points.remove(self.tracking.point.min(1));self.tracking.point=0;self.tracking.rotation=false;self.tracking.scale=false;save=true;}
            if t.points.len()==1&&ui.button("Add second point").clicked(){let mut p=t.points[0].clone();let mut serial=1;while t.points.iter().any(|old|old.id==format!("point-{serial}")){serial+=1;}p.id=format!("point-{serial}");p.name=format!("Point {serial}");p.center[0]=(p.center[0]+60.).min(t.full_size[0]as f64-20.);p.samples.clear();p.anchors.clear();t.points.push(p);save=true;}
            self.tracking.point=self.tracking.point.min(t.points.len()-1);
            ui.horizontal(|ui|{for(i,p)in t.points.iter().enumerate(){ui.selectable_value(&mut self.tracking.point,i,&p.name);}});
            let p=&mut t.points[self.tracking.point];ui.add(egui::TextEdit::singleline(&mut p.name));
            for (label,value) in ["Feature X","Feature Y"].into_iter().zip(p.center.iter_mut()){icons::property_row(ui,label,|ui|{ui.add(icons::Number::new(value).speed(0.5));});}
            for axis in 0..2{icons::property_row(ui,if axis==0{"Attach offset X"}else{"Attach offset Y"},|ui|{ui.add(icons::Number::new(&mut p.offset[axis]).speed(0.5));});}
            let factor=t.full_size[0]as f64/t.analysis_size[0]as f64;
            icons::property_row(ui,"Feature radius px",|ui|{ui.add(icons::Number::new(&mut p.feature_radius).range(3.*factor..=32.*factor));});
            icons::property_row(ui,"Search radius px",|ui|{ui.add(icons::Number::new(&mut p.search_radius).range(p.feature_radius..=96.*factor));});
            if let Some(s)=p.samples.iter().find(|s|s.frame==self.frame){ui.colored_label(if s.valid{Color32::LIGHT_GREEN}else{Color32::LIGHT_RED},&s.reason);ui.small(format!("NCC {:.3} · margin {:.3}",s.correlation,s.margin));}
            if ui.button("Apply settings / correction at playhead").clicked(){correct=true;}
            ui.small("Move the yellow attachment separately from the cyan feature. Correction offsets preserve attachment placement when re-seeding.");
            ui.horizontal(|ui|{for(label,direction,step)in [("◀◀",-1,false),("◀",-1,true),("▶",1,true),("▶▶",1,false)]{if ui.add_enabled(!busy,egui::Button::new(label)).on_hover_text(if step{"Analyze one frame"}else{"Analyze to range boundary"}).clicked(){analyze=Some((direction,step));}}});
            ui.separator();ui.label("Bake target");egui::ComboBox::from_id_salt("tracking-target").selected_text(if self.tracking.target.is_empty(){"New tracking null"}else{&self.tracking.target}).show_ui(ui,|ui|{ui.selectable_value(&mut self.tracking.target,String::new(),"New tracking null");for l in &snap.document.composition().layers{if l.id!=t.layer&&l.object_transform.is_none()&&l.camera.is_none(){ui.selectable_value(&mut self.tracking.target,l.id.clone(),&l.name);}}});
            if t.points.len()==2 {ui.checkbox(&mut self.tracking.rotation,"Rotation");ui.checkbox(&mut self.tracking.scale,"Uniform scale");}
            ui.checkbox(&mut self.tracking.replace,"Replace existing animation");if ui.add_enabled(!busy,egui::Button::new("Bake selected range")).clicked(){bake=true;}
            if ui.button("Delete tracker").clicked(){delete=true;}
        });
            };
            settings(ui);
        }
        if viewer {
            let (viewport, _) = ui.allocate_exact_size(
                ui.available_size().max(Vec2::splat(1.)),
                egui::Sense::hover(),
            );
            self.tracking
                .navigation
                .interact(ui, viewport, alpha::Tool::Select);
            let size = egui::vec2(t.full_size[0] as f32, t.full_size[1] as f32);
            let fit = (viewport.width() / size.x)
                .min(viewport.height() / size.y)
                .max(0.001);
            let zoom = fit * self.tracking.navigation.zoom;
            let rect = Rect::from_center_size(
                viewport.center() + self.tracking.navigation.pan,
                size * zoom,
            );
            let painter = ui
                .painter()
                .with_clip_rect(viewport.intersect(ui.clip_rect()));
            painter.rect_filled(viewport, 0., Color32::from_rgb(17, 20, 25));
            if let Some(texture) = &self.tracking.texture {
                painter.image(
                    *texture,
                    rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            let map = |p: [f64; 2]| rect.min + egui::vec2(p[0] as f32, p[1] as f32) * zoom;
            for p in &t.points {
                let mut previous: Option<&tracking::Sample> = None;
                for sample in &p.samples {
                    let c = map(sample.center);
                    if sample.valid {
                        if let Some(prev) =
                            previous.filter(|prev| prev.valid && sample.frame == prev.frame + 1)
                        {
                            painter.line_segment(
                                [map(prev.center), c],
                                egui::Stroke::new(1., Color32::from_rgb(80, 190, 150)),
                            );
                        }
                        painter.circle_filled(
                            c,
                            if sample.manual { 3. } else { 1.5 },
                            Color32::LIGHT_GREEN,
                        );
                    } else {
                        painter.line_segment(
                            [c - Vec2::splat(4.), c + Vec2::splat(4.)],
                            egui::Stroke::new(2., Color32::LIGHT_RED),
                        );
                    }
                    previous = Some(sample);
                }
            }
            for (i, p) in t.points.iter_mut().enumerate() {
                let center = map(p.center);
                let feature = Rect::from_center_size(
                    center,
                    Vec2::splat(p.feature_radius as f32 * zoom * 2.),
                );
                let search =
                    Rect::from_center_size(center, Vec2::splat(p.search_radius as f32 * zoom * 2.));
                for (r, color) in [(feature, Color32::LIGHT_BLUE), (search, Color32::GRAY)] {
                    painter.rect_stroke(
                        r,
                        0.,
                        egui::Stroke::new(1., color),
                        egui::StrokeKind::Inside,
                    );
                }
                let attach = map([p.center[0] + p.offset[0], p.center[1] + p.offset[1]]);
                painter.line_segment([center, attach], egui::Stroke::new(1., Color32::YELLOW));
                for (kind, pos) in [
                    ("center", center),
                    ("feature", feature.max),
                    ("search", search.max),
                    (
                        "attachment",
                        attach
                            + egui::vec2(
                                0.,
                                if attach.distance(center) < 2. {
                                    -10.
                                } else {
                                    0.
                                },
                            ),
                    ),
                ] {
                    let handle = Rect::from_center_size(pos, Vec2::splat(14.));
                    let hit = if kind == "center" {
                        feature.union(handle)
                    } else {
                        handle
                    }
                    .intersect(viewport);
                    let fresh = self.tracking.displayed.as_ref().is_some_and(|ticket| {
                        ticket.session == snap.session_id
                            && ticket.revision == snap.revision
                            && ticket.frame == self.frame
                            && ticket.tracker == self.tracking.active
                            && ticket.source == original.source
                            && ticket.source_fingerprint == original.source_fingerprint
                            && ticket.actual_pts.is_some()
                    });
                    let response = ui
                        .interact(
                            if fresh { hit } else { Rect::NOTHING },
                            ui.id().with(("tracking-handle", i, kind)),
                            egui::Sense::drag(),
                        )
                        .on_hover_cursor(if kind == "feature" || kind == "search" {
                            egui::CursorIcon::ResizeNwSe
                        } else {
                            egui::CursorIcon::Move
                        });
                    painter.circle_filled(
                        pos,
                        3.,
                        if kind == "attachment" {
                            Color32::YELLOW
                        } else {
                            Color32::LIGHT_BLUE
                        },
                    );
                    if response.drag_started() {
                        self.tracking.point = i;
                        self.tracking.drag = Some((
                            i,
                            kind.into(),
                            response.interact_pointer_pos().unwrap() - response.drag_delta(),
                            p.clone(),
                        ));
                    }
                    if response.dragged() {
                        if let Some((index, k, origin, base)) = &self.tracking.drag {
                            if *index == i && k == kind {
                                let delta =
                                    (response.interact_pointer_pos().unwrap() - *origin) / zoom;
                                match kind {
                                    "center" => {
                                        p.center = [
                                            base.center[0] + delta.x as f64,
                                            base.center[1] + delta.y as f64,
                                        ];
                                        p.offset = [
                                            base.offset[0] - delta.x as f64,
                                            base.offset[1] - delta.y as f64,
                                        ];
                                    }
                                    "attachment" => {
                                        p.offset = [
                                            base.offset[0] + delta.x as f64,
                                            base.offset[1] + delta.y as f64,
                                        ]
                                    }
                                    "feature" => {
                                        p.feature_radius = (base.feature_radius + delta.x as f64)
                                            .clamp(
                                                3. * t.full_size[0] as f64
                                                    / t.analysis_size[0] as f64,
                                                p.search_radius.min(
                                                    32. * t.full_size[0] as f64
                                                        / t.analysis_size[0] as f64,
                                                ),
                                            )
                                    }
                                    _ => {
                                        p.search_radius = (base.search_radius + delta.x as f64)
                                            .clamp(
                                                p.feature_radius,
                                                96. * t.full_size[0] as f64
                                                    / t.analysis_size[0] as f64,
                                            )
                                    }
                                }
                            }
                        }
                    }
                    if response.drag_stopped() {
                        self.tracking.drag = None;
                        correct = true;
                    }
                }
            }
            if self.tracking.displayed.as_ref().is_some_and(|ticket| {
                ticket.session == snap.session_id
                    && ticket.revision == snap.revision
                    && ticket.frame == self.frame
                    && ticket.tracker == self.tracking.active
            }) && ui.rect_contains_pointer(viewport)
                && !ctx.egui_wants_keyboard_input()
            {
                let mut delta = [0.; 2];
                for (key, axis, sign) in [
                    (egui::Key::ArrowLeft, 0, -1.),
                    (egui::Key::ArrowRight, 0, 1.),
                    (egui::Key::ArrowUp, 1, -1.),
                    (egui::Key::ArrowDown, 1, 1.),
                ] {
                    if ui.input(|i| i.key_pressed(key)) {
                        delta[axis] += sign;
                        correct = true;
                    }
                }
                if correct {
                    let p = &mut t.points[self.tracking.point];
                    for (axis, value) in delta.iter().enumerate() {
                        p.center[axis] += value;
                        p.offset[axis] -= value;
                    }
                }
            }
        }
        if correct {
            let p = &mut t.points[self.tracking.point];
            p.anchors.retain(|a| a.frame != self.frame);
            p.anchors.push(tracking::Anchor {
                frame: self.frame,
                center: p.center,
                offset: p.offset,
            });
            p.samples.retain(|s| s.frame != self.frame);
            save = true;
        }
        if delete {
            let mut d = snap.document;
            let mut list = all;
            list.retain(|old| old.id != t.id);
            if tracking::store(&mut d, &list).is_ok() {
                self.replace_project(d);
            }
            self.tracking.active.clear();
            return;
        }
        self.tracking.draft = Some((snap.session_id, snap.revision, self.frame, t.clone()));
        if save {
            self.save_tracker(t.clone());
        }
        if let Some((direction, step)) = analyze {
            self.save_tracker(t.clone());
            let from = self.frame.clamp(t.first, t.last);
            let to = if step {
                (from + direction).clamp(t.first, t.last)
            } else if direction < 0 {
                t.first
            } else {
                t.last
            };
            self.tracking_job(ctx, move |d, c, p| {
                tracking::analyze(&d, &t, from, to, &c, |frame| {
                    p.store(frame, Ordering::Release);
                })
                .map(Outcome::Analysis)
                .map_err(|e| e.to_string())
            });
        } else if bake {
            self.save_tracker(t.clone());
            let target =
                (!self.tracking.target.is_empty()).then_some(self.tracking.target.as_str());
            match tracking::bake(
                &self.session.snapshot().document,
                &t.id,
                target,
                self.tracking.rotation,
                self.tracking.scale,
                self.tracking.replace,
            ) {
                Ok(d) => {
                    self.replace_project(d);
                    self.status = "Tracking motion baked in one undoable edit".into();
                }
                Err(e) => self.status = e.to_string(),
            }
        }
        if preview_request && self.gpu_device_lost.is_none() && self.tracking.job.is_none() {
            self.tracking.preview_key = key;
            let ticket = ticket.clone();
            let worker_ticket = ticket.clone();
            let tracker = original.clone();
            let frame = self.frame;
            self.tracking_preview_job(ctx, ticket, move |d, cancel, _| {
                let (source, identity) = tracking::preview_source_gpu(&d, &tracker, frame, &cancel)
                    .map_err(|error| error.to_string())?;
                if !worker_ticket.matches_identity(&identity) {
                    return Err("Tracking preview source identity changed".into());
                }
                let display = aetherflow_headless::gpu_display::prepare_canvas_sized(
                    &source,
                    identity.analysis_size[0],
                    identity.analysis_size[1],
                    &|| cancel.load(Ordering::Acquire),
                )
                .map_err(|error| error.to_string())?;
                let mut committed_ticket = worker_ticket;
                committed_ticket.actual_pts = Some(identity.pts);
                Ok(Outcome::Preview(
                    committed_ticket,
                    identity,
                    Arc::new(display),
                ))
            });
        }
    }

    pub(super) fn open_saved_camera_tracker(&mut self, doc: &Document, ctx: &egui::Context) {
        let Some(entries) = doc
            .extensions
            .get(camera_solve::EXT)
            .and_then(|value| value.as_array())
        else {
            return;
        };
        let entry = entries
            .iter()
            .filter(|entry| {
                entry["composition"].as_str() == Some(doc.composition().id.as_str())
                    && entry["layer"].as_str().is_some_and(|id| {
                        doc.composition().layers.iter().any(|layer| layer.id == id)
                    })
            })
            .max_by_key(|entry| entry["layer"].as_str() == Some(self.selected.as_str()));
        let Some(entry) = entry else {
            return;
        };
        let layer = entry["layer"].as_str().unwrap();
        self.select_layer(layer);
        if self.selected == layer {
            self.playing = false;
            self.cache_intent = preview::CacheIntent::Idle;
            self.alpha.item_view = false;
            self.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
            self.frame = entry["reference_frame"].as_i64().unwrap_or(0);
            self.tracking.open = true;
            self.tracking.reveal_camera_solver = true;
            self.ux.prefs.hidden_panels.remove("Tracking");
            self.ux.prefs.collapsed_panels.remove("Tracking");
            ctx.request_repaint();
        }
    }

    fn camera_solve_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        let snapshot = self.session.snapshot();
        let doc = &snapshot.document;
        let selected = self.selected.clone();
        let current_revision = snapshot.revision;
        if self.restore_camera_result_if_needed(&snapshot, &selected) {
            if let Some((_, solve)) = &self.tracking.camera_result {
                if self.tracking.camera_feature_solve.as_deref() != Some(&solve.id)
                    || !solve
                        .features
                        .iter()
                        .any(|feature| Some(feature.id) == self.tracking.camera_feature)
                {
                    self.tracking.camera_feature = solve.features.first().map(|f| f.id);
                    self.tracking.camera_additional_features.clear();
                    self.tracking.camera_feature_solve = Some(solve.id.clone());
                }
            }
        }
        let frame_count = editor::timeline_frames(doc).unwrap_or(1).max(1);
        if self.tracking.camera_end == 0 {
            self.tracking.camera_end = frame_count;
        }
        if self.tracking.camera_step == 0 {
            let fps = doc.composition().fps.seconds();
            let target_step = (fps / 15.).round().max(1.) as i64;
            let capacity_step = ((frame_count - 1) / camera_solve::MAX_POSES as i64 + 1).max(1);
            self.tracking.camera_step = target_step.max(capacity_step) as u32;
        }
        if self.tracking.camera_focal == 0. {
            self.tracking.camera_focal = 1000.;
        }
        if self.tracking.camera_min_points == 0 {
            self.tracking.camera_min_points =
                camera_solve::openmvg::QualitySettings::default().minimum_points_per_frame;
        }
        let source = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == selected)
            .and_then(|l| l.source.as_deref())
            .and_then(|id| doc.assets.iter().find(|a| a.id == id));
        let can_solve_source = source.is_some_and(|a| a.kind == "video" || a.kind == "image");
        let sandbox_required = aetherflow_headless::plugin_api::plugin_execution_policy()
            == aetherflow_headless::plugin_api::PluginExecutionPolicy::MacOsSandboxRequired;
        if sandbox_required {
            if self.tracking.camera_capability.is_none()
                && self.tracking.camera_capability_rx.is_none()
            {
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let result = camera_broker::capability_status()
                        .map_err(|_| "Camera tracking sandbox runtime unavailable".to_owned());
                    let _ = tx.send(result);
                });
                self.tracking.camera_capability_rx = Some(rx);
            }
            if let Some(receiver) = &self.tracking.camera_capability_rx {
                match receiver.try_recv() {
                    Ok(result) => {
                        self.tracking.camera_capability = Some(result);
                        self.tracking.camera_capability_rx = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.tracking.camera_capability =
                            Some(Err("Camera tracking sandbox runtime unavailable".into()));
                        self.tracking.camera_capability_rx = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    }
                }
            }
        }
        let bundled_runtime = (!sandbox_required).then(bundled_openmvg_runtime).flatten();
        let selected_runtime = if self.ux.prefs.openmvg_runtime.trim().is_empty() {
            bundled_runtime.clone()
        } else {
            Some(std::path::PathBuf::from(
                self.ux.prefs.openmvg_runtime.trim(),
            ))
        };
        let sandbox_runtime_available = self
            .tracking
            .camera_capability
            .as_ref()
            .is_some_and(Result::is_ok);
        let runtime_available = if sandbox_required {
            sandbox_runtime_available
        } else {
            selected_runtime.is_some()
        };
        let sample_count = ((self
            .tracking
            .camera_end
            .clamp(self.tracking.camera_start + 1, frame_count)
            - self.tracking.camera_start.clamp(0, frame_count - 1)
            - 1)
            / self.tracking.camera_step.max(1) as i64
            + 1) as usize;
        egui::CollapsingHeader::new("3D Camera Solver")
            .id_salt("openmvg-camera-solve")
            .open(std::mem::take(&mut self.tracking.reveal_camera_solver).then_some(true))
            .show(ui, |ui| {
                ui.small("3D Camera Tracker · analyze the selected footage layer, review quality, then create a camera. Offline OpenMVG sequential SfM; scene scale is arbitrary until calibrated.");
                if sandbox_required {
                    if sandbox_runtime_available {
                        ui.small("Using the verified app-bundled Camera sandbox runtime.");
                    } else {
                        ui.small("Camera tracking sandbox runtime unavailable. Analysis is disabled in required sandbox mode.");
                    }
                }
                if !can_solve_source {
                    ui.label("Select a video or still-image layer to solve its camera motion.");
                }
                if sandbox_required {
                    ui.small("Strict mode uses only the app-bundled OpenMVG runtime; custom runtime paths are ignored.");
                } else if self.ux.prefs.openmvg_runtime.trim().is_empty() {
                    if bundled_runtime.is_some() {
                        ui.small("Using the OpenMVG 2.1 runtime bundled with this app.");
                    } else {
                        ui.small("Install an OpenMVG 2.1 CPU runtime, then select its folder. No download is started here.");
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.label("OpenMVG runtime");
                        let response = ui.add(egui::TextEdit::singleline(&mut self.ux.prefs.openmvg_runtime)
                            .hint_text("Installed runtime folder"));
                        if response.lost_focus() { self.save_preferences(); }
                    });
                }
                if !sandbox_required && ui.button("Choose OpenMVG runtime…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().set_title("Select OpenMVG Runtime Folder").pick_folder() {
                        self.ux.prefs.openmvg_runtime = path.display().to_string();
                        self.save_preferences();
                    }
                }
                icons::property_row(ui, "Range start", |ui| {
                    ui.add(icons::Number::new(&mut self.tracking.camera_start).range(0..=frame_count - 1));
                });
                icons::property_row(ui, "Range end", |ui| {
                    ui.add(icons::Number::new(&mut self.tracking.camera_end).range(1..=frame_count));
                });
                icons::property_row(ui, "Step", |ui| {
                    ui.add(icons::Number::new(&mut self.tracking.camera_step).range(1..=camera_solve::MAX_POSES as u32));
                });
                icons::property_row(ui, "Initial focal length (px)", |ui| {
                    ui.add(icons::Number::new(&mut self.tracking.camera_focal).range(10.0..=100_000.0));
                });
                for (label, seed) in [
                    ("Seed sample A", &mut self.tracking.camera_seed_a),
                    ("Seed sample B", &mut self.tracking.camera_seed_b),
                ] {
                    icons::property_row(ui, label, |ui| {
                        ui.add(icons::Number::new(seed).range(0..=camera_solve::MAX_POSES as u32 - 1))
                            .on_hover_text("Choose distinct sample indices no more than 32 frames apart.");
                    });
                }
                icons::property_row(ui, "Min. inliers per frame", |ui| {
                    ui.add(icons::Number::new(&mut self.tracking.camera_min_points).range(8..=512))
                        .on_hover_text("A frame also needs points in at least 5 of 9 image regions; 90% of samples must pass.");
                });
                ui.small("Choose two frames with clear shared detail and a wide baseline. Solves use a pinhole lens model; calibrated focal length and principal-point offset are preserved. Lens distortion correction is not included.");
                let pending = self.tracking.camera_result.as_ref().is_some_and(|(revision, _)| *revision != self.session.revision());
                if pending { self.tracking.camera_result = None; }
                if let Some((revision, solve)) = self.tracking.camera_result.clone() {
                    ui.separator();
                    let mut support: Vec<_> = solve.poses.iter().map(|pose| pose.inliers).collect();
                    support.sort_unstable();
                    let min_support = support.first().copied().unwrap_or(0);
                    let median_support = support.get(support.len() / 2).copied().unwrap_or(0);
                    ui.label(format!("Analysis passed · {} · {}/{} frames ({:.1}%) · {} total 3D points", solve.name, solve.diagnostics.solved_frames, solve.diagnostics.requested_frames, 100. * solve.diagnostics.solved_frames as f64 / solve.diagnostics.requested_frames.max(1) as f64, solve.diagnostics.landmarks));
                    ui.label(format!("Per-frame inliers: minimum {min_support}, median {median_support} · required minimum {} · image spread passed", self.tracking.camera_min_points));
                    ui.label(format!("Reprojection median {:.2}px · 95th {:.2}px · median parallax {:.2}° · baseline {:.3} scene units", solve.diagnostics.median_reprojection_error, solve.diagnostics.p95_reprojection_error, solve.diagnostics.median_parallax_angle_degrees, solve.diagnostics.maximum_baseline));
                    egui::CollapsingHeader::new(format!(
                        "Reconstructed feature candidates ({})",
                        solve.features.len()
                    ))
                    .id_salt("camera-solve-feature-candidates")
                    .default_open(false)
                    .show(ui, |ui| {
                        if solve.features.is_empty() {
                            ui.weak("No landmarks have enough observations at the reference frame to review.");
                        } else {
                            ui.small("Feature candidates appear over the footage only on sampled frames where OpenMVG observed them. Choose a row to highlight one and jump to its reference frame. Coordinates are full-resolution source pixels; 3D positions use arbitrary OpenMVG solve units.");
                            egui::ScrollArea::vertical()
                                .max_height(190.)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    egui::Grid::new("camera-solve-feature-table")
                                        .striped(true)
                                        .show(ui, |ui| {
                                            ui.strong("Feature");
                                            ui.strong("Views");
                                            ui.strong("Shot %");
                                            ui.strong("Regions");
                                            ui.strong("Median px");
                                            ui.strong("Source pixel");
                                            ui.end_row();
                                            for feature in &solve.features {
                                                let selected_feature =
                                                    self.tracking.camera_feature == Some(feature.id);
                                                if ui.selectable_label(
                                                    selected_feature,
                                                    format!("#{} · frame {}", feature.id, feature.reference_frame),
                                                ).clicked() {
                                                    self.tracking.camera_feature = Some(feature.id);
                                                    self.tracking.camera_additional_features.clear();
                                                    self.frame = feature.reference_frame;
                                                    self.playing = false;
                                                    self.request_render(ctx);
                                                }
                                                ui.label(feature.observed_frames.to_string());
                                                let support = feature.observed_frames as f64
                                                    / solve.diagnostics.requested_frames.max(1) as f64;
                                                ui.label(format!("{:.1}%", support * 100.));
                                                ui.label(feature.occupied_regions.to_string());
                                                ui.label(format!("{:.2}", feature.median_reprojection_error));
                                                ui.label(format!("{:.1}, {:.1}", feature.reference_pixel[0], feature.reference_pixel[1]));
                                                ui.end_row();
                                            }
                                        });
                                });
                            if let Some(feature) = solve.features.iter().find(|feature| {
                                self.tracking.camera_feature == Some(feature.id)
                            }) {
                                ui.small(format!(
                                    "Selected #{} · solve position [{:.3}, {:.3}, {:.3}] · observed in {} of {} solve samples ({:.1}%) · reference frame {}",
                                    feature.id,
                                    feature.position[0],
                                    feature.position[1],
                                    feature.position[2],
                                    feature.observed_frames,
                                    solve.diagnostics.requested_frames,
                                    feature.observed_frames as f64 * 100.
                                        / solve.diagnostics.requested_frames.max(1) as f64,
                                    feature.reference_frame
                                ));
                                if solve.camera_layer.is_some()
                                    && ui.button("Create 3D Marker at Selected Feature").clicked()
                                {
                                    match camera_solve::create_feature_marker(
                                        doc,
                                        &solve,
                                        feature.id,
                                    ) {
                                        Ok((document, marker_id)) => {
                                            let command = aetherflow_headless::session::Command::ReplaceDocument { document };
                                            match self.session.apply(current_revision, &[command]) {
                                                Ok(_) => {
                                                    self.status = format!(
                                                        "Created renderable 3D attachment marker {marker_id}; inspect its lock through the shot"
                                                    );
                                                    self.request_render(ctx);
                                                }
                                                Err(error) => self.status = error.to_string(),
                                            }
                                        }
                                        Err(error) => self.status = error.to_string(),
                                    }
                                }
                            }
                            ui.weak("The marker is a static reconstructed scene point, useful for judging camera lock. Point exclusion, correction, and re-solving are still unsupported.");
                        }
                    });
                    let camera_exists = solve.camera_layer.as_ref().is_some_and(|id| doc.composition().layers.iter().any(|layer| &layer.id == id && layer.camera.is_some()));
                    ui.add_enabled_ui(!camera_exists, |ui| {
                        ui.checkbox(&mut self.tracking.camera_scale_reference, "Set scale from known camera travel");
                        if self.tracking.camera_scale_reference {
                            ui.small("The distance starts at the solver baseline; replace it with measured camera travel. This sets scale, not ground-plane orientation.");
                            let frames: Vec<_> = solve.poses.iter().map(|pose| pose.frame).collect();
                            if !frames.contains(&self.tracking.camera_scale_frame_a) {
                                self.tracking.camera_scale_frame_a = frames[0];
                            }
                            if !frames.contains(&self.tracking.camera_scale_frame_b) {
                                self.tracking.camera_scale_frame_b = *frames.last().unwrap();
                            }
                            ui.horizontal(|ui| {
                                ui.label("Solved frames");
                                egui::ComboBox::from_id_salt("camera-scale-frame-a")
                                    .selected_text(format!("{}", self.tracking.camera_scale_frame_a))
                                    .show_ui(ui, |ui| for frame in &frames {
                                        ui.selectable_value(&mut self.tracking.camera_scale_frame_a, *frame, format!("{frame}"));
                                    });
                                ui.label("to");
                                egui::ComboBox::from_id_salt("camera-scale-frame-b")
                                    .selected_text(format!("{}", self.tracking.camera_scale_frame_b))
                                    .show_ui(ui, |ui| for frame in &frames {
                                        ui.selectable_value(&mut self.tracking.camera_scale_frame_b, *frame, format!("{frame}"));
                                    });
                                ui.add(icons::Number::new(&mut self.tracking.camera_scale_distance).range(1e-6..=1e6));
                                ui.label("scene units");
                            });
                            match camera_solve::with_camera_travel_reference(
                                &solve,
                                self.tracking.camera_scale_frame_a,
                                self.tracking.camera_scale_frame_b,
                                self.tracking.camera_scale_distance,
                            ) {
                                Ok(calibrated) => ui.small(format!(
                                    "Camera travel maps to {:.4} scene units per solver unit",
                                    calibrated.scene_scale
                                )),
                                Err(error) => ui.colored_label(
                                    egui::Color32::LIGHT_RED,
                                    error.to_string(),
                                ),
                            };
                        }
                        ui.checkbox(
                            &mut self.tracking.camera_origin_reference,
                            "Set world origin to a solved camera frame",
                        );
                        if self.tracking.camera_origin_reference {
                            ui.small("This shifts the camera path origin; it does not level or rotate the ground plane.");
                            egui::ComboBox::from_id_salt("camera-world-origin-frame")
                                .selected_text(format!("Frame {}", self.tracking.camera_origin_frame))
                                .show_ui(ui, |ui| {
                                    for pose in &solve.poses {
                                        ui.selectable_value(
                                            &mut self.tracking.camera_origin_frame,
                                            pose.frame,
                                            format!("Frame {}", pose.frame),
                                        );
                                    }
                                });
                        }
                    });
                    self.camera_attachment_buttons(ui, ctx);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!camera_exists, egui::Button::new("Create Camera")).clicked() {
                            let result = self.calibrated_camera_solve(&solve);
                            let apply_result = result.and_then(|result| {
                                let command = aetherflow_headless::session::Command::CameraSolveApply { result };
                                self.session.apply(revision, &[command]).map(|_| ())
                            });
                            match apply_result {
                                Ok(_) => {
                                    self.restore_camera_result_if_needed(&self.session.snapshot(), &selected);
                                    self.playing = false;
                                    self.ensure_selection();
                                    self.status = "Camera solve applied as one undoable edit".into();
                                }
                                Err(e) => { self.status = e.to_string(); }
                            }
                        }
                        if ui.button("Discard").clicked() { self.tracking.camera_result = None; }
                    });
                } else if ui.add_enabled(camera_analysis_enabled(
                    aetherflow_headless::plugin_api::plugin_execution_policy(),
                    busy,
                    can_solve_source,
                    runtime_available && (!sandbox_required || sample_count <= camera_broker::MAX_FRAMES),
                ), egui::Button::new("Analyze Selected Layer")).clicked() {
                    // Keep the action itself fail-closed as well as disabling
                    // its button, so alternate UI invocations never extract
                    // frames before discovering that strict mode is unsupported.
                    if let Some(reason) = camera_sandbox_unavailable_reason(
                        aetherflow_headless::plugin_api::plugin_execution_policy(),
                        sandbox_runtime_available,
                    ) {
                        self.status = reason.into();
                        return;
                    }
                    let start = self.tracking.camera_start.clamp(0, frame_count - 1);
                    let end = self.tracking.camera_end.clamp(start + 1, frame_count);
                    let step = self.tracking.camera_step.max(1);
                    let sample_count = ((end - start - 1) / step as i64 + 1) as usize;
                    if sandbox_required && sample_count > camera_broker::MAX_FRAMES {
                        self.status = "Sandboxed Camera Solver accepts at most 48 samples; reduce the range or increase the step".into();
                        return;
                    }
                    let a = self.tracking.camera_seed_a.min(sample_count.saturating_sub(1));
                    let b = self.tracking.camera_seed_b.min(sample_count.saturating_sub(1));
                    if let Some(reason) = camera_seed_pair_validation(sample_count, a, b) {
                        self.status = reason.into();
                        return;
                    }
                    let focal = self.tracking.camera_focal;
                    let minimum_points = self.tracking.camera_min_points;
                    let layer = selected;
                    let source_revision = self.session.revision();
                    self.tracking_job(ctx, move |doc, cancel, progress| {
                        let work = std::env::temp_dir().join(format!("aetherflow-openmvg-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos()));
                        let result = (|| {
                            if sandbox_required {
                                let (shot, frames) = camera_solve::openmvg::extract_broker_shot(
                                    &doc,
                                    &layer,
                                    camera_solve::openmvg::FrameRange { start, end_exclusive: end, step },
                                    &cancel,
                                    &progress,
                                ).map_err(|error| error.to_string())?;
                                if a == b { return Err("The initial seed pair must use two different sampled frames".into()); }
                                let request = camera_broker::make_request(
                                    focal,
                                    a.abs_diff(b).clamp(1, 32) as u8,
                                    a as u32,
                                    b as u32,
                                    frames,
                                ).map_err(|error| error.to_string())?;
                                let scene = camera_broker::run_worker(request, cancel.clone())
                                    .map_err(|error| error.to_string())?;
                                return camera_solve::openmvg::parse_scene_with_quality(
                                    &scene,
                                    &shot,
                                    &doc,
                                    camera_solve::openmvg::SolveRequest {
                                        source_revision,
                                        layer: layer.clone(),
                                        name: "Camera Solve".into(),
                                        requested_frames: shot.views.len() as u32,
                                    },
                                    camera_solve::openmvg::QualitySettings {
                                        minimum_points_per_frame: minimum_points,
                                        ..camera_solve::openmvg::QualitySettings::default()
                                    },
                                ).map_err(|error| error.to_string());
                            }
                            let root = selected_runtime.as_ref().ok_or("No OpenMVG runtime is available")?.display().to_string();
                            let tools = camera_solve::openmvg::Toolchain::from_root(root).map_err(|e|e.to_string())?;
                            let shot = camera_solve::openmvg::extract_shot(
                                &doc,
                                &layer,
                                camera_solve::openmvg::FrameRange { start, end_exclusive: end, step },
                                &work,
                                &cancel,
                                &progress,
                            ).map_err(|e|e.to_string())?;
                            if a == b { return Err("The initial seed pair must use two different sampled frames".into()); }
                            if a >= shot.views.len() || b >= shot.views.len() {
                                return Err("The selected camera seed frames could not be decoded".into());
                            }
                            if let Some(solve) = run_external_camera_solver(
                                &doc,
                                &CameraAnalysisSettings {
                                    layer_id: &layer,
                                    source_revision,
                                    runtime_root: tools.root.to_str().ok_or("OpenMVG runtime path is not UTF-8")?,
                                    start,
                                    end_exclusive: end,
                                    step,
                                    seed_a: a,
                                    seed_b: b,
                                    focal_pixels: focal,
                                    minimum_points,
                                },
                                &shot,
                                &work,
                                &cancel,
                                &progress,
                            )? {
                                return Ok(solve);
                            }
                            let options = camera_solve::openmvg::Options {
                                seed_pair: [shot.views[a].name.clone(), shot.views[b].name.clone()],
                                focal_pixels: focal,
                                sequence_overlap: a.abs_diff(b).clamp(4, 32) as u8,
                            };
                            let output = camera_solve::openmvg::solve(&tools, &shot, &options, &work.join("solve"), &cancel, &progress).map_err(|e|e.to_string())?;
                            let data: serde_json::Value = serde_json::from_slice(&std::fs::read(output.scene_json).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                            camera_solve::openmvg::parse_scene_with_quality(
                                &data,
                                &shot,
                                &doc,
                                camera_solve::openmvg::SolveRequest {
                                    source_revision,
                                    layer: layer.clone(),
                                    name: "Camera Solve".into(),
                                    requested_frames: shot.views.len() as u32,
                                },
                                camera_solve::openmvg::QualitySettings {
                                    minimum_points_per_frame: minimum_points,
                                    ..camera_solve::openmvg::QualitySettings::default()
                                },
                            ).map_err(|e|e.to_string())
                        })();
                        let _ = std::fs::remove_dir_all(work);
                        result.map(Outcome::CameraSolve)
                    });
                }
            });
    }
}

#[cfg(test)]
mod camera_gpu_artifact_capability_tests {
    use super::{camera_artifact_route, CameraArtifactRoute};

    const CANONICAL: &str = "com.aetherflow.builtin.camera-tracker";

    #[test]
    fn declared_canonical_capability_selects_host_gpu_preparation() {
        let capability = vec!["camera.gpu-artifacts.v1".to_owned()];
        assert_eq!(
            camera_artifact_route(CANONICAL, true, &capability),
            Ok(CameraArtifactRoute::HostGpuArtifacts)
        );
    }

    #[test]
    fn enabled_canonical_package_without_capability_fails_before_side_effects() {
        let mut prepared = false;
        let mut launched = false;
        let result = camera_artifact_route(CANONICAL, true, &[]).inspect(|&route| {
            if route == CameraArtifactRoute::HostGpuArtifacts {
                prepared = true;
            }
            launched = true;
        });
        assert!(result.is_err());
        assert!(!prepared, "GPU artifact preparation must not run");
        assert!(!launched, "the external worker must not launch");
        assert!(result.unwrap_err().contains("must be updated"));
    }

    #[test]
    fn custom_worker_without_camera_capability_keeps_legacy_route() {
        assert_eq!(
            camera_artifact_route("example.custom.camera", true, &[]),
            Ok(CameraArtifactRoute::LegacyCustomWorker)
        );
    }

    #[test]
    fn disabled_canonical_worker_does_not_enter_external_gpu_route() {
        assert_eq!(
            camera_artifact_route(CANONICAL, false, &[]),
            Ok(CameraArtifactRoute::NotEnabled)
        );
    }
}

impl State {
    pub(super) fn is_running(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| job.preview_ticket.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview_ticket() -> PreviewTicket {
        PreviewTicket {
            session: 1,
            revision: 2,
            tracker: "tracker-a".into(),
            source: "source-a".into(),
            source_fingerprint: "fingerprint-a".into(),
            frame: 3,
            requested: aetherflow_headless::document::Time::new(3, 24).unwrap(),
            actual_pts: None,
            full_size: [1920, 1080],
            analysis_size: [960, 540],
        }
    }

    #[test]
    fn preview_ticket_changes_invalidate_display_and_pending_work() {
        let base = preview_ticket();
        let mut changed = Vec::new();
        macro_rules! changed_ticket {
            ($field:ident, $value:expr) => {{
                let mut ticket = base.clone();
                ticket.$field = $value;
                changed.push(ticket);
            }};
        }
        changed_ticket!(session, 9);
        changed_ticket!(revision, 9);
        changed_ticket!(tracker, "tracker-b".into());
        changed_ticket!(source, "source-b".into());
        changed_ticket!(source_fingerprint, "fingerprint-b".into());
        changed_ticket!(frame, 4);
        changed_ticket!(
            requested,
            aetherflow_headless::document::Time::new(4, 24).unwrap()
        );
        changed_ticket!(full_size, [1280, 720]);
        changed_ticket!(analysis_size, [640, 360]);

        for requested in changed {
            let mut state = State {
                preview_key: base.key(),
                displayed: Some(base.clone()),
                texture: Some(egui::TextureId::User(8)),
                displayed_identity: None,
                ..State::default()
            };
            let (tx, rx) = mpsc::sync_channel(1);
            drop(tx);
            let cancel = Arc::new(AtomicBool::new(false));
            state.job = Some(Job {
                session: base.session,
                revision: base.revision,
                preview_ticket: Some(base.clone()),
                cancel: cancel.clone(),
                progress: Arc::new(AtomicI64::new(-1)),
                rx,
            });

            assert!(state.invalidate_preview_for(&requested));
            assert!(cancel.load(Ordering::Acquire));
            assert!(state.preview_key.is_empty());
            assert!(state.displayed.is_none());
            assert!(state.texture.is_none());
            assert_ne!(state.preview_key, requested.key());
        }
    }

    #[test]
    fn completed_camera_solve_applies_after_retain_and_stales_after_user_edit() {
        use aetherflow_headless::{
            camera_solve::{Diagnostics, Intrinsics, Pose, Solve},
            document::{ProjectItem, Time},
            editor,
            media::FrameIdentity,
            session::{Command, Session},
        };

        static NEXT_SOURCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        struct RemoveFixture(std::path::PathBuf);
        impl Drop for RemoveFixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let source_path = std::env::temp_dir().join(format!(
            "afs-ui-camera-retain-{}-{}.mov",
            std::process::id(),
            NEXT_SOURCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::write(&source_path, b"UI retain/apply revision fixture").unwrap();
        let _remove_fixture = RemoveFixture(source_path.clone());

        let mut doc = editor::demo();
        doc.assets.push(ProjectItem {
            primitive: None,
            path_geometry: None,
            shape: None,
            path: Some(source_path.display().to_string()),
            duration: Some(4.),
            id: "ui-camera-source".into(),
            name: "UI camera source.mov".into(),
            kind: "video".into(),
            size: [640., 360.],
            color_linear: [1.; 4],
        });
        let fingerprint = media::fingerprint(doc.assets.last().unwrap()).unwrap();
        let layer = &mut doc.composition_mut().layers[0];
        layer.source = Some("ui-camera-source".into());
        layer.size = [640., 360.];
        layer.name = "UI camera source layer".into();
        let layer_id = layer.id.clone();
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();

        let (tx, _) = mpsc::sync_channel(1);
        let (_, render_rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, render_rx, std::env::temp_dir());
        studio.replace_project(doc);
        let initial = studio.session.snapshot();
        studio
            .session
            .apply(
                initial.revision,
                &[Command::Name {
                    layer: layer_id.clone(),
                    value: "Edited before Camera analysis".into(),
                }],
            )
            .unwrap();
        let analyzed = studio.session.snapshot();
        let poses = [0, 12, 24]
            .into_iter()
            .enumerate()
            .map(|(index, frame)| Pose {
                frame,
                source: FrameIdentity {
                    requested: Time::new(index as i64, 2).unwrap(),
                    pts: Time::new(index as i64, 2).unwrap(),
                    full_size: [640, 360],
                    analysis_size: [640, 360],
                    pixel_aspect: 1.,
                    fingerprint: fingerprint.clone(),
                },
                center: [index as f64 * 2., 0., 100.],
                rotation: [0.; 3],
                inliers: 180,
                reprojection_rmse: 0.35,
            })
            .collect();
        let mut solve = Solve {
            version: camera_solve::VERSION,
            id: "ui-retain-apply".into(),
            name: "UI retain/apply fixture".into(),
            backend: camera_solve::BACKEND.into(),
            backend_version: camera_solve::BACKEND_VERSION.into(),
            source_revision: analyzed.revision,
            composition: analyzed.document.composition().id.clone(),
            layer: layer_id,
            source_fingerprint: fingerprint,
            reference_frame: 0,
            source_size: [640, 360],
            analysis_size: [640, 360],
            pixel_aspect: 1.,
            scene_scale: 1.,
            intrinsics: Intrinsics {
                model: "pinhole-radial3".into(),
                focal: [900., 900.],
                principal_point: [320., 180.],
                distortion: [0.; 5],
            },
            diagnostics: Diagnostics {
                requested_frames: 3,
                solved_frames: 3,
                landmarks: 320,
                median_reprojection_error: 0.35,
                p95_reprojection_error: 0.8,
                maximum_reprojection_error: 1.1,
                maximum_baseline: 4.,
                median_parallax_angle_degrees: 1.2,
                has_parallax: true,
            },
            poses,
            features: vec![],
            origin_frame: None,
            ground: None,
            camera_layer: None,
        };
        // Serialized times can be valid noncanonical rationals. Retain and
        // restore compare the exact represented value, not structural fields.
        solve.poses[1].source.requested = Time { num: 2, den: 4 };

        let (result_tx, result_rx) = mpsc::sync_channel(1);
        assert!(result_tx.send(Ok(Outcome::CameraSolve(solve))).is_ok());
        studio.tracking.job = Some(Job {
            session: analyzed.session_id,
            revision: analyzed.revision,
            preview_ticket: None,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicI64::new(-1)),
            rx: result_rx,
        });
        studio.poll_tracking(&egui::Context::default());

        let retained = studio.session.snapshot();
        assert_eq!(retained.revision, analyzed.revision + 1);
        assert_eq!(
            studio.status,
            "Camera solve saved in project and ready for review"
        );
        let (review_revision, review_solve) = studio.tracking.camera_result.clone().unwrap();
        assert_eq!(review_revision, retained.revision);
        assert_eq!(review_solve.source_revision, retained.revision);
        let retained_solve = camera_solve::read(&retained.document).remove(0);
        assert_eq!(retained_solve.source_revision, analyzed.revision);
        assert_eq!(
            retained_solve.poses[1].source.requested,
            Time { num: 2, den: 4 }
        );
        assert_eq!(
            media::fingerprint(
                retained
                    .document
                    .assets
                    .iter()
                    .find(|asset| asset.id == "ui-camera-source")
                    .unwrap()
            )
            .unwrap(),
            retained_solve.source_fingerprint
        );

        static NEXT_PROJECT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let project_path = std::env::temp_dir().join(format!(
            "afs-ui-camera-reopen-{}-{}.afp",
            std::process::id(),
            NEXT_PROJECT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _remove_project = RemoveFixture(project_path.clone());
        let encoded =
            aetherflow_headless::storage::project_bytes(&retained.document, &project_path).unwrap();
        std::fs::write(&project_path, encoded).unwrap();
        let reopened_document = aetherflow_headless::storage::open(&project_path).unwrap();
        let (reopen_tx, _) = mpsc::sync_channel(1);
        let (_, reopen_render_rx) = mpsc::sync_channel(1);
        let mut reopened = Studio::from_parts(reopen_tx, reopen_render_rx, std::env::temp_dir());
        reopened.session = Session::new(reopened_document.clone()).unwrap();
        let first_session_id = reopened.session.snapshot().session_id;
        assert_eq!(reopened.session.snapshot().revision, 0);
        let reopened_snapshot = reopened.session.snapshot();
        assert!(reopened.restore_camera_result_if_needed(&reopened_snapshot, &review_solve.layer,));
        let first_restore = reopened.tracking.camera_result.clone();
        assert!(first_restore.is_some());
        assert!(!reopened.restore_camera_result_if_needed(&reopened_snapshot, &review_solve.layer,));
        assert_eq!(reopened.tracking.camera_result, first_restore);
        reopened.tracking.camera_result = None; // same-context Discard
        assert!(!reopened.restore_camera_result_if_needed(&reopened_snapshot, &review_solve.layer,));
        assert!(reopened.tracking.camera_result.is_none());

        reopened.session = Session::new(reopened_document).unwrap();
        let reopened_snapshot = reopened.session.snapshot();
        assert_ne!(reopened_snapshot.session_id, first_session_id);
        assert_eq!(reopened_snapshot.revision, 0);
        assert!(reopened.restore_camera_result_if_needed(&reopened_snapshot, &review_solve.layer,));
        let restored = reopened.tracking.camera_result.as_ref().unwrap().1.clone();
        assert_eq!(retained_solve.source_revision, analyzed.revision);
        assert_eq!(restored.source_revision, 0);
        assert!(retained_solve.poses[1]
            .source
            .requested
            .compare(
                aetherflow_headless::tracking::source_time(
                    &reopened_snapshot.document,
                    &review_solve.layer,
                    retained_solve.poses[1].frame,
                )
                .unwrap()
            )
            .is_eq());
        reopened
            .session
            .apply(
                reopened_snapshot.revision,
                &[Command::CameraSolveApply {
                    result: restored.clone(),
                }],
            )
            .expect("restored transient result is rebound to the reopened Session");

        let reopened_after_apply = reopened.session.snapshot();
        let error = reopened
            .session
            .apply(
                reopened_after_apply.revision,
                &[Command::CameraSolveApply {
                    result: restored.clone(),
                }],
            )
            .unwrap_err();
        assert_eq!(error.code, "REVISION_CONFLICT");

        // A compatible presentation edit can still reuse the persisted analysis,
        // because it does not change the source association or sampled times.
        let mut compatible = retained.document.clone();
        compatible.composition_mut().layers[0].name = "Renamed footage".into();
        compatible.validate().unwrap();
        assert!(restorable_camera_solve(&compatible, &review_solve.layer, 7,).is_some());

        let mut retimed = retained.document.clone();
        retimed.composition_mut().fps = Time::new(30, 1).unwrap();
        assert!(restorable_camera_solve(&retimed, &review_solve.layer, 0,).is_none());

        let changed_source_path = source_path.with_extension("changed.mov");
        std::fs::write(&changed_source_path, b"different Camera source bytes").unwrap();
        let _remove_changed_source = RemoveFixture(changed_source_path.clone());
        let mut reassociated = retained.document.clone();
        let mut alternate_asset = reassociated
            .assets
            .iter()
            .find(|asset| asset.id == "ui-camera-source")
            .unwrap()
            .clone();
        alternate_asset.id = "ui-camera-source-alternate".into();
        alternate_asset.path = Some(changed_source_path.display().to_string());
        reassociated.assets.push(alternate_asset);
        reassociated.composition_mut().layers[0].source = Some("ui-camera-source-alternate".into());
        assert!(restorable_camera_solve(&reassociated, &review_solve.layer, 0,).is_none());

        let mut changed_source = retained.document.clone();
        changed_source
            .assets
            .iter_mut()
            .find(|asset| asset.id == "ui-camera-source")
            .unwrap()
            .path = Some(changed_source_path.display().to_string());
        assert!(restorable_camera_solve(&changed_source, &review_solve.layer, 0,).is_none());

        studio
            .session
            .apply(
                retained.revision,
                &[Command::CameraSolveApply {
                    result: review_solve.clone(),
                }],
            )
            .expect("the solve from the actual retention path applies");

        let current = studio.session.snapshot();
        let mut invalid = retained_solve.clone();
        invalid.source_revision = current.revision;
        invalid.source_fingerprint = "fnv1a64-v1:32:0000000000000000:oriented-srgb-v1".into();
        for pose in &mut invalid.poses {
            pose.source.fingerprint = invalid.source_fingerprint.clone();
        }
        studio.tracking.camera_result = Some((current.revision, review_solve.clone()));
        studio.retain_camera_result(current, invalid);
        assert!(studio.tracking.camera_result.is_none());

        let current = studio.session.snapshot();
        let mut stale_revision = retained_solve.clone();
        stale_revision.source_revision = current.revision.saturating_sub(1);
        studio.retain_camera_result(current.clone(), stale_revision);
        assert_eq!(studio.session.revision(), current.revision);
        assert_eq!(studio.status, "Stale Camera solve discarded");
        assert!(studio.tracking.camera_result.is_none());

        let stale_base = studio.session.snapshot();
        let mut late_solve = retained_solve.clone();
        late_solve.source_revision = stale_base.revision;
        let (late_tx, late_rx) = mpsc::sync_channel(1);
        late_tx.send(Ok(Outcome::CameraSolve(late_solve))).unwrap();
        studio.tracking.job = Some(Job {
            session: stale_base.session_id,
            revision: stale_base.revision,
            preview_ticket: None,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicI64::new(-1)),
            rx: late_rx,
        });
        studio
            .session
            .apply(
                stale_base.revision,
                &[Command::Name {
                    layer: review_solve.layer.clone(),
                    value: "Edited while Camera job was finishing".into(),
                }],
            )
            .unwrap();
        studio.poll_tracking(&egui::Context::default());
        assert_eq!(studio.status, "Stale tracking result discarded");
        assert!(studio.tracking.camera_result.is_none());

        let mut edited = Session::new(retained.document).unwrap();
        let mut edit_index = 0u64;
        while edited.snapshot().revision < review_revision {
            let snapshot = edited.snapshot();
            edited
                .apply(
                    snapshot.revision,
                    &[Command::Name {
                        layer: review_solve.layer.clone(),
                        value: format!("Revision alignment {edit_index}"),
                    }],
                )
                .unwrap();
            edit_index += 1;
        }
        let before_edit = edited.snapshot();
        edited
            .apply(
                before_edit.revision,
                &[Command::Name {
                    layer: review_solve.layer.clone(),
                    value: "Edited after analysis".into(),
                }],
            )
            .unwrap();
        let edited_snapshot = edited.snapshot();
        let error = edited
            .apply(
                edited_snapshot.revision,
                &[Command::CameraSolveApply {
                    result: review_solve,
                }],
            )
            .unwrap_err();
        assert_eq!(error.code, "REVISION_CONFLICT");
    }

    #[test]
    fn preview_repaint_keeps_pending_request_and_actual_pts_is_result_identity() {
        let request = preview_ticket();
        let mut state = State {
            preview_key: request.key(),
            ..State::default()
        };
        let (tx, rx) = mpsc::sync_channel(1);
        drop(tx);
        let cancel = Arc::new(AtomicBool::new(false));
        state.job = Some(Job {
            session: request.session,
            revision: request.revision,
            preview_ticket: Some(request.clone()),
            cancel: cancel.clone(),
            progress: Arc::new(AtomicI64::new(-1)),
            rx,
        });
        let actual_pts = aetherflow_headless::document::Time::new(7, 48).unwrap();
        let mut displayed = request.clone();
        displayed.actual_pts = Some(actual_pts);
        assert!(!state.invalidate_preview_for(&request));
        assert!(!cancel.load(Ordering::Acquire));
        assert!(displayed.same_request(&request));
        assert_eq!(displayed.actual_pts, Some(actual_pts));
    }

    #[test]
    fn preview_result_identity_binds_source_dimensions_and_actual_pts() {
        let mut ticket = preview_ticket();
        let actual_pts = aetherflow_headless::document::Time::new(7, 48).unwrap();
        let identity = media::FrameIdentity {
            requested: ticket.requested,
            pts: actual_pts,
            full_size: ticket.full_size,
            analysis_size: ticket.analysis_size,
            pixel_aspect: 1.,
            fingerprint: ticket.source_fingerprint.clone(),
        };
        assert!(ticket.matches_identity(&identity));
        ticket.actual_pts = Some(actual_pts);
        assert!(ticket.same_request(&preview_ticket()));
        assert_eq!(ticket.actual_pts, Some(identity.pts));

        let mut replaced = identity.clone();
        replaced.fingerprint = "replacement-fingerprint".into();
        assert!(!ticket.matches_identity(&replaced));
        replaced = identity.clone();
        replaced.analysis_size[0] += 1;
        assert!(!ticket.matches_identity(&replaced));
        replaced = identity;
        replaced.pixel_aspect = 1.25;
        assert!(!ticket.matches_identity(&replaced));
    }

    #[test]
    fn changed_frame_cannot_reuse_old_display_after_replacement_fails() {
        let old = preview_ticket();
        let mut new = old.clone();
        new.frame += 1;
        new.requested = aetherflow_headless::document::Time::new(4, 24).unwrap();
        let mut state = State {
            preview_key: old.key(),
            displayed: Some(old),
            texture: Some(egui::TextureId::User(15)),
            displayed_identity: None,
            ..State::default()
        };

        assert!(state.job.is_none(), "the displayed frame outlives its job");
        assert!(state.invalidate_preview_for(&new));
        assert!(state.displayed.is_none());
        assert!(state.texture.is_none());
        assert!(state.preview_key.is_empty());
        // A failed replacement has no image to paint or pick, and a later
        // repaint is allowed to make a fresh attempt for the new frame.
        assert_ne!(state.preview_key, new.key());
    }

    #[test]
    fn camera_seed_pair_preflight_matches_broker_overlap_limit() {
        assert_eq!(
            camera_seed_pair_validation(40, 0, 39),
            Some("Camera seed frames must be no more than 32 sampled frames apart")
        );
        assert_eq!(camera_seed_pair_validation(40, 0, 32), None);
        assert_eq!(camera_seed_pair_validation(40, 39, 7), None);
        assert_eq!(
            camera_seed_pair_validation(40, 0, 0),
            Some("The initial seed pair must use two different sampled frames")
        );
        assert_eq!(
            camera_seed_pair_validation(1, 0, 0),
            Some("The selected camera seed frames are outside the sampled range")
        );
        assert_eq!(
            camera_seed_pair_validation(40, 40, 0),
            Some("The selected camera seed frames are outside the sampled range")
        );
        assert_eq!(
            camera_seed_pair_validation(40, 0, 33),
            Some("Camera seed frames must be no more than 32 sampled frames apart")
        );
    }

    #[test]
    fn camera_analysis_is_disabled_in_required_sandbox_and_eligible_in_legacy_mode() {
        use aetherflow_headless::plugin_api::PluginExecutionPolicy;

        assert!(!camera_analysis_enabled(
            PluginExecutionPolicy::MacOsSandboxRequired,
            false,
            true,
            false,
        ));
        assert_eq!(
            camera_sandbox_unavailable_reason(PluginExecutionPolicy::MacOsSandboxRequired, false),
            Some("Camera tracking sandbox runtime unavailable")
        );
        assert_eq!(
            camera_sandbox_unavailable_reason(PluginExecutionPolicy::MacOsSandboxRequired, true),
            None
        );
        assert_eq!(
            camera_sandbox_unavailable_reason(PluginExecutionPolicy::LegacyUnrestricted, false),
            None
        );
        assert!(camera_analysis_enabled(
            PluginExecutionPolicy::MacOsSandboxRequired,
            false,
            true,
            true,
        ));
        assert!(camera_analysis_enabled(
            PluginExecutionPolicy::LegacyUnrestricted,
            false,
            true,
            true,
        ));
        assert!(!camera_analysis_enabled(
            PluginExecutionPolicy::LegacyUnrestricted,
            true,
            true,
            true,
        ));
        assert!(!camera_analysis_enabled(
            PluginExecutionPolicy::LegacyUnrestricted,
            false,
            false,
            true,
        ));
    }

    #[test]
    fn feature_overlay_maps_full_resolution_source_pixel_through_layer_transform() {
        let transform = aetherflow_headless::document::Transform {
            scale: [2., 2.],
            ..Default::default()
        };
        let point = feature_overlay_canvas_pos(
            [50., 25.],
            [100, 50],
            [200., 100.],
            [10., 20.],
            &transform,
            egui::pos2(5., 7.),
            0.5,
        )
        .unwrap();
        assert_eq!(point, egui::pos2(110., 67.));
        assert!(feature_overlay_canvas_pos(
            [0., 0.],
            [0, 50],
            [200., 100.],
            [0., 0.],
            &transform,
            egui::Pos2::ZERO,
            1.,
        )
        .is_none());
    }

    #[test]
    fn saved_camera_shortcut_selects_source_and_reveals_solver_without_editing() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.shared_document().as_ref().clone();
        let layer = doc.composition().layers[0].id.clone();
        doc.extensions.insert(
            camera_solve::EXT.into(),
            serde_json::json!([
                {"composition":doc.composition().id,"layer":layer,"reference_frame":4}
            ]),
        );
        studio.ux.prefs.hidden_panels.insert("Tracking".into());
        studio.ux.prefs.collapsed_panels.insert("Tracking".into());
        let before = studio.session.revision();
        assert!(has_saved_camera_solve(&doc));
        studio.open_saved_camera_tracker(&doc, &egui::Context::default());
        assert!(studio.tracking.open && studio.tracking.reveal_camera_solver);
        assert!(!studio.ux.prefs.hidden_panels.contains("Tracking"));
        assert!(!studio.ux.prefs.collapsed_panels.contains("Tracking"));
        assert_eq!(studio.selected, layer);
        assert_eq!(studio.frame, 4);
        assert_eq!(studio.session.revision(), before);
    }

    #[test]
    fn selected_solve_draws_only_sampled_observations_across_frames() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snapshot = studio.session.snapshot();
        let doc = snapshot.document;
        let layer = &doc.composition().layers[0];
        let solve = camera_solve::Solve {
            version: camera_solve::VERSION,
            id: "overlay-test".into(),
            name: "Overlay fixture".into(),
            backend: camera_solve::BACKEND.into(),
            backend_version: camera_solve::BACKEND_VERSION.into(),
            source_revision: snapshot.revision,
            composition: doc.composition().id.clone(),
            layer: layer.id.clone(),
            source_fingerprint: "fixture".into(),
            reference_frame: 0,
            source_size: [128, 128],
            analysis_size: [128, 128],
            pixel_aspect: 1.,
            scene_scale: 1.,
            intrinsics: camera_solve::Intrinsics {
                model: "pinhole-radial3".into(),
                focal: [100., 100.],
                principal_point: [64., 64.],
                distortion: [0.; 5],
            },
            diagnostics: camera_solve::Diagnostics {
                requested_frames: 1,
                solved_frames: 1,
                landmarks: 1,
                median_reprojection_error: 0.,
                p95_reprojection_error: 0.,
                maximum_reprojection_error: 0.,
                maximum_baseline: 1.,
                median_parallax_angle_degrees: 1.,
                has_parallax: true,
            },
            poses: Vec::new(),
            features: vec![camera_solve::FeatureCandidate {
                id: 7,
                position: [0., 0., 1.],
                observed_frames: 3,
                occupied_regions: 1,
                median_reprojection_error: 0.,
                reference_frame: 0,
                reference_pixel: [32., 32.],
                observations: vec![
                    camera_solve::FeatureObservation {
                        frame: 0,
                        pixel: [32., 32.],
                    },
                    camera_solve::FeatureObservation {
                        frame: 1,
                        pixel: [48., 44.],
                    },
                ],
            }],
            origin_frame: None,
            ground: None,
            camera_layer: None,
        };
        let mut retained_doc = doc.clone();
        retained_doc.extensions.insert(
            camera_solve::EXT.into(),
            serde_json::to_value([solve.clone()]).unwrap(),
        );
        assert_eq!(
            retained_camera_solve(&retained_doc, &layer.id),
            Some(solve.clone())
        );
        assert!(retained_camera_solve(&retained_doc, "another-layer").is_none());
        studio.selected = layer.id.clone();
        studio.tracking.camera_feature = Some(7);
        studio.tracking.camera_result = Some((snapshot.revision, solve));
        let ctx = egui::Context::default();
        let render_overlay = |studio: &Studio| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 900.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    studio.paint_camera_feature_overlay(
                        ui,
                        &doc,
                        egui::Pos2::ZERO,
                        1.,
                        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 900.)),
                    );
                },
            );
            output.textures_delta.clear();
            output.shapes.len()
        };
        studio.frame = 0;
        let reference_shapes = render_overlay(&studio);
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 900.));
        let markers = studio.camera_feature_markers(&doc, canvas.min, 1., canvas);
        let point = markers.iter().find(|(id, _)| *id == 7).unwrap().1;
        assert!(!studio.pick_camera_feature(&doc, canvas, 1., point + egui::vec2(20., 0.), false));
        assert!(studio.pick_camera_feature(&doc, canvas, 1., point, true));
        assert_eq!(studio.tracking.camera_feature, None);
        assert!(studio.pick_camera_feature(&doc, canvas, 1., point, false));
        assert_eq!(studio.tracking.camera_feature, Some(7));
        studio.frame = 1;
        let next_observed_frame_shapes = render_overlay(&studio);
        assert_eq!(reference_shapes, next_observed_frame_shapes);
        studio.frame = 2;
        let unsampled_frame_shapes = render_overlay(&studio);
        assert!(reference_shapes > unsampled_frame_shapes);
    }

    #[test]
    fn edits_stop_deletion_undo_and_reopen_reject_creative_worker_results() {
        for scenario in 0..5 {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
            let mut d = s.session.snapshot().document;
            let mut t = tracking::Tracker {
                version: 1,
                id: "tracker-test".into(),
                name: "Original".into(),
                composition: d.composition().id.clone(),
                layer: s.selected.clone(),
                source: "source-test".into(),
                source_fingerprint: "identity-test".into(),
                source_revision: 0,
                source_timing: None,
                composition_fps: d.composition().fps,
                reference: 0,
                first: 0,
                last: 1,
                full_size: [128, 128],
                analysis_size: [128, 128],
                backend: "zncc-pyramid-v1".into(),
                min_correlation: 0.8,
                min_margin: 0.025,
                points: vec![tracking::Point {
                    id: "point-test".into(),
                    name: "Point".into(),
                    center: [64., 64.],
                    offset: [0., 0.],
                    feature_radius: 12.,
                    search_radius: 48.,
                    anchors: vec![],
                    samples: vec![],
                }],
                analyzed_ranges: vec![],
                binding: None,
            };
            tracking::store(&mut d, std::slice::from_ref(&t)).unwrap();
            s.replace_project(d);
            let snap = s.session.snapshot();
            let (tx, rx) = mpsc::sync_channel(1);
            s.tracking.job = Some(Job {
                session: snap.session_id,
                revision: snap.revision,
                preview_ticket: None,
                cancel: Arc::new(AtomicBool::new(scenario == 1)),
                progress: Arc::new(AtomicI64::new(0)),
                rx,
            });
            t.name = "Late result must never win".into();
            tx.send(Ok(Outcome::Analysis(t))).unwrap();
            match scenario {
                0 => {
                    let mut d = snap.document;
                    d.composition_mut().name = "Edited during analysis".into();
                    s.replace_project(d);
                }
                1 => {}
                2 => s.delete_selected_layers(),
                3 => {
                    s.session.undo(s.session.revision()).unwrap();
                }
                _ => {
                    s.session = Session::new(snap.document).unwrap();
                }
            }
            let before = s.session.snapshot().document;
            s.poll_tracking(&egui::Context::default());
            assert!(s.tracking.job.is_none());
            assert_eq!(s.session.snapshot().document, before, "scenario {scenario}");
            assert!(!tracking::read(&before)
                .iter()
                .any(|t| t.name.contains("Late result")));
        }
    }
    #[test]
    fn feature_drag_moves_source_point_and_preserves_attachment_in_one_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut d = s.session.snapshot().document;
        let tracker: tracking::Tracker = serde_json::from_value(serde_json::json!({
            "version":1,"id":"drag-tracker","name":"Drag tracker","composition":d.composition().id,
            "layer":s.selected,"source":"source-test","source_fingerprint":"test","source_revision":0,
            "source_timing":null,"composition_fps":d.composition().fps,"reference":0,"first":0,"last":1,
            "full_size":[128,128],"analysis_size":[128,128],"backend":"zncc-pyramid-v1","min_correlation":0.8,"min_margin":0.025,
            "points":[{"id":"point-1","name":"Point 1","center":[64.,64.],"offset":[20.,0.],"feature_radius":12.,"search_radius":48.,"anchors":[],"samples":[]}],
            "analyzed_ranges":[],"binding":null
        })).unwrap();
        tracking::store(&mut d, &[tracker]).unwrap();
        s.replace_project(d);
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        s.tracking.active = "drag-tracker".into();
        s.tracking.viewing = true;
        s.project_selection = "source-test".into();
        s.alpha.item_layer = Some((before.document.composition().id.clone(), s.selected.clone()));
        let request = PreviewTicket {
            session: before.session_id,
            revision: before.revision,
            tracker: "drag-tracker".into(),
            source: "source-test".into(),
            source_fingerprint: "test".into(),
            frame: 0,
            requested: tracking::source_time(&before.document, &s.selected, 0).unwrap(),
            actual_pts: Some(tracking::source_time(&before.document, &s.selected, 0).unwrap()),
            full_size: [128, 128],
            analysis_size: [128, 128],
        };
        s.tracking.preview_key = request.key();
        s.tracking.displayed = Some(request);
        s.tracking.texture = Some(egui::TextureId::User(1));
        let mut controls_output = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| s.tracking_panel(ui, &ctx));
        });
        controls_output.textures_delta.clear();
        assert!(
            s.tracking.navigation.viewport.is_none(),
            "Controls must not own a canvas"
        );
        let draw = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(950., 640.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        assert!(s.tracking_item_view(ui, &ctx));
                    });
                },
            );
            out.textures_delta.clear();
        };
        draw(&mut s, vec![]);
        let viewport = s.tracking.navigation.viewport.unwrap().0;
        let start = viewport.center() + egui::vec2(15., -15.);
        let end = start + egui::vec2(24., 16.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(
            &mut s,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        draw(&mut s, vec![egui::Event::PointerMoved(end)]);
        draw(&mut s, vec![button(end, false)]);
        let list = tracking::read(&s.session.snapshot().document);
        let point = &list[0].points[0];
        assert!(
            point.center[0] > 64. && point.center[1] > 64.,
            "{:?}",
            point.center
        );
        assert!((point.center[0] + point.offset[0] - 84.).abs() < 1e-6);
        assert!((point.center[1] + point.offset[1] - 64.).abs() < 1e-6);
        assert_eq!(point.anchors.len(), 1);
        assert_eq!(s.session.revision(), before.revision + 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        s.open_source_view();
        assert!(!s.tracking.viewing);
        let mut controls_output = ctx.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| assert!(!s.tracking_item_view(ui, &ctx)));
        });
        controls_output.textures_delta.clear();
    }
}
