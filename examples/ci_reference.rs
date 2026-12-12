//! Explicit CPU reference fixture for headless CI; never a production fallback.
use aetherflow_headless::{document::Document, render};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let destination = std::env::args_os()
        .nth(1)
        .ok_or("expected a new output directory")?;
    let destination = std::path::PathBuf::from(destination);
    std::fs::create_dir(&destination)?;
    let doc = Document::parse(include_bytes!("two-solids.json"))?;
    for frame in [0, 6, 12, 23] {
        let image = render::at_frame(&doc, frame)?;
        std::fs::write(
            destination.join(format!("frame-{frame:04}.png")),
            render::png_bytes(&image)?,
        )?;
    }
    assert_eq!(
        render::at_frame(&doc, 24).unwrap_err().code,
        "TIME_OUT_OF_RANGE"
    );
    Ok(())
}
