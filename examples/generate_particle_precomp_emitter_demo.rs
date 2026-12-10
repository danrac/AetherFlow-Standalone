use aetherflow_headless::{
    document::{
        Document, Key, LayerTiming, ParticleEmitterFramePolicy, ParticleEmitterSampling,
        ParticleEmitterSource, Time, Track,
    },
    editor, effects, particle_bake, particle_emitter, render,
};
use std::{fs, path::PathBuf};

fn demo_document() -> Document {
    let mut doc = editor::blank();
    let main_id = doc.composition().id.clone();
    {
        let main = doc.composition_mut();
        main.name = "Precomp Emitter Review".into();
        main.width = 960;
        main.height = 540;
        main.fps = Time::new(24, 1).unwrap();
        main.duration = Time::new(4, 1).unwrap();
        let background = &mut main.layers[0];
        background.id = "review-background".into();
        background.name = "Background".into();
        background.size = [960.0, 540.0];
        background.position = [0.0, 0.0];
        background.color_linear = [0.015, 0.022, 0.04, 1.0];
        background.effects.clear();
        main.layer_order = vec!["review-background".into()];
    }

    let mut source_comp = doc.composition().clone();
    source_comp.id = "review-emitter-source".into();
    source_comp.name = "Moving Alpha Source".into();
    source_comp.layers[0].id = "review-alpha-shape".into();
    source_comp.layers[0].name = "Opaque Alpha Shape".into();
    source_comp.layers[0].size = [150.0, 180.0];
    source_comp.layers[0].position = [120.0, 175.0];
    source_comp.layers[0].color_linear = [0.2, 0.65, 1.0, 1.0];
    source_comp.layers[0].tracks = vec![Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                tangents: None,
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!([120.0, 175.0]),
            },
            Key {
                tangents: None,
                time: Time::new(4, 1).unwrap(),
                value: serde_json::json!([690.0, 250.0]),
            },
        ],
    }];
    source_comp.layer_order = vec!["review-alpha-shape".into()];
    doc.compositions.push(source_comp);

    let mut precomp_layer = doc.composition().layers[0].clone();
    precomp_layer.id = "review-precomp-input".into();
    precomp_layer.name = "Emitter Source (hidden)".into();
    precomp_layer.source = Some("review-emitter-source".into());
    precomp_layer.visible = false;
    precomp_layer.timing = Some(LayerTiming {
        start: Time::new(0, 1).unwrap(),
        in_point: Time::new(0, 1).unwrap(),
        out_point: Time::new(4, 1).unwrap(),
    });
    precomp_layer.effects.clear();

    let mut particles = doc.composition().layers[0].clone();
    particles.id = "review-particles".into();
    particles.name = "Source-Time Particle Emitter".into();
    particles.size = [960.0, 540.0];
    particles.position = [0.0, 0.0];
    particles.color_linear = [0.0, 0.0, 0.0, 0.0];
    let mut effect = effects::default_effect("particles");
    effect.params.extend(
        [
            ("particle_system_version", 2.0),
            ("emitter_shape", 3.0),
            ("emission_mode", 0.0),
            ("rate", 12.0),
            ("start_time", 0.0),
            ("end_time", 4.0),
            ("lifetime", 4.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 3.0),
            ("seed", 73.0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value)),
    );
    effect.emitter_source = Some(ParticleEmitterSource {
        source_layer_id: "review-precomp-input".into(),
        sampling: ParticleEmitterSampling::AlphaWeighted,
        precomp_frame: Some(ParticleEmitterFramePolicy::SourceTimeAtBirth),
    });
    particles.effects = vec![effect];

    let main = doc
        .compositions
        .iter_mut()
        .find(|comp| comp.id == main_id)
        .unwrap();
    main.layers.extend([precomp_layer, particles]);
    main.layer_order
        .extend(["review-precomp-input".into(), "review-particles".into()]);
    for feature in [
        "composition-instances.v1",
        "layer-timing.v1",
        "particle-image-emitter.v1",
        "particle-precomp-emitter.v1",
        "particle-bake.v1",
        "image-effects.v1",
        "color-effects.v1",
    ] {
        editor::feature(&mut doc, feature);
    }
    doc
}

fn save_png(
    doc: &Document,
    time: Time,
    path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let image = render::at_time(doc, time)?;
    fs::write(path, render::png_bytes(&image)?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/particle-precomp-emitter")
        });
    fs::create_dir_all(&output)?;
    let live = demo_document();
    live.validate()?;
    fs::write(
        output.join("source-time-live.aetherflow.json"),
        serde_json::to_vec_pretty(&live)?,
    )?;
    let mut source_preview = live.clone();
    source_preview.active_composition = Some("review-emitter-source".into());
    save_png(
        &source_preview,
        Time::new(0, 1)?,
        &output.join("source-alpha-frame-0.png"),
    )?;
    save_png(
        &source_preview,
        Time::new(3, 1)?,
        &output.join("source-alpha-frame-72.png"),
    )?;

    let mut fixed = live.clone();
    fixed
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "review-particles")
        .unwrap()
        .effects[0]
        .emitter_source
        .as_mut()
        .unwrap()
        .precomp_frame = Some(ParticleEmitterFramePolicy::Fixed { frame: 0 });
    fs::write(
        output.join("fixed-frame-live.aetherflow.json"),
        serde_json::to_vec_pretty(&fixed)?,
    )?;
    save_png(
        &fixed,
        Time::new(2, 1)?,
        &output.join("fixed-frame-live-t2.png"),
    )?;
    save_png(
        &live,
        Time::new(2, 1)?,
        &output.join("source-time-live-t2.png"),
    )?;

    let effect = &live
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == "review-particles")
        .unwrap()
        .effects[0];
    let (bake, binding_hash) = particle_emitter::build_bake_cancellable(
        &live,
        "review-particles",
        effect,
        960,
        540,
        Time::new(24, 1)?,
        0,
        96,
        None,
    )?;
    let project_root = output.join("frozen-project");
    fs::create_dir_all(&project_root)?;
    let relative = particle_bake::write_project_bake(&project_root, &bake)?;
    let mut frozen = live.clone();
    let mut reference = particle_bake::ParticleBakeRef::from_bake(relative, &bake, true)?;
    reference.binding_fingerprint_sha256 = Some(binding_hash);
    reference.resolved_project_root = Some(project_root);
    frozen
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == "review-particles")
        .unwrap()
        .effects[0]
        .simulation_bake = Some(reference);
    frozen.validate()?;
    fs::write(
        output.join("source-time-frozen.aetherflow.json"),
        serde_json::to_vec_pretty(&frozen)?,
    )?;
    save_png(
        &frozen,
        Time::new(2, 1)?,
        &output.join("source-time-frozen-t2.png"),
    )?;
    save_png(
        &live,
        Time::new(3, 1)?,
        &output.join("source-time-live-t3.png"),
    )?;
    save_png(
        &frozen,
        Time::new(3, 1)?,
        &output.join("source-time-frozen-t3.png"),
    )?;

    fs::write(
        output.join("README.md"),
        "# Precomp emitter review fixture\n\nGenerated with `sh tools/cargo.sh run --offline --locked --example generate_particle_precomp_emitter_demo`. The alpha source is a blue rectangle animated from left to right. `source-alpha-frame-0.png` and `source-alpha-frame-72.png` show the two source poses. `fixed-frame-live-t2.png` samples frame 0; `source-time-live-t2.png` samples source time at each birth. `source-time-live-t3.png` and `source-time-frozen-t3.png` compare live and baked rendering after additional births. The matching project files are included; the frozen project sidecar is in `frozen-project/Particle Cache/`. This fixture is a renderer review aid, not a native Studio launch test.\n",
    )?;
    let review_images = [
        ("Source alpha at frame 0", "source-alpha-frame-0.png"),
        ("Source alpha at frame 72", "source-alpha-frame-72.png"),
        (
            "Fixed-frame emitter, live at t=2",
            "fixed-frame-live-t2.png",
        ),
        (
            "Source-time emitter, live at t=2",
            "source-time-live-t2.png",
        ),
        (
            "Source-time emitter, live at t=3",
            "source-time-live-t3.png",
        ),
        (
            "Source-time emitter, frozen at t=2",
            "source-time-frozen-t2.png",
        ),
        (
            "Source-time emitter, frozen at t=3",
            "source-time-frozen-t3.png",
        ),
    ];
    let mut contact = String::from(
        "<!doctype html><meta charset=\"utf-8\"><title>Precomp emitter review</title><style>body{font:16px system-ui;background:#151923;color:#eef;margin:24px}.grid{display:grid;grid-template-columns:repeat(2,minmax(320px,1fr));gap:20px}figure{margin:0;padding:10px;background:#232a38}img{display:block;width:100%;height:auto}figcaption{padding:8px 0}</style><h1>Precomp emitter review</h1><p>Source-time-at-birth, fixed-frame sampling, and live/frozen comparison.</p><div class=\"grid\">",
    );
    for (label, filename) in review_images {
        contact.push_str(&format!(
            "<figure><img src=\"{filename}\" alt=\"{label}\"><figcaption>{label}</figcaption></figure>"
        ));
    }
    contact.push_str("</div>");
    fs::write(output.join("contact-sheet.html"), contact)?;
    println!("wrote review fixture to {}", output.display());
    Ok(())
}
