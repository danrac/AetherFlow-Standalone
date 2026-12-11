//! OpenMVG 2.1 adapter. Bounded source reduction runs on the shared GPU; the
//! solver and codec/file handling remain CPU work. Solver outputs are untrusted
//! until parsed and validated by `camera_solve` before an undoable commit.
use super::{
    fail, Diagnostics, Intrinsics, Pose, Solve, BACKEND, BACKEND_VERSION, MAX_POSES, VERSION,
};
use crate::{document::Document, media, tracking, Result};
use image::ImageEncoder;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const MAX_ANALYSIS_PIXELS: u64 = 1920 * 1080;
pub const MAX_WORKSPACE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub const BROKER_MAX_FRAMES: usize = crate::camera_broker::MAX_FRAMES;

fn prepare_camera_analysis_frame(
    item: &crate::document::ProjectItem,
    requested_time: crate::document::Time,
    max_long_edge: u32,
    cancel: &AtomicBool,
) -> Result<(
    crate::gpu_analysis::PreparedAnalysisRgb8,
    media::FrameIdentity,
)> {
    prepare_camera_analysis_frame_with_decoder(
        item,
        requested_time,
        max_long_edge,
        cancel,
        |path, time, cancelled| {
            media::decode_gpu_video_source_with_key_cancelable(path, time, cancelled)
        },
    )
}

fn prepare_camera_analysis_frame_with_decoder(
    item: &crate::document::ProjectItem,
    requested_time: crate::document::Time,
    max_long_edge: u32,
    cancel: &AtomicBool,
    decode_video: impl Fn(
        &Path,
        crate::document::Time,
        &dyn Fn() -> bool,
    ) -> Result<(media::DecodedVideoFrame, String)>,
) -> Result<(
    crate::gpu_analysis::PreparedAnalysisRgb8,
    media::FrameIdentity,
)> {
    let fingerprint = media::fingerprint(item)?;
    let path = Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| fail("File source required"))?,
    );
    let prepared = match item.kind.as_str() {
        "image" => {
            let (decoded, key) = media::decode_gpu_source_with_key(path)?;
            let source = crate::gpu_analysis::AnalysisSource {
                decode_identity: key,
                requested_time,
                actual_pts: requested_time,
                full_dimensions: [decoded.width, decoded.height],
                pixel_aspect: 1.0,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: "image-rs".to_owned(),
            };
            crate::gpu_analysis::prepare_rgb8_bounded(&decoded, source, max_long_edge, cancel)?
        }
        "video" => {
            let (decoded, key) =
                decode_video(path, requested_time, &|| cancel.load(Ordering::Acquire))?;
            let source = crate::gpu_analysis::AnalysisSource {
                decode_identity: key,
                requested_time,
                actual_pts: decoded.pts,
                full_dimensions: decoded.full_size,
                pixel_aspect: decoded.pixel_aspect,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: decoded.decoder.clone(),
            };
            crate::gpu_analysis::prepare_video_rgb8_bounded(
                &decoded,
                source,
                max_long_edge,
                cancel,
            )?
        }
        _ => {
            return Err(fail(
                "Camera solve requires decoded video or still-image media",
            ));
        }
    };
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Camera analysis cancelled while preparing GPU pixels"));
    }
    if media::fingerprint(item)? != fingerprint {
        return Err(fail("Source media changed during frame extraction"));
    }
    let identity = media::FrameIdentity {
        requested: requested_time,
        pts: prepared.source.actual_pts,
        full_size: prepared.source.full_dimensions,
        analysis_size: prepared.admission_dimensions,
        pixel_aspect: prepared.source.pixel_aspect,
        fingerprint,
    };
    Ok((prepared, identity))
}

#[derive(Clone, Debug)]
pub struct Toolchain {
    pub root: PathBuf,
    pub init: PathBuf,
    pub pairs: PathBuf,
    pub geometric_filter: PathBuf,
    pub incremental: PathBuf,
    pub convert: PathBuf,
    pub sensor_database: PathBuf,
}

impl Toolchain {
    /// Validate an explicitly installed runtime directory. No download or
    /// PATH fallback is attempted: model/runtime installation stays explicit.
    pub fn from_root(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().canonicalize().map_err(fail)?;
        let bin = if root.join("bin").is_dir() {
            root.join("bin")
        } else {
            root.clone()
        };
        let exe = |name: &str| {
            #[cfg(windows)]
            let name = format!("{name}.exe");
            #[cfg(not(windows))]
            let name = name.to_owned();
            bin.join(name)
        };
        let tools = Self {
            init: exe("openMVG_main_SfMInit_ImageListing"),
            pairs: exe("openMVG_main_PairGenerator"),
            geometric_filter: exe("openMVG_main_GeometricFilter"),
            // In OpenMVG 2.1 incremental SfM is an engine of openMVG_main_SfM,
            // not a separate IncrementalSfM executable.
            incremental: exe("openMVG_main_SfM"),
            convert: exe("openMVG_main_ConvertSfM_DataFormat"),
            sensor_database: [
                root.join("share/openMVG/sensor_width_camera_database.txt"),
                root.join("sensor_width_camera_database.txt"),
                root.join(
                    "share/openMVG/sensor_width_camera_database/sensor_width_camera_database.txt",
                ),
            ]
            .into_iter()
            .find(|p| p.is_file())
            .unwrap_or_default(),
            root,
        };
        for p in [
            &tools.init,
            &tools.pairs,
            &tools.geometric_filter,
            &tools.incremental,
            &tools.convert,
        ] {
            if !p.is_file() {
                return Err(fail(format!(
                    "OpenMVG runtime is incomplete: missing {}",
                    p.display()
                )));
            }
        }
        if tools.sensor_database.as_os_str().is_empty() {
            return Err(fail(
                "OpenMVG runtime is missing sensor_width_camera_database.txt",
            ));
        }
        Ok(tools)
    }
}

#[derive(Clone, Debug)]
pub struct InputView {
    pub name: String,
    pub comp_frame: i64,
    pub source: media::FrameIdentity,
}

#[derive(Clone, Debug)]
pub struct ExtractedShot {
    pub images: PathBuf,
    pub views: Vec<InputView>,
    pub size: [u32; 2],
    pub fingerprint: String,
}

#[derive(Clone, Copy, Debug)]
pub struct FrameRange {
    pub start: i64,
    pub end_exclusive: i64,
    pub step: u32,
}

/// Decode a sparse sequence through the media system's PTS mapper. The caller
/// chooses a comp-frame interval and sampling stride; memory stays bounded to
/// one decoded frame, while the checked image set is capped at MAX_POSES views.
pub fn extract_shot(
    doc: &Document,
    layer_id: &str,
    range: FrameRange,
    work_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicI64,
) -> Result<ExtractedShot> {
    let FrameRange {
        start: start_frame,
        end_exclusive: end_frame_exclusive,
        step,
    } = range;
    if start_frame < 0 || end_frame_exclusive <= start_frame || step == 0 {
        return Err(fail(
            "Choose a valid, forward frame range and nonzero sampling step",
        ));
    }
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| fail("Camera solve source layer is missing"))?;
    let source_id = l
        .source
        .as_deref()
        .ok_or_else(|| fail("Select a video or still-image layer"))?;
    let source = doc
        .assets
        .iter()
        .find(|a| a.id == source_id)
        .ok_or_else(|| fail("Source media is missing"))?;
    if source.kind != "video" && source.kind != "image" {
        return Err(fail(
            "Camera solve requires decoded video or still-image media",
        ));
    }
    let count = ((end_frame_exclusive - start_frame - 1) / step as i64 + 1) as usize;
    if !(3..=MAX_POSES).contains(&count) {
        return Err(fail(format!(
            "Camera solve needs 3–{} sampled frames",
            MAX_POSES
        )));
    }
    if work_dir.exists() {
        return Err(fail(
            "Camera solve scratch folder already exists; choose a new empty location",
        ));
    }
    fs::create_dir_all(work_dir).map_err(fail)?;
    let images = work_dir.join("images");
    fs::create_dir(&images).map_err(fail)?;
    let mut views = Vec::with_capacity(count);
    let mut expected_size = None;
    let mut fingerprint = None;
    for i in 0..count {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        let frame = start_frame + (i as i64) * step as i64;
        let source_time = tracking::source_time(doc, layer_id, frame)?;
        let (prepared, mut identity) =
            prepare_camera_analysis_frame(source, source_time, 1920, cancel)?;
        if prepared.width == 0
            || prepared.height == 0
            || prepared.width as u64 * prepared.height as u64 > MAX_ANALYSIS_PIXELS
        {
            return Err(fail(
                "Decoded analysis image exceeds the 1920×1080 pixel budget",
            ));
        }
        if (identity.pixel_aspect - 1.).abs() > 1e-6 {
            return Err(fail(
                "Camera solving currently requires square-pixel footage",
            ));
        }
        if expected_size
            .replace(identity.analysis_size)
            .is_some_and(|size| size != identity.analysis_size)
        {
            return Err(fail(
                "Analysis frame dimensions changed within the selected shot",
            ));
        }
        if fingerprint
            .as_ref()
            .is_some_and(|f| f != &identity.fingerprint)
        {
            return Err(fail("Source media changed during frame extraction"));
        }
        fingerprint = Some(identity.fingerprint.clone());
        let name = format!("afs_{i:05}.png");
        image::codecs::png::PngEncoder::new(File::create(images.join(&name)).map_err(fail)?)
            .write_image(
                &prepared.rgb,
                prepared.width,
                prepared.height,
                image::ExtendedColorType::Rgb8,
            )
            .map_err(fail)?;
        identity.analysis_size = [prepared.width, prepared.height];
        views.push(InputView {
            name,
            comp_frame: frame,
            source: identity,
        });
        progress.store((i + 1) as i64, Ordering::Release);
    }
    Ok(ExtractedShot {
        images,
        views,
        size: expected_size.ok_or_else(|| fail("No frames were decoded"))?,
        fingerprint: fingerprint.unwrap(),
    })
}

/// Decode a strict-mode camera sample directly into bounded in-memory PNG
/// packets. No media paths or project identifiers are written to disk or sent
/// to the helper. The helper receives at most 48 RGB PNGs at a 640-pixel long
/// edge, subject to the broker's independent 64 MiB encoded and decoded caps.
pub fn extract_broker_shot(
    doc: &Document,
    layer_id: &str,
    range: FrameRange,
    cancel: &AtomicBool,
    progress: &AtomicI64,
) -> Result<(ExtractedShot, Vec<crate::camera_broker::InputFrame>)> {
    let FrameRange {
        start,
        end_exclusive,
        step,
    } = range;
    if start < 0 || end_exclusive <= start || step == 0 {
        return Err(fail(
            "Choose a valid, forward frame range and nonzero sampling step",
        ));
    }
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .ok_or_else(|| fail("Camera solve source layer is missing"))?;
    let source_id = layer
        .source
        .as_deref()
        .ok_or_else(|| fail("Select a video or still-image layer"))?;
    let source = doc
        .assets
        .iter()
        .find(|asset| asset.id == source_id)
        .ok_or_else(|| fail("Source media is missing"))?;
    if source.kind != "video" && source.kind != "image" {
        return Err(fail(
            "Camera solve requires decoded video or still-image media",
        ));
    }
    let count = ((end_exclusive - start - 1) / step as i64 + 1) as usize;
    if !(3..=BROKER_MAX_FRAMES).contains(&count) {
        return Err(fail(
            "Sandboxed Camera Solver accepts 3–48 samples; reduce the range or increase the step",
        ));
    }
    let mut views = Vec::with_capacity(count);
    let mut packets = Vec::with_capacity(count);
    let mut expected_size = None;
    let mut fingerprint: Option<String> = None;
    let mut total_decoded = 0usize;
    let mut total_encoded = 0usize;
    for ordinal in 0..count {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        let frame_number = start + ordinal as i64 * step as i64;
        let source_time = tracking::source_time(doc, layer_id, frame_number)?;
        let (prepared, mut identity) = prepare_camera_analysis_frame(
            source,
            source_time,
            crate::camera_broker::DEFAULT_LONG_EDGE,
            cancel,
        )?;
        if identity.analysis_size[0] == 0
            || identity.analysis_size[1] == 0
            || identity.analysis_size[0] as u64 * identity.analysis_size[1] as u64
                > MAX_ANALYSIS_PIXELS
        {
            return Err(fail(
                "Decoded analysis image exceeds the 1920×1080 pixel budget",
            ));
        }
        if (identity.pixel_aspect - 1.).abs() > 1e-6 {
            return Err(fail(
                "Camera solving currently requires square-pixel footage",
            ));
        }
        if expected_size
            .replace(identity.analysis_size)
            .is_some_and(|size| size != identity.analysis_size)
        {
            return Err(fail(
                "Analysis frame dimensions changed within the selected shot",
            ));
        }
        if fingerprint
            .as_ref()
            .is_some_and(|value| value != &identity.fingerprint)
        {
            return Err(fail("Source media changed during frame extraction"));
        }
        fingerprint.get_or_insert_with(|| identity.fingerprint.clone());

        let (width, height, rgb) = (prepared.width, prepared.height, prepared.rgb);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
            .map_err(fail)?;
        total_decoded = total_decoded
            .checked_add(width as usize * height as usize * 4)
            .ok_or_else(|| fail("Camera decoded pixel size overflow"))?;
        total_encoded = total_encoded
            .checked_add(png.len())
            .ok_or_else(|| fail("Camera input size overflow"))?;
        if total_decoded > crate::camera_broker::MAX_DECODED_BYTES {
            return Err(fail(
                "Camera sample exceeds the 64 MiB decoded-pixel budget",
            ));
        }
        if total_encoded > crate::camera_broker::MAX_INPUT_BYTES {
            return Err(fail(
                "Camera sample exceeds the 64 MiB encoded-image budget",
            ));
        }
        identity.analysis_size = [width, height];
        let name = format!("afs_{ordinal:05}.png");
        views.push(InputView {
            name,
            comp_frame: frame_number,
            source: identity,
        });
        packets.push(crate::camera_broker::InputFrame {
            ordinal: ordinal as u32,
            width,
            height,
            png,
        });
        progress.store(
            (ordinal as i64 + 1) * 1000 / count as i64,
            Ordering::Release,
        );
    }
    let [width, height] = expected_size.ok_or_else(|| fail("No camera frames were decoded"))?;
    let scale =
        (crate::camera_broker::DEFAULT_LONG_EDGE as f64 / width.max(height) as f64).min(1.0);
    let analysis_size = [
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    ];
    let shot = ExtractedShot {
        images: PathBuf::new(),
        views,
        size: analysis_size,
        fingerprint: fingerprint.ok_or_else(|| fail("No camera source identity was decoded"))?,
    };
    Ok((shot, packets))
}

#[derive(Clone, Debug)]
pub struct Options {
    /// A reviewed pair selected from this shot; OpenMVG requires a baseline
    /// pair and otherwise falls back to an interactive terminal prompt.
    pub seed_pair: [String; 2],
    /// Initial focal length in source pixels. The solve refines the intrinsic.
    pub focal_pixels: f64,
    pub sequence_overlap: u8,
}

/// Artist-facing acceptance gates applied after OpenMVG has reconstructed the
/// shot. OpenMVG does not expose a stable maximum-feature-count option in its
/// CLI, so these settings qualify the solve rather than pretending to cap the
/// backend's internal SIFT detector.
#[derive(Clone, Copy, Debug)]
pub struct QualitySettings {
    pub minimum_points_per_frame: u32,
    /// Number of occupied cells in a 3x3 image grid. This rejects a solve
    /// supported only by a small cluster of nearby features.
    pub minimum_spatial_cells: u8,
    pub minimum_frame_coverage: f64,
}

/// Stable document identity captured when a solve starts. Kept together so
/// adapter callers cannot accidentally swap revision, layer, and request size.
#[derive(Clone, Debug)]
pub struct SolveRequest {
    pub source_revision: u64,
    pub layer: String,
    pub name: String,
    pub requested_frames: u32,
}

impl Default for QualitySettings {
    fn default() -> Self {
        Self {
            minimum_points_per_frame: 40,
            minimum_spatial_cells: 5,
            minimum_frame_coverage: 0.90,
        }
    }
}

impl QualitySettings {
    fn validate(self) -> Result<()> {
        if !(8..=512).contains(&self.minimum_points_per_frame)
            || self.minimum_spatial_cells > 9
            || !self.minimum_frame_coverage.is_finite()
            || !(0.5..=1.0).contains(&self.minimum_frame_coverage)
        {
            return Err(fail("Invalid camera solve quality thresholds"));
        }
        Ok(())
    }
}

impl Options {
    fn validate(&self, shot: &ExtractedShot) -> Result<()> {
        let seed_distance = shot
            .views
            .iter()
            .position(|view| view.name == self.seed_pair[0])
            .zip(
                shot.views
                    .iter()
                    .position(|view| view.name == self.seed_pair[1]),
            )
            .map(|(a, b)| a.abs_diff(b));
        if self.seed_pair[0] == self.seed_pair[1]
            || seed_distance.is_none()
            || seed_distance.is_some_and(|distance| distance > self.sequence_overlap as usize)
            || !self.focal_pixels.is_finite()
            || !(10.0..=100_000.0).contains(&self.focal_pixels)
            || !(1..=32).contains(&self.sequence_overlap)
        {
            return Err(fail(
                "Invalid seed pair or OpenMVG settings; seed frames must be within the matching overlap",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct PipelineOutput {
    /// Converted OpenMVG scene. Caller must parse, compute diagnostics and
    /// validate before offering its poses to the import command.
    pub scene_json: PathBuf,
    pub log: PathBuf,
}

/// Convert OpenMVG's serialized SfM_Data scene into AetherFlow's durable
/// contract. This adapter only accepts the pinhole radial-3 model that the
/// application renderer can describe; unsupported calibration is rejected.
pub fn parse_scene(
    value: &serde_json::Value,
    shot: &ExtractedShot,
    doc: &Document,
    request: SolveRequest,
) -> Result<Solve> {
    parse_scene_with_quality(
        value,
        shot,
        doc,
        request,
        QualitySettings {
            minimum_points_per_frame: 8,
            minimum_spatial_cells: 0,
            minimum_frame_coverage: 0.5,
        },
    )
}

/// Convert and quality-gate a backend result before the UI offers camera
/// creation. All metrics are computed from backend output; no UI state is used.
pub fn parse_scene_with_quality(
    value: &serde_json::Value,
    shot: &ExtractedShot,
    doc: &Document,
    request: SolveRequest,
    quality: QualitySettings,
) -> Result<Solve> {
    let SolveRequest {
        source_revision,
        layer,
        name,
        requested_frames,
    } = request;
    quality.validate()?;
    let source_size = shot
        .views
        .first()
        .ok_or_else(|| fail("Camera solve contains no decoded frames"))?
        .source
        .full_size;
    if source_size.contains(&0) || shot.size.contains(&0) {
        return Err(fail("Camera solve source or analysis dimensions are empty"));
    }
    let source_scale = [
        source_size[0] as f64 / shot.size[0] as f64,
        source_size[1] as f64 / shot.size[1] as f64,
    ];
    if !source_scale
        .iter()
        .all(|scale| scale.is_finite() && *scale > 0.)
        || (source_scale[0] - source_scale[1]).abs() > 1e-6
    {
        return Err(fail(
            "Camera analysis resize must preserve source pixel aspect uniformly",
        ));
    }
    let source_pixel_scale = source_scale[0];
    let views = entries(value, "views")?;
    let poses = entries(value, "extrinsics")?;
    let intrinsics = entries(value, "intrinsics")?;
    let structure = entries(value, "structure")?;
    let mut pose_by_id = std::collections::BTreeMap::new();
    for entry in poses {
        let key = entry
            .get("key")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| fail("OpenMVG pose has no numeric id"))?;
        let data = payload(entry.get("value").unwrap_or(entry));
        let rotation = matrix3(
            data.get("rotation")
                .ok_or_else(|| fail("OpenMVG pose is missing rotation"))?,
        )?;
        let center = vector3(
            data.get("center")
                .ok_or_else(|| fail("OpenMVG pose is missing camera center"))?,
        )?;
        pose_by_id.insert(key, (rotation, center));
    }
    let mut intrinsics_by_id = std::collections::BTreeMap::new();
    for entry in intrinsics {
        let key = entry
            .get("key")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| fail("OpenMVG intrinsic has no numeric id"))?;
        let value = entry.get("value").unwrap_or(entry);
        let data = payload(value);
        let model = value
            .get("polymorphic_name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if model != "pinhole_radial_k3" && model != "pinhole" && model != "pinhole_radial_k1" {
            return Err(fail(format!(
                "OpenMVG camera model '{model}' is not supported by this adapter"
            )));
        }
        let focal = number(data, "focal_length")?;
        let pp = vector2(
            data.get("principal_point")
                .ok_or_else(|| fail("OpenMVG intrinsic is missing principal point"))?,
        )?;
        let distortion = if let Some(d) = data.get("disto_k3") {
            let v = number_array(d)?;
            match v.as_slice() {
                [k1, k2, k3] => [*k1, *k2, 0., 0., *k3],
                _ => {
                    return Err(fail(
                        "OpenMVG radial distortion must contain three coefficients",
                    ));
                }
            }
        } else if let Some(d) = data.get("disto_k1") {
            let v = number_array(d)?;
            match v.as_slice() {
                [k1] => [*k1, 0., 0., 0., 0.],
                _ => {
                    return Err(fail(
                        "OpenMVG radial distortion must contain one coefficient",
                    ));
                }
            }
        } else {
            [0.; 5]
        };
        let calibration = Intrinsics {
            model: "pinhole-radial3".into(),
            focal: [focal, focal],
            principal_point: pp,
            distortion,
        };
        if !calibration.focal.iter().all(|v| v.is_finite() && *v > 0.) {
            return Err(fail("OpenMVG returned invalid focal length"));
        }
        intrinsics_by_id.insert(key, calibration);
    }

    let view_meta: std::collections::BTreeMap<_, _> = shot
        .views
        .iter()
        .map(|view| (view.name.as_str(), view))
        .collect();
    let mut frame_by_view_id = std::collections::BTreeMap::new();
    for view in views {
        let data = payload(view.get("value").unwrap_or(view));
        let (Some(view_id), Some(filename)) = (
            data.get("id_view").and_then(serde_json::Value::as_u64),
            data.get("filename").and_then(serde_json::Value::as_str),
        ) else {
            continue;
        };
        if let Some(input) = view_meta.get(filename) {
            frame_by_view_id.insert(view_id, input.comp_frame);
        }
    }
    let mut solved = Vec::new();
    let mut common_intrinsic: Option<Intrinsics> = None;
    let mut inliers_by_view = std::collections::BTreeMap::new();
    let mut occupied_cells_by_view: std::collections::BTreeMap<
        u64,
        std::collections::BTreeSet<u8>,
    > = std::collections::BTreeMap::new();
    let mut residuals = Vec::new();
    let mut landmark_parallax_angles = Vec::new();
    let mut residuals_by_view: std::collections::BTreeMap<u64, Vec<f64>> =
        std::collections::BTreeMap::new();
    let mut feature_candidates = Vec::new();
    let reference_frame = shot.views.first().map_or(0, |view| view.comp_frame);
    for entry in structure {
        let data = payload(entry.get("value").unwrap_or(entry));
        let Some(point_value) = data.get("X") else {
            continue;
        };
        let point = vector3(point_value)?;
        let Some(landmark_id) = entry.get("key").and_then(serde_json::Value::as_u64) else {
            continue;
        };
        let observations = data
            .get("observations")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| fail("OpenMVG landmark observations are malformed"))?;
        let mut observed_centers = Vec::new();
        let mut feature_errors = Vec::new();
        let mut feature_regions = std::collections::BTreeSet::new();
        let mut reference_pixel = None;
        let mut observed_frame_count = std::collections::BTreeSet::new();
        let mut observed_pixels = std::collections::BTreeMap::new();
        for observation in observations {
            let view_id = observation
                .get("key")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| fail("OpenMVG observation has no view id"))?;
            let od = payload(observation.get("value").unwrap_or(observation));
            let uv = vector2(
                od.get("x")
                    .ok_or_else(|| fail("OpenMVG observation has no pixel coordinate"))?,
            )?;
            if let Some((pose_id, center, calibration)) =
                view_camera_for_id(value, view_id, &pose_by_id, &intrinsics_by_id)?
            {
                observed_centers.push(center);
                let rotation = pose_by_id.get(&pose_id).unwrap().0;
                if let Some(error) = reprojection_error(point, uv, rotation, center, calibration) {
                    // OpenMVG observations are in the (possibly downscaled)
                    // analysis raster. Artist-facing diagnostics are always
                    // reported in the decoded source raster's pixel units.
                    let error = error * source_pixel_scale;
                    residuals.push(error);
                    residuals_by_view.entry(view_id).or_default().push(error);
                    inliers_by_view
                        .entry(view_id)
                        .and_modify(|n: &mut u32| *n = n.saturating_add(1))
                        .or_insert(1);
                    if uv[0] >= 0.
                        && uv[1] >= 0.
                        && uv[0] < shot.size[0] as f64
                        && uv[1] < shot.size[1] as f64
                    {
                        let column = ((uv[0] / shot.size[0] as f64) * 3.).floor() as u8;
                        let row = ((uv[1] / shot.size[1] as f64) * 3.).floor() as u8;
                        occupied_cells_by_view
                            .entry(view_id)
                            .or_default()
                            .insert(row.min(2) * 3 + column.min(2));
                        feature_errors.push(error);
                        feature_regions.insert(row.min(2) * 3 + column.min(2));
                        if let Some(frame) = frame_by_view_id.get(&view_id) {
                            observed_frame_count.insert(*frame);
                            let source_pixel =
                                [uv[0] * source_pixel_scale, uv[1] * source_pixel_scale];
                            observed_pixels.insert(*frame, source_pixel);
                            if *frame == reference_frame {
                                reference_pixel = Some(source_pixel);
                            }
                        }
                    }
                }
            }
        }
        if let Some(&anchor_center) = observed_centers.first() {
            let anchor_ray = subtract(point, anchor_center);
            let mut maximum_angle: f64 = 0.0;
            for center in observed_centers.iter().skip(1) {
                if let Some(angle) = angle_degrees(anchor_ray, subtract(point, *center)) {
                    maximum_angle = maximum_angle.max(angle);
                }
            }
            if observed_centers.len() >= 2 && maximum_angle.is_finite() {
                landmark_parallax_angles.push(maximum_angle);
            }
        }
        if let Some(reference_pixel) = reference_pixel {
            if observed_frame_count.len() >= 3 {
                if let Ok((median_error, _, _)) = robust_errors(&feature_errors) {
                    feature_candidates.push(super::FeatureCandidate {
                        id: landmark_id,
                        position: point,
                        observed_frames: observed_frame_count.len().min(u32::MAX as usize) as u32,
                        occupied_regions: feature_regions.len().min(9) as u8,
                        median_reprojection_error: median_error,
                        reference_frame,
                        reference_pixel,
                        observations: sample_feature_observations(&observed_pixels),
                    });
                }
            }
        }
    }
    for view in views {
        let data = payload(view.get("value").unwrap_or(view));
        let filename = data
            .get("filename")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| fail("OpenMVG view has no filename"))?;
        let Some(input) = view_meta.get(filename) else {
            continue;
        };
        let pose_id = data
            .get("id_pose")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| fail("OpenMVG view has no pose id"))?;
        let intrinsic_id = data
            .get("id_intrinsic")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| fail("OpenMVG view has no intrinsic id"))?;
        let (rotation, center) = *pose_by_id
            .get(&pose_id)
            .ok_or_else(|| fail("OpenMVG reconstructed view has no camera pose"))?;
        let calibration = intrinsics_by_id
            .get(&intrinsic_id)
            .ok_or_else(|| fail("OpenMVG reconstructed view has no camera calibration"))?
            .clone();
        if let Some(previous) = &common_intrinsic {
            if previous != &calibration {
                return Err(fail("Per-frame changing intrinsics are not yet supported"));
            }
        } else {
            common_intrinsic = Some(calibration.clone());
        }
        let view_id = data
            .get("id_view")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| fail("OpenMVG view has no view id"))?;
        let inliers = inliers_by_view.get(&view_id).copied().unwrap_or(0);
        let spatial_cells = occupied_cells_by_view
            .get(&view_id)
            .map_or(0, std::collections::BTreeSet::len);
        if inliers >= quality.minimum_points_per_frame
            && (quality.minimum_spatial_cells == 0
                || spatial_cells >= quality.minimum_spatial_cells as usize)
        {
            let errors = residuals_by_view
                .get(&view_id)
                .ok_or_else(|| fail("Reconstructed camera has no valid landmark observations"))?;
            let rmse = (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt();
            solved.push(Pose {
                frame: input.comp_frame,
                source: input.source.clone(),
                center,
                rotation: super::openmvg_rotation_to_renderer_euler(rotation)?,
                inliers,
                reprojection_rmse: rmse,
            });
        }
    }
    solved.sort_by_key(|pose| pose.frame);
    let frame_coverage = solved.len() as f64 / requested_frames.max(1) as f64;
    if solved.len() < 3 || frame_coverage < quality.minimum_frame_coverage {
        return Err(fail(format!(
            "Camera solve rejected: only {:.1}% of sampled frames met the minimum of {} inlier points across {} of 9 image regions; {:.0}% coverage is required. Try a more textured shot, a different seed pair, or lower the point threshold only if the result is visually trustworthy",
            frame_coverage * 100.,
            quality.minimum_points_per_frame,
            quality.minimum_spatial_cells,
            quality.minimum_frame_coverage * 100.
        )));
    }
    let calibration =
        common_intrinsic.ok_or_else(|| fail("OpenMVG returned no usable camera calibration"))?;
    // Recompute robust diagnostics on the retained camera observations.
    // The errors are calculated from the calibrated projection, not read from
    // solver log text. Reject malformed/unsupported projection data above.
    let (median, p95, maximum) = robust_errors(&residuals)?;
    let (median_parallax, _, _) = robust_errors(&landmark_parallax_angles)?;
    let mut maximum_baseline: f64 = 0.;
    for a in 0..solved.len() {
        for b in 0..a {
            maximum_baseline = maximum_baseline.max(distance(solved[a].center, solved[b].center));
        }
    }
    let landmarks = structure.len() as u32;
    let diagnostics = Diagnostics {
        requested_frames,
        solved_frames: solved.len() as u32,
        landmarks,
        median_reprojection_error: median,
        p95_reprojection_error: p95,
        maximum_reprojection_error: maximum,
        maximum_baseline,
        median_parallax_angle_degrees: median_parallax,
        has_parallax: landmarks >= 8
            && maximum_baseline > 1e-6
            && median_parallax > super::MIN_MEDIAN_PARALLAX_DEGREES,
    };
    if !diagnostics.has_parallax {
        return Err(fail(
            "OpenMVG reconstruction is degenerate or has less than 0.1 degrees median feature parallax",
        ));
    }
    feature_candidates.sort_by(|a, b| {
        b.observed_frames
            .cmp(&a.observed_frames)
            .then_with(|| b.occupied_regions.cmp(&a.occupied_regions))
            .then_with(|| {
                a.median_reprojection_error
                    .total_cmp(&b.median_reprojection_error)
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    let solved_frames: std::collections::BTreeSet<_> =
        solved.iter().map(|pose| pose.frame).collect();
    feature_candidates.retain(|feature| solved_frames.contains(&feature.reference_frame));
    for feature in &mut feature_candidates {
        feature
            .observations
            .retain(|observation| solved_frames.contains(&observation.frame));
    }
    feature_candidates.truncate(super::MAX_FEATURE_CANDIDATES);
    let source_fingerprint = shot.fingerprint.clone();
    let composition = doc.composition().id.clone();
    Ok(Solve {
        version: VERSION,
        id: format!(
            "camera-solve-{}-{}",
            source_fingerprint
                .chars()
                .rev()
                .take(12)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>(),
            source_revision
        ),
        name: name.chars().take(128).collect(),
        backend: BACKEND.into(),
        backend_version: BACKEND_VERSION.into(),
        source_revision,
        composition,
        layer,
        source_fingerprint,
        reference_frame: solved[0].frame,
        source_size,
        analysis_size: shot.size,
        pixel_aspect: shot.views[0].source.pixel_aspect,
        scene_scale: 1.,
        intrinsics: calibration,
        diagnostics,
        poses: solved,
        features: feature_candidates,
        origin_frame: None,
        ground: None,
        camera_layer: None,
    })
}

fn sample_feature_observations(
    observed: &std::collections::BTreeMap<i64, [f64; 2]>,
) -> Vec<super::FeatureObservation> {
    let values: Vec<_> = observed.iter().collect();
    if values.len() <= super::MAX_FEATURE_OBSERVATIONS {
        return values
            .into_iter()
            .map(|(&frame, &pixel)| super::FeatureObservation { frame, pixel })
            .collect();
    }
    let last = values.len() - 1;
    let count = super::MAX_FEATURE_OBSERVATIONS;
    (0..count)
        .map(|index| {
            // Include both ends and select evenly spaced real detections.
            let source_index = index * last / (count - 1);
            let (&frame, &pixel) = values[source_index];
            super::FeatureObservation { frame, pixel }
        })
        .collect()
}

/// Composition-frame pair with the largest reconstructed camera-center
/// separation, suitable as the default pair for an optional scale reference.
pub fn widest_camera_baseline_frames(poses: &[super::Pose]) -> Option<(i64, i64)> {
    let mut widest: Option<(f64, i64, i64)> = None;
    for a in 0..poses.len() {
        for b in 0..a {
            let separation = distance(poses[a].center, poses[b].center);
            if widest.is_none_or(|(best, _, _)| separation > best) {
                widest = Some((separation, poses[b].frame, poses[a].frame));
            }
        }
    }
    widest.map(|(_, a, b)| (a, b))
}

fn entries<'a>(root: &'a serde_json::Value, key: &str) -> Result<&'a [serde_json::Value]> {
    root.get(key)
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| fail(format!("OpenMVG scene is missing {key} array")))
}
fn payload(mut value: &serde_json::Value) -> &serde_json::Value {
    for _ in 0..6 {
        if let Some(next) = value
            .get("ptr_wrapper")
            .and_then(|v| v.get("data"))
            .or_else(|| value.get("value"))
        {
            value = next;
        } else {
            break;
        }
    }
    value
}
fn number(data: &serde_json::Value, field: &str) -> Result<f64> {
    data.get(field)
        .and_then(serde_json::Value::as_f64)
        .ok_or_else(|| fail(format!("OpenMVG field {field} is not numeric")))
}
fn number_array(value: &serde_json::Value) -> Result<Vec<f64>> {
    value
        .as_array()
        .ok_or_else(|| fail("OpenMVG numeric vector expected"))?
        .iter()
        .map(|v| {
            v.as_f64()
                .ok_or_else(|| fail("OpenMVG vector contains a non-number"))
        })
        .collect()
}
fn vector2(value: &serde_json::Value) -> Result<[f64; 2]> {
    let v = number_array(value)?;
    if v.len() != 2 {
        return Err(fail("OpenMVG 2D vector has invalid length"));
    }
    Ok([v[0], v[1]])
}
fn vector3(value: &serde_json::Value) -> Result<[f64; 3]> {
    let v = number_array(value)?;
    if v.len() != 3 {
        return Err(fail("OpenMVG 3D vector has invalid length"));
    }
    Ok([v[0], v[1], v[2]])
}
fn matrix3(value: &serde_json::Value) -> Result<[[f64; 3]; 3]> {
    let rows = value
        .as_array()
        .ok_or_else(|| fail("OpenMVG rotation matrix is malformed"))?;
    if rows.len() == 3
        && rows
            .iter()
            .all(|r| r.as_array().is_some_and(|a| a.len() == 3))
    {
        return Ok([vector3(&rows[0])?, vector3(&rows[1])?, vector3(&rows[2])?]);
    }
    let flat = number_array(value)?;
    if flat.len() != 9 {
        return Err(fail("OpenMVG rotation matrix has invalid size"));
    }
    Ok([
        [flat[0], flat[1], flat[2]],
        [flat[3], flat[4], flat[5]],
        [flat[6], flat[7], flat[8]],
    ])
}
fn view_camera_for_id<'a>(
    scene: &'a serde_json::Value,
    wanted: u64,
    poses: &std::collections::BTreeMap<u64, ([[f64; 3]; 3], [f64; 3])>,
    intrinsics: &'a std::collections::BTreeMap<u64, Intrinsics>,
) -> Result<Option<(u64, [f64; 3], &'a Intrinsics)>> {
    for view in entries(scene, "views")? {
        let data = payload(view.get("value").unwrap_or(view));
        if data.get("id_view").and_then(serde_json::Value::as_u64) == Some(wanted) {
            let pid = data["id_pose"]
                .as_u64()
                .ok_or_else(|| fail("OpenMVG view is missing pose id"))?;
            let iid = data["id_intrinsic"]
                .as_u64()
                .ok_or_else(|| fail("OpenMVG view is missing intrinsic id"))?;
            let center = poses
                .get(&pid)
                .ok_or_else(|| fail("OpenMVG observation references missing pose"))?
                .1;
            return Ok(Some((
                pid,
                center,
                intrinsics
                    .get(&iid)
                    .ok_or_else(|| fail("OpenMVG observation references missing intrinsic"))?,
            )));
        }
    }
    Ok(None)
}
fn reprojection_error(
    point: [f64; 3],
    observed: [f64; 2],
    rotation: [[f64; 3]; 3],
    center: [f64; 3],
    k: &Intrinsics,
) -> Option<f64> {
    let d = [
        point[0] - center[0],
        point[1] - center[1],
        point[2] - center[2],
    ];
    let q = [
        rotation[0][0] * d[0] + rotation[0][1] * d[1] + rotation[0][2] * d[2],
        rotation[1][0] * d[0] + rotation[1][1] * d[1] + rotation[1][2] * d[2],
        rotation[2][0] * d[0] + rotation[2][1] * d[1] + rotation[2][2] * d[2],
    ];
    if q[2] <= 1e-9 {
        return None;
    }
    let x = q[0] / q[2];
    let y = q[1] / q[2];
    let r2 = x * x + y * y;
    let [k1, k2, p1, p2, k3] = k.distortion;
    let radial = 1. + k1 * r2 + k2 * r2 * r2 + k3 * r2 * r2 * r2;
    let xd = x * radial + 2. * p1 * x * y + p2 * (r2 + 2. * x * x);
    let yd = y * radial + p1 * (r2 + 2. * y * y) + 2. * p2 * x * y;
    let projected = [
        k.focal[0] * xd + k.principal_point[0],
        k.focal[1] * yd + k.principal_point[1],
    ];
    Some(((projected[0] - observed[0]).powi(2) + (projected[1] - observed[1]).powi(2)).sqrt())
}
fn robust_errors(values: &[f64]) -> Result<(f64, f64, f64)> {
    if values.is_empty() || values.iter().any(|x| !x.is_finite()) {
        return Err(fail(
            "OpenMVG reconstruction has no valid reprojection observations",
        ));
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let pick = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    Ok((pick(0.5), pick(0.95), *v.last().unwrap()))
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
fn subtract(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn angle_degrees(a: [f64; 3], b: [f64; 3]) -> Option<f64> {
    let length = |v: [f64; 3]| (v[0].powi(2) + v[1].powi(2) + v[2].powi(2)).sqrt();
    let (la, lb) = (length(a), length(b));
    if !la.is_finite() || !lb.is_finite() || la <= 1e-12 || lb <= 1e-12 {
        return None;
    }
    let cosine = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (la * lb);
    Some(cosine.clamp(-1.0, 1.0).acos().to_degrees())
}

/// Produce the canonical Camera Tracker's bounded GPU artifacts before its
/// external worker starts. OpenMVG handles listing/pair generation and scalar
/// geometry; image features and putative matching use the existing host GPU
/// pipeline. The returned manifest is versioned and binds every input and
/// generated file by identity, size, and SHA-256. The exact serialized
/// manifest digest is returned separately so the external worker can bind the
/// context to the same bytes it validates.
pub fn prepare_external_gpu_artifacts(
    tools: &Toolchain,
    shot: &ExtractedShot,
    options: &Options,
    artifact_root: &Path,
    cancel: &AtomicBool,
    progress: &AtomicI64,
) -> Result<(serde_json::Value, String)> {
    use std::io::Write as _;
    options.validate(shot)?;
    if artifact_root.exists() {
        return Err(fail("Camera GPU artifact directory already exists"));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Camera analysis cancelled"));
    }
    fs::create_dir(artifact_root).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(artifact_root, fs::Permissions::from_mode(0o700)).map_err(fail)?;
    }
    let matches_dir = artifact_root.join("matches");
    fs::create_dir(&matches_dir).map_err(fail)?;
    let log = artifact_root.join("preparation.log");
    let mut input_views = Vec::with_capacity(shot.views.len());
    let mut cumulative_input_bytes = 0u64;
    for view in &shot.views {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        let path = shot.images.join(&view.name);
        let metadata = fs::symlink_metadata(&path).map_err(fail)?;
        if !metadata.file_type().is_file()
            || metadata.len() > crate::camera_broker::MAX_INPUT_BYTES as u64
        {
            return Err(fail("Camera GPU input image is not a bounded regular file"));
        }
        cumulative_input_bytes = cumulative_input_bytes
            .checked_add(metadata.len())
            .filter(|total| *total <= MAX_WORKSPACE_BYTES)
            .ok_or_else(|| fail("Camera GPU inputs exceed the 8 GiB workspace limit"))?;
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        let bytes = fs::read(&path).map_err(fail)?;
        if bytes.len() as u64 != metadata.len() {
            return Err(fail("Camera GPU input image changed while being hashed"));
        }
        let input_hash = crate::particle_bake::sha256(&bytes);
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        input_views.push(serde_json::json!({
            "name": &view.name,
            "compositionFrame": view.comp_frame,
            "identity": &view.source,
            "input": {"path": &view.name, "size": bytes.len(), "sha256": hex_sha256(&input_hash)}
        }));
    }
    let sfm = matches_dir.join("sfm_data.json");
    let [width, height] = shot.size;
    let focal = options.focal_pixels;
    let camera = format!(
        "{focal};0;{};0;{focal};{};0;0;1",
        width as f64 / 2.,
        height as f64 / 2.
    );
    run_stage(
        &tools.init,
        &[
            "-i".into(),
            shot.images.display().to_string(),
            "-d".into(),
            tools.sensor_database.display().to_string(),
            "-o".into(),
            matches_dir.display().to_string(),
            "-k".into(),
            camera,
            "-c".into(),
            "1".into(),
            "-g".into(),
            "1".into(),
        ],
        &log,
        cancel,
    )?;
    progress.store(100, Ordering::Release);
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Camera analysis cancelled"));
    }
    let pairs = matches_dir.join("pairs.bin");
    run_stage(
        &tools.pairs,
        &[
            "-i".into(),
            sfm.display().to_string(),
            "-o".into(),
            pairs.display().to_string(),
            "-m".into(),
            "CONTIGUOUS".into(),
            "-c".into(),
            options.sequence_overlap.to_string(),
        ],
        &log,
        cancel,
    )?;
    progress.store(200, Ordering::Release);
    let regions = super::gpu_bridge::produce_gpu_camera_regions(
        &sfm,
        &shot.images,
        &matches_dir,
        MAX_POSES,
        &|| cancel.load(Ordering::Acquire),
    )?;
    progress.store(300, Ordering::Release);
    let putative = matches_dir.join("matches.putative.txt");
    let match_report = super::gpu_bridge::match_gpu_camera_auto(
        &regions,
        options.sequence_overlap,
        &putative,
        &|| cancel.load(Ordering::Acquire),
    )?;
    progress.store(400, Ordering::Release);
    let prepared_bytes = directory_bytes(artifact_root)?;
    if cumulative_input_bytes
        .checked_add(prepared_bytes)
        .is_none_or(|total| total > MAX_WORKSPACE_BYTES)
    {
        return Err(fail(
            "Camera GPU inputs and artifacts exceeded the 8 GiB workspace limit",
        ));
    }

    for (view, expected) in shot.views.iter().zip(&input_views) {
        let path = shot.images.join(&view.name);
        let metadata = fs::symlink_metadata(&path).map_err(fail)?;
        if !metadata.file_type().is_file()
            || metadata.len() > crate::camera_broker::MAX_INPUT_BYTES as u64
        {
            return Err(fail("Camera GPU input image changed during preparation"));
        }
        let bytes = fs::read(&path).map_err(fail)?;
        let input = expected
            .get("input")
            .ok_or_else(|| fail("Camera input identity record is invalid"))?;
        if input.get("size").and_then(serde_json::Value::as_u64) != Some(bytes.len() as u64)
            || input.get("sha256").and_then(serde_json::Value::as_str)
                != Some(hex_sha256(&crate::particle_bake::sha256(&bytes)).as_str())
        {
            return Err(fail(
                "Camera input image changed during GPU artifact preparation",
            ));
        }
    }
    let mut artifact_names = vec![
        "sfm_data.json".to_owned(),
        "pairs.bin".to_owned(),
        "image_describer.json".to_owned(),
        "matches.putative.txt".to_owned(),
    ];
    for view in &shot.views {
        let stem = Path::new(&view.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| fail("Camera view filename is invalid"))?;
        artifact_names.push(format!("{stem}.feat"));
        artifact_names.push(format!("{stem}.desc"));
    }
    artifact_names.sort();
    artifact_names.dedup();
    let mut artifacts = Vec::with_capacity(artifact_names.len());
    let mut cumulative_artifact_bytes = 0u64;
    for name in artifact_names {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        let path = matches_dir.join(&name);
        let metadata = fs::symlink_metadata(&path).map_err(fail)?;
        let artifact_limit = if name.ends_with(".feat") || name.ends_with(".desc") {
            160 * 1024 * 1024
        } else {
            64 * 1024 * 1024
        };
        if !metadata.file_type().is_file() || metadata.len() > artifact_limit {
            return Err(fail(
                "Camera GPU artifact is missing or not a bounded regular file",
            ));
        }
        cumulative_artifact_bytes = cumulative_artifact_bytes
            .checked_add(metadata.len())
            .filter(|total| {
                cumulative_input_bytes
                    .checked_add(*total)
                    .is_some_and(|combined| combined <= MAX_WORKSPACE_BYTES)
            })
            .ok_or_else(|| {
                fail("Camera GPU inputs and artifacts exceed the 8 GiB workspace limit")
            })?;
        let bytes = fs::read(&path).map_err(fail)?;
        if bytes.len() as u64 != metadata.len() {
            return Err(fail("Camera GPU artifact changed while being hashed"));
        }
        let artifact_hash = crate::particle_bake::sha256(&bytes);
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        artifacts.push(serde_json::json!({
            "path": format!("matches/{name}"), "size": bytes.len(),
            "sha256": hex_sha256(&artifact_hash)
        }));
    }
    let manifest = serde_json::json!({
        "schema": "camera.gpu-artifacts.v1", "sourceFingerprint": &shot.fingerprint,
        "imageSize": shot.size, "sequenceOverlap": options.sequence_overlap,
        "inputViews": input_views, "artifacts": artifacts,
        "gpuReport": {"views": match_report.view_count, "features": match_report.feature_count,
            "pairs": match_report.pair_count, "matches": match_report.match_count}
    });
    let manifest_bytes = serde_json::to_vec(&manifest).map_err(fail)?;
    if manifest_bytes.len() > 4 * 1024 * 1024 {
        return Err(fail("Camera GPU artifact manifest exceeds its size limit"));
    }
    let manifest_path = artifact_root.join("manifest.json");
    let temporary_path = artifact_root.join("manifest.json.tmp");
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .map_err(fail)?;
    file.write_all(&manifest_bytes).map_err(fail)?;
    file.sync_all().map_err(fail)?;
    drop(file);
    fs::rename(&temporary_path, &manifest_path).map_err(fail)?;
    let manifest_hash = hex_sha256(&crate::particle_bake::sha256(&manifest_bytes));
    Ok((manifest, manifest_hash))
}

fn hex_sha256(hash: &[u8; 32]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Run the documented OpenMVG sequential SfM stages without a shell. Every
/// child is cancellable, arguments are passed literally, stdout/stderr are
/// file-backed (no pipe deadlocks), and failed output is never imported.
pub fn solve(
    tools: &Toolchain,
    shot: &ExtractedShot,
    options: &Options,
    output_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicI64,
) -> Result<PipelineOutput> {
    options.validate(shot)?;
    if output_dir.exists() {
        return Err(fail(
            "Camera solve output folder already exists; choose a new location",
        ));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Camera analysis cancelled"));
    }
    fs::create_dir_all(output_dir).map_err(fail)?;
    let matches_dir = output_dir.join("matches");
    fs::create_dir(&matches_dir).map_err(fail)?;
    let reconstruction = output_dir.join("reconstruction");
    fs::create_dir(&reconstruction).map_err(fail)?;
    let log = output_dir.join("openmvg.log");
    let sfm = matches_dir.join("sfm_data.json");
    let [w, h] = shot.size;
    let focal = options.focal_pixels;
    let k = format!(
        "{focal};0;{};0;{focal};{};0;0;1",
        w as f64 / 2.,
        h as f64 / 2.
    );
    let pair_list = matches_dir.join("pairs.bin");
    let putative_matches = matches_dir.join("matches.putative.txt");
    let geometric_matches = matches_dir.join("matches.e.bin");
    // OpenMVG 2.1 exposes the sequential incremental solver as an engine in
    // openMVG_main_SfM. Pair generation and filtering are explicit stages.
    enum Stage {
        Process(PathBuf, Vec<String>),
        GpuFeatures,
        GpuMatches,
    }
    let stages = [
        Stage::Process(
            tools.init.clone(),
            vec![
                "-i".into(),
                shot.images.display().to_string(),
                "-d".into(),
                tools.sensor_database.display().to_string(),
                "-o".into(),
                matches_dir.display().to_string(),
                "-k".into(),
                k,
                "-c".into(),
                // Use OpenMVG's pinhole model. The application currently
                // cannot undistort source footage and redistort the rendered
                // scene, so fitting radial coefficients here would produce a
                // solve that the artist cannot apply.
                "1".into(),
                "-g".into(),
                "1".into(),
            ],
        ),
        Stage::GpuFeatures,
        Stage::Process(
            tools.pairs.clone(),
            vec![
                "-i".into(),
                sfm.display().to_string(),
                "-o".into(),
                pair_list.display().to_string(),
                "-m".into(),
                "CONTIGUOUS".into(),
                "-c".into(),
                options.sequence_overlap.to_string(),
            ],
        ),
        Stage::GpuMatches,
        Stage::Process(
            tools.geometric_filter.clone(),
            vec![
                "-i".into(),
                sfm.display().to_string(),
                "-m".into(),
                putative_matches.display().to_string(),
                "-o".into(),
                geometric_matches.display().to_string(),
                "-p".into(),
                pair_list.display().to_string(),
                "-g".into(),
                "e".into(),
                "-f".into(),
                "1".into(),
            ],
        ),
        Stage::Process(
            tools.incremental.clone(),
            vec![
                "-s".into(),
                "INCREMENTAL".into(),
                "-i".into(),
                sfm.display().to_string(),
                "-m".into(),
                matches_dir.display().to_string(),
                "-o".into(),
                reconstruction.display().to_string(),
                "-a".into(),
                options.seed_pair[0].clone(),
                "-b".into(),
                options.seed_pair[1].clone(),
            ],
        ),
        Stage::Process(
            tools.convert.clone(),
            vec![
                "-i".into(),
                reconstruction.join("sfm_data.bin").display().to_string(),
                "-o".into(),
                reconstruction.join("sfm_data.json").display().to_string(),
                "-V".into(),
                "-E".into(),
                "-I".into(),
                "-S".into(),
            ],
        ),
    ];
    let stage_count = stages.len() as i64;
    let mut gpu_regions = None;
    for (i, stage) in stages.iter().enumerate() {
        let stage_started = Instant::now();
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Camera analysis cancelled"));
        }
        match stage {
            Stage::Process(program, args) => run_stage(program, args, &log, cancel)?,
            Stage::GpuFeatures => {
                let regions = super::gpu_bridge::produce_gpu_camera_regions(
                    &sfm,
                    &shot.images,
                    &matches_dir,
                    super::MAX_POSES,
                    &|| cancel.load(Ordering::Acquire),
                )?;
                let timing = regions.timings;
                use std::io::Write;
                writeln!(
                    File::options()
                        .create(true)
                        .append(true)
                        .open(&log)
                        .map_err(fail)?,
                    "\n$ GPU VLFeat feature extraction elapsed_ms={} views={} first_view_ms={} later_views_ms={} decode_ms={} scale_space_ms={} localization_ms={} descriptors_ms={} serialize_ms={}",
                    stage_started.elapsed().as_millis(),
                    timing.view_count,
                    timing.first_view_us / 1_000,
                    timing.later_views_us / 1_000,
                    timing.decode_us / 1_000,
                    timing.scale_space_us / 1_000,
                    timing.localize_us / 1_000,
                    timing.describe_us / 1_000,
                    timing.serialize_us / 1_000,
                )
                .map_err(fail)?;
                gpu_regions = Some(regions);
            }
            Stage::GpuMatches => {
                let regions = gpu_regions
                    .take()
                    .ok_or_else(|| fail("GPU Camera regions were not produced"))?;
                let report = super::gpu_bridge::match_gpu_camera_auto(
                    &regions,
                    options.sequence_overlap,
                    &putative_matches,
                    &|| cancel.load(Ordering::Acquire),
                )?;
                use std::io::Write;
                writeln!(
                    File::options()
                        .create(true)
                        .append(true)
                        .open(&log)
                        .map_err(fail)?,
                    "\n$ GPU OpenMVG AUTO matching views={} features={} pairs={} matches={} elapsed_ms={}",
                    report.view_count,
                    report.feature_count,
                    report.pair_count,
                    report.match_count,
                    stage_started.elapsed().as_millis()
                )
                .map_err(fail)?;
            }
        }
        if directory_bytes(output_dir)? > MAX_WORKSPACE_BYTES {
            return Err(fail("OpenMVG analysis exceeded the 8 GiB scratch limit"));
        }
        progress.store((i as i64 + 1) * 100 / stage_count, Ordering::Release);
    }
    let scene_json = reconstruction.join("sfm_data.json");
    if !scene_json.is_file() {
        return Err(fail(
            "OpenMVG completed but did not write reconstruction/sfm_data.json",
        ));
    }
    let metadata = fs::metadata(&scene_json).map_err(fail)?;
    if metadata.len() == 0 || metadata.len() > MAX_WORKSPACE_BYTES {
        return Err(fail(
            "OpenMVG scene output is empty or exceeds the workspace limit",
        ));
    }
    Ok(PipelineOutput { scene_json, log })
}

fn directory_bytes(root: &Path) -> Result<u64> {
    let mut total = 0u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let ty = entry.file_type().map_err(fail)?;
            if ty.is_symlink() {
                continue;
            }
            if ty.is_dir() {
                pending.push(entry.path());
            } else if ty.is_file() {
                total = total.saturating_add(entry.metadata().map_err(fail)?.len());
            }
            if total > MAX_WORKSPACE_BYTES {
                return Ok(total);
            }
        }
    }
    Ok(total)
}

fn run_stage(program: &Path, args: &[String], log: &Path, cancel: &AtomicBool) -> Result<()> {
    let stage_started = Instant::now();
    let mut file = File::options()
        .create(true)
        .append(true)
        .open(log)
        .map_err(fail)?;
    use std::io::Write;
    writeln!(file, "\n$ {} {}", program.display(), args.join(" ")).map_err(fail)?;
    let stderr = file.try_clone().map_err(fail)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(fail)?;
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail("Camera analysis cancelled"));
        }
        if let Some(status) = child.try_wait().map_err(fail)? {
            if !status.success() {
                return Err(fail(format!(
                    "OpenMVG stage {} failed with {status}; see the analysis log",
                    program.file_name().unwrap_or_default().to_string_lossy()
                )));
            }
            let mut file = File::options()
                .create(true)
                .append(true)
                .open(log)
                .map_err(fail)?;
            writeln!(
                file,
                "completed {} in {} ms",
                program.file_name().unwrap_or_default().to_string_lossy(),
                stage_started.elapsed().as_millis()
            )
            .map_err(fail)?;
            return Ok(());
        }
        thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(test)]
mod forced_gpu_video_source_tests {
    use super::*;

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; forces raw fallback through the Camera caller"]
    fn camera_video_analysis_preserves_forced_fallback_identity_and_pixels() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = crate::document::Time::new(19, 12).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "camera-forced-video".into(),
            name: "Camera forced video".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        let cancel = AtomicBool::new(false);
        let (prepared, identity) = prepare_camera_analysis_frame_with_decoder(
            &item,
            requested,
            640,
            &cancel,
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .unwrap();
        assert_eq!(identity.requested, requested);
        assert_eq!(identity.fingerprint, media::fingerprint(&item).unwrap());
        assert_eq!(identity.full_size, [960, 540]);
        assert_eq!(identity.analysis_size, prepared.admission_dimensions);
        assert_eq!(identity.pts, prepared.source.actual_pts);
        assert_eq!((prepared.width, prepared.height), (640, 360));
        let legacy =
            media::legacy_ffmpeg_png_analysis_source_for_test(&path, requested, 1920).unwrap();
        let expected = crate::gpu_analysis::prepare_rgb8_bounded(
            &legacy,
            crate::gpu_analysis::AnalysisSource {
                decode_identity: "legacy-png-camera-oracle".into(),
                requested_time: requested,
                actual_pts: identity.pts,
                full_dimensions: identity.full_size,
                pixel_aspect: identity.pixel_aspect,
                orientation_degrees: 0,
                orientation_applied: true,
                decoder: "ffmpeg-png-oracle".into(),
            },
            640,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            (prepared.width, prepared.height),
            (expected.width, expected.height)
        );
        assert!(prepared
            .rgb
            .iter()
            .zip(&expected.rgb)
            .all(|(actual, expected)| actual.abs_diff(*expected) <= 1));
        let distinct = prepared
            .rgb
            .chunks_exact(3)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect::<std::collections::HashSet<_>>();
        assert!(
            distinct.len() >= 8,
            "Camera analysis returned only {} distinct colors",
            distinct.len()
        );

        let cancelled = AtomicBool::new(true);
        assert!(prepare_camera_analysis_frame_with_decoder(
            &item,
            requested,
            640,
            &cancelled,
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .is_err());
    }
}
