//! Durable camera-solve results and the undoable boundary that turns one into
//! an animated render camera. Analysis backends must produce immutable,
//! revision-tagged results before they can enter the document.
use crate::{
    document::{Document, Key, ObjectTransform, Time, Track},
    error, media, Result,
};
use serde::{Deserialize, Serialize};

pub const EXT: &str = "org.aetherflow.camera-solves";
pub const VERSION: u32 = 1;
pub const BACKEND: &str = "openmvg-sequential";
pub const BACKEND_VERSION: &str = "2.1";
/// Bound per-solve poses while allowing a full ~84-second shot at 15 fps.
pub const MAX_POSES: usize = 1536;
/// Persist a useful but bounded set of reconstructed feature candidates for
/// artist review. The complete point cloud remains disposable solver output.
pub const MAX_FEATURE_CANDIDATES: usize = 256;
/// Keep temporal feature review useful across a long clip without copying the
/// backend's entire point cloud into every project. Observations are sampled
/// deterministically from each candidate's actual measured frames.
pub const MAX_FEATURE_OBSERVATIONS: usize = 128;
/// Below this median triangulation angle, an apparently moving solution is
/// too close to pure rotation/low-parallax geometry to trust for attachment.
pub const MIN_MEDIAN_PARALLAX_DEGREES: f64 = 0.1;

/// One solved pose mapped back through the media decoder's actual frame PTS.
/// `frame` is the composition-frame key location; `source` retains the exact
/// decoded frame identity used as the solver input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub frame: i64,
    pub source: media::FrameIdentity,
    /// Camera center in AetherFlow scene coordinates, in the solver's
    /// documented arbitrary scale unless the artist later sets a reference.
    pub center: [f64; 3],
    /// Camera Euler XYZ degrees using the renderer's camera convention.
    pub rotation: [f64; 3],
    pub inliers: u32,
    pub reprojection_rmse: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intrinsics {
    pub model: String,
    /// Pixel focal lengths and principal point at `analysis_size`.
    pub focal: [f64; 2],
    pub principal_point: [f64; 2],
    /// Brown-Conrady radial/tangential coefficients. The current compositor
    /// does not redistort its output, so a nonzero lens model remains recorded
    /// as a limitation until the undistort/redistort pass is wired in.
    pub distortion: [f64; 5],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostics {
    pub requested_frames: u32,
    pub solved_frames: u32,
    pub landmarks: u32,
    pub median_reprojection_error: f64,
    pub p95_reprojection_error: f64,
    pub maximum_reprojection_error: f64,
    pub maximum_baseline: f64,
    /// Median largest ray angle per triangulated feature across its observed
    /// cameras. Zero is accepted when reading older v1 results.
    #[serde(default)]
    pub median_parallax_angle_degrees: f64,
    /// True means the solver observed parallax and triangulated a usable
    /// structure. It is false for pure-rotation/degenerate shots.
    pub has_parallax: bool,
}

/// A reconstructed landmark summarized for review. `position` is in the
/// OpenMVG solve's arbitrary world coordinate system; `reference_pixel` is in
/// full-resolution source pixels and is an observed measurement, not a
/// renderer-space overlay coordinate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureCandidate {
    pub id: u64,
    pub position: [f64; 3],
    pub observed_frames: u32,
    pub occupied_regions: u8,
    pub median_reprojection_error: f64,
    pub reference_frame: i64,
    pub reference_pixel: [f64; 2],
    /// Sampled source-pixel measurements from frames where the solver actually
    /// observed this landmark. Empty for older v1 project files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<FeatureObservation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureObservation {
    pub frame: i64,
    pub pixel: [f64; 2],
}

/// Approved analysis output. Point tracks and working images remain backend
/// scratch data; the pose curve, frame PTS and diagnostics are project-owned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solve {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub backend: String,
    pub backend_version: String,
    pub source_revision: u64,
    pub composition: String,
    pub layer: String,
    pub source_fingerprint: String,
    pub reference_frame: i64,
    pub source_size: [u32; 2],
    pub analysis_size: [u32; 2],
    pub pixel_aspect: f64,
    /// Scene units per solver unit. Monocular scale is arbitrary by default.
    pub scene_scale: f64,
    pub intrinsics: Intrinsics,
    pub diagnostics: Diagnostics,
    pub poses: Vec<Pose>,
    /// Top supported landmarks only. Full OpenMVG point clouds are scratch
    /// data and are deliberately not copied into the project document.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<FeatureCandidate>,
    /// Optional composition frame whose camera center becomes the world
    /// origin on apply. This does not level a ground plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_frame: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<GroundPlane>,
    /// The camera created by the user's Apply action, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_layer: Option<String>,
}

/// Origin in OpenMVG coordinates and an orthonormal basis in renderer coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundPlane {
    origin: [f64; 3],
    basis: [[f64; 3]; 3],
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("CAMERA_SOLVE_ERROR", EXT, &message.to_string())
}

pub mod gpu_bridge;
pub mod openmvg;

pub fn read(doc: &Document) -> Vec<Solve> {
    doc.extensions
        .get(EXT)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// Persist a completed analysis for review without creating a camera. The
/// document owns the approved solve so it survives save/reopen and can be
/// undone like the rest of the project state.
pub fn retain(doc: &Document, solve: &Solve) -> Result<Document> {
    validate_solve_for_document(doc, solve)?;
    let mut next = doc.clone();
    let mut solves = read(&next);
    if let Some(existing) = solves.iter_mut().find(|entry| entry.id == solve.id) {
        *existing = solve.clone();
    } else {
        if solves.len() >= 16 {
            return Err(fail("At most 16 retained camera solves are allowed"));
        }
        solves.push(solve.clone());
    }
    next.extensions.insert(
        EXT.into(),
        serde_json::to_value(solves).map_err(|error| fail(error.to_string()))?,
    );
    crate::editor::feature(&mut next, "camera-solving.v1");
    next.validate()?;
    Ok(next)
}

/// Return a solve calibrated from a measured camera travel between two
/// reconstructed composition frames. This resolves monocular scale only; it
/// does not establish a ground plane or a real-world coordinate orientation.
pub fn with_camera_travel_reference(
    solve: &Solve,
    frame_a: i64,
    frame_b: i64,
    known_distance_scene_units: f64,
) -> Result<Solve> {
    if frame_a == frame_b
        || !known_distance_scene_units.is_finite()
        || known_distance_scene_units <= 0.
    {
        return Err(fail(
            "Scale reference needs two distinct solved frames and a positive measured distance",
        ));
    }
    let a = solve
        .poses
        .iter()
        .find(|pose| pose.frame == frame_a)
        .ok_or_else(|| fail("First scale-reference frame was not reconstructed"))?;
    let b = solve
        .poses
        .iter()
        .find(|pose| pose.frame == frame_b)
        .ok_or_else(|| fail("Second scale-reference frame was not reconstructed"))?;
    let solver_distance = pose_distance(a.center, b.center);
    if !solver_distance.is_finite() || solver_distance <= 1e-8 {
        return Err(fail("Scale-reference camera travel is degenerate"));
    }
    let scale = known_distance_scene_units / solver_distance;
    if !(1e-6..=1e6).contains(&scale) {
        return Err(fail("Scale reference is outside the supported scale range"));
    }
    let mut calibrated = solve.clone();
    calibrated.scene_scale = scale;
    Ok(calibrated)
}

/// Return a solve whose selected reconstructed camera center becomes the
/// world origin on apply. Camera orientation is unchanged.
pub fn with_origin_frame(solve: &Solve, frame: i64) -> Result<Solve> {
    if !solve.poses.iter().any(|pose| pose.frame == frame) {
        return Err(fail("World-origin frame was not reconstructed"));
    }
    let mut aligned = solve.clone();
    aligned.origin_frame = Some(frame);
    aligned.ground = None;
    Ok(aligned)
}

fn pose_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub fn validate(doc: &Document) -> Result<()> {
    let Some(value) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let solves: Vec<Solve> =
        serde_json::from_value(value.clone()).map_err(|e| fail(e.to_string()))?;
    if solves.len() > 16 {
        return Err(fail("At most 16 retained camera solves are allowed"));
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut pose_total = 0usize;
    for solve in solves {
        if solve.version != VERSION
            || solve.backend != BACKEND
            || solve.backend_version != BACKEND_VERSION
            || solve.id.is_empty()
            || solve.id.len() > 128
            || !ids.insert(solve.id.clone())
            || solve.name.len() > 128
            || solve.source_revision > crate::document::MAX_INTEGER as u64
            || solve.reference_frame < 0
            || solve.source_size.contains(&0)
            || solve.analysis_size.contains(&0)
            || solve.source_size.iter().any(|d| *d > 16384)
            || solve.analysis_size.iter().any(|d| *d > 1920)
            || !solve.pixel_aspect.is_finite()
            || (solve.pixel_aspect - 1.).abs() > 1e-6
            || !solve.scene_scale.is_finite()
            || !(1e-6..=1e6).contains(&solve.scene_scale)
            || solve.intrinsics.model != "pinhole-radial3"
            || !solve
                .intrinsics
                .focal
                .iter()
                .chain(&solve.intrinsics.principal_point)
                .chain(&solve.intrinsics.distortion)
                .all(|v| v.is_finite())
            || solve
                .intrinsics
                .focal
                .iter()
                .any(|v| !(1.0..=100_000.).contains(v))
            || solve
                .intrinsics
                .principal_point
                .iter()
                .any(|v| v.abs() > 32768.)
            || solve.intrinsics.distortion.iter().any(|v| v.abs() > 10.)
            || solve.diagnostics.requested_frames < 3
            || solve.diagnostics.solved_frames < 3
            || solve.diagnostics.solved_frames as usize != solve.poses.len()
            || solve.diagnostics.solved_frames > solve.diagnostics.requested_frames
            || solve.diagnostics.landmarks < 8
            || !solve.diagnostics.has_parallax
            || !solve.diagnostics.median_reprojection_error.is_finite()
            || !solve.diagnostics.p95_reprojection_error.is_finite()
            || !solve.diagnostics.maximum_reprojection_error.is_finite()
            || !solve.diagnostics.maximum_baseline.is_finite()
            || !solve.diagnostics.median_parallax_angle_degrees.is_finite()
            || solve.diagnostics.median_reprojection_error < 0.
            || solve.diagnostics.p95_reprojection_error
                < solve.diagnostics.median_reprojection_error
            || solve.diagnostics.maximum_reprojection_error
                < solve.diagnostics.p95_reprojection_error
            || solve.diagnostics.maximum_baseline <= 1e-8
            || !(0.0..=180.0).contains(&solve.diagnostics.median_parallax_angle_degrees)
            || solve.poses.len() < 3
            || solve.poses.len() > MAX_POSES
            || solve.features.len() > MAX_FEATURE_CANDIDATES
            || solve.features.iter().any(|feature| {
                feature.observed_frames < 3
                    || feature.occupied_regions == 0
                    || feature.occupied_regions > 9
                    || !feature
                        .position
                        .iter()
                        .all(|v| v.is_finite() && v.abs() < 1e9)
                    || !feature.median_reprojection_error.is_finite()
                    || feature.median_reprojection_error < 0.
                    || !feature.reference_pixel.iter().all(|v| v.is_finite())
                    || feature.reference_pixel[0] < 0.
                    || feature.reference_pixel[1] < 0.
                    || feature.reference_pixel[0] > solve.source_size[0] as f64
                    || feature.reference_pixel[1] > solve.source_size[1] as f64
                    || !solve
                        .poses
                        .iter()
                        .any(|pose| pose.frame == feature.reference_frame)
                    || feature.observations.len() > MAX_FEATURE_OBSERVATIONS
                    || feature.observations.iter().any(|observation| {
                        observation.frame < 0
                            || !solve
                                .poses
                                .iter()
                                .any(|pose| pose.frame == observation.frame)
                            || !observation.pixel.iter().all(|v| v.is_finite())
                            || observation.pixel[0] < 0.
                            || observation.pixel[1] < 0.
                            || observation.pixel[0] > solve.source_size[0] as f64
                            || observation.pixel[1] > solve.source_size[1] as f64
                    })
                    || feature
                        .observations
                        .windows(2)
                        .any(|pair| pair[0].frame >= pair[1].frame)
            })
            || solve.ground.as_ref().is_some_and(|ground| {
                solve.origin_frame.is_some()
                    || ground
                        .origin
                        .iter()
                        .any(|v| !v.is_finite() || v.abs() >= 1e9)
                    || ground.basis.iter().flatten().any(|v| !v.is_finite())
                    || (0..3).any(|i| {
                        (0..3).any(|j| {
                            (dot(ground.basis[i], ground.basis[j]) - f64::from(i == j)).abs() > 1e-7
                        })
                    })
                    || dot(cross(ground.basis[0], ground.basis[1]), ground.basis[2]) < 0.9999999
            })
            || solve
                .origin_frame
                .is_some_and(|frame| !solve.poses.iter().any(|pose| pose.frame == frame))
        {
            return Err(fail(
                "Invalid solve metadata or degenerate shot diagnostics",
            ));
        }
        let mut last_frame = -1;
        let mut last_pts: Option<Time> = None;
        for pose in &solve.poses {
            pose_total += 1;
            if pose.frame <= last_frame
                || pose.frame < 0
                || pose.source.full_size != solve.source_size
                || pose.source.analysis_size != solve.analysis_size
                || pose.source.fingerprint != solve.source_fingerprint
                || pose.source.pixel_aspect != 1.
                || pose.source.pts.validated().is_err()
                || pose.source.requested.validated().is_err()
                || !pose
                    .center
                    .iter()
                    .chain(&pose.rotation)
                    .all(|v| v.is_finite() && v.abs() < 1e7)
                || pose.inliers < 8
                || !pose.reprojection_rmse.is_finite()
                || pose.reprojection_rmse < 0.
                || last_pts.is_some_and(|p| pose.source.pts.compare(p).is_lt())
            {
                return Err(fail("Invalid camera pose or media-time mapping"));
            }
            last_frame = pose.frame;
            last_pts = Some(pose.source.pts);
        }
        if pose_total > 4096 {
            return Err(fail("Camera solve pose limit exceeded"));
        }
    }
    Ok(())
}

/// Convert a validated solve into a new 3D camera with linear XYZ keyframes.
/// Existing cameras and their animation are preserved; the caller commits the
/// returned document through the normal revision-checked Session command.
pub fn apply(doc: &Document, solve: &Solve) -> Result<(Document, String)> {
    validate_solve_for_document(doc, solve)?;
    if solve.intrinsics.distortion.iter().any(|v| v.abs() > 1e-8) {
        return Err(fail(
            "This renderer cannot yet redistort footage; apply is limited to distortion-free camera solves",
        ));
    }

    let (mut next, id) = crate::scene3d::create_camera(doc)?;
    let rotations = unwrap_rotations(solve)?;
    let c = next.composition_mut();
    let composition_size = [c.width as f64, c.height as f64];
    let projection_offset = [
        (solve.intrinsics.principal_point[0] - solve.analysis_size[0] as f64 * 0.5)
            * composition_size[0]
            / solve.analysis_size[0] as f64,
        (solve.intrinsics.principal_point[1] - solve.analysis_size[1] as f64 * 0.5)
            * composition_size[1]
            / solve.analysis_size[1] as f64,
    ];
    let camera = c
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| fail("Created camera disappeared"))?;
    let first = &solve.poses[0];
    camera.name = format!("{} Camera Solve", solve.name);
    camera.object_transform = Some(ObjectTransform {
        position: world_point(solve, first.center),
        rotation: rotations[0],
        scale: [1.; 3],
        ..Default::default()
    });
    camera.camera.as_mut().unwrap().zoom =
        solve.intrinsics.focal[0] * c.width as f64 / solve.analysis_size[0] as f64;
    camera.camera.as_mut().unwrap().projection_offset = projection_offset;
    camera.visible = true;
    camera.tracks.clear();
    let fps = c.fps;
    for (property, component) in [
        ("objectPositionX", 0),
        ("objectPositionY", 1),
        ("objectPositionZ", 2),
        ("objectRotationX", 3),
        ("objectRotationY", 4),
        ("objectRotationZ", 5),
    ] {
        let keys = solve
            .poses
            .iter()
            .enumerate()
            .map(|(sample_index, pose)| {
                let time = Time::wide(pose.frame as i128 * fps.den as i128, fps.num as i128)?;
                let value = if component < 3 {
                    world_point(solve, pose.center)[component]
                } else {
                    rotations[sample_index][component - 3]
                };
                Ok(Key {
                    tangents: None,
                    time,
                    value: serde_json::Value::from(value),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        camera.tracks.push(Track {
            property: property.into(),
            interpolation: "linear".into(),
            keys,
        });
    }
    crate::editor::feature(&mut next, "animated-3d.v1");
    crate::scene3d::activate_camera(&next, Some(&id)).map(|mut d| {
        let mut solves = read(&d);
        let mut stored = solve.clone();
        stored.camera_layer = Some(id.clone());
        if let Some(existing) = solves.iter_mut().find(|s| s.id == stored.id) {
            *existing = stored;
        } else {
            solves.push(stored);
        }
        let serialized = serde_json::to_value(solves).map_err(fail)?;
        d.extensions.insert(EXT.into(), serialized);
        crate::editor::feature(&mut d, "camera-solving.v1");
        crate::editor::feature(&mut d, "animated-3d.v1");
        d.validate()?;
        Ok((d, id))
    })?
}

/// Create a small, renderable 3D sphere at a reviewed reconstructed feature.
/// This is a practical attachment check: the marker is stationary in solve
/// world space while the generated camera animates. It requires the solve's
/// camera to have already been applied and keeps the footage/source untouched.
pub fn create_feature_marker(
    doc: &Document,
    solve: &Solve,
    feature_id: u64,
) -> Result<(Document, String)> {
    validate_solve_for_document(doc, solve)?;
    let camera_id = solve
        .camera_layer
        .as_deref()
        .ok_or_else(|| fail("Apply the reviewed camera before creating a feature marker"))?;
    if !doc
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == camera_id && layer.camera.is_some())
    {
        return Err(fail("The camera from this solve is missing"));
    }
    let feature = solve
        .features
        .iter()
        .find(|feature| feature.id == feature_id)
        .ok_or_else(|| fail("Select a retained reconstructed feature"))?;
    let position = world_point(solve, feature.position);

    let (mut next, layer_id) = crate::primitives::add(doc, "sphere")?;
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .ok_or_else(|| fail("Created feature marker disappeared"))?;
    layer.name = format!("Track Anchor #{}", feature.id);
    layer.size = [64., 64.];
    layer.spatial_coordinates = true;
    layer.spatial_anchor = [0.; 2];
    let transform = layer
        .object_transform
        .as_mut()
        .ok_or_else(|| fail("Feature marker has no 3D transform"))?;
    transform.position = position;
    transform.rotation = [0.; 3];
    transform.scale = [1.; 3];
    layer.scene_3d = true;
    crate::editor::feature(&mut next, "spatial-coordinates.v1");
    crate::editor::feature(&mut next, "scene-3d.v1");
    crate::editor::feature(&mut next, "object-transform-3d.v1");
    next.validate()?;
    Ok((next, layer_id))
}

/// Attachment layers created from reconstructed footage points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Null,
    Solid,
    Text,
    ShadowCatcher,
}

/// Create a static 3D attachment and, on the first placement, its animated
/// camera. The caller can commit both with a single undoable document edit.
pub fn create_attachment(
    doc: &Document,
    solve: &Solve,
    frame: i64,
    ids: &[u64],
    kind: AttachmentKind,
) -> Result<(Document, String)> {
    create_attachment_with_text(doc, solve, frame, ids, kind, None)
}

pub fn create_attachment_with_text(
    doc: &Document,
    solve: &Solve,
    frame: i64,
    ids: &[u64],
    kind: AttachmentKind,
    text_source: Option<&str>,
) -> Result<(Document, String)> {
    validate_solve_for_document(doc, solve)?;
    let plane = kind != AttachmentKind::Null;
    if ids.is_empty() || ids.len() > 3 || (plane && ids.len() != 3) {
        return Err(fail(
            "Select one to three points for a null, or three points for a surface",
        ));
    }
    let (pose, points) = selected_points(solve, frame, ids)?;
    let points: Vec<_> = points
        .into_iter()
        .map(|point| world_point(solve, point))
        .collect();
    let center = centroid(&points);
    let (rotation, size) = if plane {
        tracked_plane(&points, center, world_point(solve, pose.center))?
    } else {
        ([0.; 3], [100.; 2])
    };
    let next = if solve.camera_layer.as_deref().is_some_and(|id| {
        doc.composition()
            .layers
            .iter()
            .any(|layer| layer.id == id && layer.camera.is_some())
    }) {
        doc.clone()
    } else {
        apply(doc, solve)?.0
    };
    let name = match kind {
        AttachmentKind::Null => "Tracked Null",
        AttachmentKind::Solid => "Tracked Solid",
        AttachmentKind::Text => "Tracked Text",
        AttachmentKind::ShadowCatcher => "Tracked Shadow Catcher",
    };
    let (id, crate::session::Command::ReplaceDocument { document: mut next }) = (match kind {
        AttachmentKind::Null => crate::editor::new_null(&next)?,
        AttachmentKind::Text => {
            let source = text_source
                .filter(|id| crate::text::source(&next, id).is_some())
                .ok_or_else(|| fail("Supply an editable project text source"))?;
            crate::editor::instance(&next, source)?
        }
        AttachmentKind::Solid | AttachmentKind::ShadowCatcher => {
            let mut next = next;
            let source = crate::editor::unique_layer_id(&next);
            next.assets.push(crate::document::ProjectItem {
                id: source.clone(),
                name: name.into(),
                kind: "solid".into(),
                size,
                color_linear: [0.13, 0.64, 0.72, 1.],
                primitive: None,
                path_geometry: None,
                shape: None,
                path: None,
                duration: None,
            });
            crate::editor::instance(&next, &source)?
        }
    }) else {
        unreachable!("The editor instancing commands replace the document")
    };
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == id)
        .ok_or_else(|| fail("Created attachment disappeared"))?;
    layer.name = name.into();
    layer.scene_3d = true;
    layer.spatial_coordinates = true;
    layer.spatial_anchor = layer.size.map(|axis| axis * 0.5);
    let fit = size[0] / layer.size[0].max(layer.size[1]).max(1.);
    layer.object_transform = Some(ObjectTransform {
        position: center,
        rotation,
        scale: [fit; 3],
        ..Default::default()
    });
    for feature in [
        "spatial-coordinates.v1",
        "scene-3d.v1",
        "object-transform-3d.v1",
    ] {
        crate::editor::feature(&mut next, feature);
    }
    if kind == AttachmentKind::ShadowCatcher {
        next.extensions
            .entry(SHADOW_CATCHERS.into())
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| fail("Invalid shadow catcher settings"))?
            .insert(id.clone(), true.into());
        crate::editor::feature(&mut next, "shadow-catchers.v1");
        let (mut document, light_id) =
            crate::scene_lights::create(&next, crate::scene_lights::Kind::Directional)?;
        let light = document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == light_id)
            .unwrap();
        light.light.as_mut().unwrap().shadows = true;
        light.object_transform.as_mut().unwrap().rotation = rotation;
        next = document;
    }
    next.validate()?;
    Ok((next, id))
}

/// Align a solve before camera creation. Existing 3D scene layers retain their world coordinates.
pub fn with_ground_plane(solve: &Solve, frame: i64, ids: &[u64]) -> Result<Solve> {
    if ids.len() != 3 || solve.camera_layer.is_some() {
        return Err(fail(
            "Select three points and set the ground before creating the camera",
        ));
    }
    let (pose, points) = selected_points(solve, frame, ids)?;
    let world: Vec<_> = points
        .iter()
        .map(|&point| renderer_center(point, 1.))
        .collect();
    let (right, normal) = plane_axes(&world, centroid(&world), renderer_center(pose.center, 1.))?;
    let down = normal.map(|v| -v);
    let mut next = solve.clone();
    next.origin_frame = None;
    next.ground = Some(GroundPlane {
        origin: centroid(&points),
        basis: [right, down, cross(right, down)],
    });
    Ok(next)
}

pub(crate) const SHADOW_CATCHERS: &str = "org.aetherflow.shadow-catchers";

pub(crate) fn is_shadow_catcher(doc: &Document, layer: &str) -> bool {
    doc.extensions
        .get(SHADOW_CATCHERS)
        .and_then(|v| v.get(layer))
        .and_then(|v| v.as_bool())
        == Some(true)
}

pub(crate) fn validate_shadow_catchers(doc: &Document) -> Result<()> {
    let Some(catchers) = doc.extensions.get(SHADOW_CATCHERS) else {
        return Ok(());
    };
    let catchers = catchers
        .as_object()
        .ok_or_else(|| fail("Invalid shadow catcher settings"))?;
    if !doc
        .required_features
        .iter()
        .any(|feature| feature == "shadow-catchers.v1")
    {
        return Err(fail("Shadow catcher settings require shadow-catchers.v1"));
    }
    for layer in doc
        .compositions
        .iter()
        .flat_map(|comp| &comp.layers)
        .filter(|layer| catchers.contains_key(&layer.id))
    {
        if catchers[&layer.id].as_bool() != Some(true) {
            return Err(fail("Invalid shadow catcher flag"));
        }
        if layer.scene_3d
            && (layer.kind != "solid"
                || layer.shape.is_some()
                || layer.camera.is_some()
                || layer.light.is_some()
                || layer.extrusion.is_some()
                || !layer.masks.is_empty()
                || layer.matte.is_some()
                || layer.effects.iter().any(|effect| effect.enabled)
                || layer.source.as_ref().is_some_and(|source| {
                    !doc.assets.iter().any(|item| {
                        &item.id == source
                            && item.kind == "solid"
                            && item.shape.is_none()
                            && item.path_geometry.is_none()
                    })
                }))
        {
            return Err(fail("A shadow catcher must be a plain 3D solid"));
        }
    }
    Ok(())
}

fn centroid(points: &[[f64; 3]]) -> [f64; 3] {
    std::array::from_fn(|i| points.iter().map(|point| point[i]).sum::<f64>() / points.len() as f64)
}

fn selected_points<'a>(
    solve: &'a Solve,
    frame: i64,
    ids: &[u64],
) -> Result<(&'a Pose, Vec<[f64; 3]>)> {
    if ids.is_empty() || ids.len() > 3 {
        return Err(fail(
            "Select one to three points for a null, or three points for a solid",
        ));
    }
    let pose = solve
        .poses
        .iter()
        .find(|pose| pose.frame == frame)
        .ok_or_else(|| fail("Move to a solved frame"))?;
    let mut points = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let point = solve
            .features
            .iter()
            .find(|feature| {
                feature.id == *id
                    && !ids[..index].contains(id)
                    && (feature.reference_frame == frame
                        || feature
                            .observations
                            .iter()
                            .any(|sample| sample.frame == frame))
            })
            .ok_or_else(|| fail("Choose distinct track points visible on the same solved frame"))?;
        points.push(point.position);
    }
    Ok((pose, points))
}

fn tracked_plane(
    points: &[[f64; 3]],
    center: [f64; 3],
    camera: [f64; 3],
) -> Result<([f64; 3], [f64; 2])> {
    let (right, normal) = plane_axes(points, center, camera)?;
    let rotation = openmvg_rotation_to_euler([right, cross(normal, right), normal])?;
    let size = (pose_distance(points[1], points[0]).max(pose_distance(points[2], points[0])) * 0.6)
        .clamp(1., 8192.);
    Ok((rotation, [size; 2]))
}

fn plane_axes(
    points: &[[f64; 3]],
    center: [f64; 3],
    camera: [f64; 3],
) -> Result<([f64; 3], [f64; 3])> {
    let edge = subtract_center(points[1], points[0]);
    let second = subtract_center(points[2], points[0]);
    let edge_length = pose_distance(points[1], points[0]);
    let second_length = pose_distance(points[2], points[0]);
    let normal = cross(edge, second);
    let normal_length = pose_distance(normal, [0.; 3]);
    if edge_length <= 1e-8
        || second_length <= 1e-8
        || normal_length <= edge_length * second_length * 1e-4
    {
        return Err(fail("Choose three points that form a triangle"));
    }
    let right = edge.map(|component| component / edge_length);
    let from_camera = subtract_center(center, camera);
    let sign = if normal
        .into_iter()
        .zip(from_camera)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        > 0.
    {
        -1.
    } else {
        1.
    };
    let normal = normal.map(|component| component * sign / normal_length);
    Ok((right, normal))
}

fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn renderer_center(center: [f64; 3], scale: f64) -> [f64; 3] {
    [center[0] * scale, center[1] * scale, -center[2] * scale]
}

fn subtract_center(center: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    [
        center[0] - origin[0],
        center[1] - origin[1],
        center[2] - origin[2],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn world_point(solve: &Solve, point: [f64; 3]) -> [f64; 3] {
    let origin = solve
        .ground
        .as_ref()
        .map(|ground| ground.origin)
        .or_else(|| {
            solve
                .origin_frame
                .and_then(|frame| solve.poses.iter().find(|pose| pose.frame == frame))
                .map(|pose| pose.center)
        })
        .unwrap_or([0.; 3]);
    let point = renderer_center(subtract_center(point, origin), solve.scene_scale);
    solve
        .ground
        .as_ref()
        .map_or(point, |ground| ground.basis.map(|axis| dot(axis, point)))
}

fn unwrap_rotations(solve: &Solve) -> Result<Vec<[f64; 3]>> {
    let mut values: Vec<[f64; 3]> = Vec::with_capacity(solve.poses.len());
    for pose in &solve.poses {
        let mut rotation = pose.rotation;
        if let Some(ground) = &solve.ground {
            let world_to_camera = |mut axis: [f64; 3]| {
                for (i, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate().rev() {
                    let (sin, cos) = (-pose.rotation[i]).to_radians().sin_cos();
                    (axis[a], axis[b]) =
                        (axis[a] * cos - axis[b] * sin, axis[a] * sin + axis[b] * cos);
                }
                axis
            };
            let columns = ground.basis.map(world_to_camera);
            rotation =
                openmvg_rotation_to_euler(std::array::from_fn(|i| columns.map(|axis| axis[i])))?;
        }
        if let Some(previous) = values.last() {
            for axis in 0..3 {
                let delta = (rotation[axis] - previous[axis] + 180.).rem_euclid(360.) - 180.;
                rotation[axis] = previous[axis] + delta;
            }
        }
        values.push(rotation);
    }
    Ok(values)
}

fn validate_solve_for_document(doc: &Document, solve: &Solve) -> Result<()> {
    let mut temporary = doc.clone();
    let mut solves = read(&temporary);
    if let Some(existing) = solves.iter_mut().find(|s| s.id == solve.id) {
        *existing = solve.clone();
    } else {
        solves.push(solve.clone());
    }
    temporary.extensions.insert(
        EXT.into(),
        serde_json::to_value(solves).map_err(|e| fail(e.to_string()))?,
    );
    validate(&temporary)?;
    if solve.composition != doc.composition().id {
        return Err(fail("Solve belongs to a different active composition"));
    }
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == solve.layer)
        .ok_or_else(|| fail("Solve source layer is missing"))?;
    if layer.camera.is_some() || layer.light.is_some() || layer.source.is_none() {
        return Err(fail("Solve source must be a footage layer"));
    }
    if solve.diagnostics.solved_frames as f64 / (solve.diagnostics.requested_frames as f64) < 0.5 {
        return Err(fail(
            "Fewer than half of requested frames solved; inspect the shot and settings",
        ));
    }
    let source_id = layer
        .source
        .as_deref()
        .ok_or_else(|| fail("Solve source is no longer a media layer"))?;
    let item = doc
        .assets
        .iter()
        .find(|asset| asset.id == source_id)
        .ok_or_else(|| fail("Solve source media item is missing"))?;
    if media::fingerprint(item)? != solve.source_fingerprint {
        return Err(fail("Source media changed since analysis; solve discarded"));
    }
    Ok(())
}

/// Recover renderer Euler XYZ degrees from the world-to-camera rotation
/// matrix used by the OpenMVG adapter. Matrix layout is row-major.
pub fn openmvg_rotation_to_euler(rotation: [[f64; 3]; 3]) -> Result<[f64; 3]> {
    if !rotation.iter().flatten().all(|v| v.is_finite()) {
        return Err(fail("Non-finite camera rotation"));
    }
    // The scene renderer applies inverse XYZ camera rotation in this order.
    let pitch = rotation[0][2].clamp(-1., 1.).asin();
    let (roll_x, roll_z) = if pitch.cos().abs() > 1e-8 {
        (
            (-rotation[1][2]).atan2(rotation[2][2]),
            (-rotation[0][1]).atan2(rotation[0][0]),
        )
    } else {
        (0., rotation[1][0].atan2(rotation[1][1]))
    };
    let degrees = [-roll_x, -pitch, -roll_z].map(f64::to_degrees);
    if degrees.iter().all(|v| v.is_finite()) {
        Ok(degrees)
    } else {
        Err(fail("Invalid converted camera rotation"))
    }
}

/// Convert OpenMVG's +Z-forward world/camera basis into the renderer's
/// +Z-toward-viewer convention. Reflecting both sides preserves a proper
/// rotation and leaves camera-space image X/Y unchanged.
pub fn openmvg_rotation_to_renderer_euler(rotation: [[f64; 3]; 3]) -> Result<[f64; 3]> {
    let mut converted = rotation;
    for (row_index, row) in converted.iter_mut().enumerate() {
        for (column_index, value) in row.iter_mut().enumerate() {
            if (row_index == 2) ^ (column_index == 2) {
                *value = -*value;
            }
        }
    }
    openmvg_rotation_to_euler(converted)
}
