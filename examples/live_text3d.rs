//! Generate an editable native 3D title and compare actual GPU/CPU geometry output.
use aetherflow_headless::{
    document::Time,
    editor, editor_camera, gpu_scene, media, render, scene3d,
    session::{Command, Session},
    storage,
    text::{self, TextSource},
    text3d::Extrusion,
    workflows as wf,
};
use serde_json::json;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).ok_or("Output directory required")?);
    std::fs::create_dir_all(&out)?;
    let out = std::fs::canonicalize(out)?;
    let draft = TextSource {
        content: "BOLD 3D".into(),
        size: 84.,
        color: [244, 187, 95, 255],
        font: args
            .get(2)
            .cloned()
            .unwrap_or_else(|| TextSource::default().font),
        ..Default::default()
    };
    let svg = text::outlined_text(&draft, 640, 360)?;
    let path = out.join("title-outlines.svg");
    storage::atomic_write(&path, svg.as_bytes(), storage::Fault::None)?;
    let mut doc = editor::blank();
    let mut item = media::import(&path, &out, "title-source".into())?;
    item.kind = "text".into();
    item.name = draft.content.clone();
    doc.assets.push(item);
    doc.extensions
        .insert(text::EXT.into(), json!({"title-source":draft}));
    for f in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
        editor::feature(&mut doc, f);
    }
    let (id, command) = editor::instance(&doc, "title-source")?;
    let mut session = Session::new(doc)?;
    session.apply(
        session.revision(),
        &[
            command,
            Command::TextExtrusion {
                layer: id.clone(),
                value: Some(Extrusion {
                    depth: 32.,
                    side_color: [0.15, 0.035, 0.28],
                    ..Default::default()
                }),
            },
        ],
    )?;
    if args.iter().any(|a| a == "--bevel") {
        use aetherflow_headless::{
            lighting::Surface,
            text3d::{materials::Material, Bevel},
        };
        let names = ["Face", "Back", "Walls", "Bevel"];
        let colors = [
            [0.8, 0.4, 0.06],
            [0.04, 0.6, 0.8],
            [0.15, 0.035, 0.28],
            [0.85, 0.9, 1.],
        ];
        let mut commands: Vec<_> = names
            .iter()
            .zip(colors)
            .map(|(name, color)| Command::TextMaterial {
                id: name.to_lowercase(),
                value: Some(Material {
                    graph: None,
                    name: name.to_string(),
                    surface: Surface {
                        color,
                        roughness: 0.25,
                        specular: 0.5,
                        ..Default::default()
                    },
                }),
            })
            .collect();
        commands.push(Command::TextExtrusion {
            layer: id.clone(),
            value: Some(Extrusion {
                depth: 32.,
                bevel: Some(Bevel {
                    width: 0.6,
                    depth: 2.,
                    segments: 8,
                    controls: [[0., 0.55228475], [0.44771525, 1.]],
                    ..Default::default()
                }),
                materials: names.map(|n| Some(n.to_lowercase())),
                ..Default::default()
            }),
        });
        session.apply(session.revision(), &commands)?;
    }
    let mut doc = session.snapshot().document;
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.object_transform.as_mut().unwrap().position = [100., 130., 0.];
    let time = Time::new(0, 1)?;
    let mut nav = editor_camera::Navigation::frame(&doc, time, None);
    nav.orbit(60., 25.);
    doc = editor_camera::create_from_view(&doc, &nav)?.0;
    doc.composition_mut().scene_samples = 4;
    editor::feature(&mut doc, "scene-antialias.v1");
    doc.composition_mut().name = "Live 3D Title".into();
    // A live composition reference, not a flattened or duplicated title asset.
    let mut workflow = wf::new_workflow("live-title", "Live 3D Title");
    workflow.width = doc.composition().width;
    workflow.height = doc.composition().height;
    let mut source = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut source, &doc.composition().id)?;
    workflow.nodes.push(source);
    for kind in ["image_output", "render_output"] {
        let output = wf::new_node(&workflow, kind);
        let output_id = output.id.clone();
        workflow.nodes.push(output);
        wf::connect(
            &mut workflow,
            &output_id,
            0,
            Some(wf::Link {
                node: "node-1".into(),
                port: "Image".into(),
            }),
        )?;
    }
    let preset = wf::preset(&workflow)?;
    // Presets deliberately omit project-specific timeline socket connections;
    // compare the imported graph against that normalized portable form.
    let imported = wf::import(&preset, &doc)?;
    let mut portable_nodes = workflow.nodes.clone();
    for node in &mut portable_nodes {
        node.timeline_inputs.clear();
    }
    assert_eq!(imported.nodes, portable_nodes);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )?;
    storage::atomic_write(
        &out.join("live-title.workflow.json"),
        &preset,
        storage::Fault::None,
    )?;
    let c = doc.composition();
    let layers: Vec<_> = c
        .layer_order
        .iter()
        .filter_map(|id| c.layers.iter().find(|l| &l.id == id && l.scene_3d))
        .collect();
    let mut cpu = vec![[0.; 4]; c.width as usize * c.height as usize];
    scene3d::composite_cpu(&doc, &layers, time, &mut cpu, 0)?;
    let mut gpu = vec![[0.; 4]; cpu.len()];
    gpu_scene::take_used();
    let start = std::time::Instant::now();
    scene3d::composite(&doc, &layers, time, &mut gpu, 0)?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    assert!(
        gpu_scene::take_used(),
        "GPU NOT RUN: {:?}",
        gpu_scene::last_error()
    );
    let mut max = 0f32;
    let mut mismatches = 0;
    let mut sum = 0f64;
    for (a, b) in cpu.iter().zip(&gpu) {
        if (a[3] == 0.) != (b[3] == 0.) {
            mismatches += 1;
            continue;
        }
        for i in 0..4 {
            let delta = (a[i] - b[i]).abs();
            max = max.max(delta);
            sum += delta as f64;
        }
    }
    // Same predeclared mesh tolerance; fractional colors retained independently of PNG.
    assert!(
        mismatches as f64 / cpu.len() as f64 <= 0.001
            && max <= 0.002
            && sum / (cpu.len() * 4) as f64 <= 0.00005,
        "Mismatch: coverage={mismatches}, max={max}"
    );
    let image = render::at_time(&doc, time)?;
    for output in ["node-2", "node-3"] {
        let (built, _) = wf::build(&doc, &workflow, output)?;
        assert_eq!(render::at_time(&built, time)?.pixels, image.pixels);
    }
    let mut editing = Session::new(doc.clone())?;
    editing.apply(
        editing.revision(),
        &[Command::TextExtrusion {
            layer: id.clone(),
            value: Some(Extrusion {
                depth: 64.,
                ..doc
                    .composition()
                    .layers
                    .iter()
                    .find(|l| l.id == id)
                    .unwrap()
                    .extrusion
                    .clone()
                    .unwrap()
            }),
        }],
    )?;
    let changed = editing.snapshot().document;
    let changed_image = render::at_time(&changed, time)?;
    assert_ne!(changed_image.pixels, image.pixels);
    let (built, _) = wf::build(&changed, &workflow, "node-2")?;
    assert_eq!(render::at_time(&built, time)?.pixels, changed_image.pixels);
    editing.undo(editing.revision())?;
    assert_eq!(
        render::at_time(&editing.snapshot().document, time)?.pixels,
        image.pixels
    );
    storage::atomic_write(
        &out.join("live-title.png"),
        &render::png_bytes(&image)?,
        storage::Fault::None,
    )?;
    let project = out.join("live-title.afp");
    storage::atomic_write(
        &project,
        &storage::project_bytes(&doc, &project)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&project)?;
    media::purge_caches();
    assert!(render::at_time(&reopened, time)?.pixels == image.pixels);
    println!(
        "{}",
        json!({"status":"pass","project":project,"gpu_including_initialization_ms":elapsed,"coverage_disagreement":mismatches,"max_channel_error":max,"reopen_cache_purge":"exact pixels","native_ui":"NOT RUN"})
    );
    Ok(())
}
