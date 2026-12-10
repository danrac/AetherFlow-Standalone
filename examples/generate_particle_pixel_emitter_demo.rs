use aetherflow_headless::{
    document::{Document, ParticleEmitterSampling, ParticleEmitterSource, Time},
    editor, effects, render, storage,
};
use std::{fs, path::PathBuf};

fn document(output: &std::path::Path) -> Result<Document, Box<dyn std::error::Error>> {
    let mut doc = editor::blank();
    let main_id = doc.composition().id.clone();
    let composition = doc.composition_mut();
    composition.name = "Literal Pixel Emitter Review".into();
    composition.width = 960;
    composition.height = 540;
    composition.fps = Time::new(24, 1)?;
    composition.duration = Time::new(4, 1)?;
    composition.layers[0].id = "pixel-emitter-background".into();
    composition.layers[0].name = "Dark Background".into();
    composition.layers[0].size = [960.0, 540.0];
    composition.layers[0].position = [0.0, 0.0];
    composition.layers[0].color_linear = [0.012, 0.018, 0.03, 1.0];
    composition.layers[0].effects.clear();
    composition.layer_order = vec!["pixel-emitter-background".into()];

    let source_path = output.join("alpha-source.png");
    let mut source = image::RgbaImage::new(4, 3);
    for (x, y, alpha) in [
        (0, 0, 255),
        (1, 0, 192),
        (2, 0, 32),
        (3, 0, 255),
        (0, 1, 255),
        (1, 1, 0),
        (2, 1, 255),
        (3, 1, 48),
        (0, 2, 32),
        (1, 2, 255),
        (2, 2, 192),
        (3, 2, 255),
    ] {
        source.put_pixel(
            x,
            y,
            image::Rgba([
                (55 + x * 45) as u8,
                (95 + y * 45) as u8,
                (235 - x * 30) as u8,
                alpha,
            ]),
        );
    }
    source.save(&source_path)?;
    doc.assets.push(aetherflow_headless::document::ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(source_path.to_string_lossy().into_owned()),
        duration: None,
        id: "pixel-alpha-image".into(),
        name: "Four by Three Alpha Source".into(),
        kind: "image".into(),
        size: [4.0, 3.0],
        color_linear: [1.0; 4],
    });
    let mut source_layer = doc.composition().layers[0].clone();
    source_layer.id = "pixel-alpha-layer".into();
    source_layer.name = "Alpha Source".into();
    source_layer.source = Some("pixel-alpha-image".into());
    source_layer.position = [560.0, 190.0];
    source_layer.size = [4.0, 3.0];
    source_layer.transform.scale = [50.0, 50.0];
    source_layer.visible = true;
    source_layer.opacity = 1.0;
    source_layer.effects.clear();
    let composition = doc
        .compositions
        .iter_mut()
        .find(|item| item.id == main_id)
        .unwrap();
    composition.layers.push(source_layer);
    composition.layer_order.push("pixel-alpha-layer".into());

    let mut particles = composition.layers[0].clone();
    particles.id = "literal-pixel-particles".into();
    particles.name = "One Particle per Eligible Pixel".into();
    particles.size = [960.0, 540.0];
    particles.position = [0.0, 0.0];
    particles.color_linear = [1.0; 4];
    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 3.0),
            ("emission_mode", 1.0),
            ("burst_count", 1.0),
            ("burst_time", 0.0),
            ("lifetime", 4.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 10.0),
            ("seed", 73.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    effect.emitter_source = Some(ParticleEmitterSource {
        source_layer_id: "pixel-alpha-layer".into(),
        sampling: ParticleEmitterSampling::OnePerEligiblePixel {
            alpha_threshold: 0.25,
        },
        precomp_frame: None,
    });
    particles.effects = vec![effect];
    composition.layers.push(particles);
    composition.layer_order = vec![
        "pixel-emitter-background".into(),
        "pixel-alpha-layer".into(),
        "literal-pixel-particles".into(),
    ];
    doc.required_features.extend([
        "color-effects.v1".into(),
        "image-effects.v1".into(),
        "project-items.v1".into(),
        "media-sources.v1".into(),
        "particle-image-emitter.v1".into(),
        "particle-pixel-emitter.v1".into(),
        "transform-2d.v1".into(),
    ]);
    Ok(doc)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/particle-pixel-emitter")
        });
    fs::create_dir_all(&output)?;
    let doc = document(&output)?;
    doc.validate()?;
    let image = render::at_time(&doc, Time::new(0, 1)?)?;
    fs::write(
        output.join("literal-pixel-emitter.png"),
        render::png_bytes(&image)?,
    )?;
    fs::write(
        output.join("literal-pixel-emitter.aetherflow.json"),
        serde_json::to_vec_pretty(&storage::portable(
            &doc,
            &output.join("literal-pixel-emitter.aetherflow.json"),
        ))?,
    )?;
    fs::write(
        output.join("README.md"),
        "# Literal pixel emitter review\n\nThe 4×3 alpha source is shown beside the emitted dots. The emitter uses threshold 0.25, so each of its eight eligible pixels creates exactly one particle at burst time. Authored Burst Count is 1 and is intentionally ignored in this mode. This is a headless render fixture, not a native Studio launch test.\n",
    )?;
    fs::write(
        output.join("contact-sheet.html"),
        "<!doctype html><meta charset=\"utf-8\"><title>Literal pixel emitter review</title><style>body{font:16px system-ui;background:#151922;color:#eee;margin:2rem}img{max-width:100%;height:auto;border:1px solid #566}</style><h1>One particle per eligible source pixel</h1><p>Threshold 0.25; eight eligible pixels become eight particles. Authored burst count is 1 and is ignored. Source shown in the composition.</p><img src=\"literal-pixel-emitter.png\" alt=\"Visible alpha source and corresponding emitted particles\">",
    )?;
    Ok(())
}
