//! Test-only end-to-end Roto acceptance runner. It must be copied into a
//! temporary app's Contents/MacOS directory so the production broker resolves
//! the signed helper and enrollment from that app layout.
use aetherflow_headless::{
    plugin_api::{self, PluginExecutionPolicy},
    roto, roto_broker, roto_runtime, storage,
};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

fn required_arg(args: &mut impl Iterator<Item = String>, name: &str) -> Result<PathBuf, String> {
    args.next()
        .map(PathBuf::from)
        .ok_or_else(|| format!("missing {name} argument"))
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let project_path = required_arg(&mut args, "project path")?;
    let frame_map_path = required_arg(&mut args, "frame map path")?;
    let output_root_arg = required_arg(&mut args, "output root")?;
    if args.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    fs::create_dir_all(&output_root_arg).map_err(|error| error.to_string())?;
    let output_root = output_root_arg
        .canonicalize()
        .map_err(|error| error.to_string())?;

    plugin_api::initialize_plugin_execution_policy(PluginExecutionPolicy::MacOsSandboxRequired)
        .map_err(|error| error.to_string())?;
    let capability = roto_broker::capability_status().map_err(|error| error.to_string())?;
    let frame_map: Value =
        serde_json::from_slice(&fs::read(&frame_map_path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let mut doc = storage::open(&project_path).map_err(|error| error.to_string())?;
    let source_layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == "solid-1")
        .ok_or("fixture source layer solid-1 is missing")?;
    if source_layer.source.as_deref() != Some("img7330-source") {
        return Err("fixture source layer is no longer bound to IMG_7330 footage".into());
    }
    let source = doc
        .assets
        .iter()
        .find(|asset| asset.id == "img7330-source")
        .ok_or("fixture footage asset is missing")?;
    let expected_source = frame_map["source"]
        .as_str()
        .ok_or("frame map source missing")?;
    if source.path.as_deref() != Some(expected_source) || !Path::new(expected_source).is_file() {
        return Err("project source path differs from the reviewed footage fixture".into());
    }
    let samples = frame_map["samples"]
        .as_array()
        .ok_or("frame map samples missing")?;
    if samples.len() < 24 {
        return Err("frame map does not contain 24 samples".into());
    }

    let mut object = roto::new(&doc, "solid-1", 0).map_err(|error| error.to_string())?;
    object.first = 0;
    object.last = 23;
    object.seed = 0;
    object.band = 6.0;
    let point = |x: f64, y: f64| [x * 6.0, y * 6.0];
    object.strokes = vec![roto::Stroke {
        id: "lamp-foreground-seed".into(),
        frame: 0,
        mode: "foreground".into(),
        radius: 72.0,
        points: vec![point(230.0, 70.0), point(250.0, 160.0)],
    }];
    for (index, (x, y)) in [
        (140.0, 150.0),
        (330.0, 160.0),
        (250.0, 240.0),
        (150.0, 30.0),
    ]
    .into_iter()
    .enumerate()
    {
        object.strokes.push(roto::Stroke {
            id: format!("outside-background-{index}"),
            frame: 0,
            mode: "background".into(),
            radius: 72.0,
            points: vec![point(x, y)],
        });
    }

    let project_dir = output_root.join("project");
    let asset_dir = project_dir.join("Media");
    fs::create_dir_all(&asset_dir).map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    let completed = roto_runtime::analyze(
        &doc,
        object,
        roto_runtime::Analysis {
            first: 0,
            last: 23,
            seed: 0,
            reverse: false,
            device: "cpu",
            assets_dir: &asset_dir,
        },
        Arc::new(AtomicBool::new(false)),
        |message| eprintln!("Roto: {message}"),
    )
    .map_err(|error| error.to_string())?;
    let inference_seconds = started.elapsed().as_secs_f64();
    if completed.object.frames.len() != 24 {
        return Err(format!(
            "expected 24 frames, got {}",
            completed.object.frames.len()
        ));
    }
    if completed.assets.len() != 48 {
        return Err(format!(
            "expected 48 matte assets, got {}",
            completed.assets.len()
        ));
    }

    // Match Studio's analysis commit: add returned project assets, replace the
    // prior object with the completed object, then validate before editing it.
    doc.assets.extend(completed.assets);
    let mut objects = roto::read(&doc);
    objects.retain(|existing| existing.id != completed.object.id);
    objects.push(completed.object);
    roto::store(&mut doc, &objects).map_err(|error| error.to_string())?;
    doc.validate().map_err(|error| error.to_string())?;

    let mut objects = roto::read(&doc);
    let object = objects
        .iter_mut()
        .find(|object| object.layer == "solid-1")
        .ok_or("committed Roto object is missing")?;
    roto::freeze(&doc, object).map_err(|error| error.to_string())?;
    roto::store(&mut doc, &objects).map_err(|error| error.to_string())?;
    doc.validate().map_err(|error| error.to_string())?;

    let project_path_out = project_dir.join("IMG_7330-roto-host-acceptance.afp");
    let mut save =
        storage::SaveTarget::new(project_path_out.clone()).map_err(|error| error.to_string())?;
    save.save(&doc, storage::Fault::None)
        .map_err(|error| error.to_string())?;
    let reopened = storage::open(&project_path_out).map_err(|error| error.to_string())?;
    reopened.validate().map_err(|error| error.to_string())?;
    let reopened_objects = roto::read(&reopened);
    let reopened_object = reopened_objects
        .iter()
        .find(|object| object.layer == "solid-1")
        .ok_or("reopened Roto object is missing")?;
    if reopened_object.frames.len() != 24
        || reopened_object.frames.iter().any(|frame| !frame.frozen)
    {
        return Err("reopened project does not contain 24 frozen frames".into());
    }

    let mut frame_metrics = Vec::new();
    for frame in &reopened_object.frames {
        let sample = samples
            .get(frame.frame as usize)
            .ok_or("frame-map sample missing")?;
        let expected_pts = sample["ptsSeconds"].as_f64().ok_or("sample PTS missing")?;
        let actual_pts = frame.identity.pts.num as f64 / frame.identity.pts.den as f64;
        if (actual_pts - expected_pts).abs() > 0.002 {
            return Err(format!(
                "source PTS mismatch at frame {}: expected {expected_pts}, got {actual_pts}",
                frame.frame
            ));
        }
        if frame.size != [512, 288] {
            return Err(format!(
                "unexpected matte size at frame {}: {:?}",
                frame.frame, frame.size
            ));
        }
        for asset_id in [&frame.alpha, &frame.segmentation] {
            let asset = reopened
                .assets
                .iter()
                .find(|asset| &asset.id == asset_id)
                .ok_or("reopened project matte asset is missing")?;
            let path = Path::new(asset.path.as_deref().ok_or("matte path missing")?);
            if !path.starts_with(&project_dir)
                || roto::hash(path).map_err(|error| error.to_string())?
                    != if asset_id == &frame.alpha {
                        frame.alpha_hash.clone()
                    } else {
                        frame.segmentation_hash.clone()
                    }
            {
                return Err("matte is outside the project folder or its hash changed".into());
            }
        }
        let matte = roto::load(&reopened, frame, &reopened_object.finish)
            .map_err(|error| error.to_string())?;
        let foreground = matte.alpha.iter().filter(|value| **value >= 0.5).count();
        if foreground == 0 || matte.alpha.len() != (512 * 288) as usize {
            return Err("reopened matte is empty or has an invalid pixel count".into());
        }
        frame_metrics.push(json!({
            "frame": frame.frame,
            "requested": frame.identity.requested,
            "pts": frame.identity.pts,
            "size": frame.size,
            "foreground_pixels_alpha_ge_half": foreground,
            "alpha_asset_integrity_hash_fnv1a64": frame.alpha_hash,
            "selection_asset_integrity_hash_fnv1a64": frame.segmentation_hash,
        }));
    }

    // A deliberately broken copy proves the normal host loader rejects an
    // edited matte after reopening without modifying the accepted saved data.
    let mut corrupt = reopened.clone();
    let corrupt_objects = roto::read(&corrupt);
    let corrupt_object = corrupt_objects
        .into_iter()
        .find(|object| object.layer == "solid-1")
        .ok_or("corruption fixture object missing")?;
    let first = corrupt_object
        .frames
        .first()
        .cloned()
        .ok_or("corruption fixture frame missing")?;
    let finish = corrupt_object.finish.clone();
    let corrupt_asset = corrupt
        .assets
        .iter_mut()
        .find(|asset| asset.id == first.alpha)
        .ok_or("corruption fixture asset missing")?;
    let tampered = project_dir.join("Media/intentional-corruption.png");
    fs::write(&tampered, b"corrupt matte fixture").map_err(|error| error.to_string())?;
    corrupt_asset.path = Some(tampered.display().to_string());
    if roto::load(&corrupt, &first, &finish).is_ok() {
        return Err("host accepted a deliberately corrupted matte".into());
    }
    let _ = fs::remove_file(tampered);

    let report = json!({
        "result": "PASS",
        "scope": "production roto_runtime::analyze -> broker capability/response validation -> Studio-equivalent commit -> freeze -> save/reopen/hash validation",
        "host_identity_limit": "test-runner executable in a temporary app layout; outer app signature is not valid. Nested signed helper, host helper-enrollment hash, worker, and model are verified by production capability_status.",
        "helper_sha256": capability.helper_sha256,
        "model": "sam2.1_hiera_small / enrolled CPU backend",
        "source_project": project_path,
        "source": expected_source,
        "frames": frame_metrics,
        "asset_integrity_hash_algorithm": "FNV-1a 64-bit (non-cryptographic)",
        "inference_seconds": inference_seconds,
        "saved_project": project_path_out,
        "assets_folder": asset_dir,
        "tampered_matte_rejected": true,
        "limitations": ["No Studio UI interaction or installed signed-host acceptance was performed."],
    });
    let report_path = output_root.join("host-acceptance-report.json");
    fs::write(
        &report_path,
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
    );
    Ok(())
}
