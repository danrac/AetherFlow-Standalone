//! Workflow-local instances, layer stack, composition and dedicated viewer.
use aetherflow_headless::{editor, render, storage, workflows as wf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("Output directory")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc)?;
    let template = doc.assets[0].clone();
    let mut w = wf::new_workflow("local-canvas", "Local Canvas");
    w.width = 640;
    w.height = 360;
    for (i, (color, offset)) in [
        ([0.6, 0.2, 0.1, 1.], [-90., -30.]),
        ([0.2, 0.3, 0.8, 1.], [90., 30.]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut a = template.clone();
        a.id = format!("canvas-asset-{i}");
        a.name = format!("Canvas source {}", i + 1);
        a.size = [150., 100.];
        a.color_linear = color;
        let id = a.id.clone();
        doc.assets.push(a);
        let mut n = wf::new_node(&w, "object");
        wf::bind(&doc, &mut n, &id)?;
        n.instance.offset = offset;
        n.position = [20., 40. + i as f32 * 180.];
        w.nodes.push(n);
    }
    let mut stack = wf::new_node(&w, "layer_stack");
    stack.position = [260., 100.];
    stack.inputs = vec![
        Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        }),
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into(),
        }),
    ];
    w.nodes.push(stack);
    for (kind, source, position) in [
        ("canvas", "node-3", [480., 100.]),
        ("image_output", "node-4", [700., 40.]),
        ("render_output", "node-4", [700., 220.]),
    ] {
        let mut n = wf::new_node(&w, kind);
        n.inputs[0] = Some(wf::Link {
            node: source.into(),
            port: "Image".into(),
        });
        n.position = position;
        w.nodes.push(n);
    }
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )?;
    let file = out.join("node-canvas.afp");
    storage::atomic_write(
        &file,
        &storage::project_bytes(&doc, &file)?,
        storage::Fault::None,
    )?;
    let built = wf::build(&doc, &w, "node-5")?.0;
    let image = render::at_frame(&built, 0)?;
    storage::atomic_write(
        &out.join("node-canvas.png"),
        &render::png_bytes(&image)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&file)?;
    let again = wf::build(&reopened, &wf::read(&reopened)?.workflows[0], "node-5")?.0;
    assert_eq!(render::at_frame(&again, 0)?.pixels, image.pixels);
    assert_eq!(
        render::at_frame(&wf::build(&doc, &w, "node-6")?.0, 0)?.pixels,
        image.pixels
    );
    let sources = doc.assets.clone();
    w.nodes[1].instance.offset[0] -= 100.;
    assert_ne!(
        render::at_frame(&wf::build(&doc, &w, "node-5")?.0, 0)?.pixels,
        image.pixels
    );
    assert_eq!(doc.assets, sources);
    println!("PASS: local instances, stack, viewer/render equality, local edit and reopen");
    Ok(())
}
