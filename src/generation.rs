//! Authored generation requests and retained results; inference never runs in evaluation.
use crate::{document::Document, editor, workflows as wf};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
};
type R<T> = Result<T, String>;
#[path = "generation_hdri_runtime.rs"]
pub mod hdri_runtime;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub asset: String,
    pub prompt: String,
    pub seed: u32,
    pub provider: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoSettings {
    pub frames: u32,
    pub fps: u32,
}
impl Default for VideoSettings {
    fn default() -> Self {
        Self { frames: 9, fps: 12 }
    }
}
impl VideoSettings {
    pub fn valid(&self) -> bool {
        (9..=65).contains(&self.frames)
            && (self.frames - 1).is_multiple_of(4)
            && [12, 24].contains(&self.fps)
    }
}
/// Authored image-model selection. Missing selection keeps the existing application default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageWorkflow {
    Flux2Klein,
    LegacyPackage,
    ZImageTurbo,
}
#[derive(Clone, Copy, Debug)]
pub struct ResolutionLimits {
    pub min_side: u32,
    pub max_side: u32,
    pub multiple: u32,
    pub max_pixels: u64,
    pub fixed: Option<(u32, u32)>,
    pub allowed_shapes: &'static [(u32, u32)],
}
impl ResolutionLimits {
    pub fn accepts(self, width: u32, height: u32) -> bool {
        if let Some(shape) = self.fixed {
            return (width, height) == shape;
        }
        if !self.allowed_shapes.is_empty() {
            return self.allowed_shapes.contains(&(width, height));
        }
        (self.min_side..=self.max_side).contains(&width)
            && (self.min_side..=self.max_side).contains(&height)
            && width.is_multiple_of(self.multiple)
            && height.is_multiple_of(self.multiple)
            && u64::from(width) * u64::from(height) <= self.max_pixels
    }
    pub fn description(self) -> String {
        if let Some((width, height)) = self.fixed {
            return format!("This workflow is fixed at {width} × {height} pixels.");
        }
        if !self.allowed_shapes.is_empty() {
            return "This legacy package supports only 128 × 128 and 512 × 512 pixels.".into();
        }
        format!(
            "Each side: {}–{} pixels, multiples of {}. Maximum {} pixels total.",
            self.min_side, self.max_side, self.multiple, self.max_pixels
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ImageProvider {
    pub id: ImageWorkflow,
    pub label: &'static str,
    pub blocked_reason: Option<&'static str>,
    pub resolutions: &'static [(u32, u32)],
}
pub const IMAGE_PROVIDERS: [ImageProvider; 3] = [
    ImageProvider { id: ImageWorkflow::Flux2Klein, label: "FLUX.2 Klein 4B · MLX Metal", blocked_reason: None, resolutions: &[(128, 128), (512, 512)] },
    ImageProvider { id: ImageWorkflow::LegacyPackage, label: "Legacy Image Generator package", blocked_reason: None, resolutions: &[(128, 128), (512, 512)] },
    ImageProvider { id: ImageWorkflow::ZImageTurbo, label: "Z-Image Turbo · unavailable", blocked_reason: Some("Z-Image Turbo has no accepted standalone GPU image workflow. Installing model files alone does not enable generation."), resolutions: &[] },
];
pub fn effective_image_workflow(settings: &Settings) -> R<ImageWorkflow> {
    if let Some(workflow) = settings.image_workflow {
        return Ok(workflow);
    }
    Ok(match crate::runtime_locations::selected_image_provider()? {
        crate::runtime_locations::ImageProvider::Flux2Klein => ImageWorkflow::Flux2Klein,
        crate::runtime_locations::ImageProvider::LegacySelectedPackage => {
            ImageWorkflow::LegacyPackage
        }
    })
}
pub fn image_resolution_limits(workflow: ImageWorkflow) -> ResolutionLimits {
    ResolutionLimits {
        min_side: 128,
        max_side: 1024,
        multiple: 16,
        max_pixels: 1_048_576,
        fixed: None,
        allowed_shapes: if workflow == ImageWorkflow::LegacyPackage {
            &[(128, 128), (512, 512)]
        } else {
            &[]
        },
    }
}
pub fn image_shape_ready(settings: &Settings) -> bool {
    effective_image_workflow(settings).is_ok_and(|workflow| {
        workflow != ImageWorkflow::ZImageTurbo
            && image_resolution_limits(workflow).accepts(settings.width, settings.height)
    })
}
pub fn image_workflow_ready(workflow: ImageWorkflow) -> R<()> {
    let provider = match workflow {
        ImageWorkflow::Flux2Klein => crate::runtime_locations::ImageProvider::Flux2Klein,
        ImageWorkflow::LegacyPackage => {
            crate::runtime_locations::ImageProvider::LegacySelectedPackage
        }
        ImageWorkflow::ZImageTurbo => {
            return Err(IMAGE_PROVIDERS[2].blocked_reason.unwrap().into())
        }
    };
    let resolved = crate::runtime_locations::resolve_image_provider_for(provider)?;
    if let crate::runtime_locations::ResolvedImageProvider::LegacySelectedPackage {
        package_root,
        ..
    } = resolved
    {
        if !operation_available(&package_root, "image_generate") {
            return Err("The selected legacy package has no accepted GPU image operation.".into());
        }
    }
    Ok(())
}
pub fn video_resolution_limits(workflow: VideoWorkflow) -> ResolutionLimits {
    ResolutionLimits {
        min_side: 128,
        max_side: 832,
        multiple: if workflow == VideoWorkflow::WanFast {
            32
        } else {
            16
        },
        max_pixels: 832 * 480,
        fixed: if workflow == VideoWorkflow::OneToAll13bV1 {
            Some((384, 512))
        } else {
            None
        },
        allowed_shapes: &[],
    }
}
fn bounded_video_frame_limit(workflow: VideoWorkflow, width: u32, height: u32) -> Option<u32> {
    if !video_resolution_limits(workflow).accepts(width, height) {
        return None;
    }
    let pixels = u64::from(width) * u64::from(height);
    let (small, medium) = if workflow == VideoWorkflow::WanFast {
        (416 * 256, 640 * 384)
    } else {
        (416 * 240, 640 * 368)
    };
    Some(if pixels <= small {
        65
    } else if pixels <= medium {
        49
    } else {
        33
    })
}
/// The quality presets and workload caps are mirrored by the offline worker.
pub const WAN_RESOLUTIONS: [(u32, u32); 3] = [(416, 240), (640, 368), (832, 480)];
pub fn wan_frame_limit(width: u32, height: u32) -> Option<u32> {
    bounded_video_frame_limit(VideoWorkflow::WanLegacy, width, height)
}
pub fn wan_settings_ready(settings: &Settings) -> bool {
    settings.valid()
        && settings.video.as_ref().is_some_and(|video| {
            wan_frame_limit(settings.width, settings.height)
                .is_some_and(|limit| video.frames <= limit)
        })
}
pub const FAST_WAN_RESOLUTIONS: [(u32, u32); 3] = [(416, 256), (640, 384), (832, 480)];
/// Stable serialized workflow identities, independent of the node's display name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoWorkflow {
    WanLegacy,
    WanFast,
    OneToAll13bV1,
}
#[derive(Clone, Copy, Debug)]
pub struct VideoInput {
    pub label: &'static str,
    pub port_type: &'static str,
    pub required: bool,
    pub supported: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct VideoProvider {
    pub id: VideoWorkflow,
    pub label: &'static str,
    pub inputs: &'static [VideoInput],
    pub resolutions: &'static [(u32, u32)],
    pub frame_rates: &'static [u32],
    pub min_frames: u32,
    pub frame_step: u32,
    pub experimental: bool,
    pub blocked_reason: Option<&'static str>,
    pub prompt_required: bool,
    pub output_type: &'static str,
}
const WAN_INPUTS: [VideoInput; 2] = [
    VideoInput {
        label: "Image (unsupported legacy connection)",
        port_type: "Image",
        required: false,
        supported: false,
    },
    VideoInput {
        label: "Text",
        port_type: "Text",
        required: false,
        supported: true,
    },
];
const FAST_INPUTS: [VideoInput; 2] = [
    VideoInput {
        label: "Image",
        port_type: "Image",
        required: false,
        supported: true,
    },
    VideoInput {
        label: "Text",
        port_type: "Text",
        required: false,
        supported: true,
    },
];
// Slots 0 and 1 retain their Image/Text semantics across provider changes.
const ONE_TO_ALL_INPUTS: [VideoInput; 3] = [
    VideoInput {
        label: "Character Image",
        port_type: "Image",
        required: true,
        supported: true,
    },
    VideoInput {
        label: "Text",
        port_type: "Text",
        required: false,
        supported: true,
    },
    VideoInput {
        label: "Motion Video",
        port_type: "Video",
        required: true,
        supported: true,
    },
];
pub const VIDEO_PROVIDERS: [VideoProvider; 3] = [
    VideoProvider {
        id: VideoWorkflow::WanLegacy,
        label: "WAN 2.1 VACE 1.3B",
        inputs: &WAN_INPUTS,
        resolutions: &WAN_RESOLUTIONS,
        frame_rates: &[12, 24],
        min_frames: 9,
        frame_step: 4,
        experimental: false,
        blocked_reason: None,
        prompt_required: true,
        output_type: "Video",
    },
    VideoProvider {
        id: VideoWorkflow::WanFast,
        label: "FastMetal WAN 2.2 5B",
        inputs: &FAST_INPUTS,
        resolutions: &FAST_WAN_RESOLUTIONS,
        frame_rates: &[12, 24],
        min_frames: 9,
        frame_step: 4,
        experimental: true,
        blocked_reason: None,
        prompt_required: true,
        output_type: "Video",
    },
    VideoProvider {
        id: VideoWorkflow::OneToAll13bV1,
        label: "One-to-All Animation 1.3B v1 · body motion pilot",
        inputs: &ONE_TO_ALL_INPUTS,
        resolutions: &[(384, 512)],
        frame_rates: &[24],
        min_frames: 25,
        frame_step: 1,
        experimental: true,
        blocked_reason: None,
        prompt_required: false,
        output_type: "Video",
    },
];
pub fn is_video_kind(kind: &str) -> bool {
    matches!(
        kind,
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate"
    )
}
pub fn video_provider(kind: &str, settings: &Settings) -> Option<&'static VideoProvider> {
    let id = match kind {
        "wan_video_generate" => VideoWorkflow::WanLegacy,
        "wan_fast_video_generate" => VideoWorkflow::WanFast,
        "video_generate" => settings.video_workflow.unwrap_or(VideoWorkflow::WanFast),
        _ => return None,
    };
    VIDEO_PROVIDERS.iter().find(|provider| provider.id == id)
}
/// Legacy compatibility helper. New callers must pass authored settings.
pub fn video_frame_limit(kind: &str, width: u32, height: u32) -> Option<u32> {
    video_frame_limit_for(kind, &Settings::default(), width, height)
}
pub fn video_frame_limit_for(
    kind: &str,
    settings: &Settings,
    width: u32,
    height: u32,
) -> Option<u32> {
    match video_provider(kind, settings)?.id {
        VideoWorkflow::WanFast => bounded_video_frame_limit(VideoWorkflow::WanFast, width, height),
        VideoWorkflow::WanLegacy => wan_frame_limit(width, height),
        VideoWorkflow::OneToAll13bV1 => ((width, height) == (384, 512)).then_some(25),
    }
}
pub fn video_settings_ready(kind: &str, settings: &Settings) -> bool {
    let Some(provider) = video_provider(kind, settings) else {
        return false;
    };
    provider.blocked_reason.is_none()
        && (provider.id != VideoWorkflow::OneToAll13bV1 || one_to_all_recipe_ready(settings))
        && settings.valid()
        && settings.video.as_ref().is_some_and(|video| {
            provider.frame_rates.contains(&video.fps)
                && video_frame_limit_for(kind, settings, settings.width, settings.height)
                    .is_some_and(|limit| video.frames <= limit)
        })
}
pub const ONE_TO_ALL_MAX_INPUT_SIDE: u32 = 4096;
pub const ONE_TO_ALL_MAX_INPUT_PIXELS: u64 = 8 * 1024 * 1024;
pub const ONE_TO_ALL_MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
pub const ONE_TO_ALL_MAX_VIDEO_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// A bounded inclusive window of ORIGINAL source-video frame ordinals.
/// The worker samples physical source PTS at the authored output FPS; this is
/// not an instruction to reinterpret source frames at a different speed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSettings {
    pub start_frame: u32,
    pub end_frame: u32,
    /// Original source coordinates, normalized xyxy; used for subject extraction.
    pub subject_bbox: [f64; 4],
}
impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            start_frame: 0,
            end_frame: 24,
            subject_bbox: [0., 0., 1., 1.],
        }
    }
}
pub fn normalized_subject_bbox_valid(value: &[f64; 4]) -> bool {
    value
        .iter()
        .all(|v| v.is_finite() && (0. ..=1.).contains(v))
        && value[0] < value[2]
        && value[1] < value[3]
}
impl MotionSettings {
    pub fn valid(&self) -> bool {
        self.start_frame <= self.end_frame
            && self.end_frame <= 216000
            && self.end_frame - self.start_frame < 4096
            && normalized_subject_bbox_valid(&self.subject_bbox)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferencePoseMode {
    #[default]
    Automatic,
    ManualImported,
}
impl ReferencePoseMode {
    fn is_automatic(&self) -> bool {
        *self == Self::Automatic
    }
}
pub const REFERENCE_BODY18_JOINT_NAMES: [&str; 18] = [
    "nose",
    "neck",
    "right_shoulder",
    "right_elbow",
    "right_wrist",
    "left_shoulder",
    "left_elbow",
    "left_wrist",
    "right_hip",
    "right_knee",
    "right_ankle",
    "left_hip",
    "left_knee",
    "left_ankle",
    "right_eye",
    "left_eye",
    "right_ear",
    "left_ear",
];
/// BODY18/OpenPose order. Invisible joints are explicitly absent, never inferred.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceBodyJoint {
    pub position: [f64; 2],
    pub visible: bool,
    pub confidence: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedReferencePose {
    pub reference_image_sha256: String,
    pub body: [ReferenceBodyJoint; 18],
}
impl ImportedReferencePose {
    pub fn valid(&self) -> bool {
        self.reference_image_sha256.len() == 64
            && self
                .reference_image_sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            && self.body.iter().any(|joint| joint.visible)
            && self.body.iter().all(|joint| {
                joint
                    .position
                    .iter()
                    .all(|v| v.is_finite() && (0. ..=1.).contains(v))
                    && joint.confidence.is_finite()
                    && if joint.visible {
                        joint.confidence > 0. && joint.confidence <= 1.
                    } else {
                        joint.confidence == 0. && joint.position == [0., 0.]
                    }
            })
    }
    pub fn parse_json(bytes: &[u8]) -> R<Self> {
        if bytes.is_empty() || bytes.len() > 32 * 1024 {
            return Err("Reference pose JSON must contain 1–32768 bytes".into());
        }
        let pose: Self = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid BODY18 reference pose: {e}"))?;
        if !pose.valid() {
            return Err("Reference pose requires an image SHA-256 and 18 explicit normalized joints with valid visibility/confidence".into());
        }
        Ok(pose)
    }
}
/// Request-only original media binding. No decoded still stands in for a video.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OriginalAssetInput {
    pub asset_id: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub kind: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OriginalGenerationInputs {
    pub reference: OriginalAssetInput,
    pub motion: OriginalAssetInput,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFileIdentity {
    pub bytes: u64,
    pub modified_ns: Option<u128>,
    pub device: Option<u64>,
    pub inode: Option<u64>,
}
impl OriginalAssetInput {
    /// Metadata-only admission for the pending worker thread. Full hashing,
    /// timestamp probing and immutable snapshotting belong to that worker.
    pub fn file_identity(&self) -> R<SourceFileIdentity> {
        let metadata = std::fs::symlink_metadata(&self.path).map_err(|e| e.to_string())?;
        let limit = if self.kind == "video" {
            ONE_TO_ALL_MAX_VIDEO_BYTES
        } else {
            ONE_TO_ALL_MAX_IMAGE_BYTES
        };
        if !metadata.is_file()
            || metadata.len() == 0
            || metadata.len() > limit
            || !self.path.is_absolute()
            || self.path.canonicalize().map_err(|e| e.to_string())? != self.path
        {
            return Err(
                "Original generation input must be a bounded canonical regular file".into(),
            );
        }
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|t| t.as_nanos());
        #[cfg(unix)]
        let (device, inode) = {
            use std::os::unix::fs::MetadataExt;
            (Some(metadata.dev()), Some(metadata.ino()))
        };
        #[cfg(not(unix))]
        let (device, inode) = (None, None);
        Ok(SourceFileIdentity {
            bytes: metadata.len(),
            modified_ns,
            device,
            inode,
        })
    }
}
/// Proven pilot output envelope only. Does not bypass provider qualification.
pub fn one_to_all_recipe_ready(settings: &Settings) -> bool {
    settings.valid()
        && (settings.width, settings.height) == (384, 512)
        && settings
            .video
            .as_ref()
            .is_some_and(|v| v.frames == 25 && v.fps == 24)
        && settings
            .motion
            .as_ref()
            .is_some_and(|motion| motion.valid() && motion.start_frame < motion.end_frame)
        && (settings.reference_pose_mode == ReferencePoseMode::Automatic
            || settings.reference_pose.is_some())
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Request-only GPU-rendered reference; never serialized into authored settings.
    #[serde(skip)]
    pub conditioning_png: Option<Vec<u8>>,
    #[serde(skip)]
    pub original_inputs: Option<OriginalGenerationInputs>,
    pub prompt: String,
    pub seed: u32,
    pub width: u32,
    pub height: u32,
    pub versions: Vec<Version>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_workflow: Option<VideoWorkflow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_workflow: Option<ImageWorkflow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_subject_bbox: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "ReferencePoseMode::is_automatic")]
    pub reference_pose_mode: ReferencePoseMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_pose: Option<ImportedReferencePose>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            conditioning_png: None,
            original_inputs: None,
            prompt: String::new(),
            seed: 42,
            width: 512,
            height: 512,
            versions: vec![],
            video: None,
            video_workflow: None,
            image_workflow: None,
            motion: None,
            reference_subject_bbox: None,
            reference_pose_mode: ReferencePoseMode::Automatic,
            reference_pose: None,
        }
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        self.conditioning_png
            .as_ref()
            .is_none_or(|bytes| !bytes.is_empty() && bytes.len() <= 16 * 1024 * 1024)
            && self.video.as_ref().is_none_or(VideoSettings::valid)
            && self.motion.as_ref().is_none_or(MotionSettings::valid)
            && self
                .reference_subject_bbox
                .as_ref()
                .is_none_or(normalized_subject_bbox_valid)
            && self
                .reference_pose
                .as_ref()
                .is_none_or(ImportedReferencePose::valid)
            && self.prompt.len() <= 4096
            // Authored values may be temporarily outside a model's launch envelope.
            // Keep typed dimensions in the project; backend admission reports the limit.
            && (1..=4096).contains(&self.width)
            && (1..=4096).contains(&self.height)
            && self.versions.len() <= 64
            && self.versions.iter().all(|v| {
                !v.asset.is_empty()
                    && v.prompt.len() <= 4096
                    && !v.provider.is_empty()
                    && v.provider.len() <= 256
            })
    }
}
fn selection_path() -> R<PathBuf> {
    if let Some(path) = crate::app_profile::local_test_path("generation-package.json") {
        return Ok(path);
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    };
    Ok(base
        .ok_or("User profile unavailable")?
        .join("AetherFlow/generation-package.json"))
}

const MAX_WORKER_BYTES: u64 = 256 * 1024 * 1024;
const ONE_TO_ALL_WORKER: &[u8] = include_bytes!("../tools/generation/one_to_all_worker.py");
const ONE_TO_ALL_SOURCES: [(&str, &[u8]); 6] = [
    ("one_to_all_worker.py", ONE_TO_ALL_WORKER),
    (
        "one_to_all_media.py",
        include_bytes!("../tools/generation/one_to_all_media.py"),
    ),
    (
        "one_to_all_stage.py",
        include_bytes!("../tools/generation/one_to_all_stage.py"),
    ),
    (
        "one_to_all_core.zip",
        include_bytes!("../tools/generation/one_to_all_core.zip"),
    ),
    (
        "wan_node_worker.py",
        include_bytes!("../tools/generation/wan_node_worker.py"),
    ),
    (
        "wan_quality_worker.py",
        include_bytes!("../tools/generation/wan_quality_worker.py"),
    ),
];

const FLUX_NODE_WORKER: &[u8] = include_bytes!("../tools/generation/flux_node_worker.py");
const FLUX_NODE_ADAPTERS: [(&str, &[u8]); 3] = [
    (
        "storyboard_flux.py",
        include_bytes!("../tools/generation/storyboard_flux.py"),
    ),
    (
        "lineart_pilot.py",
        include_bytes!("../tools/generation/lineart_pilot.py"),
    ),
    (
        "flux_image_output.py",
        include_bytes!("../tools/generation/flux_image_output.py"),
    ),
];
const FLUX_NODE_NETWORK_PROFILE: &str = "(version 1) (allow default) (deny network*)";

pub(crate) const QUALIFIED_FLUX_NODE_SOURCE_DIGESTS: [(&str, &str); 4] = [
    (
        "flux_node_worker.py",
        "6cbe46c147077cc41048b6fbd50a145efd78842129daa7ce35463e008151438a",
    ),
    (
        "storyboard_flux.py",
        "b473026aedd982ce81775beb270af0665567d17828117e6d330e7adce9ed9d7d",
    ),
    (
        "lineart_pilot.py",
        "9b4fbb029450c7c22e7b06884d8b5c16d6491aa31e0041c9a861037c10153079",
    ),
    (
        "flux_image_output.py",
        "f04d44e452d9f4bf13547d4fb7b4653231af17fb6febe9801aa606db37039f83",
    ),
];

pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    crate::particle_bake::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_digest(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn read_package_manifest(root: &Path) -> R<serde_json::Value> {
    use std::io::Read;
    let path = root.join("package.json");
    let path_meta =
        std::fs::symlink_metadata(&path).map_err(|_| "Choose an AetherFlow generation package")?;
    if path_meta.file_type().is_symlink() || !path_meta.is_file() || path_meta.len() > 8192 {
        return Err("Invalid package manifest".into());
    }
    let path_identity = file_identity(&path_meta)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = options
        .open(&path)
        .map_err(|_| "Could not open package manifest safely")?;
    let opened = file.metadata().map_err(|e| e.to_string())?;
    if file_identity(&opened)? != path_identity {
        return Err("Package manifest changed while opening".into());
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.by_ref()
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != opened.len() || bytes.len() > 8192 {
        return Err("Package manifest changed while reading".into());
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    if file_identity(&after)? != path_identity {
        return Err("Package manifest changed while reading".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn expected_operation_digest(manifest: &serde_json::Value, kind: &str) -> R<String> {
    let operation = manifest
        .get("operations")
        .and_then(|operations| operations.get(kind))
        .ok_or("Generation operation is not accepted by this package")?;
    if operation.get("accepted") != Some(&serde_json::Value::Bool(true))
        || operation.get("gpu_required") != Some(&serde_json::Value::Bool(true))
    {
        return Err("Generation operation is not GPU-accepted".into());
    }
    if kind == "image_generate" && !has_exact_validated_image_shapes(operation) {
        return Err("Image operation has no exact validated GPU shape contract".into());
    }
    if !valid_digest(
        manifest
            .get("adapter_source_sha256")
            .and_then(|v| v.as_str()),
    ) {
        return Err("Generation package source provenance is invalid".into());
    }
    let digest = manifest
        .get("worker_sha256")
        .and_then(|v| v.as_str())
        .ok_or("Generation package worker digest is missing")?;
    if !valid_digest(Some(digest)) {
        return Err("Generation package worker digest is invalid".into());
    }
    let backends = operation
        .get("backends")
        .and_then(|value| value.as_array())
        .ok_or("Generation operation GPU backends are missing")?;
    let required_backend = if kind == "image_generate" || cfg!(target_os = "macos") {
        "mps"
    } else {
        "cuda"
    };
    if kind == "image_generate" && !cfg!(target_os = "macos") {
        return Err("image generation requires the MPS runtime on macOS".into());
    }
    if !backends
        .iter()
        .any(|value| value.as_str() == Some(required_backend))
    {
        return Err("Generation operation has no accepted GPU backend on this platform".into());
    }
    Ok(digest.to_owned())
}

fn has_exact_validated_image_shapes(operation: &serde_json::Value) -> bool {
    let Some(shapes) = operation
        .get("validated_shapes")
        .and_then(|value| value.as_array())
    else {
        return false;
    };
    let mut parsed = Vec::with_capacity(shapes.len());
    for shape in shapes {
        let Some(object) = shape.as_object() else {
            return false;
        };
        if object.len() != 2 {
            return false;
        }
        let (Some(width), Some(height)) = (
            object.get("width").and_then(|value| value.as_u64()),
            object.get("height").and_then(|value| value.as_u64()),
        ) else {
            return false;
        };
        parsed.push((width, height));
    }
    parsed.sort_unstable();
    parsed == vec![(128_u64, 128_u64), (512_u64, 512_u64)]
}

fn image_shape_validated(manifest: &serde_json::Value, width: u32, height: u32) -> bool {
    manifest
        .get("operations")
        .and_then(|operations| operations.get("image_generate"))
        .filter(|operation| has_exact_validated_image_shapes(operation))
        .and_then(|operation| operation.get("validated_shapes"))
        .and_then(|value| value.as_array())
        .is_some_and(|shapes| {
            shapes.iter().any(|shape| {
                shape.get("width").and_then(|value| value.as_u64()) == Some(width as u64)
                    && shape.get("height").and_then(|value| value.as_u64()) == Some(height as u64)
            })
        })
}

/// Cheap capability summary for Runtime Manager. This does not hash or launch the worker.
pub fn operation_available(root: &Path, kind: &str) -> bool {
    read_package_manifest(root)
        .ok()
        .and_then(|manifest| expected_operation_digest(&manifest, kind).ok())
        .is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

fn file_identity(metadata: &std::fs::Metadata) -> R<FileIdentity> {
    if !metadata.is_file() {
        return Err("Generation worker is not a regular file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

fn verify_worker_digest(path: &Path, expected: &str) -> R<FileIdentity> {
    use std::io::Read;
    let path_before = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if path_before.file_type().is_symlink() {
        return Err("Generation worker must not be a symlink".into());
    }
    let before = file_identity(&path_before)?;
    if before.len == 0 || before.len > MAX_WORKER_BYTES {
        return Err("Generation worker size is invalid".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options
        .open(path)
        .map_err(|_| "Could not open generation worker safely")?;
    let opened = file_identity(&file.metadata().map_err(|e| e.to_string())?)?;
    if opened != before {
        return Err("Generation worker changed while opening".into());
    }
    let mut bytes = Vec::with_capacity(before.len as usize);
    (&file)
        .take(MAX_WORKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let after_handle = file_identity(&file.metadata().map_err(|e| e.to_string())?)?;
    let after_path = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if after_handle != before
        || file_identity(&after_path)? != before
        || bytes.len() as u64 != before.len
    {
        return Err("Generation worker changed while verifying".into());
    }
    if hex_digest(&bytes) != expected {
        return Err("Generation worker digest does not match package".into());
    }
    Ok(before)
}

pub(crate) fn verify_flux_node_sources(worker: &Path) -> R<()> {
    let directory = worker
        .parent()
        .ok_or("FLUX worker directory is unavailable")?;
    verify_worker_digest(worker, &hex_digest(FLUX_NODE_WORKER))?;
    for (name, bytes) in FLUX_NODE_ADAPTERS {
        verify_worker_digest(&directory.join(name), &hex_digest(bytes))?;
    }
    Ok(())
}

pub(crate) fn flux_node_sources_match_qualification() -> bool {
    if !flux_node_embedded_sources_match_qualification() {
        return false;
    }
    let Ok(worker) = flux_node_worker_location() else {
        return false;
    };
    let Some(directory) = worker.parent() else {
        return false;
    };
    let embedded =
        std::iter::once(("flux_node_worker.py", FLUX_NODE_WORKER)).chain(FLUX_NODE_ADAPTERS);
    for ((name, bytes), (qualified_name, qualified_digest)) in
        embedded.zip(QUALIFIED_FLUX_NODE_SOURCE_DIGESTS)
    {
        if name != qualified_name || hex_digest(bytes) != qualified_digest {
            return false;
        }
        let path = if name == "flux_node_worker.py" {
            worker.clone()
        } else {
            directory.join(name)
        };
        if verify_worker_digest(&path, qualified_digest).is_err() {
            return false;
        }
    }
    true
}

pub(crate) fn flux_node_embedded_sources_match_qualification() -> bool {
    std::iter::once(("flux_node_worker.py", FLUX_NODE_WORKER))
        .chain(FLUX_NODE_ADAPTERS)
        .zip(QUALIFIED_FLUX_NODE_SOURCE_DIGESTS)
        .all(|((name, bytes), (qualified_name, qualified_digest))| {
            name == qualified_name && hex_digest(bytes) == qualified_digest
        })
}

fn spawn_if_not_cancelled(
    cancelled: &AtomicBool,
    spawn: impl FnOnce() -> R<crate::language::Job>,
) -> R<crate::language::Job> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    spawn()
}

enum JobState {
    Pending(Receiver<R<crate::language::Job>>),
    Running(crate::language::Job),
}

pub struct Job {
    state: JobState,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    fn pending(
        worker: PathBuf,
        models: PathBuf,
        directory: PathBuf,
        request: serde_json::Value,
        expected_digest: String,
    ) -> Self {
        Self::pending_with_hdri_verification(worker,models,directory,request,expected_digest,None)
    }

    fn pending_with_hdri_verification(
        worker: PathBuf,
        models: PathBuf,
        directory: PathBuf,
        request: serde_json::Value,
        expected_digest: String,
        hdri_library:Option<PathBuf>,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            let result = (|| {
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                if let Some(library)=hdri_library {
                    let verified=hdri_runtime::verify_library(&library,&thread_cancelled)?;
                    if worker!=verified.join("afs-generation/afs-generation")||models!=verified.join("models"){return Err("HDRI runtime route changed before launch".into())}
                }
                let verified_identity = verify_worker_digest(&worker, &expected_digest)?;
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let current_path = std::fs::symlink_metadata(&worker).map_err(|e| e.to_string())?;
                if file_identity(&current_path)? != verified_identity {
                    return Err("Generation worker changed before launch".into());
                }
                spawn_if_not_cancelled(&thread_cancelled, || {
                    crate::language::Job::spawn(&worker, &[models, directory], &request)
                })
            })();
            // A dropped receiver causes an already-spawned Job to be dropped here,
            // which kills/reaps the child through language::Job::Drop.
            let _ = tx.send(result);
        });
        Self {
            state: JobState::Pending(rx),
            cancelled,
        }
    }

    fn pending_flux(
        python: PathBuf,
        worker: PathBuf,
        model_root: PathBuf,
        directory: PathBuf,
        request: serde_json::Value,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            let result = (|| {
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let expected_digest = hex_digest(FLUX_NODE_WORKER);
                let verified_identity = verify_worker_digest(&worker, &expected_digest)?;
                let worker_directory = worker
                    .parent()
                    .ok_or("FLUX worker directory is unavailable")?;
                let mut adapter_identities = Vec::with_capacity(FLUX_NODE_ADAPTERS.len());
                for (name, source) in FLUX_NODE_ADAPTERS {
                    let path = worker_directory.join(name);
                    let identity = verify_worker_digest(&path, &hex_digest(source))?;
                    adapter_identities.push((path, identity));
                }
                let model_canonical = model_root
                    .canonicalize()
                    .map_err(|_| "Bind an available canonical FLUX model directory")?;
                if model_canonical != model_root || !model_root.is_dir() {
                    return Err("The bound FLUX model path changed before launch".into());
                }
                let venv_root = python
                    .parent()
                    .and_then(Path::parent)
                    .ok_or("Bound MFLUX environment path is invalid")?;
                if venv_root.canonicalize().map_err(|e| e.to_string())? != venv_root
                    || !venv_root.join("pyvenv.cfg").is_file()
                    || !python.metadata().is_ok_and(|metadata| metadata.is_file())
                {
                    return Err("The bound MFLUX virtual environment is unavailable".into());
                }
                crate::runtime_locations::validate_flux_job_binding(&model_root, venv_root)?;
                if !image_resolution_limits(ImageWorkflow::Flux2Klein).accepts(
                    request["width"].as_u64().unwrap_or_default() as u32,
                    request["height"].as_u64().unwrap_or_default() as u32,
                ) {
                    return Err(
                        "FLUX dimensions must be 128–1024 pixels per side, multiples of 16, at most 1,048,576 pixels"
                            .into(),
                    );
                }
                let current_path = std::fs::symlink_metadata(&worker).map_err(|e| e.to_string())?;
                if file_identity(&current_path)? != verified_identity {
                    return Err("FLUX adapter changed before launch".into());
                }
                for (path, identity) in &adapter_identities {
                    let current_path =
                        std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
                    if file_identity(&current_path)? != *identity {
                        return Err("FLUX adapter source changed before launch".into());
                    }
                }
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let sandbox = Path::new("/usr/bin/sandbox-exec");
                if !sandbox.is_file() {
                    return Err("The required network-denied worker sandbox is unavailable".into());
                }
                // Validate a configured library in the pending worker, then
                // pass it explicitly to the pilot adapter. Never let an
                // inherited stale environment silently select another root.
                let _ = crate::runtime_locations::library_subdirectory("models")?;
                let library_root =
                    crate::runtime_locations::library_root()?.map(|path| path.into_os_string());
                let environment = [("AETHERFLOW_MODEL_LIBRARY_ROOT", library_root)];
                let arguments = [
                    PathBuf::from("-p"),
                    PathBuf::from(FLUX_NODE_NETWORK_PROFILE),
                    python,
                    PathBuf::from("-I"),
                    PathBuf::from("-B"),
                    worker,
                    PathBuf::from("--node-request"),
                    model_root,
                    directory.clone(),
                ];
                spawn_if_not_cancelled(&thread_cancelled, || {
                    crate::language::Job::spawn_with_env(
                        sandbox,
                        &arguments,
                        &request,
                        &environment,
                    )
                })
            })();
            let _ = tx.send(result);
        });
        Self {
            state: JobState::Pending(rx),
            cancelled,
        }
    }

    fn pending_one_to_all(
        worker: PathBuf,
        library: PathBuf,
        directory: PathBuf,
        settings: Settings,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            let result = (|| {
                if thread_cancelled.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                if directory.exists() || directory.is_symlink() {
                    return Err("Choose a new One-to-All scratch directory".into());
                }
                let parent = worker
                    .parent()
                    .ok_or("One-to-All worker directory missing")?;
                let mut identities = Vec::with_capacity(ONE_TO_ALL_SOURCES.len());
                for (name, bytes) in ONE_TO_ALL_SOURCES {
                    let path = parent.join(name);
                    identities.push((
                        path.clone(),
                        verify_worker_digest(&path, &hex_digest(bytes))?,
                    ));
                }
                if library.canonicalize().map_err(|e| e.to_string())? != library
                    || !library.is_dir()
                {
                    return Err("One-to-All model library must remain a canonical directory".into());
                }
                let request = one_to_all_request(&settings)?;
                for (path, identity) in &identities {
                    let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
                    if file_identity(&metadata)? != *identity {
                        return Err("One-to-All worker sources changed before launch".into());
                    }
                }
                let inputs = settings
                    .original_inputs
                    .as_ref()
                    .ok_or("Original input bindings missing")?;
                for (input, field) in [
                    (&inputs.reference, "reference"),
                    (&inputs.motion, "motion_source"),
                ] {
                    let current =
                        serde_json::to_value(input.file_identity()?).map_err(|e| e.to_string())?;
                    if current != request[field]["identity"] {
                        return Err("Original source changed before One-to-All launch".into());
                    }
                }
                let sandbox = Path::new("/usr/bin/sandbox-exec");
                if !sandbox.is_file() {
                    return Err("One-to-All network-denied worker sandbox unavailable".into());
                }
                let args = [
                    PathBuf::from("-p"),
                    PathBuf::from(FLUX_NODE_NETWORK_PROFILE),
                    PathBuf::from("/usr/bin/python3"),
                    PathBuf::from("-I"),
                    PathBuf::from("-B"),
                    worker,
                    library,
                    directory,
                ];
                spawn_if_not_cancelled(&thread_cancelled, || {
                    crate::language::Job::spawn(sandbox, &args, &request)
                })
            })();
            let _ = tx.send(result);
        });
        Self {
            state: JobState::Pending(rx),
            cancelled,
        }
    }

    pub fn from_running(job: crate::language::Job) -> Self {
        Self {
            state: JobState::Running(job),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn poll(&mut self) -> Option<serde_json::Value> {
        let pending = match &self.state {
            JobState::Pending(receiver) => Some(receiver.try_recv()),
            JobState::Running(_) => None,
        };
        if let Some(result) = pending {
            match result {
                Ok(Ok(job)) => self.state = JobState::Running(job),
                Ok(Err(error)) => return Some(serde_json::json!({"error": error})),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(serde_json::json!({"error": "Generation admission stopped"}));
                }
            }
        }
        match &mut self.state {
            JobState::Running(job) => job.poll(),
            JobState::Pending(_) => None,
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub fn package(root: &Path) -> R<(PathBuf, PathBuf)> {
    let v = read_package_manifest(root)?;
    if v["format"] != "aetherflow.generation-runtime" || v["version"] != 1 {
        return Err("Unsupported generation package".into());
    }
    let platform = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    if v["platform"] != platform {
        return Err("Generation package is for another platform".into());
    }
    let worker = root.join(if cfg!(windows) {
        "afs-generation/afs-generation.exe"
    } else {
        "afs-generation/afs-generation"
    });
    if !std::fs::metadata(&worker).is_ok_and(|metadata| metadata.is_file()) {
        return Err("Generation worker missing for this platform".into());
    }
    Ok((worker, root.join("models")))
}
pub fn location() -> R<(PathBuf, PathBuf)> {
    if let Ok(bytes) = std::fs::read(selection_path()?) {
        if bytes.len() < 8192 {
            if let Ok(path) = serde_json::from_slice::<PathBuf>(&bytes) {
                return package(&path);
            }
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe.parent().ok_or("Application path unavailable")?;
    for root in [
        parent.join("../Resources/generation"),
        parent.join("generation"),
    ] {
        if let Ok(p) = package(&root) {
            return Ok(p);
        }
    }
    if let Some(root) = std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT") {
        return package(&PathBuf::from(root).join("out/generation-package"));
    }
    Err("Select the standalone generation package in Runtime Manager".into())
}
pub fn select(root: &Path) -> R<()> {
    package(root)?;
    let dest = selection_path()?;
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = dest.with_extension("tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec(&root.canonicalize().map_err(|e| e.to_string())?).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, dest).map_err(|e| e.to_string())
}
/// Installed byte count from the bounded manifest; no model weights read on the UI thread.
pub fn model_bytes(root: &Path) -> Option<u64> {
    if std::fs::metadata(root.join("files.json")).ok()?.len() > 1_048_576 {
        return None;
    }
    let files: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(root.join("files.json")).ok()?).ok()?;
    if files.len() > 4096 {
        return None;
    }
    files.keys().try_fold(0u64, |sum, name| {
        if Path::new(name)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return None;
        }
        sum.checked_add(std::fs::metadata(root.join(name)).ok()?.len())
    })
}
/// Resolve an optional connected text source without changing the authored fallback.
pub fn workflow_prompt(doc: &Document, workflow: &str, node: &str) -> R<String> {
    let book = wf::read(doc)?;
    wf::check(&book)?;
    let w = book
        .workflows
        .iter()
        .find(|w| w.id == workflow)
        .ok_or("Workflow missing")?;
    let n = w
        .nodes
        .iter()
        .find(|n| n.id == node)
        .ok_or("Generator missing")?;
    if n.muted{return Err("Generator node is muted".into());}
    let s = n.generation.as_ref().ok_or("Not a generator")?;
    if !is_video_kind(&n.kind) {
        return Ok(s.prompt.clone());
    }
    let Some(link) = n.inputs.get(1).and_then(Option::as_ref) else {
        return Ok(s.prompt.clone());
    };
    let source = w
        .nodes
        .iter()
        .find(|n| n.id == link.node)
        .ok_or("Text source missing")?;
    if source.muted{return Err("Text conditioning source is muted".into());}
    if link.port != "Text" || !wf::source_has_port(source, "Text") {
        return Err("Connect an editable Text source to the Text input".into());
    }
    let text = crate::text::source(doc, source.item.as_deref().ok_or("Bind the Text source")?)
        .ok_or("Editable text content missing")?
        .content;
    if text.trim().is_empty() || text.len() > 4096 {
        return Err("Connected Text must contain 1–4096 bytes".into());
    }
    Ok(text)
}

/// Build the strict worker wire request in the pending admission thread only.
/// The worker hashes/snapshots original media and validates timestamp sampling.
fn one_to_all_request(settings: &Settings) -> R<serde_json::Value> {
    if !one_to_all_recipe_ready(settings) || settings.conditioning_png.is_some() {
        return Err(
            "One-to-All requires its exact bounded output recipe and original media inputs".into(),
        );
    }
    let inputs = settings
        .original_inputs
        .as_ref()
        .ok_or("Original One-to-All image/video bindings are missing")?;
    fn source(value: &OriginalAssetInput, kind: &str) -> R<serde_json::Value> {
        if value.kind != kind
            || value.asset_id.is_empty()
            || value.asset_id.len() > 128
            || value.width == 0
            || value.height == 0
            || value.width > ONE_TO_ALL_MAX_INPUT_SIDE
            || value.height > ONE_TO_ALL_MAX_INPUT_SIDE
            || u64::from(value.width) * u64::from(value.height) > ONE_TO_ALL_MAX_INPUT_PIXELS
        {
            return Err("Invalid original generation input metadata".into());
        }
        let mut result = serde_json::to_value(value).map_err(|e| e.to_string())?;
        result["identity"] =
            serde_json::to_value(value.file_identity()?).map_err(|e| e.to_string())?;
        Ok(result)
    }
    Ok(serde_json::json!({
        "protocol": 1, "operation": "one_to_all_generate",
        "prompt": settings.prompt, "seed": settings.seed,
        "width": settings.width, "height": settings.height, "video": settings.video,
        "motion": settings.motion,
        "reference_subject_bbox": settings.reference_subject_bbox.unwrap_or([0.,0.,1.,1.]),
        "reference_pose_mode": settings.reference_pose_mode,
        "reference_pose": settings.reference_pose,
        "reference": source(&inputs.reference, "image")?,
        "motion_source": source(&inputs.motion, "video")?,
    }))
}

/// Resolve raw original bindings from graph/document metadata only; no file I/O,
/// decoding, hashing or pixels are performed on the caller/UI thread.
pub fn workflow_original_inputs(
    doc: &Document,
    workflow: &str,
    node: &str,
) -> R<OriginalGenerationInputs> {
    let book = wf::read(doc)?;
    wf::check(&book)?;
    let workflow = book
        .workflows
        .iter()
        .find(|w| w.id == workflow)
        .ok_or("Workflow missing")?;
    let generator = workflow
        .nodes
        .iter()
        .find(|n| n.id == node)
        .ok_or("Generator missing")?;
    if generator.muted{return Err("Generator node is muted".into());}
    let settings = generator
        .generation
        .as_ref()
        .ok_or("Generator settings missing")?;
    if video_provider(&generator.kind, settings)
        .is_none_or(|p| p.id != VideoWorkflow::OneToAll13bV1)
    {
        return Err("Original motion inputs require One-to-All".into());
    }
    fn resolve(
        doc: &Document,
        workflow: &wf::Workflow,
        generator: &wf::Node,
        slot: usize,
        kind: &str,
    ) -> R<OriginalAssetInput> {
        let link = generator
            .inputs
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or(if slot == 0 {
                "Connect Character Image"
            } else {
                "Connect Motion Video"
            })?;
        let source = workflow
            .nodes
            .iter()
            .find(|n| n.id == link.node)
            .ok_or("Original input node missing")?;
        if source.muted{return Err("Original conditioning source is muted".into());}
        if source.kind != "object"
            || source.object_layer.is_some()
            || source.instance != wf::Instance::default()
        {
            return Err("One-to-All requires direct original image/video Objects with default transforms and no composition-layer timing; bake unsupported branches first".into());
        }
        if (slot == 2 && link.port != "Video")
            || (slot == 0 && !["Layer", "Image"].contains(&link.port.as_str()))
        {
            return Err("Original input socket type does not match".into());
        }
        let asset = doc
            .assets
            .iter()
            .find(|a| Some(&a.id) == source.item.as_ref())
            .ok_or("Bind an original project asset")?;
        if asset.kind != kind {
            return Err(format!("Choose an original {kind} asset"));
        }
        let path = PathBuf::from(
            asset
                .path
                .as_ref()
                .ok_or("Original asset has no source file")?,
        );
        if !path.is_absolute() {
            return Err("Relink the original input to an absolute source file".into());
        }
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if kind == "image" && !["png", "jpg", "jpeg"].contains(&extension.as_str()) {
            return Err("Character Image currently requires an original PNG or JPEG".into());
        }
        if asset.size.iter().any(|v| {
            !v.is_finite()
                || *v < 1.
                || *v > f64::from(ONE_TO_ALL_MAX_INPUT_SIDE)
                || v.fract() != 0.
        }) || asset.size[0] * asset.size[1] > ONE_TO_ALL_MAX_INPUT_PIXELS as f64
        {
            return Err("Original input dimensions exceed the bounded pixel envelope".into());
        }
        Ok(OriginalAssetInput {
            asset_id: asset.id.clone(),
            path,
            width: asset.size[0] as u32,
            height: asset.size[1] as u32,
            kind: asset.kind.clone(),
        })
    }
    Ok(OriginalGenerationInputs {
        reference: resolve(doc, workflow, generator, 0, "image")?,
        motion: resolve(doc, workflow, generator, 2, "video")?,
    })
}

/// Capture image/text inputs from the same immutable revision used by the job.
/// Image rendering and PNG packing stay on the GPU; the CPU only encodes PNG.
pub fn workflow_settings(doc: &Document, workflow: &str, node: &str) -> R<Settings> {
    let book = wf::read(doc)?;
    wf::check(&book)?;
    let w = book
        .workflows
        .iter()
        .find(|w| w.id == workflow)
        .ok_or("Workflow missing")?;
    let n = w
        .nodes
        .iter()
        .find(|n| n.id == node)
        .ok_or("Generator missing")?;
    if n.muted{return Err("Generator node is muted".into());}
    let mut settings = n.generation.clone().ok_or("Not a generator")?;
    settings.prompt = workflow_prompt(doc, workflow, node)?;
    if is_video_kind(&n.kind) {
        let provider = video_provider(&n.kind, &settings).ok_or("Video workflow missing")?;
        if let Some(reason) = provider.blocked_reason {
            return Err(reason.into());
        }
        for (index, input) in provider.inputs.iter().enumerate() {
            let connected = n.inputs.get(index).is_some_and(Option::is_some);
            if connected && !input.supported {
                return Err(format!(
                    "{} does not support {} conditioning",
                    provider.label, input.port_type
                ));
            }
            if !connected && input.required {
                return Err(format!("Connect {}", input.label));
            }
        }
        if provider.id == VideoWorkflow::OneToAll13bV1 {
            if !one_to_all_recipe_ready(&settings) {
                return Err("One-to-All requires 384×512, 25 frames at 24 fps, a valid source interval and explicit reference-pose mode".into());
            }
            settings.original_inputs = Some(workflow_original_inputs(doc, workflow, node)?);
            return Ok(settings);
        }
        if let Some(link) = n.inputs.first().and_then(Option::as_ref) {
            if video_provider(&n.kind, &settings).is_none_or(|p| p.id != VideoWorkflow::WanFast) {
                return Err(
                    "Image conditioning requires FastMetal WAN 2.2 5B (experimental)".into(),
                );
            }
            if !video_settings_ready(&n.kind, &settings) {
                return Err(
                    "Choose a supported WAN resolution and length before rendering its Image input"
                        .into(),
                );
            }
            let mut branch = w.clone();
            branch.width = settings.width;
            branch.height = settings.height;
            let frame = wf::evaluate_image_branch_gpu_cancelable(
                doc,
                &branch,
                &link.node,
                &link.port,
                crate::document::Time::new(0, 1).unwrap(),
                &|| false,
            )?;
            settings.conditioning_png = Some(
                crate::export::gpu_image_bytes(
                    &frame,
                    crate::export::ImageFormat::Png8,
                    None,
                    &AtomicBool::new(false),
                )
                .map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(settings)
}

pub fn start(kind: &str, settings: &Settings, directory: &Path) -> R<Job> {
    if is_video_kind(kind) {
        if let Some(reason) = video_provider(kind, settings).and_then(|p| p.blocked_reason) {
            return Err(reason.into());
        }
        if video_provider(kind, settings).is_some_and(|p| p.id == VideoWorkflow::OneToAll13bV1) {
            return start_one_to_all_node(settings, directory);
        }
        return start_wan_node(kind, settings, directory);
    }
    if settings.conditioning_png.is_some() {
        return Err("Image conditioning requires FastMetal WAN".into());
    }
    if kind == "image_generate" {
        let workflow = effective_image_workflow(settings)?;
        if !settings.valid()
            || !image_resolution_limits(workflow).accepts(settings.width, settings.height)
        {
            return Err(format!(
                "Image dimensions are unsupported by this model. {}",
                image_resolution_limits(workflow).description()
            ));
        }
        let provider = match workflow {
            ImageWorkflow::Flux2Klein => crate::runtime_locations::ImageProvider::Flux2Klein,
            ImageWorkflow::LegacyPackage => {
                crate::runtime_locations::ImageProvider::LegacySelectedPackage
            }
            ImageWorkflow::ZImageTurbo => {
                return Err(IMAGE_PROVIDERS[2].blocked_reason.unwrap().into())
            }
        };
        return match crate::runtime_locations::resolve_image_provider_for(provider)? {
            crate::runtime_locations::ResolvedImageProvider::LegacySelectedPackage {
                package_root,
                ..
            } => start_in_package(&package_root, kind, settings, directory),
            crate::runtime_locations::ResolvedImageProvider::Flux2Klein {
                model_root,
                python,
                ..
            } => start_flux_node(settings, directory, model_root, python),
        };
    }
    if kind=="hdri_generate" {
        let (root,library)=hdri_runtime::resolve()?;
        return start_in_package_checked(&root,kind,settings,directory,library);
    }
    let (worker, _) = location()?;
    let root = worker
        .parent()
        .and_then(Path::parent)
        .ok_or("Generation package root unavailable")?;
    start_in_package(root, kind, settings, directory)
}

fn start_one_to_all_node(settings: &Settings, directory: &Path) -> R<Job> {
    if !cfg!(target_os = "macos") {
        return Err("One-to-All currently requires macOS Metal".into());
    }
    if !one_to_all_recipe_ready(settings)
        || settings.original_inputs.is_none()
        || settings.conditioning_png.is_some()
    {
        return Err("Choose the bounded One-to-All recipe and connect original Character Image/Motion Video Objects".into());
    }
    let library = crate::runtime_locations::library_root()?
        .ok_or("Choose the model library folder in Runtime Manager")?;
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundled = executable
        .parent()
        .ok_or("Application path unavailable")?
        .join("../Resources/generation/one_to_all_worker.py");
    let worker = if bundled.is_file() {
        bundled
    } else {
        PathBuf::from(
            std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT")
                .ok_or("One-to-All worker is not bundled; rebuild the app")?,
        )
        .join("tools/generation/one_to_all_worker.py")
    };
    Ok(Job::pending_one_to_all(
        worker,
        library,
        directory.to_path_buf(),
        settings.clone(),
    ))
}

const WAN_NODE_WORKER: &[u8] = include_bytes!("../tools/generation/wan_node_worker.py");
const WAN_QUALITY_WORKER: &[u8] = include_bytes!("../tools/generation/wan_quality_worker.py");
fn start_wan_node(kind: &str, settings: &Settings, directory: &Path) -> R<Job> {
    if !cfg!(target_os = "macos") {
        return Err("WAN currently requires macOS Metal".into());
    }
    if !video_settings_ready(kind, settings) || settings.prompt.trim().is_empty() {
        return Err("Choose a WAN quality resolution, supported video length, 12 or 24 fps, and enter a prompt".into());
    }
    if directory.exists() || directory.is_symlink() {
        return Err("Choose a new WAN scratch directory".into());
    }
    let library = crate::runtime_locations::library_root()?
        .ok_or("Choose the model library folder in Runtime Manager")?;
    let fast = video_provider(kind, settings).is_some_and(|p| p.id == VideoWorkflow::WanFast);
    if settings.conditioning_png.is_some() && !fast {
        return Err("Image conditioning requires FastMetal WAN".into());
    }
    let worker_name = if fast {
        "wan_fastmetal_worker.py"
    } else {
        "wan_node_worker.py"
    };
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundled = executable
        .parent()
        .ok_or("Application path unavailable")?
        .join("../Resources/generation")
        .join(worker_name);
    let worker = if bundled.is_file() {
        bundled.canonicalize().map_err(|e| e.to_string())?
    } else {
        PathBuf::from(
            std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT")
                .ok_or("WAN worker is not bundled; rebuild the app")?,
        )
        .join("tools/generation")
        .join(worker_name)
    };
    if fast {
        for (name, content) in [
            (
                "wan_fastmetal_worker.py",
                include_bytes!("../tools/generation/wan_fastmetal_worker.py").as_slice(),
            ),
            (
                "wan_fastmetal_sample.py",
                include_bytes!("../tools/generation/wan_fastmetal_sample.py").as_slice(),
            ),
            (
                "wan_fastmetal_decode.py",
                include_bytes!("../tools/generation/wan_fastmetal_decode.py").as_slice(),
            ),
            (
                "wan_fastmetal_core.zip",
                include_bytes!("../tools/generation/wan_fastmetal_core.zip").as_slice(),
            ),
            (
                "wan_fastmetal_encode.py",
                include_bytes!("../tools/generation/wan_fastmetal_encode.py").as_slice(),
            ),
            ("wan_node_worker.py", WAN_NODE_WORKER),
        ] {
            verify_worker_digest(&worker.with_file_name(name), &hex_digest(content))?;
        }
    } else {
        verify_worker_digest(&worker, &hex_digest(WAN_NODE_WORKER))?;
        verify_worker_digest(
            &worker.with_file_name("wan_quality_worker.py"),
            &hex_digest(WAN_QUALITY_WORKER),
        )?;
    }
    let sandbox = Path::new("/usr/bin/sandbox-exec");
    if !sandbox.is_file() {
        return Err("WAN network-denied worker sandbox unavailable".into());
    }
    let args = [
        PathBuf::from("-p"),
        PathBuf::from(FLUX_NODE_NETWORK_PROFILE),
        PathBuf::from("/usr/bin/python3"),
        PathBuf::from("-I"),
        PathBuf::from("-B"),
        worker,
        library,
        directory.to_path_buf(),
    ];
    let mut request = serde_json::json!({"prompt": settings.prompt, "seed": settings.seed, "width": settings.width, "height": settings.height, "video": settings.video});
    let prepared = settings.conditioning_png.is_some();
    if let Some(png) = &settings.conditioning_png {
        if png.len() > 16 * 1024 * 1024 || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("Invalid bounded conditioning PNG".into());
        }
        std::fs::create_dir(directory).map_err(|e| e.to_string())?;
        if let Err(error) = std::fs::write(directory.join("starting-image.png"), png) {
            let _ = std::fs::remove_dir_all(directory);
            return Err(error.to_string());
        }
        request["image"] =
            serde_json::json!({"file":"starting-image.png", "sha256":hex_digest(png)});
    }
    let result = crate::language::Job::spawn(sandbox, &args, &request).map(Job::from_running);
    if prepared && result.is_err() {
        let _ = std::fs::remove_dir_all(directory);
    }
    result
}

pub fn runtime_provider_label() -> R<String> {
    match crate::runtime_locations::selected_image_provider()? {
        crate::runtime_locations::ImageProvider::LegacySelectedPackage => {
            let (worker, _) = location()?;
            let root = worker
                .parent()
                .and_then(Path::parent)
                .ok_or("Generation package root unavailable")?;
            if operation_available(root, "image_generate") {
                Ok("selected legacy generation package".into())
            } else {
                Ok("selected legacy package · Image Generator is not accepted; choose a qualified provider in Runtime Manager".into())
            }
        }
        crate::runtime_locations::ImageProvider::Flux2Klein => {
            Ok("FLUX.2 Klein · MLX Metal · verified before each job".into())
        }
    }
}

pub(crate) fn flux_node_worker_location() -> R<PathBuf> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let parent = executable.parent().ok_or("Application path unavailable")?;
    let bundled = parent.join("../Resources/generation/flux_node_worker.py");
    if let Ok(path) = bundled.canonicalize() {
        if path.is_file() {
            return Ok(path);
        }
    }
    if let Some(root) = std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT") {
        let source = PathBuf::from(root).join("tools/generation/flux_node_worker.py");
        if source.canonicalize().is_ok_and(|path| path == source) && source.is_file() {
            return Ok(source);
        }
    }
    Err("The verified FLUX Image Generator worker is not bundled".into())
}

fn start_flux_node(
    settings: &Settings,
    directory: &Path,
    model_root: PathBuf,
    python: PathBuf,
) -> R<Job> {
    if !settings.valid() || settings.prompt.trim().is_empty() {
        return Err("Enter a prompt and valid image dimensions".into());
    }
    if !image_resolution_limits(ImageWorkflow::Flux2Klein).accepts(settings.width, settings.height)
    {
        return Err(
            "FLUX dimensions must be 128–1024 pixels per side, multiples of 16, at most 1,048,576 pixels".into(),
        );
    }
    if directory.exists() || directory.is_symlink() {
        return Err("Choose a new generation scratch directory".into());
    }
    let worker = flux_node_worker_location()?;
    Ok(Job::pending_flux(
        python,
        worker,
        model_root,
        directory.to_path_buf(),
        serde_json::json!({"version":1,"kind":"image_generate","prompt":settings.prompt,"seed":settings.seed,"width":settings.width,"height":settings.height}),
    ))
}

/// MCP background research route. Unlike general legacy node package selection,
/// this accepts only the enrolled active model library, reverified in native
/// pending admission before launch. It accepts no caller-selected runtime path.
pub(crate) fn start_hdri_background(settings:&Settings,directory:&Path)->R<Job>{
    let library=crate::runtime_locations::library_root()?.ok_or("Choose the local HDRI model library")?;
    let root=library.join("runtime/hdri-research-20261207");
    let (selected,_)=hdri_runtime::resolve()?;
    if selected!=root{return Err("MCP HDRI requires the enrolled active local model library runtime".into())}
    start_in_package_checked(&root,"hdri_generate",settings,directory,Some(library))
}

/// Start one accepted operation from an already selected package root. Runtime
/// uses `start`; this entrypoint also lets isolated lifecycle tests exercise the
/// same manifest, worker digest, model path, cancellation, and launch checks.
pub fn start_in_package(root: &Path, kind: &str, settings: &Settings, directory: &Path) -> R<Job> {
    start_in_package_checked(root,kind,settings,directory,None)
}
fn start_in_package_checked(root: &Path,kind:&str,settings:&Settings,directory:&Path,hdri_library:Option<PathBuf>)->R<Job>{
    if !settings.valid()
        || settings.prompt.trim().is_empty()
        || !["image_generate", "hdri_generate"].contains(&kind)
    {
        return Err("Enter a prompt and valid image dimensions".into());
    }
    if kind == "hdri_generate"
        && (!(128..=1024).contains(&settings.width)
            || !(128..=1024).contains(&settings.height)
            || !settings.width.is_multiple_of(16)
            || !settings.height.is_multiple_of(16))
    {
        return Err("HDRI dimensions must be 128–1024 pixels per side, multiples of 16".into());
    }
    let (worker, models) = package(root)?;
    let manifest = read_package_manifest(root)?;
    let expected_digest = expected_operation_digest(&manifest, kind)?;
    if kind == "image_generate"
        && !image_shape_validated(&manifest, settings.width, settings.height)
    {
        return Err("This image package supports only its explicitly validated dimensions; saved settings were not changed".into());
    }
    let model = if kind == "image_generate" {
        "z-image-turbo/model_index.json"
    } else {
        "hdri/model.pt"
    };
    if !models.join(model).is_file() {
        return Err(format!(
            "Model missing: {model}. Update the installed generation package."
        ));
    }
    Ok(Job::pending_with_hdri_verification(
        worker,
        models,
        directory.to_path_buf(),
        serde_json::json!({"version":1,"kind":kind,"prompt":settings.prompt,"seed":settings.seed,"width":settings.width,"height":settings.height}),
        expected_digest,
        hdri_library,
    ))
}
/// Called only after the UI verifies the captured session/revision. One normal edit owns all changes.
pub fn accept(
    doc: &Document,
    workflow: &str,
    node: &str,
    file: &Path,
    directory: &Path,
    provider: &str,
) -> R<Document> {
    let effective_prompt = workflow_prompt(doc, workflow, node)?;
    let mut next = doc.clone();
    let mut book = wf::read(doc)?;
    let n = book
        .workflows
        .iter_mut()
        .find(|w| w.id == workflow)
        .and_then(|w| w.nodes.iter_mut().find(|n| n.id == node))
        .ok_or("Generator was removed")?;
    let s = n.generation.as_mut().ok_or("Not a generator")?;
    if s.versions.len() >= 64 {
        return Err("Generator version limit reached (64)".into());
    }
    let expected = match n.kind.as_str() {
        "image_generate" => "png",
        "hdri_generate" => "exr",
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => "mp4",
        _ => return Err("Not a generator".into()),
    };
    if file.extension().and_then(|v| v.to_str()) != Some(expected)
        || file.is_symlink()
        || provider.is_empty()
        || provider.len() > 256
    {
        return Err("Invalid generator output format or provenance".into());
    }
    let id = editor::unique_layer_id(&next);
    let mut item = crate::media::import(file, directory, id.clone()).map_err(|e| e.to_string())?;
    let expected_kind = if is_video_kind(&n.kind) {
        "video"
    } else {
        "image"
    };
    if item.kind != expected_kind {
        return Err("Generator output has the wrong media type".into());
    }
    item.name = format!("{} · version {}", n.name, s.versions.len() + 1);
    n.item = Some(id.clone());
    n.item_name = item.name.clone();
    n.item_kind = expected_kind.into();
    s.versions.push(Version {
        asset: id,
        prompt: effective_prompt,
        seed: s.seed,
        provider: provider.into(),
    });
    next.assets.push(item);
    editor::feature(&mut next, "project-items.v1");
    editor::feature(&mut next, "media-sources.v1");
    wf::store(&mut next, &book)?;
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod admission_v3_tests {
    use super::*;

    fn accepted_manifest() -> serde_json::Value {
        serde_json::json!({
            "format": "aetherflow.generation-runtime",
            "version": 1,
            "platform": if cfg!(target_os = "macos") { "darwin" } else if cfg!(windows) { "win32" } else { "linux" },
            "adapter_source_sha256": "a".repeat(64),
            "worker_sha256": "b".repeat(64),
            "operations": {
                "hdri_generate": { "accepted": true, "gpu_required": true, "backends": [if cfg!(target_os = "macos") { "mps" } else { "cuda" }] },
                "image_generate": { "accepted": false, "gpu_required": true, "backends": [] }
            }
        })
    }

    #[test]
    fn per_operation_acceptance_does_not_conflate_image_and_hdri() {
        let manifest = accepted_manifest();
        assert_eq!(
            expected_operation_digest(&manifest, "hdri_generate").unwrap(),
            "b".repeat(64)
        );
        assert!(expected_operation_digest(&manifest, "image_generate").is_err());
        assert!(expected_operation_digest(&manifest, "unknown").is_err());
        let mut malformed = manifest.clone();
        malformed["operations"]["hdri_generate"]["gpu_required"] = serde_json::json!(false);
        assert!(expected_operation_digest(&malformed, "hdri_generate").is_err());
        let mut wrong_backend = manifest;
        wrong_backend["operations"]["hdri_generate"]["backends"] = serde_json::json!(["cpu"]);
        assert!(expected_operation_digest(&wrong_backend, "hdri_generate").is_err());
        let mut missing_digest = accepted_manifest();
        missing_digest
            .as_object_mut()
            .unwrap()
            .remove("worker_sha256");
        assert!(expected_operation_digest(&missing_digest, "hdri_generate").is_err());
        let mut malformed_digest = accepted_manifest();
        malformed_digest["worker_sha256"] = serde_json::json!("B".repeat(64));
        assert!(expected_operation_digest(&malformed_digest, "hdri_generate").is_err());
    }

    #[test]
    fn image_manifest_requires_exact_shapes_and_keeps_hdri_independent() {
        let mut manifest = accepted_manifest();
        let image_shapes = serde_json::json!([
            {"width":128,"height":128},
            {"width":512,"height":512}
        ]);
        manifest["operations"]["image_generate"] = serde_json::json!({
            "accepted": true,
            "gpu_required": true,
            "backends": ["mps"],
            "validated_shapes": image_shapes
        });
        assert_eq!(
            expected_operation_digest(&manifest, "hdri_generate").unwrap(),
            "b".repeat(64)
        );
        assert_eq!(
            expected_operation_digest(&manifest, "image_generate").is_ok(),
            cfg!(target_os = "macos")
        );
        assert!(image_shape_validated(&manifest, 128, 128));
        assert!(image_shape_validated(&manifest, 512, 512));
        for unsupported in [(256, 256), (128, 512), (1024, 1024)] {
            assert!(!image_shape_validated(
                &manifest,
                unsupported.0,
                unsupported.1
            ));
        }

        let mut missing = manifest.clone();
        missing["operations"]["image_generate"]
            .as_object_mut()
            .unwrap()
            .remove("validated_shapes");
        assert!(expected_operation_digest(&missing, "image_generate").is_err());
        let mut extra = manifest.clone();
        extra["operations"]["image_generate"]["validated_shapes"][0]["width"] =
            serde_json::json!(256);
        assert!(expected_operation_digest(&extra, "image_generate").is_err());
        let mut duplicate = manifest;
        duplicate["operations"]["image_generate"]["validated_shapes"][1] =
            serde_json::json!({"width":128,"height":128});
        assert!(expected_operation_digest(&duplicate, "image_generate").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unsupported_image_shape_refuses_before_worker_launch_or_output_creation() {
        let root = std::env::temp_dir().join(format!(
            "afs-generation-shape-refusal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let worker_dir = root.join("afs-generation");
        std::fs::create_dir_all(&worker_dir).unwrap();
        let worker = worker_dir.join("afs-generation");
        let marker = root.join("worker-started");
        let worker_bytes = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
        std::fs::write(&worker, worker_bytes.as_bytes()).unwrap();
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            "linux"
        };
        let manifest = serde_json::json!({
            "format":"aetherflow.generation-runtime", "version":1, "platform":platform,
            "adapter_source_sha256":"a".repeat(64),
            "worker_sha256":hex_digest(worker_bytes.as_bytes()),
            "operations":{
                "image_generate":{"accepted":true,"gpu_required":true,"backends":["mps"],
                    "validated_shapes":[{"width":128,"height":128},{"width":512,"height":512}]}
            }
        });
        std::fs::write(
            root.join("package.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let settings = Settings {
            conditioning_png: None,
            original_inputs: None,
            prompt: "shape refusal".into(),
            seed: 1,
            width: 256,
            height: 256,
            versions: vec![],
            video: None,
            video_workflow: None,
            image_workflow: None,
            motion: None,
            reference_subject_bbox: None,
            reference_pose_mode: ReferencePoseMode::Automatic,
            reference_pose: None,
        };
        let output = root.join("output-must-not-be-created");
        let error = start_in_package(&root, "image_generate", &settings, &output)
            .err()
            .expect("unsupported image shape must be refused");
        assert!(error.contains("explicitly validated dimensions"), "{error}");
        assert!(!output.exists());
        assert!(!marker.exists(), "worker launched before shape refusal");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn worker_digest_is_bounded_regular_and_matches_open_file_bytes() {
        let root = std::env::temp_dir().join(format!(
            "afs-generation-admission-v3-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("worker");
        let bytes = b"synthetic worker bytes";
        std::fs::write(&path, bytes).unwrap();
        assert!(verify_worker_digest(&path, &hex_digest(bytes)).is_ok());
        assert!(verify_worker_digest(&path, &"0".repeat(64)).is_err());
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_WORKER_BYTES + 1)
            .unwrap();
        assert!(verify_worker_digest(&path, &hex_digest(bytes)).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = root.join("worker-link");
            symlink(&path, &link).unwrap();
            assert!(verify_worker_digest(&link, &hex_digest(bytes)).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dropping_pending_admission_kills_a_child_that_raced_with_cancel() {
        use std::{os::unix::fs::PermissionsExt, time::Duration};
        let root = std::env::temp_dir().join(format!(
            "afs-generation-pending-v3-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let worker = root.join("worker.sh");
        let started = root.join("started");
        let started_tmp = root.join("started.tmp");
        std::fs::write(
            &worker,
            format!(
                r#"#!/bin/sh
read request
/bin/sleep 30 &
child=$!
printf '%s %s\n' "$$" "$child" > '{}'
/bin/mv '{}' '{}'
wait "$child"
"#,
                started_tmp.display(),
                started_tmp.display(),
                started.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        let bytes = std::fs::read(&worker).unwrap();
        let job = Job::pending(
            worker,
            root.clone(),
            root.clone(),
            serde_json::json!({}),
            hex_digest(&bytes),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !started.exists() {
            assert!(std::time::Instant::now() < deadline, "worker did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let pids: Vec<i32> = std::fs::read_to_string(&started)
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(pids.len(), 2);
        assert_ne!(pids[0], pids[1]);
        for pid in &pids {
            assert_eq!(
                unsafe { libc::kill(*pid, 0) },
                0,
                "recorded process was not alive before drop"
            );
        }
        // Do not poll: keep the receiver unread while the worker is admitted and
        // prove that dropping the Pending wrapper disposes the queued child job.
        drop(job);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let alive = pids.iter().any(|pid| unsafe { libc::kill(*pid, 0) } == 0);
            if !alive {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pending-job drop left a worker/process-group child alive: {pids:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_between_verification_and_spawn_refuses_without_child() {
        let cancelled = AtomicBool::new(true);
        let spawned = std::sync::atomic::AtomicUsize::new(0);
        let result = spawn_if_not_cancelled(&cancelled, || {
            spawned.fetch_add(1, Ordering::SeqCst);
            Err("must not execute".into())
        });
        assert!(result.is_err());
        assert_eq!(spawned.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn authored_generation_json_contract_is_unchanged() {
        let settings = Settings::default();
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 5);
        let version = Version {
            asset: "asset".into(),
            prompt: "prompt".into(),
            seed: 7,
            provider: "provider".into(),
        };
        let version_value = serde_json::to_value(&version).unwrap();
        assert_eq!(version_value.as_object().unwrap().len(), 4);
        assert_eq!(
            serde_json::from_value::<Version>(version_value).unwrap(),
            version
        );
    }
    #[test]
    fn fast_wan_admits_native_shapes_and_preserves_original_recipes() {
        let mut settings = Settings {
            width: 832,
            height: 480,
            video: Some(VideoSettings::default()),
            ..Settings::default()
        };
        assert!(video_settings_ready("wan_fast_video_generate", &settings));
        assert!(video_settings_ready("wan_video_generate", &settings));
        settings.width = 640;
        settings.height = 368;
        let original = settings.clone();
        assert!(video_settings_ready("wan_video_generate", &settings));
        assert!(!video_settings_ready("wan_fast_video_generate", &settings));
        assert_eq!(settings, original);
        settings.height = 384;
        assert!(video_settings_ready("wan_fast_video_generate", &settings));
        // Both backends support these aligned custom dimensions; their clip caps still differ.
        assert!(video_settings_ready("wan_video_generate", &settings));
        settings.video.as_mut().unwrap().frames = 53;
        assert!(!video_settings_ready("wan_fast_video_generate", &settings));
        assert!(!video_settings_ready("image_generate", &settings));
    }
    #[test]
    fn one_to_all_wire_preserves_source_ordinals_and_explicit_reference_mode() {
        let root = std::env::temp_dir().join(format!("afs-one-to-all-wire-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let reference = root.join("reference.png");
        let motion = root.join("motion.mov");
        std::fs::write(&reference, b"codec fixture reference").unwrap();
        std::fs::write(&motion, b"codec fixture motion").unwrap();
        let mut settings = Settings {
            width: 384,
            height: 512,
            video: Some(VideoSettings {
                frames: 25,
                fps: 24,
            }),
            video_workflow: Some(VideoWorkflow::OneToAll13bV1),
            image_workflow: None,
            motion: Some(MotionSettings {
                start_frame: 127,
                end_frame: 184,
                subject_bbox: [0.1, 0.2, 0.9, 1.],
            }),
            original_inputs: Some(OriginalGenerationInputs {
                reference: OriginalAssetInput {
                    asset_id: "reference".into(),
                    path: reference.canonicalize().unwrap(),
                    width: 800,
                    height: 1200,
                    kind: "image".into(),
                },
                motion: OriginalAssetInput {
                    asset_id: "motion".into(),
                    path: motion.canonicalize().unwrap(),
                    width: 1920,
                    height: 1080,
                    kind: "video".into(),
                },
            }),
            ..Default::default()
        };
        let request = one_to_all_request(&settings).unwrap();
        assert_eq!(request["protocol"], 1);
        assert_eq!(request["operation"], "one_to_all_generate");
        assert_eq!(request["motion"]["start_frame"], 127);
        assert_eq!(request["motion"]["end_frame"], 184);
        assert_eq!(request["video"], serde_json::json!({"frames":25,"fps":24}));
        assert_eq!(request["reference"]["width"], 800);
        assert_eq!(request["reference"]["height"], 1200);
        assert_eq!(request["reference_pose_mode"], "automatic");
        assert!(request["reference_pose"].is_null());
        assert!(
            request["motion_source"]["identity"]["bytes"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(request.get("versions").is_none());
        settings.reference_pose_mode = ReferencePoseMode::ManualImported;
        assert!(
            one_to_all_request(&settings).is_err(),
            "Manual mode must never silently run automatic pose extraction"
        );
        settings.reference_pose_mode = ReferencePoseMode::Automatic;
        settings.conditioning_png = Some(vec![1, 2, 3]);
        assert!(
            one_to_all_request(&settings).is_err(),
            "A rendered still cannot replace original motion media"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
