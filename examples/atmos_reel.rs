use aetherflow_headless::{document::Time, render, storage};
use std::{fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all("review/frames")?;
    for n in ["rain", "snow", "fairy", "embers", "full", "flame"] {
        let doc = storage::open(Path::new(&format!("review/{n}.aetherflow.json")))?;
        for f in 0..48 {
            let t = Time::new(24 + f, 24).unwrap();
            let frame = render::at_time_gpu_preview_cancelable(&doc, t, 2, &|| false)?;
            let img = frame.readback_image()?;
            fs::write(
                format!("review/frames/{n}-{f:02}.png"),
                render::png_bytes(&img)?,
            )?;
        }
        println!("Rendered {n}");
    }
    Ok(())
}
