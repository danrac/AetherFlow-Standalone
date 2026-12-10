//! Two explicit color branches sharing one live composition, with portable presets.
use aetherflow_headless::{editor, render, storage, workflows as wf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("Output directory required")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = editor::demo();
    doc.composition_mut().name = "Shared Master".into();
    editor::materialize_sources(&mut doc)?;
    let mut workflow = wf::new_workflow("color-deliveries", "Color Deliveries");
    let mut source = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut source, &doc.composition().id)?;
    workflow.nodes.push(source);
    let mut original = wf::new_node(&workflow, "render_output");
    original.name = "Original".into();
    workflow.nodes.push(original);
    workflow
        .nodes
        .push(wf::new_node(&workflow, "effect:invert"));
    let mut variant = wf::new_node(&workflow, "render_output");
    variant.name = "Inverted".into();
    workflow.nodes.push(variant);
    for (to, from) in [
        ("node-2", "node-1"),
        ("node-3", "node-1"),
        ("node-4", "node-3"),
    ] {
        wf::connect(
            &mut workflow,
            to,
            0,
            Some(wf::Link {
                node: from.into(),
                port: "Image".into(),
            }),
        )?;
    }
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )?;
    let file = out.join("named-outputs.afp");
    storage::atomic_write(
        &file,
        &storage::project_bytes(&doc, &file)?,
        storage::Fault::None,
    )?;
    storage::atomic_write(
        &out.join("named-outputs.workflow.json"),
        &wf::preset(&workflow)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&file)?;
    let batch = wf::render_batch(&doc, &workflow)?;
    assert_eq!(batch.len(), 2);
    let mut images = vec![];
    for (name, document) in &batch {
        let image = render::at_frame(document, 0)?;
        storage::atomic_write(
            &out.join(format!("{name}.png")),
            &render::png_bytes(&image)?,
            storage::Fault::None,
        )?;
        images.push(image.pixels);
    }
    assert_ne!(images[0], images[1]);
    assert_eq!(images[0], render::at_frame(&doc, 0)?.pixels);
    let reopened_batch = wf::render_batch(&reopened, &wf::read(&reopened)?.workflows[0])?;
    for (index, (_, document)) in reopened_batch.iter().enumerate() {
        assert_eq!(render::at_frame(document, 0)?.pixels, images[index]);
    }
    println!(
        "{}",
        serde_json::json!({"status":"pass","project":file,"outputs":batch.iter().map(|(name,_)| name).collect::<Vec<_>>(),"reopen":"exact output pixels","native_ui":"NOT RUN"})
    );
    Ok(())
}
