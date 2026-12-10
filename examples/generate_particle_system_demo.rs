use aetherflow_headless::{document::Document, editor, effects, render};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/particle-system-v1-demo.aetherflow.json")
    });
    let mut document: Document = editor::blank();
    let composition = document.composition_mut();
    composition.width = 960;
    composition.height = 540;
    let layer = &mut composition.layers[0];
    layer.name = "Particle System v1".into();
    layer.source = None;
    layer.position = [0.0, 0.0];
    layer.size = [960.0, 540.0];
    layer.tracks.clear();
    layer.color_linear = [0.02, 0.03, 0.06, 1.0];

    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 1.0),
            ("emitter_x", 0.0),
            ("emitter_y", 0.0),
            ("emitter_width", 760.0),
            ("emitter_height", 380.0),
            ("emission_mode", 1.0),
            ("burst_count", 180.0),
            ("burst_time", 0.0),
            ("lifetime", 10.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 2.4),
            ("seed", 37.0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value)),
    );
    layer.effects = vec![effect];
    editor::feature(&mut document, "image-effects.v1");
    editor::feature(&mut document, "color-effects.v1");
    document.validate()?;
    let preview = render::at_frame(&document, 0)?;
    if !preview.pixels.iter().any(|pixel| pixel[3] > 0.0) {
        return Err("particle preview rendered no visible pixels".into());
    }
    fs::write(&output, serde_json::to_vec_pretty(&document)?)?;
    let preview_path = output.with_extension("png");
    fs::write(&preview_path, render::png_bytes(&preview)?)?;
    println!("wrote {}", output.display());
    println!("wrote {}", preview_path.display());
    Ok(())
}
