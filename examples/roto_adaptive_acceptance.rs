//! Signed-helper acceptance using shared benchmark geometry and codec fixtures.
use aetherflow_headless::{
    document::{ProjectItem, Time},
    editor,
    plugin_api::{self, PluginExecutionPolicy},
    roto, roto_broker, roto_runtime, storage,
};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};
fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 5 {
        return Err("expected inputs.json clip-id movie-path output-root".into());
    }
    let inputs: Value = serde_json::from_slice(&fs::read(&args[1]).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let clip = inputs["clips"]
        .as_array()
        .ok_or("clips")?
        .iter()
        .find(|c| c["id"].as_str() == Some(&args[2]))
        .ok_or("clip")?;
    let n = clip["frames"].as_array().ok_or("frames")?.len() as i64;
    let fps = clip["frames"][1]["pts"][1].as_i64().ok_or("fps")?;
    let width = clip["width"].as_u64().ok_or("width")? as u32;
    let height = clip["height"].as_u64().ok_or("height")? as u32;
    let out = PathBuf::from(&args[4]);
    fs::create_dir_all(out.join("Media")).map_err(|e| e.to_string())?;
    plugin_api::initialize_plugin_execution_policy(PluginExecutionPolicy::MacOsSandboxRequired)
        .map_err(|e| e.to_string())?;
    let capability = roto_broker::capability_status().map_err(|e| e.to_string())?;
    let mut doc = editor::blank();
    doc.composition_mut().width = width;
    doc.composition_mut().height = height;
    doc.composition_mut().duration = Time::new(n, fps).map_err(|e| e.to_string())?;
    // Keep timeline and fixture source timestamps aligned.
    doc.composition_mut().fps = Time::new(fps, 1).map_err(|e| e.to_string())?;
    let l = &mut doc.composition_mut().layers[0];
    l.position = [0., 0.];
    l.size = [width as f64, height as f64];
    l.tracks.clear();
    l.source = Some("shared-plate".into());
    let id = l.id.clone();
    doc.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        id: "shared-plate".into(),
        name: "Shared plate".into(),
        kind: "video".into(),
        size: [width as f64, height as f64],
        path: Some(args[3].clone()),
        duration: Some(n as f64 / fps as f64),
        shape: None,
        color_linear: [1.; 4],
    });
    for f in ["project-items.v1", "media-sources.v1"] {
        editor::feature(&mut doc, f);
    }
    doc.validate().map_err(|e| e.to_string())?;
    let mut object = roto::new(&doc, &id, 0).map_err(|e| e.to_string())?;
    object.first = 0;
    object.last = n - 1;
    object.band = 6.;
    object.strokes = serde_json::from_value(clip["strokes"].clone()).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let done = roto_runtime::analyze(
        &doc,
        object,
        roto_runtime::Analysis {
            first: 0,
            last: n - 1,
            seed: 0,
            reverse: false,
            device: "mps",
            assets_dir: &out.join("Media"),
        },
        Arc::new(AtomicBool::new(false)),
        |s| eprintln!("{s}"),
    )
    .map_err(|e| e.to_string())?;
    let elapsed = started.elapsed().as_secs_f64();
    if done.object.frames.len() != n as usize {
        return Err("incomplete frame set".into());
    }
    doc.assets.extend(done.assets);
    roto::store(&mut doc, &[done.object]).map_err(|e| e.to_string())?;
    let mut objects = roto::read(&doc);
    roto::freeze(&doc, &mut objects[0]).map_err(|e| e.to_string())?;
    roto::store(&mut doc, &objects).map_err(|e| e.to_string())?;
    let project = out.join("adaptive.afp");
    storage::SaveTarget::new(project.clone())
        .map_err(|e| e.to_string())?
        .save(&doc, storage::Fault::None)
        .map_err(|e| e.to_string())?;
    let reopened = storage::open(&project).map_err(|e| e.to_string())?;
    reopened.validate().map_err(|e| e.to_string())?;
    let objects = roto::read(&reopened);
    let object = &objects[0];
    let mut metrics = Vec::new();
    for f in &object.frames {
        if !f.frozen || f.absent {
            return Err(
                "inferred result became an authored absent boundary or was not frozen".into(),
            );
        }
        for (asset_id, hash) in [
            (&f.alpha, &f.alpha_hash),
            (&f.segmentation, &f.segmentation_hash),
        ] {
            let a = reopened
                .assets
                .iter()
                .find(|a| &a.id == asset_id)
                .ok_or("asset")?;
            if roto::hash(std::path::Path::new(a.path.as_deref().ok_or("path")?))
                .map_err(|e| e.to_string())?
                != *hash
            {
                return Err("saved asset hash changed".into());
            }
        }
        let matte = roto::load(&reopened, f, &object.finish).map_err(|e| e.to_string())?;
        let foreground = matte.alpha.iter().filter(|v| **v >= 0.5).count();
        metrics.push(json!({"frame":f.frame,"foreground_pixels":foreground,"size":f.size,"alpha_asset":f.alpha,"selection_asset":f.segmentation}));
    }
    let report = json!({"status":"pass","clip":args[2],"helper_sha256":capability.helper_sha256,"analyze_seconds":elapsed,"scope":"signed helper, codec decode, GPU prepare, seed gate, propagation, GPU alpha, asset writes; movie encoding excluded","save_freeze_reopen":"pass","frames":metrics});
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}
