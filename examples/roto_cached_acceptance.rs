//! Native acceptance: refine persisted empty selections through the signed helper.
use aetherflow_headless::{
    plugin_api::{self, PluginExecutionPolicy},
    roto, roto_runtime, storage,
};
use std::{
    env, fs,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};
fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        return Err("expected project output-root".into());
    }
    plugin_api::initialize_plugin_execution_policy(PluginExecutionPolicy::MacOsSandboxRequired)
        .map_err(|e| e.to_string())?;
    let mut doc = storage::open(std::path::Path::new(&args[1])).map_err(|e| e.to_string())?;
    let mut object = roto::read(&doc).into_iter().next().ok_or("object")?;
    let before = object
        .frames
        .iter()
        .map(|f| {
            Ok((
                f.frame,
                roto::load(&doc, f, &object.finish)
                    .map_err(|e| e.to_string())?
                    .alpha
                    .clone(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for frame in &mut object.frames {
        frame.frozen = false;
    }
    object.strokes.push(roto::Stroke {
        id: "cached-refine-background".into(),
        frame: 0,
        mode: "known_background".into(),
        radius: 2.,
        points: vec![[4., 4.]],
    });
    let out = PathBuf::from(&args[2]);
    fs::create_dir_all(out.join("Media")).map_err(|e| e.to_string())?;
    let done = roto_runtime::analyze(
        &doc,
        object,
        roto_runtime::Analysis {
            first: 0,
            last: 11,
            seed: 0,
            reverse: false,
            device: "mps",
            assets_dir: &out.join("Media"),
        },
        Arc::new(AtomicBool::new(false)),
        |s| eprintln!("{s}"),
    )
    .map_err(|e| e.to_string())?;
    doc.assets.extend(done.assets);
    let mut object = done.object;
    if object.frames.len() != before.len() {
        return Err("refinement changed coverage".into());
    }
    let mut empty = 0;
    for (frame, (_, old)) in object.frames.iter().zip(&before) {
        if old.iter().all(|v| *v == 0.) {
            let matte = roto::load(&doc, frame, &object.finish).map_err(|e| e.to_string())?;
            if matte.alpha.iter().any(|v| *v != 0.) || frame.absent {
                return Err("cached empty result changed".into());
            }
            empty += 1;
        }
    }
    if empty != 3 {
        return Err(format!("expected 3 cached empty frames, got {empty}"));
    }
    roto::freeze(&doc, &mut object).map_err(|e| e.to_string())?;
    roto::store(&mut doc, &[object]).map_err(|e| e.to_string())?;
    let p = out.join("refined.afp");
    storage::SaveTarget::new(p.clone())
        .map_err(|e| e.to_string())?
        .save(&doc, storage::Fault::None)
        .map_err(|e| e.to_string())?;
    let reopened = storage::open(&p).map_err(|e| e.to_string())?;
    reopened.validate().map_err(|e| e.to_string())?;
    for f in roto::read(&reopened)[0].frames.iter() {
        if !f.frozen || f.absent {
            return Err("refined frame persistence changed".into());
        }
    }
    let report = serde_json::json!({"status":"pass","cached_empty_frames":empty,"refine_only":"pass","save_freeze_reopen":"pass"});
    fs::write(out.join("report.json"), report.to_string()).map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}
