//! Build an AetherFlow camera-solve test scene from an OpenMVG solve and a
//! timestamped sparse-frame manifest. Intended for offline, local evaluation.
use aetherflow_headless::{
    camera_solve::{
        self,
        openmvg::{ExtractedShot, InputView},
    },
    document::{LayerTiming, ProjectItem, Time},
    editor,
    media::{self, FrameIdentity},
    primitives, render,
    session::Command,
    storage,
};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    source: String,
    review_video: String,
    source_size: [u32; 2],
    analysis_size: [u32; 2],
    sample_fps: i64,
    #[serde(default)]
    source_start_seconds: i64,
    #[serde(default)]
    solve_sample_count: usize,
    samples: Vec<Sample>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    output_index: usize,
    requested: Time,
    pts: Time,
}
type SurfaceFit = ([f64; 3], [f64; 3], f64);

fn fail(message: impl std::fmt::Display) -> Box<dyn std::error::Error> {
    message.to_string().into()
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}
fn normalize(a: [f64; 3]) -> Result<[f64; 3], Box<dyn std::error::Error>> {
    let length = length3(a);
    if !length.is_finite() || length < 1e-10 {
        return Err(fail("cannot normalize a degenerate 3D vector"));
    }
    Ok(a.map(|v| v / length))
}
fn fit_local_surface(
    anchor: [f64; 3],
    nearby: &[(f64, [f64; 3])],
) -> Result<SurfaceFit, Box<dyn std::error::Error>> {
    let points = nearby
        .iter()
        .filter(|(distance, _)| *distance > 8.)
        .map(|(_, p)| *p)
        .collect::<Vec<_>>();
    if points.len() < 3 {
        return Err(fail(
            "not enough nearby reconstructed features to fit a local surface",
        ));
    }
    let centroid = points
        .iter()
        .fold([0.; 3], |sum, p| add3(sum, *p))
        .map(|v| v / points.len() as f64);
    let mut covariance = [[0.; 3]; 3];
    for p in &points {
        let d = sub3(*p, centroid);
        for row in 0..3 {
            for col in 0..3 {
                covariance[row][col] += d[row] * d[col];
            }
        }
    }
    // Small symmetric Jacobi eigensolve. The eigenvector for the least
    // variance is the local plane normal; this avoids averaging cross-product
    // normals from unrelated nearby triangles.
    let mut eigenvectors = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for _ in 0..24 {
        let mut pair = (0, 1);
        for (a, b) in [(0, 2), (1, 2)] {
            if covariance[a][b].abs() > covariance[pair.0][pair.1].abs() {
                pair = (a, b);
            }
        }
        let (p, q) = pair;
        if covariance[p][q].abs() < 1e-14 {
            break;
        }
        let angle = 0.5 * (2. * covariance[p][q]).atan2(covariance[q][q] - covariance[p][p]);
        let (s, c) = angle.sin_cos();
        let app = covariance[p][p];
        let aqq = covariance[q][q];
        let apq = covariance[p][q];
        covariance[p][p] = c * c * app - 2. * s * c * apq + s * s * aqq;
        covariance[q][q] = s * s * app + 2. * s * c * apq + c * c * aqq;
        covariance[p][q] = 0.;
        covariance[q][p] = 0.;
        for k in 0..3 {
            if k != p && k != q {
                let akp = covariance[k][p];
                let akq = covariance[k][q];
                covariance[k][p] = c * akp - s * akq;
                covariance[p][k] = covariance[k][p];
                covariance[k][q] = s * akp + c * akq;
                covariance[q][k] = covariance[k][q];
            }
            let vkp = eigenvectors[k][p];
            let vkq = eigenvectors[k][q];
            eigenvectors[k][p] = c * vkp - s * vkq;
            eigenvectors[k][q] = s * vkp + c * vkq;
        }
    }
    let axis = (0..3)
        .min_by(|&a, &b| covariance[a][a].total_cmp(&covariance[b][b]))
        .unwrap();
    let raw_normal = normalize(std::array::from_fn(|row| eigenvectors[row][axis]))?;
    let residual = dot3(raw_normal, sub3(anchor, centroid)).abs();
    // Project the selected landmark back onto the fitted plane before moving
    // the object's center one half-extent along the surface normal.
    let surface_point = sub3(
        anchor,
        raw_normal.map(|v| v * dot3(raw_normal, sub3(anchor, centroid))),
    );
    Ok((raw_normal, surface_point, residual))
}
fn align_local_z(normal: [f64; 3]) -> Result<[f64; 3], Box<dyn std::error::Error>> {
    let candidate = if normal[0].abs() < 0.85 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let x = normalize(sub3(candidate, normal.map(|n| n * dot3(candidate, normal))))?;
    let y = normalize(cross3(normal, x))?;
    let (r00, r10, r20) = (x[0], x[1], x[2]);
    let (r01, r11, r21) = (y[0], y[1], y[2]);
    let r22 = normal[2];
    let pitch = (-r20).clamp(-1., 1.).asin();
    let (roll_x, roll_z) = if pitch.cos().abs() > 1e-8 {
        (r21.atan2(r22), r10.atan2(r00))
    } else {
        (0., (-r01).atan2(r11))
    };
    Ok([roll_x, pitch, roll_z].map(f64::to_degrees))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let manifest_path = PathBuf::from(
        args.next()
            .ok_or("usage: camera_solve_footage FRAME_MAP SCENE_JSON IMAGE_DIR OUTPUT_AFP")?,
    );
    let scene_path = PathBuf::from(args.next().ok_or("missing OpenMVG scene JSON")?);
    let image_dir = fs::canonicalize(PathBuf::from(
        args.next().ok_or("missing sparse image directory")?,
    ))?;
    let output_path = PathBuf::from(args.next().ok_or("missing output AFP path")?);
    let anchor_hint = args
        .next()
        .zip(args.next())
        .map(|(x, y)| Ok::<_, Box<dyn std::error::Error>>([x.parse()?, y.parse()?]))
        .transpose()?
        .unwrap_or([1352.93, 468.86]);
    if args.next().is_some() {
        return Err(fail("unexpected extra argument"));
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(&manifest_path)?)?;
    // Older evaluation frame maps may store this helper movie relative to the
    // repository root. Resolve it before adding it to the project so a saved
    // review project does not reinterpret that path relative to its own folder.
    let review_video = fs::canonicalize(&manifest.review_video)?;
    let solve_sample_count = if manifest.solve_sample_count == 0 {
        manifest.samples.len()
    } else {
        manifest.solve_sample_count
    };
    let is_contextual_review = manifest.samples.len() < solve_sample_count;
    let mut doc = editor::blank();
    {
        let comp = doc.composition_mut();
        let source_end = manifest.source_start_seconds as f64
            + manifest.samples.len() as f64 / manifest.sample_fps as f64;
        comp.name = if is_contextual_review {
            format!(
                "IMG_7330 camera solve review · {:.1}–{source_end:.1}s of full-context solve",
                manifest.source_start_seconds as f64
            )
        } else {
            format!(
                "IMG_7330 camera-tracking evaluation · {:.1}–{source_end:.1}s",
                manifest.source_start_seconds as f64
            )
        };
        comp.width = manifest.analysis_size[0];
        comp.height = manifest.analysis_size[1];
        comp.fps = Time::new(manifest.sample_fps, 1)?;
        comp.duration = Time::new(manifest.samples.len() as i64, manifest.sample_fps)?;
        comp.layers.clear();
        comp.layer_order.clear();
    }
    let src = ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(manifest.source.clone()),
        duration: Some(83.7017),
        id: "img7330-source".into(),
        name: "IMG_7330.MOV (original)".into(),
        kind: "video".into(),
        size: manifest.source_size.map(f64::from),
        color_linear: [1.; 4],
    };
    doc.assets.push(src);
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    let (source_layer, command) = editor::instance(&doc, "img7330-source")?;
    let Command::ReplaceDocument { document } = command else {
        return Err(fail("unexpected source-layer command"));
    };
    doc = document;
    let source = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == source_layer)
        .unwrap();
    source.name = "IMG_7330 source footage".into();
    source.size = manifest.analysis_size.map(f64::from);
    source.position = [0., 0.];
    source.timing = Some(LayerTiming {
        start: Time::new(0, 1)?,
        in_point: Time::new(0, 1)?,
        out_point: Time::new(manifest.samples.len() as i64, manifest.sample_fps)?,
    });
    editor::feature(&mut doc, "layer-timing.v1");
    let fingerprint = media::fingerprint(&doc.assets[0])?;

    let map: serde_json::Value = serde_json::from_slice(&fs::read(manifest_path)?)?;
    let samples = map["samples"]
        .as_array()
        .ok_or("frame map has no samples")?;
    let views = manifest
        .samples
        .iter()
        .map(|sample| {
            let pts: Time = serde_json::from_value(samples[sample.output_index]["pts"].clone())?;
            Ok::<_, Box<dyn std::error::Error>>(InputView {
                name: format!("afs_{:05}.png", sample.output_index),
                comp_frame: sample.output_index as i64,
                source: FrameIdentity {
                    requested: sample.requested,
                    pts,
                    full_size: manifest.source_size,
                    analysis_size: manifest.analysis_size,
                    pixel_aspect: 1.,
                    fingerprint: fingerprint.clone(),
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let shot = ExtractedShot {
        images: image_dir,
        views,
        size: manifest.analysis_size,
        fingerprint: fingerprint.clone(),
    };
    let raw_scene: serde_json::Value = serde_json::from_slice(&fs::read(scene_path)?)?;
    let solve = camera_solve::openmvg::parse_scene_with_quality(
        &raw_scene,
        &shot,
        &doc,
        camera_solve::openmvg::SolveRequest {
            source_revision: 1,
            layer: source_layer.clone(),
            name: "IMG_7330".into(),
            requested_frames: samples.len() as u32,
        },
        camera_solve::openmvg::QualitySettings::default(),
    )?;
    let (mut doc, camera_id) = camera_solve::apply(&doc, &solve)?;

    // The local movie decoder and analysis extractor currently use different
    // preview scaling paths for this 4K source. Keep the untouched movie as
    // the solve source, and show the exact PTS-selected analysis frames as a
    // same-rate plate sequence so the review composite compares like-for-like.
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == source_layer)
        .unwrap()
        .visible = false;
    let parent_id = doc.composition().id.clone();
    // Use one lossless sampled-video layer in the review comp. That preserves
    // every image sample without creating hundreds of project items or layers.
    let plate_asset_id = "img7330-analysis-plates";
    doc.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(review_video.display().to_string()),
        duration: Some(manifest.samples.len() as f64 / manifest.sample_fps as f64),
        id: plate_asset_id.into(),
        name: format!("IMG_7330 analysis plates ({} fps)", manifest.sample_fps),
        kind: "video".into(),
        size: manifest.analysis_size.map(f64::from),
        color_linear: [1.; 4],
    });
    let (plate_layer_id, command) = editor::instance(&doc, plate_asset_id)?;
    let Command::ReplaceDocument { document } = command else {
        return Err(fail("unexpected review-plate video command"));
    };
    doc = document;
    let plate_layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == plate_layer_id)
        .unwrap();
    plate_layer.visible = true;
    plate_layer.size = manifest.analysis_size.map(f64::from);
    plate_layer.position = [0., 0.];
    plate_layer.timing = Some(LayerTiming {
        start: Time::new(0, 1)?,
        in_point: Time::new(0, 1)?,
        out_point: Time::new(manifest.samples.len() as i64, manifest.sample_fps)?,
    });
    editor::feature(&mut doc, "layer-timing.v1");
    doc.active_composition = Some(parent_id);

    // Attach the demonstration object near an explicitly selected image-space
    // landmark. This fixture builder is not an automatic placement heuristic
    // for arbitrary footage.
    let view0 = raw_scene["views"]
        .as_array()
        .and_then(|views| {
            views.iter().find(|v| {
                let data = &v["value"]["ptr_wrapper"]["data"];
                data["filename"] == "afs_00000.png"
            })
        })
        .ok_or("first reconstructed view is absent")?;
    let view_id = view0["value"]["ptr_wrapper"]["data"]["id_view"]
        .as_u64()
        .ok_or("invalid view id")?;
    let point_hint = anchor_hint;
    let mut marker: Option<(u64, [f64; 3], usize, f64)> = None;
    for entry in raw_scene["structure"]
        .as_array()
        .ok_or("scene has no structure")?
    {
        let xyz = entry["value"]["X"].as_array().ok_or("bad point")?;
        let point = [
            xyz[0].as_f64().unwrap(),
            xyz[1].as_f64().unwrap(),
            xyz[2].as_f64().unwrap(),
        ];
        let observations = entry["value"]["observations"].as_array().unwrap();
        if let Some(observation) = observations
            .iter()
            .find(|o| o["key"].as_u64() == Some(view_id))
        {
            let uv = observation["value"]["x"].as_array().unwrap();
            let x = uv[0].as_f64().unwrap();
            let y = uv[1].as_f64().unwrap();
            // Keep candidate selection local to the user-specified image
            // anchor. Surface fit remains a placement aid; image lock is
            // checked independently.
            let distance = (x - point_hint[0]).powi(2) + (y - point_hint[1]).powi(2);
            if distance > 24.0_f64.powi(2) {
                continue;
            }
            let point_id = entry["key"].as_u64().ok_or("invalid landmark id")?;
            let coverage = observations.len();
            if marker.is_none_or(|(_, _, best_coverage, best_distance)| {
                distance < best_distance || (distance == best_distance && coverage > best_coverage)
            }) {
                marker = Some((point_id, point, coverage, distance));
            }
        }
    }
    let (marker_point_id, point, marker_coverage, _) =
        marker.ok_or("no feature in reference view")?;
    let surface_points = raw_scene["structure"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| {
            let observations = entry["value"]["observations"].as_array()?;
            let uv = observations
                .iter()
                .find(|o| o["key"].as_u64() == Some(view_id))?
                .get("value")?
                .get("x")?
                .as_array()?;
            let x = uv[0].as_f64()?;
            let y = uv[1].as_f64()?;
            let distance = ((x - point_hint[0]).powi(2) + (y - point_hint[1]).powi(2)).sqrt();
            if distance > 85. || observations.len() < 3 {
                return None;
            }
            let xyz = entry["value"]["X"].as_array()?;
            Some((
                distance,
                [xyz[0].as_f64()?, xyz[1].as_f64()?, xyz[2].as_f64()?],
            ))
        })
        .collect::<Vec<_>>();
    let (raw_normal, surface_point, surface_fit_residual) =
        fit_local_surface(point, &surface_points)?;
    let (mut doc_with_marker, marker_id) = primitives::add(&doc, "cube")?;
    let cube = doc_with_marker
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == marker_id)
        .unwrap();
    cube.name = "Tracked scene marker".into();
    cube.spatial_coordinates = true;
    cube.size = [0.10, 0.10];
    // Primitive dimensions are derived from the layer size at 0.32 scale.
    // Put the cube center one half-extent above the fitted surface and orient one
    // face flush to it; this makes the render demonstrate a placed object,
    // not a camera-facing annotation or an arbitrary floating landmark.
    let origin = solve
        .origin_frame
        .and_then(|frame| solve.poses.iter().find(|pose| pose.frame == frame))
        .map_or([0.; 3], |pose| pose.center);
    let to_renderer = |p: [f64; 3]| {
        [
            (p[0] - origin[0]) * solve.scene_scale,
            (p[1] - origin[1]) * solve.scene_scale,
            -(p[2] - origin[2]) * solve.scene_scale,
        ]
    };
    let renderer_point = to_renderer(surface_point);
    let camera_position = to_renderer(solve.poses[0].center);
    // Reflect OpenMVG +Z-forward scene space into AetherFlow's +Z-toward-viewer
    // coordinate convention, matching the camera and attached object point.
    let normal = [raw_normal[0], raw_normal[1], -raw_normal[2]];
    let toward_camera = normalize(sub3(camera_position, renderer_point))?;
    let normal = if dot3(normal, toward_camera) < 0. {
        normal.map(|v| -v)
    } else {
        normal
    };
    let side = 0.10 * 0.32;
    let rotation = align_local_z(normal)?;
    cube.object_transform.as_mut().unwrap().position =
        add3(renderer_point, normal.map(|v| v * side));
    cube.object_transform.as_mut().unwrap().rotation = rotation;
    doc = doc_with_marker;
    let marker_surface = aetherflow_headless::lighting::Surface {
        color: [0.68, 0.25, 0.055],
        roughness: 0.32,
        specular: 0.4,
        metallic: 0.25,
        ..Default::default()
    };
    let marker_light = aetherflow_headless::lighting::light(&doc);
    aetherflow_headless::lighting::set(&mut doc, &marker_id, marker_surface, marker_light)?;
    doc.validate()?;
    let landmark = raw_scene["structure"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["key"].as_u64() == Some(marker_point_id))
        .unwrap();
    let mut attachment_errors = Vec::new();
    for view in &shot.views {
        let view_entry = raw_scene["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["value"]["ptr_wrapper"]["data"]["filename"] == view.name)
            .ok_or("sample view missing from reconstruction")?;
        let view_id = view_entry["value"]["ptr_wrapper"]["data"]["id_view"]
            .as_u64()
            .ok_or("invalid view id")?;
        let Some(observation) = landmark["value"]["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|observation| observation["key"].as_u64() == Some(view_id))
        else {
            continue;
        };
        let uv = observation["value"]["x"]
            .as_array()
            .ok_or("invalid landmark observation")?;
        let time = Time::new(view.comp_frame, manifest.sample_fps)?;
        if let Some(projected) = aetherflow_headless::scene3d::project_point(
            &doc,
            [point[0], point[1], -point[2]],
            time,
        )? {
            attachment_errors.push(
                ((projected[0] - uv[0].as_f64().unwrap()).powi(2)
                    + (projected[1] - uv[1].as_f64().unwrap()).powi(2))
                .sqrt(),
            );
        }
    }
    attachment_errors.sort_by(f64::total_cmp);
    let attachment_median = attachment_errors
        .get(attachment_errors.len() / 2)
        .copied()
        .unwrap_or(f64::NAN);
    let attachment_p95 = attachment_errors
        .get((attachment_errors.len().saturating_sub(1) as f64 * 0.95).ceil() as usize)
        .copied()
        .unwrap_or(f64::NAN);
    let attachment_max = attachment_errors.last().copied().unwrap_or(f64::NAN);
    // Retain per-view camera projections as an audit trail. This lets the
    // independent image-space validation compare the solved point against
    // optical flow even for views OpenMVG did not triangulate this landmark
    // in, instead of reporting only the solver's observed subset.
    let mut attachment_trajectory = Vec::with_capacity(shot.views.len());
    for view in &shot.views {
        let view_entry = raw_scene["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["value"]["ptr_wrapper"]["data"]["filename"] == view.name)
            .ok_or("sample view missing from reconstruction")?;
        let view_id = view_entry["value"]["ptr_wrapper"]["data"]["id_view"]
            .as_u64()
            .ok_or("invalid view id")?;
        let observation = landmark["value"]["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|observation| observation["key"].as_u64() == Some(view_id))
            .and_then(|observation| observation["value"]["x"].as_array())
            .map(|uv| [uv[0].as_f64().unwrap(), uv[1].as_f64().unwrap()]);
        let time = Time::new(view.comp_frame, manifest.sample_fps)?;
        attachment_trajectory.push(serde_json::json!({
            "view": view.name,
            "compFrame": view.comp_frame,
            "observed": observation,
            "projected": aetherflow_headless::scene3d::project_point(
                &doc,
                to_renderer(point),
                time,
            )?,
        }));
    }
    storage::atomic_write(
        &output_path,
        &storage::project_bytes(&doc, &output_path)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&output_path)?;
    if camera_solve::read(&reopened)
        .iter()
        .all(|saved| saved.id != solve.id)
    {
        return Err(fail("saved project did not retain the camera solve"));
    }
    if !reopened
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == marker_id)
    {
        return Err(fail("saved project did not retain the attached marker"));
    }

    // Render representative samples through AetherFlow's compositor over the
    // original footage plates; the project itself retains every solved frame.
    // Render the reopened document so previews verify project paths too.
    let last_frame = shot.views.last().map_or(0, |view| view.comp_frame);
    let mut preview_frames = [0, 2, 4, 8, 12, 16]
        .into_iter()
        .map(|seconds| seconds * manifest.sample_fps)
        .filter(|frame| *frame <= last_frame)
        .collect::<Vec<_>>();
    if !preview_frames.contains(&last_frame) {
        preview_frames.push(last_frame);
    }
    preview_frames.sort_unstable();
    for frame in &preview_frames {
        let image = render::at_frame(&reopened, *frame)?;
        let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
        for rgba in image.pixels {
            for channel in rgba[..3].iter().copied() {
                let c = channel.clamp(0., 1.);
                let srgb = if c <= 0.0031308 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1. / 2.4) - 0.055
                };
                bytes.push((srgb * 255. + 0.5) as u8);
            }
            bytes.push((rgba[3].clamp(0., 1.) * 255. + 0.5) as u8);
        }
        let preview = output_path.with_file_name(format!("img7330-camera-render-{frame:04}.png"));
        image::save_buffer(
            &preview,
            &bytes,
            manifest.analysis_size[0],
            manifest.analysis_size[1],
            image::ColorType::Rgba8,
        )?;
    }
    let report = serde_json::json!({
        "source": manifest.source,
        "sourceSize": manifest.source_size,
        "analysisSize": manifest.analysis_size,
        "savedProject": output_path,
        "saveReopenValidated": true,
        "cameraLayer": camera_id,
        "attachedMarkerLayer": marker_id,
        "backend": solve.backend,
        "backendVersion": solve.backend_version,
        "requestedFrames": solve.diagnostics.requested_frames,
        "solvedFrames": solve.diagnostics.solved_frames,
        "coverage": solve.diagnostics.solved_frames as f64 / solve.diagnostics.requested_frames as f64,
        "landmarks": solve.diagnostics.landmarks,
        "reviewFeatureCount": solve.features.len(),
        "demoMarkerInReviewList": solve.features.iter().any(|feature| feature.id == marker_point_id),
        "reprojectionMedianPx": solve.diagnostics.median_reprojection_error,
        "reprojectionP95Px": solve.diagnostics.p95_reprojection_error,
        "reprojectionMaxPx": solve.diagnostics.maximum_reprojection_error,
        "medianParallaxAngleDegrees": solve.diagnostics.median_parallax_angle_degrees,
        "attachedPoint": {"landmarkId": marker_point_id, "observedCoverage": marker_coverage, "projectedCoverage": attachment_errors.len(), "medianProjectionErrorPx": attachment_median, "p95ProjectionErrorPx": attachment_p95, "maximumProjectionErrorPx": attachment_max, "trajectory": attachment_trajectory},
        "demoSurfaceNormal": normal,
        "demoSurfaceFitResidualSolverUnits": surface_fit_residual,
        "maxCameraBaselineSolverUnits": solve.diagnostics.maximum_baseline,
        "intrinsics": {"focalPx": solve.intrinsics.focal, "principalPointPx": solve.intrinsics.principal_point, "radialDistortion": solve.intrinsics.distortion},
        "samplePts": manifest.samples.iter().map(|s| s.pts).collect::<Vec<_>>(),
        "previewFrames": preview_frames,
        "analysisSampling": {"fps": manifest.sample_fps, "sampleCount": manifest.samples.len(), "solveInputFrames": solve_sample_count, "reviewOnlyFirstSamples": is_contextual_review, "sourceFootageVisible": false, "reviewPlatesVisible": true, "renderRateFps": manifest.sample_fps},
        "note": format!("Analysis frames were decoded through AetherFlow media::analysis_frame and retain actual source PTS. The saved project reviews source time {:.1}–{:.1}s ({}/{} solve-input samples) using exact {} fps analysis-frame plates under the solved 3D marker; it is not evidence that the attachment holds through footage outside this range. The current full-resolution video render path does not preserve the analysis-frame framing for this 4K source. The original MOV remains included and referenced as the camera-solve source.", manifest.source_start_seconds as f64, manifest.source_start_seconds as f64 + manifest.samples.len() as f64 / manifest.sample_fps as f64, manifest.samples.len(), solve_sample_count, manifest.sample_fps)
    });
    let report_path = output_path.with_file_name("img7330-camera-solve-report.json");
    storage::atomic_write(
        &report_path,
        &serde_json::to_vec_pretty(&report)?,
        storage::Fault::None,
    )?;
    println!("{}", report_path.display());
    Ok(())
}
