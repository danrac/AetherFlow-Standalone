use aetherflow_headless::{
    document::{Document, ParticleEmitterSampling, ParticleEmitterSource, ProjectItem, Time},
    editor, effects, particle_bake, particle_emitter, render,
};
use std::{env, fs, path::PathBuf};

fn document(output: &std::path::Path) -> Result<Document, Box<dyn std::error::Error>> {
    let mut image = image::RgbaImage::new(420, 240);
    for y in 0..240 {
        for x in 0..420 {
            let u = x as f32 / 419.0;
            let center = 112.0 + 47.0 * (u * std::f32::consts::TAU).sin();
            let distance = (y as f32 - center).abs();
            let alpha = (1.0 - ((distance - 12.0) / 5.0).clamp(0.0, 1.0)) * 0.48;
            if alpha > 0.0 {
                image.put_pixel(
                    x,
                    y,
                    image::Rgba([30, 210, 230, (alpha * 255.0).round() as u8]),
                );
            }
        }
    }
    let source_path = output.join("image-emitter-map.png");
    image.save(&source_path)?;

    let mut doc: Document = editor::blank();
    {
        let comp = doc.composition_mut();
        comp.width = 960;
        comp.height = 540;
        comp.duration = Time::new(4, 1)?;
    }
    doc.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(source_path.to_string_lossy().into_owned()),
        duration: None,
        id: "image-emitter-map".into(),
        name: "Alpha-weighted emitter guide".into(),
        kind: "image".into(),
        size: [420.0, 240.0],
        color_linear: [1.0; 4],
    });
    let comp = doc.composition_mut();
    let target = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == "solid-blue")
        .ok_or("blank project has no target layer")?;
    target.name = "Particle System · Image Emitter".into();
    target.source = None;
    target.position = [0.0, 0.0];
    target.size = [960.0, 540.0];
    target.tracks.clear();
    target.color_linear = [0.01, 0.018, 0.04, 1.0];
    let mut particles = effects::default_effect("particles");
    particles.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 3.0),
            ("emission_mode", 1.0),
            ("burst_count", 64.0),
            ("burst_time", 0.0),
            ("lifetime", 8.0),
            ("velocity_x", 7.0),
            ("velocity_y", -3.0),
            ("sprite_size", 3.0),
            ("seed", 73.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    particles.emitter_source = Some(ParticleEmitterSource {
        source_layer_id: "image-emitter-source".into(),
        sampling: ParticleEmitterSampling::AlphaWeighted,
        precomp_frame: None,
    });
    target.effects = vec![particles];

    let mut background = comp.layers[0].clone();
    background.id = "image-emitter-background".into();
    background.name = "Deep Navy Background".into();
    background.effects.clear();
    background.color_linear = [0.008, 0.014, 0.032, 1.0];
    let mut guide = comp.layers[0].clone();
    guide.id = "image-emitter-source".into();
    guide.name = "Visible Alpha Guide".into();
    guide.kind = "solid".into();
    guide.source = Some("image-emitter-map".into());
    guide.effects.clear();
    guide.position = [270.0, 150.0];
    guide.size = [420.0, 240.0];
    guide.opacity = 0.7;
    let comp = doc.composition_mut();
    comp.layer_order.insert(0, background.id.clone());
    comp.layers.push(background);
    comp.layer_order.push(guide.id.clone());
    comp.layers.push(guide);
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "particle-image-emitter.v1");
    doc.validate()?;
    Ok(doc)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/particle-image-emitter")
    });
    fs::create_dir_all(&output_dir)?;
    let live = document(&output_dir)?;
    let birth_time = Time::new(0, 1)?;
    let later_time = Time::new(1, 1)?;
    let live_birth = render::at_time(&live, birth_time)?;
    let live_later = render::at_time(&live, later_time)?;
    fs::write(
        output_dir.join("image-live-birth.png"),
        render::png_bytes(&live_birth)?,
    )?;
    fs::write(
        output_dir.join("image-live-later.png"),
        render::png_bytes(&live_later)?,
    )?;
    fs::write(
        output_dir.join("image-emitter-live.aetherflow.json"),
        serde_json::to_vec_pretty(&live)?,
    )?;

    let effect = &live.composition().layers[0].effects[0];
    let (bake, binding_hash) = particle_emitter::build_bake_cancellable(
        &live,
        "solid-blue",
        effect,
        live.composition().width,
        live.composition().height,
        live.composition().fps,
        0,
        96,
        None,
    )?;
    let cache_root = output_dir.clone();
    let uri = particle_bake::write_project_bake(&cache_root, &bake)?;
    let mut frozen = live.clone();
    let effect = &mut frozen.composition_mut().layers[0].effects[0];
    let mut reference = particle_bake::ParticleBakeRef::from_bake(uri, &bake, true)?;
    reference.binding_fingerprint_sha256 = Some(binding_hash);
    reference.resolved_project_root = Some(cache_root);
    effect.simulation_bake = Some(reference);
    editor::feature(&mut frozen, "particle-bake.v1");
    frozen.validate()?;
    let frozen_birth = render::at_time(&frozen, birth_time)?;
    let frozen_later = render::at_time(&frozen, later_time)?;
    if live_birth.pixels != frozen_birth.pixels || live_later.pixels != frozen_later.pixels {
        return Err("frozen/live image emitter render mismatch".into());
    }
    fs::write(
        output_dir.join("image-live-frozen-birth.png"),
        render::png_bytes(&frozen_birth)?,
    )?;
    fs::write(
        output_dir.join("image-live-frozen-later.png"),
        render::png_bytes(&frozen_later)?,
    )?;
    fs::write(
        output_dir.join("image-emitter-frozen.aetherflow.json"),
        serde_json::to_vec_pretty(&frozen)?,
    )?;
    fs::write(
        output_dir.join("README.txt"),
        "Static Image emitter review fixture. Open image-emitter-live.aetherflow.json for the editable scene or image-emitter-frozen.aetherflow.json for the baked equivalent. contact-sheet.png labels live and frozen birth/later frames. The cyan semi-transparent stripe is the visible source guide; particles are born at alpha-weighted pixel centers. The birth and later frame pairs are pixel-identical between live and frozen playback. Keep this directory, including image-emitter-map.png and Particle Cache, beside the project files. This is a renderer/core fixture, not a native-app UI launch test.\n",
    )?;
    println!(
        "wrote Image emitter review fixture to {}",
        output_dir.display()
    );
    Ok(())
}
