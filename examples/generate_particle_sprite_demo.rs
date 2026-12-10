use aetherflow_headless::{
    document::{Document, ParticleSpriteSource, ProjectItem},
    editor, effects, render,
};
use std::{env, fs, path::PathBuf};

fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/prototype/particle-image-sprite-demo")
    });
    fs::create_dir_all(&output)?;
    let sprite_path = output.join("sprite-source.png");
    let (sw, sh) = (128_u32, 64_u32);
    let mut source_pixels = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        for x in 0..sw {
            let dx = (x as f64 + 0.5 - sw as f64 * 0.5) / (sw as f64 * 0.48);
            let dy = (y as f64 + 0.5 - sh as f64 * 0.5) / (sh as f64 * 0.45);
            let edge = (1.0 - dx.hypot(dy)).clamp(0.0, 1.0);
            let alpha = (edge * 255.0).round() as u8;
            let t = x as f64 / (sw - 1) as f64;
            source_pixels.extend_from_slice(&[
                (40.0 + 190.0 * t).round() as u8,
                (210.0 - 130.0 * t).round() as u8,
                245,
                alpha,
            ]);
        }
    }
    write_png(&sprite_path, sw, sh, &source_pixels)?;

    let mut document: Document = editor::blank();
    let composition = document.composition_mut();
    composition.width = 960;
    composition.height = 540;
    let mut particle_layer = composition.layers[0].clone();
    particle_layer.name = "Image Sprite Particles".into();
    particle_layer.source = None;
    particle_layer.position = [0.0, 0.0];
    particle_layer.size = [960.0, 540.0];
    particle_layer.color_linear = [0.0, 0.0, 0.0, 1.0];
    particle_layer.tracks.clear();
    let particle_id = particle_layer.id.clone();

    let mut background = particle_layer.clone();
    background.id = "particle-demo-background".into();
    background.name = "Background".into();
    background.color_linear = [0.018, 0.028, 0.055, 1.0];
    background.effects.clear();
    composition.layers = vec![background, particle_layer];
    composition.layer_order = vec!["particle-demo-background".into(), particle_id.clone()];

    document.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(sprite_path.to_string_lossy().into_owned()),
        duration: None,
        id: "particle-demo-sprite".into(),
        name: "Cyan to magenta ellipse".into(),
        kind: "image".into(),
        size: [sw as f64, sh as f64],
        color_linear: [1.0; 4],
    });

    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 1.0),
            ("emitter_x", 0.0),
            ("emitter_y", 0.0),
            ("emitter_width", 600.0),
            ("emitter_height", 310.0),
            ("emission_mode", 1.0),
            ("burst_count", 72.0),
            ("burst_time", 0.0),
            ("lifetime", 5.0),
            ("velocity_x", 0.0),
            ("velocity_y", 14.0),
            ("sprite_size", 12.0),
            ("seed", 21.0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value)),
    );
    effect.sprite_source = Some(ParticleSpriteSource::Image {
        asset_id: "particle-demo-sprite".into(),
    });
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == particle_id)
        .unwrap()
        .effects = vec![effect];
    for feature in [
        "media-sources.v1",
        "project-items.v1",
        "particle-sprites.v1",
        "color-effects.v1",
        "image-effects.v1",
    ] {
        editor::feature(&mut document, feature);
    }
    document.validate()?;
    let preview = render::at_frame(&document, 24)?;
    if !preview.pixels.iter().any(|pixel| pixel[3] > 0.0) {
        return Err("particle preview rendered no visible pixels".into());
    }
    let project_path = output.join("particle-image-sprite-demo.aetherflow.json");
    fs::write(&project_path, serde_json::to_vec_pretty(&document)?)?;
    let preview_path = output.join("particle-image-sprite-demo.png");
    fs::write(&preview_path, render::png_bytes(&preview)?)?;
    println!("wrote {}", project_path.display());
    println!("wrote {}", sprite_path.display());
    println!("wrote {}", preview_path.display());
    Ok(())
}
