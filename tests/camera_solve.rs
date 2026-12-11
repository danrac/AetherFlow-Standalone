use aetherflow_headless::{
    camera_solve::{self, Diagnostics, Intrinsics, Pose, Solve},
    document::{Document, ProjectItem, Time, MAX_JSON_BYTES},
    editor,
    media::FrameIdentity,
    session::{Command, Session},
};

struct TempSource(std::path::PathBuf);

impl Drop for TempSource {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn fixture() -> (Document, Solve, std::path::PathBuf) {
    static NEXT_SOURCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "afs-camera-solve-{}-{}.mov",
        std::process::id(),
        NEXT_SOURCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&path, b"camera solver source fingerprint fixture").unwrap();
    let mut doc = editor::demo();
    doc.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        path: Some(path.display().to_string()),
        duration: Some(4.),
        id: "solve-source".into(),
        name: "Solve source.mov".into(),
        kind: "video".into(),
        size: [640., 360.],
        color_linear: [1.; 4],
    });
    let source = doc.assets.last().unwrap();
    let fingerprint = aetherflow_headless::media::fingerprint(source).unwrap();
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = Some("solve-source".into());
    layer.size = [640., 360.];
    layer.name = "Solve source layer".into();
    let layer_id = layer.id.clone();
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    doc.validate().unwrap();

    let poses = [0, 12, 24]
        .into_iter()
        .enumerate()
        .map(|(i, frame)| Pose {
            frame,
            source: FrameIdentity {
                requested: Time::new(i as i64, 2).unwrap(),
                pts: Time::new(i as i64, 2).unwrap(),
                full_size: [640, 360],
                analysis_size: [640, 360],
                pixel_aspect: 1.,
                fingerprint: fingerprint.clone(),
            },
            center: [i as f64 * 2., 0., 100.],
            rotation: [
                0.,
                0.,
                if i == 0 {
                    179.
                } else {
                    -179. + (i - 1) as f64 * 2.
                },
            ],
            inliers: 180,
            reprojection_rmse: 0.35,
        })
        .collect();
    let solve = Solve {
        version: camera_solve::VERSION,
        id: "solve-1".into(),
        name: "Test camera solve".into(),
        backend: camera_solve::BACKEND.into(),
        backend_version: camera_solve::BACKEND_VERSION.into(),
        source_revision: 0,
        composition: doc.composition().id.clone(),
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
    (doc, solve, path)
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn camera_broker_extract_uses_gpu_analysis_and_matches_legacy_rgb_packets() {
    use std::sync::atomic::{AtomicBool, AtomicI64};

    static NEXT_SOURCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let path = std::env::temp_dir().join(format!(
        "afs-camera-gpu-analysis-{}-{}.png",
        std::process::id(),
        NEXT_SOURCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _source_file = TempSource(path.clone());
    let source_pixels = image::RgbaImage::from_fn(1921, 1081, |x, y| {
        image::Rgba([
            ((x * 13 + y * 7) % 256) as u8,
            ((x * 3 + y * 19) % 256) as u8,
            ((x * 31 + y * 5) % 256) as u8,
            if (x + y) % 11 == 0 { 0 } else { 255 },
        ])
    });
    source_pixels.save(&path).unwrap();

    let mut doc = editor::demo();
    let item = ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        path: Some(path.display().to_string()),
        duration: None,
        id: "camera-gpu-image".into(),
        name: "Camera GPU image".into(),
        kind: "image".into(),
        size: [1921.0, 1081.0],
        color_linear: [1.0; 4],
    };
    let fingerprint = aetherflow_headless::media::fingerprint(&item).unwrap();
    doc.assets.push(item.clone());
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = Some(item.id.clone());
    layer.size = [1921.0, 1081.0];
    layer.tracks.clear();
    let layer_id = layer.id.clone();
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    doc.validate().unwrap();

    let cancel = AtomicBool::new(false);
    let progress = AtomicI64::new(0);
    let (shot, packets) = aetherflow_headless::camera_solve::openmvg::extract_broker_shot(
        &doc,
        &layer_id,
        aetherflow_headless::camera_solve::openmvg::FrameRange {
            start: 0,
            end_exclusive: 3,
            step: 1,
        },
        &cancel,
        &progress,
    )
    .unwrap();
    assert_eq!(packets.len(), 3);
    assert_eq!(shot.fingerprint, fingerprint);
    assert_eq!(shot.size, [640, 360]);
    let (legacy, identity) =
        aetherflow_headless::media::analysis_frame(&item, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!(identity.analysis_size, [legacy.width, legacy.height]);
    let rgba =
        image::RgbaImage::from_raw(legacy.width, legacy.height, legacy.rgba.to_vec()).unwrap();
    let expected = image::imageops::resize(&rgba, 640, 360, image::imageops::FilterType::Lanczos3);
    let decoded = image::load_from_memory(&packets[0].png).unwrap().to_rgb8();
    assert_eq!(decoded.dimensions(), (640, 360));
    let expected_rgb = expected
        .pixels()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect::<Vec<_>>();
    let mismatch_count = decoded
        .as_raw()
        .iter()
        .zip(&expected_rgb)
        .filter(|(actual, expected)| actual != expected)
        .count();
    let max_delta = decoded
        .as_raw()
        .iter()
        .zip(&expected_rgb)
        .map(|(actual, expected)| actual.abs_diff(*expected))
        .max()
        .unwrap_or(0);
    assert!(
        max_delta <= 1 && mismatch_count as f64 / expected_rgb.len() as f64 <= 1e-5,
        "640px Camera analysis mismatch count={mismatch_count}/{} max_delta={max_delta}",
        expected_rgb.len()
    );
    assert_eq!(shot.views[0].source.analysis_size, [640, 360]);
}

#[test]
fn applying_solve_creates_tracked_camera_and_one_undoable_action() {
    let (doc, solve, path) = fixture();
    let mut session = Session::new(doc).unwrap();
    session
        .apply_named(
            0,
            &[Command::CameraSolveApply {
                result: solve.clone(),
            }],
            "Apply camera solve",
        )
        .unwrap();
    let solved = session.snapshot().document;
    let camera_id = camera_solve::read(&solved)[0].camera_layer.clone().unwrap();
    let camera = solved
        .composition()
        .layers
        .iter()
        .find(|l| l.id == camera_id)
        .unwrap();
    assert!(camera.camera.is_some());
    assert_eq!(camera.tracks.len(), 6);
    assert_eq!(camera.tracks[5].keys.len(), 3);
    let values: Vec<_> = camera.tracks[5]
        .keys
        .iter()
        .map(|k| k.value.as_f64().unwrap())
        .collect();
    assert!((values[1] - 181.).abs() < 1e-9);
    assert!((values[2] - 183.).abs() < 1e-9);
    assert_eq!(
        session.history().actions.last().unwrap(),
        "Apply camera solve"
    );

    let reopened = Document::parse(&serde_json::to_vec(&solved).unwrap()).unwrap();
    assert_eq!(camera_solve::read(&reopened)[0].poses, solve.poses);
    assert_eq!(
        reopened.composition().layers.len(),
        solved.composition().layers.len()
    );
    session.undo(session.revision()).unwrap();
    assert!(camera_solve::read(&session.snapshot().document).is_empty());
    assert!(!session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .any(|l| l.id == camera_id));
    session.redo(session.revision()).unwrap();
    assert!(
        camera_solve::read(&session.snapshot().document)[0]
            .camera_layer
            .as_deref()
            == Some(camera_id.as_str())
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn reviewed_feature_candidates_round_trip_and_reject_invalid_coordinates() {
    let (doc, mut solve, path) = fixture();
    solve.features.push(camera_solve::FeatureCandidate {
        id: 42,
        position: [1.0, 2.0, 3.0],
        observed_frames: 18,
        occupied_regions: 5,
        median_reprojection_error: 0.75,
        reference_frame: 0,
        reference_pixel: [320.0, 180.0],
        observations: vec![camera_solve::FeatureObservation {
            frame: 0,
            pixel: [320.0, 180.0],
        }],
    });
    let retained = camera_solve::retain(&doc, &solve).unwrap();
    let reopened_retained = Document::parse(&serde_json::to_vec(&retained).unwrap()).unwrap();
    assert_eq!(
        camera_solve::read(&reopened_retained)[0].features,
        solve.features
    );
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply_named(
            0,
            &[Command::ReplaceDocument {
                document: retained.clone(),
            }],
            "Retain camera solve",
        )
        .unwrap();
    assert_eq!(camera_solve::read(&session.snapshot().document).len(), 1);
    session.undo(session.revision()).unwrap();
    assert!(camera_solve::read(&session.snapshot().document).is_empty());
    session.redo(session.revision()).unwrap();
    assert_eq!(camera_solve::read(&session.snapshot().document).len(), 1);
    let (applied, _) = camera_solve::apply(&doc, &solve).unwrap();
    let reopened = Document::parse(&serde_json::to_vec(&applied).unwrap()).unwrap();
    assert_eq!(camera_solve::read(&reopened)[0].features, solve.features);

    solve.features[0].reference_pixel[0] = 641.0;
    assert!(camera_solve::apply(&doc, &solve).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn full_clip_solve_fits_bounded_document_key_and_file_limits() {
    let (mut doc, mut solve, path) = fixture();
    let count = 1_256usize;
    doc.composition_mut().duration = Time::new(1_300, 24).unwrap();
    let template = solve.poses[0].clone();
    solve.poses = (0..count)
        .map(|frame| {
            let mut pose = template.clone();
            pose.frame = frame as i64;
            pose.source.requested = Time::new(frame as i64, 15).unwrap();
            pose.source.pts = pose.source.requested;
            pose.center = [frame as f64 * 0.01, 0., 100.];
            pose.rotation = [0., 0., frame as f64 * 0.01];
            pose
        })
        .collect();
    solve.features = (0..camera_solve::MAX_FEATURE_CANDIDATES)
        .map(|id| camera_solve::FeatureCandidate {
            id: id as u64,
            position: [id as f64, 0., 100.],
            observed_frames: count as u32,
            occupied_regions: 9,
            median_reprojection_error: 0.5,
            reference_frame: 0,
            reference_pixel: [320., 180.],
            observations: (0..camera_solve::MAX_FEATURE_OBSERVATIONS)
                .map(|index| camera_solve::FeatureObservation {
                    frame: (index * (count - 1) / (camera_solve::MAX_FEATURE_OBSERVATIONS - 1))
                        as i64,
                    pixel: [320. + index as f64 * 0.01, 180.],
                })
                .collect(),
        })
        .collect();
    assert!(serde_json::to_vec(&solve).unwrap().len() < MAX_JSON_BYTES);
    solve.diagnostics.requested_frames = count as u32;
    solve.diagnostics.solved_frames = count as u32;
    solve.diagnostics.maximum_baseline = 12.55;

    let (applied, camera_id) = camera_solve::apply(&doc, &solve).unwrap();
    let camera = applied
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == camera_id)
        .unwrap();
    assert_eq!(
        camera
            .tracks
            .iter()
            .map(|track| track.keys.len())
            .sum::<usize>(),
        count * 6
    );
    let bytes = serde_json::to_vec(&applied).unwrap();
    assert!(bytes.len() < MAX_JSON_BYTES);
    let reopened = Document::parse(&bytes).unwrap();
    assert_eq!(camera_solve::read(&reopened)[0].poses.len(), count);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn applying_centered_pinhole_solve_preserves_small_calibrated_principal_shift() {
    let (doc, mut solve, path) = fixture();
    solve.intrinsics.principal_point = [325., 185.];
    let (solved, camera_id) = camera_solve::apply(&doc, &solve).unwrap();
    let camera = solved
        .composition()
        .layers
        .iter()
        .find(|l| l.id == camera_id)
        .unwrap();
    assert_eq!(camera.camera.as_ref().unwrap().projection_offset, [5., 5.]);
    assert_eq!(
        camera_solve::read(&solved)[0].intrinsics.principal_point,
        [325., 185.]
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn rejects_old_revision_missing_parallax_bad_coverage_and_changed_source() {
    let (doc, solve, path) = fixture();
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::Name {
                layer: solve.layer.clone(),
                value: "Edited source".into(),
            }],
        )
        .unwrap();
    let stale = session.apply(
        session.revision(),
        &[Command::CameraSolveApply {
            result: solve.clone(),
        }],
    );
    assert!(stale.is_err());

    let mut no_parallax = solve.clone();
    no_parallax.diagnostics.has_parallax = false;
    assert!(camera_solve::apply(&doc, &no_parallax).is_err());

    let mut low_coverage = solve.clone();
    low_coverage.diagnostics.requested_frames = 10;
    assert!(camera_solve::apply(&doc, &low_coverage).is_err());

    std::fs::write(&path, b"changed after camera analysis").unwrap();
    assert!(camera_solve::apply(&doc, &solve).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn refuses_nonzero_lens_distortion_but_accepts_calibrated_principal_point_offset() {
    let (doc, mut solve, path) = fixture();
    solve.intrinsics.principal_point = [327., 177.];
    assert!(camera_solve::apply(&doc, &solve).is_ok());

    for coefficient in 0..solve.intrinsics.distortion.len() {
        let mut distorted = solve.clone();
        distorted.intrinsics.distortion[coefficient] = 0.001;
        let error = camera_solve::apply(&doc, &distorted).unwrap_err();
        assert!(error.to_string().contains("cannot yet redistort footage"));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn measured_camera_travel_calibrates_and_persists_scene_scale() {
    let (doc, solve, path) = fixture();
    assert_eq!(
        camera_solve::openmvg::widest_camera_baseline_frames(&solve.poses),
        Some((0, 24))
    );
    let calibrated = camera_solve::with_camera_travel_reference(&solve, 0, 24, 40.).unwrap();
    assert_eq!(calibrated.scene_scale, 10.);
    assert_eq!(
        solve.scene_scale, 1.0,
        "calibration leaves the reviewed solve immutable"
    );
    let calibrated = camera_solve::with_origin_frame(&calibrated, 12).unwrap();
    assert_eq!(calibrated.origin_frame, Some(12));

    let (applied, camera_id) = camera_solve::apply(&doc, &calibrated).unwrap();
    let camera = applied
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == camera_id)
        .unwrap();
    let last_x = camera.tracks[0]
        .keys
        .last()
        .unwrap()
        .value
        .as_f64()
        .unwrap();
    assert_eq!(last_x, 20.);
    for component in 0..3 {
        assert_eq!(
            camera.tracks[component].keys[1].value.as_f64().unwrap(),
            0.0,
            "the selected origin frame camera position must be zero"
        );
    }
    let saved =
        camera_solve::read(&Document::parse(&serde_json::to_vec(&applied).unwrap()).unwrap());
    assert_eq!(saved[0].scene_scale, 10.);
    assert_eq!(saved[0].origin_frame, Some(12));

    assert!(camera_solve::with_camera_travel_reference(&solve, 0, 0, 4.).is_err());
    assert!(camera_solve::with_camera_travel_reference(&solve, 0, 24, 0.).is_err());
    assert!(camera_solve::with_camera_travel_reference(&solve, 0, 24, 1e20).is_err());
    assert!(camera_solve::with_origin_frame(&solve, 10).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn selected_reconstructed_feature_creates_a_renderable_world_locked_marker() {
    let (doc, mut solve, path) = fixture();
    for pose in &mut solve.poses {
        pose.center[2] = -100.;
        pose.rotation = [0.; 3];
    }
    solve.features.push(camera_solve::FeatureCandidate {
        id: 91,
        position: [0., 0., 0.],
        observed_frames: 3,
        occupied_regions: 1,
        median_reprojection_error: 0.,
        reference_frame: 0,
        reference_pixel: [320., 180.],
        observations: vec![
            camera_solve::FeatureObservation {
                frame: 0,
                pixel: [320., 180.],
            },
            camera_solve::FeatureObservation {
                frame: 12,
                pixel: [302., 180.],
            },
            camera_solve::FeatureObservation {
                frame: 24,
                pixel: [284., 180.],
            },
        ],
    });

    let (with_camera, _) = camera_solve::apply(&doc, &solve).unwrap();
    let applied_solve = camera_solve::read(&with_camera)
        .into_iter()
        .find(|saved| saved.id == solve.id)
        .unwrap();
    let (with_marker, marker_id) =
        camera_solve::create_feature_marker(&with_camera, &applied_solve, 91).unwrap();
    let marker = with_marker
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == marker_id)
        .unwrap();
    assert_eq!(marker.name, "Track Anchor #91");
    assert!(marker.scene_3d && marker.spatial_coordinates);
    assert_eq!(
        marker
            .source
            .as_deref()
            .and_then(|source| { with_marker.assets.iter().find(|asset| asset.id == source) })
            .unwrap()
            .primitive
            .as_ref()
            .unwrap()
            .kind,
        "sphere"
    );
    assert_eq!(
        marker.object_transform.as_ref().unwrap().position,
        [0., 0., 0.]
    );

    // Independently project the static feature through the generated camera at
    // all three solved times: this is the actual camera-lock acceptance check.
    for (frame, expected) in [(0, [320., 180.]), (12, [302., 180.]), (24, [284., 180.])] {
        let time = Time::new(frame, 24).unwrap();
        let projected = aetherflow_headless::scene3d::project_point(
            &with_marker,
            marker.object_transform.as_ref().unwrap().position,
            time,
        )
        .unwrap()
        .unwrap();
        assert!((projected[0] - expected[0]).abs() < 1e-8);
        assert!((projected[1] - expected[1]).abs() < 1e-8);
    }

    let serialized = serde_json::to_vec(&with_marker).unwrap();
    let reopened = Document::parse(&serialized).unwrap();
    assert!(reopened
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == marker_id));
    let mut session = Session::new(with_camera).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: with_marker,
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert!(!session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == marker_id));
    session.redo(session.revision()).unwrap();
    assert!(session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == marker_id));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn rotation_adapter_matches_renderer_convention_for_known_axis_matrices() {
    let identity =
        camera_solve::openmvg_rotation_to_euler([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]])
            .unwrap();
    assert!(identity.iter().all(|a| a.abs() < 1e-9));
    let rz_minus_90 =
        camera_solve::openmvg_rotation_to_euler([[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]])
            .unwrap();
    assert!((rz_minus_90[2] - 90.).abs() < 1e-8);
    let rx_minus_45 = camera_solve::openmvg_rotation_to_euler([
        [1., 0., 0.],
        [0., 2f64.sqrt() / 2., 2f64.sqrt() / 2.],
        [0., -2f64.sqrt() / 2., 2f64.sqrt() / 2.],
    ])
    .unwrap();
    assert!((rx_minus_45[0] - 45.).abs() < 1e-8);
    let rx_renderer = camera_solve::openmvg_rotation_to_renderer_euler([
        [1., 0., 0.],
        [0., 2f64.sqrt() / 2., 2f64.sqrt() / 2.],
        [0., -2f64.sqrt() / 2., 2f64.sqrt() / 2.],
    ])
    .unwrap();
    assert!((rx_renderer[0] + 45.).abs() < 1e-8);
}

#[test]
fn strict_broker_sample_count_is_refused_before_media_decode() {
    let (doc, _, path) = fixture();
    let layer = doc.composition().layers[0].id.clone();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let progress = std::sync::atomic::AtomicI64::new(0);
    let error = camera_solve::openmvg::extract_broker_shot(
        &doc,
        &layer,
        camera_solve::openmvg::FrameRange {
            start: 0,
            end_exclusive: 49,
            step: 1,
        },
        &cancel,
        &progress,
    )
    .unwrap_err();
    assert!(error.to_string().contains("3–48 samples"));
    assert_eq!(progress.load(std::sync::atomic::Ordering::Acquire), 0);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn openmvg_frame_extraction_preserves_actual_media_identity_and_bounds_views() {
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
    let path = std::env::temp_dir().join(format!("afs-openmvg-still-{}.png", std::process::id()));
    let scratch = std::env::temp_dir().join(format!("afs-openmvg-work-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(&scratch);
    let pixels = vec![255u8; 16 * 12 * 4];
    image::save_buffer(&path, &pixels, 16, 12, image::ColorType::Rgba8).unwrap();

    let mut doc = editor::demo();
    doc.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        path: Some(path.display().to_string()),
        duration: Some(4.),
        id: "openmvg-still".into(),
        name: "Plate.png".into(),
        kind: "image".into(),
        size: [16., 12.],
        color_linear: [1.; 4],
    });
    let layer = &mut doc.composition_mut().layers[0];
    layer.source = Some("openmvg-still".into());
    layer.name = "Plate".into();
    let layer_id = layer.id.clone();
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    doc.validate().unwrap();

    let cancel = AtomicBool::new(false);
    let progress = AtomicI64::new(0);
    let shot = camera_solve::openmvg::extract_shot(
        &doc,
        &layer_id,
        camera_solve::openmvg::FrameRange {
            start: 0,
            end_exclusive: 48,
            step: 16,
        },
        &scratch,
        &cancel,
        &progress,
    )
    .unwrap();
    assert_eq!(shot.views.len(), 3);
    assert_eq!(progress.load(Ordering::Acquire), 3);
    assert_eq!(shot.size, [16, 12]);
    assert_eq!(
        shot.views.iter().map(|v| v.comp_frame).collect::<Vec<_>>(),
        [0, 16, 32]
    );
    assert_eq!(shot.views[0].source.pts, Time::new(0, 1).unwrap());
    assert_eq!(shot.views[1].source.pts, Time::new(2, 3).unwrap());
    assert!(shot
        .views
        .iter()
        .all(|v| shot.images.join(&v.name).is_file()));

    // Independent fixture: twelve known 3D points are projected through three
    // known pinhole cameras, so expected reprojection error is exactly zero.
    let cameras = [[0., 0., 0.], [1., 0., 0.], [2., 0., 0.]];
    let views: Vec<_> = shot
        .views
        .iter()
        .enumerate()
        .map(|(i, v)| {
            serde_json::json!({
                "key": i, "value": {"ptr_wrapper": {"data": {
                    "filename": v.name, "id_view": i, "id_pose": i, "id_intrinsic": 0,
                    "width": 16, "height": 12
                }}}
            })
        })
        .collect();
    let poses: Vec<_> = cameras
        .iter()
        .enumerate()
        .map(|(i, c)| {
            serde_json::json!({
                "key": i, "value": {"rotation": [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]], "center": c}
            })
        })
        .collect();
    let mut structure = Vec::new();
    for i in 0..12 {
        // Keep the first point visible through all three frames so the review
        // candidate is genuinely trackable; the remaining fixture points
        // retain a broader depth range for the independent solve checks.
        let point = if i == 0 {
            [1.0, 0.0, 100.0]
        } else {
            [i as f64 * 0.03, (i % 4) as f64 * 0.02, 10. + (i % 3) as f64]
        };
        let obs: Vec<_> = cameras.iter().enumerate().map(|(view_id, center)| serde_json::json!({
            "key": view_id, "value": {"x": [100. * (point[0] - center[0]) / point[2] + 8., 100. * point[1] / point[2] + 6.]}
        })).collect();
        structure.push(serde_json::json!({"key": i, "value": {"X": point, "observations": obs}}));
    }
    let sfm = serde_json::json!({
        "views": views,
        "extrinsics": poses,
        "intrinsics": [{"key": 0, "value": {"polymorphic_name": "pinhole_radial_k3", "ptr_wrapper": {"data": {
            "focal_length": 100., "principal_point": [8., 6.], "disto_k3": [0.,0.,0.]
        }}}}],
        "structure": structure
    });
    let result = camera_solve::openmvg::parse_scene(
        &sfm,
        &shot,
        &doc,
        camera_solve::openmvg::SolveRequest {
            source_revision: 0,
            layer: layer_id.clone(),
            name: "known fixture".into(),
            requested_frames: 3,
        },
    )
    .unwrap();
    assert_eq!(result.poses.len(), 3);
    assert_eq!(result.diagnostics.landmarks, 12);
    assert_eq!(result.diagnostics.solved_frames, 3);
    assert!(result.diagnostics.maximum_baseline >= 2.);
    assert!(result.diagnostics.median_parallax_angle_degrees > 0.1);
    assert!(result.diagnostics.maximum_reprojection_error < 1e-9);
    assert_eq!(result.features.len(), 1);
    assert_eq!(result.features[0].id, 0);
    assert_eq!(result.features[0].observed_frames, 3);
    assert_eq!(result.features[0].reference_frame, 0);
    assert!(result.features[0].reference_pixel[0].is_finite());
    assert_eq!(result.features[0].observations.len(), 3);
    assert_eq!(result.features[0].observations[0].frame, 0);
    assert_eq!(result.features[0].observations[2].frame, 32);
    assert!(camera_solve::apply(&doc, &result).is_ok());

    let rejected = camera_solve::openmvg::parse_scene_with_quality(
        &sfm,
        &shot,
        &doc,
        camera_solve::openmvg::SolveRequest {
            source_revision: 0,
            layer: layer_id.clone(),
            name: "too sparse fixture".into(),
            requested_frames: 3,
        },
        camera_solve::openmvg::QualitySettings {
            minimum_points_per_frame: 13,
            minimum_spatial_cells: 1,
            minimum_frame_coverage: 0.9,
        },
    )
    .unwrap_err();
    assert!(rejected.to_string().contains("Camera solve rejected"));
    assert!(rejected.to_string().contains("minimum of 13 inlier points"));

    // Solver observations live at analysis resolution, but artist-facing
    // diagnostics must be expressed in the original source pixels.
    let mut full_resolution_shot = shot.clone();
    for view in &mut full_resolution_shot.views {
        view.source.full_size = [32, 24];
    }
    let mut one_analysis_pixel_error = sfm.clone();
    let pixel =
        &mut one_analysis_pixel_error["structure"][0]["value"]["observations"][0]["value"]["x"][0];
    *pixel = serde_json::json!(pixel.as_f64().unwrap() + 1.0);
    let scaled_result = camera_solve::openmvg::parse_scene(
        &one_analysis_pixel_error,
        &full_resolution_shot,
        &doc,
        camera_solve::openmvg::SolveRequest {
            source_revision: 0,
            layer: layer_id.clone(),
            name: "source-resolution diagnostics".into(),
            requested_frames: 3,
        },
    )
    .unwrap();
    assert!(
        (scaled_result.diagnostics.maximum_reprojection_error - 2.0).abs() < 1e-4,
        "expected one analysis pixel to report as two source pixels: {:#?}",
        scaled_result.diagnostics
    );

    // A tiny but nonzero reconstructed baseline used to pass the baseline-only
    // degeneracy check despite providing effectively no triangulation depth.
    let mut weak_parallax = sfm.clone();
    let tiny_cameras = [[0., 0., 0.], [1e-5, 0., 0.], [2e-5, 0., 0.]];
    for (index, pose) in weak_parallax["extrinsics"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        pose["value"]["center"] = serde_json::json!(tiny_cameras[index]);
    }
    for point_entry in weak_parallax["structure"].as_array_mut().unwrap() {
        let point = point_entry["value"]["X"].as_array().unwrap();
        let point = [
            point[0].as_f64().unwrap(),
            point[1].as_f64().unwrap(),
            point[2].as_f64().unwrap(),
        ];
        for observation in point_entry["value"]["observations"].as_array_mut().unwrap() {
            let view = observation["key"].as_u64().unwrap() as usize;
            let center = tiny_cameras[view];
            observation["value"]["x"] = serde_json::json!([
                100. * (point[0] - center[0]) / point[2] + 8.,
                100. * point[1] / point[2] + 6.
            ]);
        }
    }
    let error = camera_solve::openmvg::parse_scene(
        &weak_parallax,
        &shot,
        &doc,
        camera_solve::openmvg::SolveRequest {
            source_revision: 0,
            layer: layer_id.clone(),
            name: "weak parallax fixture".into(),
            requested_frames: 3,
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("less than 0.1 degrees median"));

    let oversized = camera_solve::openmvg::extract_shot(
        &doc,
        &layer_id,
        camera_solve::openmvg::FrameRange {
            start: 0,
            end_exclusive: 1000,
            step: 1,
        },
        &scratch.join("second"),
        &cancel,
        &AtomicI64::new(0),
    );
    assert!(oversized.is_err());
    std::fs::remove_dir_all(&scratch).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn openmvg_runtime_discovery_never_falls_back_to_a_fake_backend() {
    let root = std::env::temp_dir().join(format!("afs-empty-openmvg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    assert!(camera_solve::openmvg::Toolchain::from_root(&root).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires native GPU support and an OpenMVG 2.1 runtime; run with AFS_OPENMVG_RUNTIME set"]
fn openmvg_gpu_end_to_end_reconstructs_a_known_translating_camera() {
    use aetherflow_headless::camera_solve::openmvg::{self, ExtractedShot, InputView, Options};
    use image::{Rgb, RgbImage};
    use std::{
        path::{Path, PathBuf},
        process::Command,
        sync::{
            atomic::{AtomicBool, AtomicI64, Ordering},
            Mutex,
        },
        time::Instant,
    };

    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    let _serial = TEST_LOCK.lock().unwrap();
    let runtime = PathBuf::from(
        std::env::var_os("AFS_OPENMVG_RUNTIME")
            .expect("set AFS_OPENMVG_RUNTIME to an OpenMVG 2.1 runtime directory"),
    );
    let tools = openmvg::Toolchain::from_root(&runtime).unwrap();
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let root =
        std::env::temp_dir().join(format!("afs-openmvg-e2e-{}-{unique}", std::process::id()));
    let images = root.join("images");
    std::fs::create_dir_all(&images).unwrap();

    // A deterministic 3D point cloud projects through eight calibrated,
    // parallel cameras with known lateral translation. Each point carries a
    // stable, high-contrast patch so matches are independent of the solver.
    let mut views = Vec::new();
    for frame in 0..8 {
        let camera_x = -0.72 + f64::from(frame) * 0.205;
        let mut image = RgbImage::from_pixel(640, 360, Rgb([22, 24, 28]));
        for point_id in 0..260_u32 {
            let x = (f64::from((point_id * 37) % 101) / 50. - 1.) * 2.35;
            let y = (f64::from((point_id * 61) % 97) / 48. - 1.) * 1.5;
            let z = 3.6 + f64::from((point_id * 17) % 53) / 53. * 4.8;
            let px = (520. * (x - camera_x) / z + 320.).round() as i32;
            let py = (520. * y / z + 180.).round() as i32;
            for dy in -4..=4 {
                for dx in -4..=4 {
                    let xx = px + dx;
                    let yy = py + dy;
                    if xx < 1 || yy < 1 || xx >= 639 || yy >= 359 {
                        continue;
                    }
                    let bits = point_id
                        .wrapping_mul(0x9e37_79b9)
                        .rotate_left(((dx + 4) * 3 + dy + 4) as u32)
                        ^ (dx * 0x045d_9f3b + dy * 0x119d_e1f3) as u32;
                    let value = if bits & 1 == 0 { 245 } else { 16 };
                    image.put_pixel(xx as u32, yy as u32, Rgb([value, value, value]));
                }
            }
        }
        let name = format!("afs_{frame:05}.png");
        image.save(images.join(&name)).unwrap();
        let time = aetherflow_headless::document::Time::new(frame as i64, 24).unwrap();
        views.push(InputView {
            name,
            comp_frame: i64::from(frame),
            source: FrameIdentity {
                requested: time,
                pts: time,
                full_size: [640, 360],
                analysis_size: [640, 360],
                pixel_aspect: 1.,
                fingerprint: "independent-known-camera-fixture".into(),
            },
        });
    }

    let shot = ExtractedShot {
        images,
        views,
        size: [640, 360],
        fingerprint: "independent-known-camera-fixture".into(),
    };
    let cancel = AtomicBool::new(false);
    let progress = AtomicI64::new(0);
    let solve_started = Instant::now();
    let output = openmvg::solve(
        &tools,
        &shot,
        &Options {
            seed_pair: ["afs_00000.png".into(), "afs_00004.png".into()],
            focal_pixels: 520.,
            sequence_overlap: 4,
        },
        &root.join("solve"),
        &cancel,
        &progress,
    )
    .unwrap();
    let solve_elapsed_ms = solve_started.elapsed().as_millis();
    let solver_log = std::fs::read_to_string(&output.log).unwrap();
    let stage_timings = solver_log
        .lines()
        .filter(|line| line.contains("completed ") || line.contains("elapsed_ms="))
        .collect::<Vec<_>>();
    eprintln!("OpenMVG GPU solve stages:\n{}", stage_timings.join("\n"));
    assert!(
        stage_timings.iter().any(|line| line.contains("GPU VLFeat"))
            && stage_timings
                .iter()
                .any(|line| line.contains("GPU OpenMVG AUTO matching")),
        "solver log must include both GPU image stages"
    );
    assert_eq!(progress.load(Ordering::Acquire), 100);
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output.scene_json).unwrap()).unwrap();
    let document = editor::demo();
    let result = openmvg::parse_scene(
        &value,
        &shot,
        &document,
        openmvg::SolveRequest {
            source_revision: 1,
            layer: document.composition().layers[0].id.clone(),
            name: "GPU end-to-end fixture".into(),
            requested_frames: 8,
        },
    )
    .unwrap();
    eprintln!(
        "OpenMVG 2.1 synthetic solve: {}/{} views, {} landmarks, median {:.3}px, p95 {:.3}px, max {:.3}px, baseline {:.3} scene units",
        result.diagnostics.solved_frames,
        result.diagnostics.requested_frames,
        result.diagnostics.landmarks,
        result.diagnostics.median_reprojection_error,
        result.diagnostics.p95_reprojection_error,
        result.diagnostics.maximum_reprojection_error,
        result.diagnostics.maximum_baseline,
    );
    assert!(
        result.diagnostics.solved_frames >= 6,
        "{:#?}",
        result.diagnostics
    );
    assert!(
        result.diagnostics.median_reprojection_error < 2.0,
        "{:#?}",
        result.diagnostics
    );
    assert!(
        result.diagnostics.p95_reprojection_error < 5.0,
        "{:#?}",
        result.diagnostics
    );
    assert!(result.diagnostics.has_parallax);

    fn elapsed_field(line: &str, field: &str) -> Option<u64> {
        let (_, tail) = line.split_once(field)?;
        let digits = tail
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>();
        digits.parse().ok()
    }
    fn completed_ms(line: &str) -> Option<u64> {
        let (_, tail) = line.split_once("completed successfully in ")?;
        let digits = tail
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>();
        digits.parse().ok()
    }

    // Opt-in repeated same-process profile: the solve above is the cold
    // sample, followed by three warmups and ten recorded solves over the same
    // preserved eight RGB8 inputs. This separates pipeline/cache warmup from
    // repeated steady-state feature, matching, geometry, and total timings.
    let mut profile_runs = Vec::new();
    if std::env::var("AFS_CAMERA_PROFILE_REPEATS").as_deref() == Ok("1") {
        assert!(
            std::env::var_os("AFS_CAMERA_ORACLE_OUT").is_some(),
            "repeated Camera profiling requires AFS_CAMERA_ORACLE_OUT so the run is retained"
        );
        for index in 0..13 {
            let phase = if index < 3 { "warmup" } else { "measured" };
            let profile_root = root.join(format!("profile-{index:02}"));
            let sample_cancel = AtomicBool::new(false);
            let sample_progress = AtomicI64::new(0);
            let started = Instant::now();
            let sample_output = openmvg::solve(
                &tools,
                &shot,
                &Options {
                    seed_pair: ["afs_00000.png".into(), "afs_00004.png".into()],
                    focal_pixels: 520.,
                    sequence_overlap: 4,
                },
                &profile_root,
                &sample_cancel,
                &sample_progress,
            )
            .unwrap();
            let elapsed_ms = started.elapsed().as_millis() as u64;
            assert_eq!(sample_progress.load(Ordering::Acquire), 100);
            let log = std::fs::read_to_string(&sample_output.log).unwrap();
            let lines = log
                .lines()
                .filter(|line| line.contains("completed ") || line.contains("elapsed_ms="))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let feature_ms = lines
                .iter()
                .find(|line| line.contains("GPU VLFeat"))
                .and_then(|line| elapsed_field(line, "elapsed_ms="))
                .expect("profile run records GPU feature extraction time");
            let matching_ms = lines
                .iter()
                .find(|line| line.contains("GPU OpenMVG AUTO matching"))
                .and_then(|line| elapsed_field(line, "elapsed_ms="))
                .expect("profile run records GPU matching time");
            let feature_line = lines
                .iter()
                .find(|line| line.contains("GPU VLFeat"))
                .expect("feature extraction timing line");
            let external_completed_ms = lines
                .iter()
                .filter_map(|line| completed_ms(line))
                .sum::<u64>();
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&sample_output.scene_json).unwrap()).unwrap();
            let profile_document = editor::demo();
            let profile_result = openmvg::parse_scene(
                &value,
                &shot,
                &profile_document,
                openmvg::SolveRequest {
                    source_revision: 1,
                    layer: profile_document.composition().layers[0].id.clone(),
                    name: "GPU end-to-end fixture profile".into(),
                    requested_frames: 8,
                },
            )
            .unwrap();
            assert_eq!(profile_result.diagnostics.solved_frames, 8);
            assert_eq!(
                profile_result.diagnostics.landmarks,
                result.diagnostics.landmarks
            );
            assert!(profile_result.diagnostics.median_reprojection_error < 2.0);
            assert!(profile_result.diagnostics.p95_reprojection_error < 5.0);
            let other_ms = elapsed_ms.saturating_sub(feature_ms + matching_ms);
            eprintln!(
                "Camera profile {phase} {index}: total={elapsed_ms}ms feature={feature_ms}ms match={matching_ms}ms other={other_ms}ms"
            );
            profile_runs.push(serde_json::json!({
                "index": index,
                "phase": phase,
                "solve_elapsed_ms": elapsed_ms,
                "gpu_feature_ms": feature_ms,
                "gpu_matching_ms": matching_ms,
                "gpu_feature_substages_ms": {
                    "first_view": elapsed_field(feature_line, "first_view_ms="),
                    "later_views": elapsed_field(feature_line, "later_views_ms="),
                    "decode": elapsed_field(feature_line, "decode_ms="),
                    "scale_space": elapsed_field(feature_line, "scale_space_ms="),
                    "localization": elapsed_field(feature_line, "localization_ms="),
                    "descriptors": elapsed_field(feature_line, "descriptors_ms="),
                    "serialize": elapsed_field(feature_line, "serialize_ms="),
                },
                "external_completed_ms": external_completed_ms,
                "other_in_solve_ms": other_ms,
                "quality": {
                    "solved_frames": profile_result.diagnostics.solved_frames,
                    "landmarks": profile_result.diagnostics.landmarks,
                    "median_reprojection_error_px": profile_result.diagnostics.median_reprojection_error,
                    "p95_reprojection_error_px": profile_result.diagnostics.p95_reprojection_error,
                    "maximum_reprojection_error_px": profile_result.diagnostics.maximum_reprojection_error,
                    "baseline_scene_units": profile_result.diagnostics.maximum_baseline,
                },
                "stage_log_lines": lines,
            }));
        }
    }

    if let Some(artifact_root) = std::env::var_os("AFS_CAMERA_ORACLE_OUT") {
        fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
            std::fs::create_dir_all(destination)?;
            for entry in std::fs::read_dir(source)? {
                let entry = entry?;
                let source_path = entry.path();
                let destination_path = destination.join(entry.file_name());
                if entry.file_type()?.is_dir() {
                    copy_tree(&source_path, &destination_path)?;
                } else if entry.file_type()?.is_file() {
                    std::fs::copy(source_path, destination_path)?;
                }
            }
            Ok(())
        }
        fn sha256_file(path: &Path) -> String {
            let output = Command::new("shasum")
                .args(["-a", "256"])
                .arg(path)
                .output()
                .unwrap_or_else(|error| panic!("cannot hash {}: {error}", path.display()));
            assert!(
                output.status.success(),
                "SHA-256 failed for {}",
                path.display()
            );
            String::from_utf8(output.stdout)
                .unwrap()
                .split_whitespace()
                .next()
                .expect("shasum output contains a digest")
                .to_owned()
        }

        let artifact_root = PathBuf::from(artifact_root);
        assert!(
            !artifact_root.exists(),
            "refusing to overwrite Camera oracle artifacts at {}",
            artifact_root.display()
        );
        if let Some(parent) = artifact_root.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::create_dir(&artifact_root).unwrap();
        let preserved_run = artifact_root.join("run");
        copy_tree(&root, &preserved_run).unwrap();

        let source_paths = [
            "src/camera_solve/openmvg.rs",
            "src/camera_solve/gpu_bridge.rs",
            "src/gpu_sift.rs",
            "src/gpu_vl_sift.rs",
            "src/gpu_vl_sift_features.rs",
            "src/gpu_vl_sift_cascade.rs",
            "tests/camera_solve.rs",
            "Cargo.lock",
        ];
        let mut source_hashes = serde_json::Map::new();
        for relative in source_paths {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative);
            source_hashes.insert(relative.into(), serde_json::json!(sha256_file(&path)));
        }
        let executable = std::env::current_exe().unwrap();
        let runtime_files = [
            ("image_listing", &tools.init),
            ("pair_generator", &tools.pairs),
            ("geometric_filter", &tools.geometric_filter),
            ("incremental_sfm", &tools.incremental),
            ("scene_converter", &tools.convert),
            ("sensor_database", &tools.sensor_database),
        ];
        let mut binary_hashes = serde_json::Map::new();
        binary_hashes.insert(
            "camera_solve_test_binary".into(),
            serde_json::json!(sha256_file(&executable)),
        );
        for (name, path) in runtime_files {
            binary_hashes.insert(name.into(), serde_json::json!(sha256_file(path)));
        }
        let mut input_hashes = serde_json::Map::new();
        for entry in std::fs::read_dir(&shot.images).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "png") {
                input_hashes.insert(
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    serde_json::json!(sha256_file(&path)),
                );
            }
        }
        let gpu = aetherflow_headless::gpu_context::shared().ok();
        let profile_summary = if profile_runs.is_empty() {
            serde_json::Value::Null
        } else {
            fn summary(values: &mut [u64]) -> serde_json::Value {
                values.sort_unstable();
                let median = values[values.len() / 2];
                let p95_index = ((values.len() - 1) * 95).div_ceil(100);
                serde_json::json!({
                    "samples": values.len(),
                    "median_ms": median,
                    "p95_ms": values[p95_index],
                    "min_ms": values[0],
                    "max_ms": values[values.len() - 1],
                })
            }
            let measured = profile_runs
                .iter()
                .filter(|run| run["phase"] == "measured")
                .collect::<Vec<_>>();
            assert_eq!(
                measured.len(),
                10,
                "profile must retain ten measured solves"
            );
            let collect = |key: &str| {
                measured
                    .iter()
                    .map(|run| run[key].as_u64().unwrap())
                    .collect::<Vec<_>>()
            };
            let cold_feature_line = stage_timings
                .iter()
                .find(|line| line.contains("GPU VLFeat"));
            serde_json::json!({
                "cold_sample": {
                    "solve_elapsed_ms": solve_elapsed_ms,
                    "gpu_feature_ms": stage_timings.iter().find(|line| line.contains("GPU VLFeat")).and_then(|line| elapsed_field(line, "elapsed_ms=")),
                    "gpu_matching_ms": stage_timings.iter().find(|line| line.contains("GPU OpenMVG AUTO matching")).and_then(|line| elapsed_field(line, "elapsed_ms=")),
                    "gpu_feature_substages_ms": {
                        "first_view": cold_feature_line.and_then(|line| elapsed_field(line, "first_view_ms=")),
                        "later_views": cold_feature_line.and_then(|line| elapsed_field(line, "later_views_ms=")),
                        "decode": cold_feature_line.and_then(|line| elapsed_field(line, "decode_ms=")),
                        "scale_space": cold_feature_line.and_then(|line| elapsed_field(line, "scale_space_ms=")),
                        "localization": cold_feature_line.and_then(|line| elapsed_field(line, "localization_ms=")),
                        "descriptors": cold_feature_line.and_then(|line| elapsed_field(line, "descriptors_ms=")),
                        "serialize": cold_feature_line.and_then(|line| elapsed_field(line, "serialize_ms=")),
                    },
                    "external_completed_ms": stage_timings.iter().filter_map(|line| completed_ms(line)).sum::<u64>(),
                    "quality": {
                        "solved_frames": result.diagnostics.solved_frames,
                        "landmarks": result.diagnostics.landmarks,
                        "median_reprojection_error_px": result.diagnostics.median_reprojection_error,
                        "p95_reprojection_error_px": result.diagnostics.p95_reprojection_error,
                        "maximum_reprojection_error_px": result.diagnostics.maximum_reprojection_error,
                    },
                    "stage_log_lines": stage_timings,
                },
                "warmup_count": 3,
                "measured_count": measured.len(),
                "measured_summary": {
                    "solve": summary(&mut collect("solve_elapsed_ms")),
                    "gpu_feature_extraction": summary(&mut collect("gpu_feature_ms")),
                    "gpu_auto_matching": summary(&mut collect("gpu_matching_ms")),
                    "other_in_solve": summary(&mut collect("other_in_solve_ms")),
                    "external_completed_stages": summary(&mut collect("external_completed_ms")),
                    "gpu_scale_space": summary(&mut measured.iter().map(|run| run["gpu_feature_substages_ms"]["scale_space"].as_u64().unwrap()).collect::<Vec<_>>()),
                    "gpu_descriptors": summary(&mut measured.iter().map(|run| run["gpu_feature_substages_ms"]["descriptors"].as_u64().unwrap()).collect::<Vec<_>>()),
                },
                "runs": profile_runs,
            })
        };
        let report = serde_json::json!({
            "test": "openmvg_gpu_end_to_end_reconstructs_a_known_translating_camera",
            "result": "pass",
            "command": "sh tools/cargo.sh test --offline --locked --test camera_solve openmvg_gpu_end_to_end_reconstructs_a_known_translating_camera -- --ignored --nocapture",
            "working_directory": std::env::current_dir().unwrap().display().to_string(),
            "runtime_root": runtime.display().to_string(),
            "environment": {
                "AFS_OPENMVG_RUNTIME": runtime.display().to_string(),
                "AFS_CAMERA_ORACLE_OUT": artifact_root.display().to_string(),
                "AFS_CAMERA_PROFILE_REPEATS": std::env::var("AFS_CAMERA_PROFILE_REPEATS").ok(),
                "OMP_NUM_THREADS": std::env::var("OMP_NUM_THREADS").ok(),
                "LC_ALL": std::env::var("LC_ALL").ok(),
            },
            "runtime_manifest_sha256": runtime.join("MANIFEST.json").is_file().then(|| sha256_file(&runtime.join("MANIFEST.json"))),
            "gpu_adapter": gpu.map(|context| serde_json::json!({
                "name": context.adapter_info.name,
                "backend": format!("{:?}", context.adapter_info.backend),
                "device_type": format!("{:?}", context.adapter_info.device_type),
            })),
            "fixture": { "views": 8, "width": 640, "height": 360, "overlap": 4, "seed_pair": [0, 4] },
            "quality": {
                "solved_frames": result.diagnostics.solved_frames,
                "requested_frames": result.diagnostics.requested_frames,
                "landmarks": result.diagnostics.landmarks,
                "median_reprojection_error_px": result.diagnostics.median_reprojection_error,
                "p95_reprojection_error_px": result.diagnostics.p95_reprojection_error,
                "maximum_reprojection_error_px": result.diagnostics.maximum_reprojection_error,
                "baseline_scene_units": result.diagnostics.maximum_baseline,
            },
            "solve_elapsed_ms": solve_elapsed_ms,
            "stage_log_lines": stage_timings,
            "repeated_profile": profile_summary,
            "input_png_sha256": input_hashes,
            "source_sha256": source_hashes,
            "binary_sha256": binary_hashes,
            "preserved_run_relative_path": "run/",
        });
        std::fs::write(
            artifact_root.join("report.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
#[ignore = "requires scene.json from tools/camera/test_sandbox_helper_native.py"]
fn native_sandbox_scene_passes_the_host_camera_quality_parser() {
    use aetherflow_headless::camera_solve::openmvg::{
        self, ExtractedShot, InputView, QualitySettings, SolveRequest,
    };
    let scene_path = std::env::var_os("AFS_CAMERA_SCENE")
        .expect("set AFS_CAMERA_SCENE to the successful native helper scene.json");
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(scene_path).unwrap()).unwrap();
    let doc = editor::demo();
    let views = (0..8)
        .map(|index| {
            let time = Time::new(index, 24).unwrap();
            InputView {
                name: format!("afs_{index:05}.png"),
                comp_frame: index,
                source: FrameIdentity {
                    requested: time,
                    pts: time,
                    // The helper receives a 640x360 proxy from a 1280x720
                    // source; both spaces are retained explicitly in the solve.
                    full_size: [1280, 720],
                    analysis_size: [640, 360],
                    pixel_aspect: 1.,
                    fingerprint: "native-helper-synthetic-v1".into(),
                },
            }
        })
        .collect();
    let shot = ExtractedShot {
        images: std::path::PathBuf::new(),
        views,
        size: [640, 360],
        fingerprint: "native-helper-synthetic-v1".into(),
    };
    let result = openmvg::parse_scene_with_quality(
        &scene,
        &shot,
        &doc,
        SolveRequest {
            source_revision: 1,
            layer: doc.composition().layers[0].id.clone(),
            name: "Native sandbox acceptance".into(),
            requested_frames: 8,
        },
        QualitySettings::default(),
    )
    .unwrap();
    assert_eq!(
        result
            .poses
            .iter()
            .map(|pose| pose.frame)
            .collect::<Vec<_>>(),
        (0..8).collect::<Vec<_>>(),
        "the host parser must retain every sampled frame"
    );
    assert!(result.diagnostics.has_parallax, "{:#?}", result.diagnostics);
    assert!(
        result.diagnostics.landmarks >= 32,
        "{:#?}",
        result.diagnostics
    );
    let raw_analysis_focal = scene["intrinsics"][0]["value"]["ptr_wrapper"]["data"]["focal_length"]
        .as_f64()
        .unwrap();
    assert_eq!(result.source_size, [1280, 720]);
    assert_eq!(result.analysis_size, [640, 360]);
    assert!(
        (result.intrinsics.focal[0] - raw_analysis_focal).abs() < 1e-9,
        "the helper calibration must remain in the recorded 640x360 analysis space"
    );

    // The camera consumer must use analysis-space calibration even when the
    // decoded source is larger. Compare with the equivalent 640x360 source
    // reference, converting only the source-space observation coordinates.
    let (doc, fixture_solve, path) = fixture();
    let mut result = result;
    result.layer = fixture_solve.layer.clone();
    result.source_fingerprint = fixture_solve.source_fingerprint.clone();
    for pose in &mut result.poses {
        pose.source.fingerprint = result.source_fingerprint.clone();
    }
    let (source_camera_doc, source_camera_id) = camera_solve::apply(&doc, &result).unwrap();
    let mut reference = result.clone();
    reference.source_size = [640, 360];
    for pose in &mut reference.poses {
        pose.source.full_size = [640, 360];
    }
    for feature in &mut reference.features {
        for coordinate in &mut feature.reference_pixel {
            *coordinate *= 0.5;
        }
        for observation in &mut feature.observations {
            for coordinate in &mut observation.pixel {
                *coordinate *= 0.5;
            }
        }
    }
    let (reference_camera_doc, reference_camera_id) =
        camera_solve::apply(&doc, &reference).unwrap();
    let source_camera = source_camera_doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == source_camera_id)
        .unwrap()
        .camera
        .as_ref()
        .unwrap();
    let reference_camera = reference_camera_doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == reference_camera_id)
        .unwrap()
        .camera
        .as_ref()
        .unwrap();
    assert!((source_camera.zoom - reference_camera.zoom).abs() < 1e-9);
    for (source, reference) in source_camera
        .projection_offset
        .iter()
        .zip(reference_camera.projection_offset)
    {
        assert!((*source - reference).abs() < 1e-9);
    }
    let anchor = result
        .features
        .first()
        .map_or([0.0, 0.0, -10.0], |feature| {
            [
                feature.position[0],
                feature.position[1],
                -feature.position[2],
            ]
        });
    let projected_source = aetherflow_headless::scene3d::project_point(
        &source_camera_doc,
        anchor,
        Time::new(0, 24).unwrap(),
    )
    .unwrap()
    .unwrap();
    let projected_reference = aetherflow_headless::scene3d::project_point(
        &reference_camera_doc,
        anchor,
        Time::new(0, 24).unwrap(),
    )
    .unwrap()
    .unwrap();
    assert!(
        (projected_source[0] - projected_reference[0]).abs() < 1e-9
            && (projected_source[1] - projected_reference[1]).abs() < 1e-9,
        "the same reconstructed 3D anchor must project identically for source and analysis sizes"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn tracked_null_and_solid_share_one_camera_and_round_trip() {
    use camera_solve::{AttachmentKind, FeatureCandidate, FeatureObservation};
    let (doc, mut solve, path) = fixture();
    let _source = TempSource(path);
    for pose in &mut solve.poses {
        pose.center[2] = -100.;
        pose.rotation = [0.; 3];
    }
    let points = [
        [-10., -10., 0.],
        [10., -10., 0.],
        [0., 20., 15.],
        [0., -10., 0.],
    ];
    for (index, position) in points.into_iter().enumerate() {
        solve.features.push(FeatureCandidate {
            id: index as u64 + 1,
            position,
            reference_frame: 0,
            reference_pixel: [320., 180.],
            observed_frames: 3,
            occupied_regions: 1,
            median_reprojection_error: 0.,
            observations: vec![FeatureObservation {
                frame: 0,
                pixel: [320., 180.],
            }],
        });
    }
    let aligned = camera_solve::with_ground_plane(&solve, 0, &[1, 2, 3]).unwrap();
    let (grounded, _) = camera_solve::apply(&doc, &aligned).unwrap();
    let (original, _) = camera_solve::apply(&doc, &solve).unwrap();
    let stored = camera_solve::read(&grounded).pop().unwrap();
    assert!(stored.ground.is_some());
    for id in 1..=3 {
        let (next, null_id) =
            camera_solve::create_attachment(&grounded, &stored, 0, &[id], AttachmentKind::Null)
                .unwrap();
        let ground = next
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == null_id)
            .unwrap()
            .object_transform
            .as_ref()
            .unwrap()
            .position;
        assert!(ground[1].abs() < 1e-8, "{ground:?}");
        let [x, y, z] = points[id as usize - 1];
        for frame in [0, 12, 24] {
            let time = Time::new(frame, 24).unwrap();
            let project = aetherflow_headless::scene3d::project_point;
            let a = project(&grounded, ground, time).unwrap().unwrap();
            let b = project(&original, [x, y, -z], time).unwrap().unwrap();
            assert!(
                a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-8),
                "{a:?} vs {b:?}"
            );
        }
    }
    assert!(
        camera_solve::create_attachment(&doc, &solve, 0, &[1, 2, 4], AttachmentKind::Solid)
            .is_err()
    );
    assert!(camera_solve::create_attachment(&doc, &solve, 12, &[1], AttachmentKind::Null).is_err());
    assert!(
        camera_solve::create_attachment(&doc, &solve, 0, &[1, 1], AttachmentKind::Null).is_err()
    );
    let (placed, null_id) =
        camera_solve::create_attachment(&doc, &solve, 0, &[1], AttachmentKind::Null).unwrap();
    let mut session = Session::new(doc).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: placed.clone(),
            }],
        )
        .unwrap();
    session.undo(1).unwrap();
    assert!(session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .all(|layer| layer.camera.is_none() && layer.id != null_id));

    let reopened = Document::parse(&serde_json::to_vec(&placed).unwrap()).unwrap();
    let stored = &camera_solve::read(&reopened)[0];
    let (next, solid_id) =
        camera_solve::create_attachment(&reopened, stored, 0, &[1, 2, 3], AttachmentKind::Solid)
            .unwrap();
    let layers = &next.composition().layers;
    assert_eq!(
        layers.iter().filter(|layer| layer.camera.is_some()).count(),
        1
    );
    let null = layers.iter().find(|layer| layer.id == null_id).unwrap();
    assert_eq!(null.kind, "null");
    assert_eq!(
        null.object_transform.as_ref().unwrap().position,
        [-10., -10., 0.]
    );
    let solid = layers.iter().find(|layer| layer.id == solid_id).unwrap();
    assert!(solid.scene_3d && solid.spatial_coordinates);
    let transform = solid.object_transform.as_ref().unwrap();
    assert_eq!(transform.position, [0., 0., -5.]);
    assert!((transform.rotation[0] - (-0.5_f64).atan().to_degrees()).abs() < 1e-8);
    assert_eq!(&transform.rotation[1..], &[0., 0.]);
    for (frame, x, z) in [(0, 0., 100.), (12, 2., 100.), (24, 4., 100.)] {
        let projected = aetherflow_headless::scene3d::project_point(
            &next,
            transform.position,
            Time::new(frame, 24).unwrap(),
        )
        .unwrap()
        .unwrap();
        assert!((projected[0] - (320. - 900. * x / (z + 5.))).abs() < 1e-8);
        assert!((projected[1] - 180.).abs() < 1e-8);
    }
}

#[test]
#[ignore = "requires native Metal for the resident scene compositor"]
fn tracked_shadow_catcher_is_transparent_until_occluded_on_gpu() {
    use camera_solve::{AttachmentKind, FeatureCandidate};
    let (doc, mut solve, path) = fixture();
    let _source = TempSource(path);
    for pose in &mut solve.poses {
        pose.center[2] = -100.;
        pose.rotation = [0.; 3];
    }
    for (index, position) in [[-20., -20., 0.], [20., -20., 0.], [0., 40., 0.]]
        .into_iter()
        .enumerate()
    {
        solve.features.push(FeatureCandidate {
            id: index as u64 + 1,
            position,
            reference_frame: 0,
            reference_pixel: [320., 180.],
            observed_frames: 3,
            occupied_regions: 1,
            median_reprojection_error: 0.,
            observations: vec![],
        });
    }
    let (mut doc, receiver) =
        camera_solve::create_attachment(&doc, &solve, 0, &[1, 2, 3], AttachmentKind::ShadowCatcher)
            .unwrap();
    for layer in &mut doc.composition_mut().layers {
        if layer.camera.is_none() && layer.light.is_none() && layer.id != receiver {
            layer.visible = false;
        }
    }
    let render = |doc: &Document| {
        aetherflow_headless::render::at_time_gpu_cancelable(doc, Time::new(0, 1).unwrap(), &|| {
            false
        })
        .unwrap()
        .readback_image()
        .unwrap()
    };
    let clear = render(&doc);
    assert!(clear.pixels.iter().all(|pixel| pixel[3] == 0.));
    let (mut doc, caster) = aetherflow_headless::primitives::add(&doc, "sphere").unwrap();
    let caster = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == caster)
        .unwrap();
    caster.size = [8.; 2];
    caster.spatial_coordinates = true;
    caster.object_transform.as_mut().unwrap().position = [0., 0., 20.];
    aetherflow_headless::editor::feature(&mut doc, "spatial-coordinates.v1");
    let light = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.light.is_some())
        .unwrap();
    light.object_transform.as_mut().unwrap().rotation[1] = 35.;
    let shadow = render(&doc);
    let light = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.light.is_some())
        .unwrap();
    light.light.as_mut().unwrap().shadows = false;
    let unshadowed = render(&doc);
    assert!(shadow
        .pixels
        .iter()
        .zip(unshadowed.pixels)
        .any(|(a, b)| a == &[0., 0., 0., 1.] && b == [0.; 4]));
}
