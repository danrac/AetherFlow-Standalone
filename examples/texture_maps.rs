//! Reproducible, connected map-generation workflow and data exports.
use aetherflow_headless::{
    editor,
    export::{self, ImageFormat},
    render, storage, workflows as wf,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output directory required")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = editor::blank();
    let template = doc.composition().layers[0].clone();
    doc.composition_mut().layers.clear();
    doc.composition_mut().layer_order.clear();
    for y in 0..8 {
        for x in 0..8 {
            let mut tile = template.clone();
            tile.id = format!("tile-{x}-{y}");
            tile.name = tile.id.clone();
            tile.source = None;
            tile.size = [80., 45.];
            tile.position = [x as f64 * 80., y as f64 * 45.];
            tile.tracks.clear();
            tile.transform = Default::default();
            let v = if (x + y) % 2 == 0 { 0.15 } else { 0.85 };
            tile.color_linear = [v, v, v, 1.];
            doc.composition_mut().layer_order.push(tile.id.clone());
            doc.composition_mut().layers.push(tile);
        }
    }
    editor::materialize_sources(&mut doc)?;
    let mut w = wf::new_workflow("texture-demo", "Texture maps from a composition");
    w.frames = 1;
    let mut source = wf::new_node(&w, "object");
    wf::bind(&doc, &mut source, &doc.composition().id)?;
    let sid = source.id.clone();
    w.nodes.push(source);
    let maps = wf::new_node(&w, "texture_maps");
    let mid = maps.id.clone();
    w.nodes.push(maps);
    wf::connect(
        &mut w,
        &mid,
        0,
        Some(wf::Link {
            node: sid,
            port: "Image".into(),
        }),
    )?;
    for port in aetherflow_headless::texture_maps::PORTS {
        let mut node = wf::new_node(&w, "render_output");
        node.name = port.into();
        let id = node.id.clone();
        w.nodes.push(node);
        wf::connect(
            &mut w,
            &id,
            0,
            Some(wf::Link {
                node: mid.clone(),
                port: port.into(),
            }),
        )?;
    }
    let viewer = wf::new_node(&w, "image_output");
    let vid = viewer.id.clone();
    w.nodes.push(viewer);
    wf::connect(
        &mut w,
        &vid,
        0,
        Some(wf::Link {
            node: mid,
            port: "Normal".into(),
        }),
    )?;
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )?;
    let path = out.join("texture-maps.afp");
    storage::atomic_write(
        &path,
        &storage::project_bytes(&doc, &path)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&path)?;
    for (name, built) in wf::render_batch(&reopened, &w)? {
        let image = render::at_frame(&built, 0)?;
        assert!(!image.role.is_color());
        for format in [ImageFormat::Png16, ImageFormat::Exr32] {
            storage::atomic_write(
                &out.join(format!("{name}.{}", format.extension())),
                &export::image_bytes(&image, format, None)?,
                storage::Fault::None,
            )?;
        }
    }
    println!("{}", path.display());
    Ok(())
}
