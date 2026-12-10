use aetherflow_headless::{
    document::{Document, Time},
    editor, effects, render,
};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/particle-over-life")
    });
    fs::create_dir_all(&output)?;

    let mut document: Document = editor::blank();
    let composition = document.composition_mut();
    composition.name = "Particle over-life review".into();
    composition.width = 192;
    composition.height = 128;
    composition.fps = Time::new(24, 1)?;
    composition.duration = Time::new(4, 1)?;

    let mut background = composition
        .layers
        .first()
        .cloned()
        .ok_or("blank project has no layer template")?;
    let mut particles = background.clone();
    background.id = "particle-review-background".into();
    background.name = "Background".into();
    background.source = None;
    background.position = [0.0, 0.0];
    background.size = [192.0, 128.0];
    background.color_linear = [0.015, 0.025, 0.055, 1.0];
    background.opacity = 1.0;
    background.visible = true;
    background.tracks.clear();
    background.effects.clear();

    particles.id = "particle-review-system".into();
    particles.name = "Seeded particles with over-life curves".into();
    particles.source = None;
    particles.position = [0.0, 0.0];
    particles.size = [192.0, 128.0];
    particles.color_linear = [0.0; 4];
    particles.opacity = 1.0;
    particles.visible = true;
    particles.tracks.clear();

    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 1.0),
            ("emitter_x", 0.0),
            ("emitter_y", 0.0),
            ("emitter_width", 72.0),
            ("emitter_height", 48.0),
            ("emission_mode", 1.0),
            ("burst_count", 14.0),
            ("burst_time", 0.0),
            ("lifetime", 4.0),
            ("velocity_x", 2.5),
            ("velocity_y", -1.0),
            ("sprite_size", 5.0),
            ("seed", 37.0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value)),
    );
    effect.particle_appearance = Some(aetherflow_headless::document::ParticleAppearanceV1 {
        size_multiplier: [0.7, 1.35],
        rotation_degrees: [-160.0, 160.0],
        color_multiplier_min: [0.65, 0.8, 0.9],
        color_multiplier_max: [1.35, 1.2, 1.1],
    });
    effect.particle_over_life = Some(aetherflow_headless::document::ParticleOverLifeV1 {
        size: Some(vec![[0.0, 0.35], [0.2, 1.4], [0.7, 0.9], [1.0, 0.2]]),
        opacity: Some(vec![[0.0, 1.0], [0.6, 0.85], [1.0, 0.12]]),
        red: Some(vec![[0.0, 1.0], [0.4, 1.2], [1.0, 0.35]]),
        green: Some(vec![[0.0, 0.5], [0.55, 1.2], [1.0, 0.4]]),
        blue: Some(vec![[0.0, 0.25], [0.5, 1.0], [1.0, 1.5]]),
    });
    particles.effects = vec![effect];

    composition.layers = vec![background, particles];
    composition.layer_order = vec![
        "particle-review-background".into(),
        "particle-review-system".into(),
    ];
    editor::feature(&mut document, "image-effects.v1");
    editor::feature(&mut document, "color-effects.v1");
    editor::feature(&mut document, "particle-appearance.v1");
    editor::feature(&mut document, "particle-over-life.v1");
    document.validate()?;

    let project = output.join("particle-over-life-review.aetherflow.json");
    fs::write(&project, serde_json::to_vec_pretty(&document)?)?;
    for frame in [0, 24, 48, 72] {
        let image = render::at_frame(&document, frame)?;
        if !image.pixels.iter().any(|pixel| pixel[3] > 0.0) {
            return Err(format!("frame {frame} rendered no visible pixels").into());
        }
        fs::write(
            output.join(format!("particle-over-life-{frame:03}.png")),
            render::png_bytes(&image)?,
        )?;
    }
    fs::write(
        output.join("README.txt"),
        "Four exact renders of the saved point-emitter review project. Frames 0, 24, 48, and 72 are rational ages 0, 1, 2, and 3 seconds at 24 fps. The project uses stable seeded static size/color variation plus size, opacity, and RGB curves over normalized particle age. It uses no bound source emitter, external asset, or unsupported renderer feature.\n",
    )?;
    println!("wrote {}", project.display());
    for frame in [0, 24, 48, 72] {
        println!("wrote particle-over-life-{frame:03}.png");
    }
    Ok(())
}
