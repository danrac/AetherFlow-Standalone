use aetherflow_headless::{
    document::{
        Document, Key, ParticleCurveDistribution, ParticleCurveEmitter, PathGeometryV1,
        PathStyleV1, Time, Track,
    },
    editor, effects, particle_bake, particle_curve, render,
};
use std::{env, fs, path::PathBuf};

fn build_document(
    distribution: ParticleCurveDistribution,
) -> Result<Document, Box<dyn std::error::Error>> {
    let mut document: Document = editor::blank();
    let composition = document.composition_mut();
    composition.width = 960;
    composition.height = 540;
    composition.duration = Time::new(4, 1)?;
    let target = composition
        .layers
        .iter_mut()
        .find(|layer| layer.id == "solid-blue")
        .ok_or("blank project has no target layer")?;
    target.name = "Curve Emitter · Live".into();
    target.source = None;
    target.position = [0.0, 0.0];
    target.size = [960.0, 540.0];
    target.tracks.clear();
    target.color_linear = [0.015, 0.025, 0.055, 1.0];
    let mut particles = effects::default_effect("particles");
    particles.params.extend(
        [
            ("particle_system_version", 1.0),
            ("emitter_shape", 2.0),
            ("emission_mode", 1.0),
            ("burst_count", 48.0),
            ("burst_time", 0.0),
            ("lifetime", 10.0),
            ("velocity_x", 0.0),
            ("velocity_y", 0.0),
            ("sprite_size", 3.5),
            ("seed", 43.0),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value)),
    );
    particles.curve_emitter = Some(ParticleCurveEmitter {
        source_layer_id: "curve-source".into(),
        distribution,
        start_percent: 0.0,
        end_percent: 100.0,
        tangent_speed: 22.0,
    });
    target.effects = vec![particles];

    document
        .assets
        .push(aetherflow_headless::document::ProjectItem {
            path_geometry: Some(PathGeometryV1 {
                geometry_modifiers: Vec::new(),
                version: 1,
                closed: false,
                // A deliberately uneven cubic makes arc-length spacing visible.
                points: vec![
                    [0.0, 0.0],
                    [0.0, 0.0],
                    [100.0, -15.0],
                    [300.0, 90.0],
                    [190.0, 90.0],
                    [410.0, 75.0],
                    [620.0, -25.0],
                    [500.0, -10.0],
                    [770.0, 70.0],
                    [900.0, 230.0],
                    [810.0, 230.0],
                    [900.0, 230.0],
                ],
            }),
            primitive: None,
            shape: None,
            path: None,
            duration: None,
            id: "curve-path-item".into(),
            name: "Uneven Bezier Emitter Path".into(),
            kind: "solid".into(),
            size: [960.0, 540.0],
            color_linear: [1.0; 4],
        });
    let mut source = document.composition().layers[0].clone();
    source.id = "curve-source".into();
    source.name = "Animated Curve Source (hidden)".into();
    source.kind = "solid".into();
    source.source = Some("curve-path-item".into());
    source.effects.clear();
    source.position = [30.0, 150.0];
    source.size = [960.0, 540.0];
    source.visible = true;
    let mut path_style = PathStyleV1::new_path_default(false);
    path_style.stroke.enabled = true;
    path_style.stroke.width = 2.0;
    path_style.stroke.color_linear = Some([0.24, 0.62, 1.0, 0.42]);
    source.path_style = Some(path_style);
    source.tracks.push(Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1)?,
                value: serde_json::json!([30.0, 150.0]),
                tangents: None,
            },
            Key {
                time: Time::new(2, 1)?,
                value: serde_json::json!([30.0, 110.0]),
                tangents: None,
            },
        ],
    });
    let mut background = document.composition().layers[0].clone();
    background.id = "curve-background".into();
    background.name = "Deep Blue Background".into();
    background.effects.clear();
    background.color_linear = [0.012, 0.025, 0.065, 1.0];
    let composition = document.composition_mut();
    composition.layer_order.insert(0, background.id.clone());
    composition.layers.push(background);
    composition.layer_order.push(source.id.clone());
    composition.layers.push(source);
    editor::feature(&mut document, "image-effects.v1");
    editor::feature(&mut document, "color-effects.v1");
    editor::feature(&mut document, "shape-masks.v1");
    editor::feature(&mut document, "project-items.v1");
    editor::feature(&mut document, "path-strokes.v1");
    editor::feature(&mut document, "particle-curve-emitter.v1");
    document.validate()?;
    Ok(document)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/particle-curve")
    });
    fs::create_dir_all(&output_dir)?;
    let frame = 48;
    let time = Time::new(frame, 24)?;
    let live = build_document(ParticleCurveDistribution::Even)?;
    let live_image = render::at_time(&live, time)?;
    let live_project = output_dir.join("curve-even-live.aetherflow.json");
    fs::write(&live_project, serde_json::to_vec_pretty(&live)?)?;
    fs::write(
        output_dir.join("curve-even-live.png"),
        render::png_bytes(&live_image)?,
    )?;
    let birth_image = render::at_frame(&live, 0)?;
    fs::write(
        output_dir.join("curve-birth-frame.png"),
        render::png_bytes(&birth_image)?,
    )?;

    let mut frozen = live.clone();
    let effect = &live.composition().layers[0].effects[0];
    let (bake, binding_hash) = particle_curve::build_bake_cancellable(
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
    fs::create_dir_all(&cache_root)?;
    let uri = particle_bake::write_project_bake(&cache_root, &bake)?;
    let mut reference = particle_bake::ParticleBakeRef::from_bake(uri, &bake, true)?;
    reference.binding_fingerprint_sha256 = Some(binding_hash);
    reference.resolved_project_root = Some(cache_root);
    frozen.composition_mut().layers[0].effects[0].simulation_bake = Some(reference);
    editor::feature(&mut frozen, "particle-bake.v1");
    frozen.validate()?;
    let frozen_image = render::at_time(&frozen, time)?;
    if frozen_image.pixels != live_image.pixels {
        return Err("frozen/live curve render mismatch".into());
    }
    fs::write(
        output_dir.join("curve-even-frozen.aetherflow.json"),
        serde_json::to_vec_pretty(&frozen)?,
    )?;
    fs::write(
        output_dir.join("curve-even-frozen.png"),
        render::png_bytes(&frozen_image)?,
    )?;

    let random = build_document(ParticleCurveDistribution::SeededRandom)?;
    let random_image = render::at_time(&random, time)?;
    fs::write(
        output_dir.join("curve-seeded-random.aetherflow.json"),
        serde_json::to_vec_pretty(&random)?,
    )?;
    fs::write(
        output_dir.join("curve-seeded-random.png"),
        render::png_bytes(&random_image)?,
    )?;
    fs::write(
        output_dir.join("README.txt"),
        "Curve emitter review fixture. Open curve-even-live.aetherflow.json or curve-even-frozen.aetherflow.json in AetherFlow Studio. A faint blue guide shows the nonuniform multi-segment cubic. The path layer translates over time; particles use tangent speed. curve-birth-frame.png shows the initial distribution; curve-even-live.png and curve-even-frozen.png show frame 48 and are pixel-identical. curve-seeded-random.png shows deterministic seeded placement. This is a render/core artifact, not a native-app UI launch test. The frozen project keeps its managed sidecar under Particle Cache; move the project file together with that cache folder.\n",
    )?;
    println!(
        "wrote Curve emitter review fixture to {}",
        output_dir.display()
    );
    Ok(())
}
