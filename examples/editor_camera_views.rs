//! Reproduce active-camera and non-authoring editor-camera images from one project.
use aetherflow_headless::{
    document::Time,
    editor_camera::{self, Navigation},
    render, storage,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let project = args.get(1).ok_or("project path required")?;
    let out = std::path::Path::new(args.get(2).ok_or("output directory required")?);
    std::fs::create_dir_all(out)?;
    let doc = storage::open(std::path::Path::new(project))?;
    let before = doc.clone();
    let t = Time::new(0, 1)?;
    let mut nav = Navigation::frame(&doc, t, None);
    nav.orbit(110., 35.);
    let preview = editor_camera::preview_document(&doc, &nav)?;
    for (name, d) in [
        ("active-camera.png", &doc),
        ("editor-perspective.png", &preview),
    ] {
        storage::atomic_write(
            &out.join(name),
            &render::png_bytes(&render::at_time(d, t)?)?,
            storage::Fault::None,
        )?;
    }
    assert_eq!(doc, before);
    println!("{}", out.display());
    Ok(())
}
