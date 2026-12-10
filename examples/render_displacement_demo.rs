//! Render the checked-in height/displacement workflow demo.
use aetherflow_headless::{render, storage, workflows};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let project = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "out/prototype/displacement-demo/displacement-demo.afp".into());
    let output = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "out/prototype/displacement-demo/displacement-demo.png".into());
    let document = storage::open(Path::new(&project))?;
    let book = workflows::read(&document)?;
    let workflow = book
        .workflows
        .first()
        .ok_or("displacement demo has no workflow")?;
    let output_node = workflow
        .nodes
        .iter()
        .find(|node| node.kind == "image_output")
        .ok_or("displacement demo has no Viewer output")?;
    let (built, _) = workflows::build(&document, workflow, &output_node.id)?;
    let image = render::at_frame(&built, 0)?;
    std::fs::write(&output, render::png_bytes(&image)?)?;
    println!("{output}");
    Ok(())
}
