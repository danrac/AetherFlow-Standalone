//! Import a real WAN MP4 into its generator and verify retained timeline output.
use aetherflow_headless::{
    document::Document,
    editor, generation,
    session::{Command, Session},
    workflows as wf,
};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().collect();
    if !(3..=4).contains(&args.len()) {
        return Err("usage: wan_video_node INPUT.mp4 OUTPUT_DIRECTORY [NODE_KIND]".into());
    }
    let kind = args
        .get(3)
        .and_then(|s| s.to_str())
        .unwrap_or("wan_video_generate");
    if !generation::is_video_kind(kind) {
        return Err("Expected a WAN video node kind".into());
    }
    let file = std::path::PathBuf::from(&args[1]);
    let output = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    let mut doc = editor::blank();
    doc.compositions[0].width = 832;
    doc.compositions[0].height = 480;
    doc.compositions[0].fps = aetherflow_headless::document::Time::new(12, 1).unwrap();
    doc.compositions[0].duration = aetherflow_headless::document::Time::new(9, 12).unwrap();
    doc.compositions[0].name = "WAN Video".into();
    let comp = doc.composition().id.clone();
    let mut workflow = wf::new_workflow("wan-video", "WAN Video");
    workflow.width = 832;
    workflow.height = 480;
    let mut generator = wf::new_node(&workflow, kind);
    generator.generation.as_mut().unwrap().prompt = "Photorealistic wide shot of a single small red sailboat with a tall white triangular sail gliding slowly from left to right across a calm blue mountain lake. The entire boat and sail are clearly visible in the center of the frame. Small ripples trail behind the red hull. Distant green mountains line the far shore. Warm golden morning sunlight, natural colors, detailed water reflections, locked-off steady camera.".into();
    let generator_id = generator.id.clone();
    workflow.nodes.push(generator);
    let mut target = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut target, &comp)?;
    let target_id = target.id.clone();
    workflow.nodes.push(target);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
    )?;
    let initial = doc.clone();
    doc = generation::accept(
        &doc,
        "wan-video",
        &generator_id,
        &file,
        &output,
        if kind == "wan_fast_video_generate" {
            "FastMetal WAN 2.2 5B / MLX / trained 3-step / full Wan VAE (experimental)"
        } else {
            "WAN 2.1 VACE 1.3B / UniPC 30 / full-frame VAE / Metal (experimental)"
        },
    )?;
    assert_eq!(doc.assets.last().unwrap().kind, "video");
    assert!(doc.assets.last().unwrap().duration.unwrap() > 0.);
    let first = doc.clone();
    doc = generation::accept(
        &doc,
        "wan-video",
        &generator_id,
        &file,
        &output,
        "WAN retained version check",
    )?;
    assert_eq!(
        wf::read(&doc)?.workflows[0].nodes[0]
            .generation
            .as_ref()
            .unwrap()
            .versions
            .len(),
        2
    );
    doc = wf::connect_timeline_input(&doc, "wan-video", &target_id, 0, &generator_id, "Layer")?;
    let reopened =
        Document::parse(&doc.serialize().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    assert_eq!(wf::timeline_bridges(&reopened)?.bridges.len(), 1);
    let mut session = Session::new(initial.clone()).map_err(|e| e.to_string())?;
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: first.clone(),
            }],
        )
        .map_err(|e| e.to_string())?;
    session
        .undo(session.revision())
        .map_err(|e| e.to_string())?;
    assert_eq!(session.snapshot().document, initial);
    session
        .redo(session.revision())
        .map_err(|e| e.to_string())?;
    assert_eq!(session.snapshot().document, first);
    std::fs::write(
        output.join("WAN Video.afp"),
        reopened.serialize().map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("PASS: real video import, two retained versions, timeline Layer connection, save/reopen, undo/redo");
    Ok(())
}
