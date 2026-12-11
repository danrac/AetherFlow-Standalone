//! Exercise connected Image/Text inputs through the real local WAN job API.
use aetherflow_headless::{
    document::{Document, ProjectItem, Time},
    editor, generation, media, runtime_locations,
    session::{Command, Session},
    text, workflows as wf,
};
use std::path::PathBuf;
fn main() -> Result<(), String> {
    let a: Vec<_> = std::env::args_os().collect();
    if a.len() != 4 {
        return Err("usage: wan_inputs LIBRARY OUTPUT_DIRECTORY IMAGE.png".into());
    }
    if std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_none() {
        return Err("Use an isolated local test profile".into());
    }
    let root = PathBuf::from(&a[2]);
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    runtime_locations::choose_models_root(std::path::Path::new(&a[1]))?;
    let mut doc = editor::blank();
    doc.compositions[0].width = 832;
    doc.compositions[0].height = 480;
    doc.compositions[0].fps = Time::new(12, 1).unwrap();
    doc.compositions[0].duration = Time::new(9, 12).unwrap();
    let comp = doc.compositions[0].id.clone();
    let image = media::import(std::path::Path::new(&a[3]), &root, "starting-image".into())
        .map_err(|e| e.to_string())?;
    doc.assets.push(image);
    let prompt="A red sailboat glides slowly to the right across the mountain lake, gentle water ripples trailing behind the hull. Keep the same boat, landscape and lighting. Locked-off steady camera.";
    let draft = text::TextSource {
        content: prompt.into(),
        size: 24.,
        ..Default::default()
    };
    let svg = root.join("Prompt.svg");
    std::fs::write(&svg, text::outlined_text(&draft, 832, 480)?).map_err(|e| e.to_string())?;
    doc.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(svg.to_string_lossy().into()),
        duration: None,
        id: "motion-prompt".into(),
        name: "WAN motion prompt".into(),
        kind: "text".into(),
        size: [832., 480.],
        color_linear: [1.; 4],
    });
    doc.extensions
        .insert(text::EXT.into(), serde_json::json!({"motion-prompt":draft}));
    editor::feature(&mut doc, "live-text.v1");
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "project-items.v1");
    let mut w = wf::new_workflow("wan-inputs", "WAN Image + Text");
    w.width = 832;
    w.height = 480;
    let mut img = wf::new_node(&w, "object");
    wf::bind(&doc, &mut img, "starting-image")?;
    img.position = [-400., -150.];
    let iid = img.id.clone();
    w.nodes.push(img);
    let mut txt = wf::new_node(&w, "text_input");
    wf::bind(&doc, &mut txt, "motion-prompt")?;
    txt.position = [-400., 150.];
    let tid = txt.id.clone();
    w.nodes.push(txt);
    let mut wan = wf::new_node(&w, "wan_fast_video_generate");
    wan.generation.as_mut().unwrap().prompt = "Saved fallback prompt".into();
    let id = wan.id.clone();
    w.nodes.push(wan);
    wf::connect(
        &mut w,
        &id,
        0,
        Some(wf::Link {
            node: iid,
            port: "Layer".into(),
        }),
    )?;
    wf::connect(
        &mut w,
        &id,
        1,
        Some(wf::Link {
            node: tid,
            port: "Text".into(),
        }),
    )?;
    let mut target = wf::new_node(&w, "composition");
    wf::bind(&doc, &mut target, &comp)?;
    target.position = [400., 0.];
    let target_id = target.id.clone();
    w.nodes.push(target);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w],
        },
    )?;
    doc.validate().map_err(|e| e.to_string())?;
    let original = doc.clone();
    let settings = generation::workflow_settings(&doc, "wan-inputs", &id)?;
    assert_eq!(settings.prompt, prompt);
    assert!(settings.conditioning_png.is_some());
    let jobdir = root.join("job");
    let mut job = generation::start("wan_fast_video_generate", &settings, &jobdir)?;
    let start = std::time::Instant::now();
    let provider = loop {
        if start.elapsed().as_secs() > 5400 {
            return Err("WAN timed out".into());
        }
        if let Some(event) = job.poll() {
            println!("{event}");
            if let Some(e) = event["error"].as_str() {
                return Err(e.into());
            }
            if let Some(p) = event["result"]["provider"].as_str() {
                break p.to_owned();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    doc = generation::accept(
        &doc,
        "wan-inputs",
        &id,
        &jobdir.join("result.mp4"),
        &root,
        &provider,
    )?;
    let book = wf::read(&doc)?;
    let settings = book.workflows[0]
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .generation
        .as_ref()
        .unwrap();
    assert_eq!(settings.prompt, "Saved fallback prompt");
    assert_eq!(settings.versions[0].prompt, prompt);
    doc = wf::connect_timeline_input(&doc, "wan-inputs", &target_id, 0, &id, "Layer")?;
    let reopened =
        Document::parse(&doc.serialize().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    assert_eq!(
        wf::read(&reopened)?.workflows[0].nodes[2]
            .inputs
            .iter()
            .flatten()
            .count(),
        2
    );
    let mut session = Session::new(original.clone()).map_err(|e| e.to_string())?;
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: doc.clone(),
            }],
        )
        .map_err(|e| e.to_string())?;
    session
        .undo(session.revision())
        .map_err(|e| e.to_string())?;
    assert_eq!(session.snapshot().document, original);
    session
        .redo(session.revision())
        .map_err(|e| e.to_string())?;
    assert_eq!(session.snapshot().document, doc);
    std::fs::write(
        root.join("WAN Image and Text.afp"),
        reopened.serialize().map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("PASS: GPU image capture, connected prompt, real local image+text generation, effective prompt metadata, fallback preserved, save/reopen, timeline, undo/redo");
    Ok(())
}
