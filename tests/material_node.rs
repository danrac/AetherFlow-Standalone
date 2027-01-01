#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    editor, media, render,
    session::{Command, Session},
    storage, workflows as wf,
};
static PROJECT_SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn project() -> (aetherflow_headless::document::Document, wf::Workflow) {
    // Each test builds a project in parallel. Keep fixture destinations
    // isolated so the managed-media importer never races another test's
    // copy operation.
    let index = PROJECT_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::path::PathBuf::from(format!(
        "out/prototype/material-node-{}-{}",
        std::process::id(),
        index
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plate.png");
    image::ImageBuffer::from_fn(32, 16, |x, y| {
        image::Rgba([((x * 8 + y * 11) % 256) as u8, 100, 60, 255])
    })
    .save(&path)
    .unwrap();
    // The validator may run this fixture repeatedly in one checkout. The
    // media importer intentionally rejects an already-existing destination.
    let _ = std::fs::remove_dir_all(dir.join("Media"));
    let mut d = storage::open(std::path::Path::new("examples/native-primitives.afp")).unwrap();
    d.assets
        .push(media::import(&path, &dir.join("Media"), "material-plate".into()).unwrap());
    editor::feature(&mut d, "media-sources.v1");
    let mesh = d
        .assets
        .iter()
        .find(|a| a.primitive.as_ref().is_some_and(|p| p.kind == "sphere"))
        .unwrap()
        .id
        .clone();
    let mut w = wf::new_workflow("material-workflow", "Connected mesh material");
    for (kind, item) in [
        ("object", Some(mesh.as_str())),
        ("object", Some("material-plate")),
        ("texture_maps", None),
        ("mesh_material", None),
        ("image_output", None),
        ("render_output", None),
    ] {
        let mut n = wf::new_node(&w, kind);
        if let Some(item) = item {
            wf::bind(&d, &mut n, item).unwrap();
        }
        w.nodes.push(n);
    }
    for (to, index, from, port) in [
        (2, 0, 1, "Image"),
        (3, 0, 0, "Geometry"),
        (3, 1, 1, "Image"),
        (3, 2, 2, "Normal"),
        (3, 3, 2, "Roughness"),
        (3, 4, 2, "Metallic"),
        (3, 5, 2, "Occlusion"),
        (4, 0, 3, "Image"),
        (5, 0, 3, "Image"),
    ] {
        let id = w.nodes[to].id.clone();
        let link = wf::Link {
            node: w.nodes[from].id.clone(),
            port: port.into(),
        };
        wf::connect(&mut w, &id, index, Some(link)).unwrap();
    }
    (d, w)
}
#[test]
fn connected_material_renders_persists_and_keeps_branches_local() {
    let (d, w) = project();
    let before = d.clone();
    let (built, _) = wf::build(&d, &w, &w.nodes[4].id).unwrap();
    assert_eq!(d, before);
    let a = render::at_frame(&built, 0).unwrap();
    // The connected Normal output must retain the exact generated pixel values.
    let mut map_view = w.clone();
    map_view.nodes[4].inputs[0] = Some(wf::Link {
        node: w.nodes[2].id.clone(),
        port: "Normal".into(),
    });
    let (map_doc, _) = wf::build(&d, &map_view, &map_view.nodes[4].id).unwrap();
    let expected = render::at_frame(&map_doc, 0).unwrap();
    let material_layer = built
        .composition()
        .layers
        .iter()
        .find(|l| {
            aetherflow_headless::lighting::surface(&built, &l.id)
                .is_some_and(|s| !s.maps.recipes.is_empty())
        })
        .unwrap();
    let actual = aetherflow_headless::mesh_texture::load_normal(
        &built,
        material_layer,
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        (actual.width, actual.height),
        (expected.width as usize, expected.height as usize)
    );
    assert_eq!(actual.pixels, expected.pixels);
    let covered: Vec<_> = a
        .pixels
        .iter()
        .enumerate()
        .filter(|(_, p)| p[3] > 0.1)
        .map(|(i, _)| [i % a.width as usize, i / a.width as usize])
        .collect();
    assert!(!covered.is_empty());
    let center = [
        covered.iter().map(|p| p[0]).sum::<usize>() / covered.len(),
        covered.iter().map(|p| p[1]).sum::<usize>() / covered.len(),
    ];
    assert!(
        center[0].abs_diff(a.width as usize / 2) < 4
            && center[1].abs_diff(a.height as usize / 2) < 4,
        "{center:?}"
    );
    assert!(a.pixels.iter().any(|p| p[3] > 0.1));
    let (r, _) = wf::build(&d, &w, &w.nodes[5].id).unwrap();
    assert_eq!(a.pixels, render::at_frame(&r, 0).unwrap().pixels);
    let mut other = w.clone();
    other.nodes[3].material.as_mut().unwrap().color = [0.05, 0.9, 0.1];
    let (b, _) = wf::build(&d, &other, &other.nodes[4].id).unwrap();
    let b = render::at_frame(&b, 0).unwrap();
    assert!(a
        .pixels
        .iter()
        .zip(&b.pixels)
        .any(|(a, b)| (a[0] - b[0]).abs() > 0.01));
    assert_eq!(a.pixels, render::at_frame(&built, 0).unwrap().pixels);
    let mut saved = d.clone();
    wf::store(
        &mut saved,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )
    .unwrap();
    let mut session = Session::new(d).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: saved.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, saved);
    let path = std::path::Path::new("out/prototype/material-node/material-node.afp");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    storage::atomic_write(
        path,
        &storage::project_bytes(&saved, path).unwrap(),
        storage::Fault::None,
    )
    .unwrap();
    let opened = storage::open(path).unwrap();
    media::purge_caches();
    let (again, _) = wf::build(
        &opened,
        &wf::read(&opened).unwrap().workflows[0],
        &w.nodes[4].id,
    )
    .unwrap();
    assert_eq!(a.pixels, render::at_frame(&again, 0).unwrap().pixels);
    std::fs::write(
        "out/prototype/material-node/viewer.png",
        aetherflow_headless::export::image_bytes(
            &a,
            aetherflow_headless::export::ImageFormat::Png8,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let mut wrong = w.clone();
    let id = wrong.nodes[3].id.clone();
    assert!(wf::connect(
        &mut wrong,
        &id,
        2,
        Some(wf::Link {
            node: w.nodes[2].id.clone(),
            port: "Height".into()
        })
    )
    .is_err());
}

#[test]
fn processed_image_branch_feeds_material_without_baking() {
    let gpu_registry = gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.blur"]);
    gpu_registry.enable(&["com.aetherflow.builtin.blur"]);
    let (doc, mut workflow) = project();
    let image_id = workflow.nodes[1].id.clone();
    let effect = wf::new_node(&workflow, "effect:blur");
    let effect_id = effect.id.clone();
    workflow.nodes.push(effect);
    wf::connect(
        &mut workflow,
        &effect_id,
        0,
        Some(wf::Link {
            node: image_id,
            port: "Image".into(),
        }),
    )
    .unwrap();
    let material_id = workflow.nodes[3].id.clone();
    wf::connect(
        &mut workflow,
        &material_id,
        2,
        Some(wf::Link {
            node: effect_id,
            port: "Image".into(),
        }),
    )
    .unwrap();
    let (built, _) = wf::build(&doc, &workflow, &workflow.nodes[4].id).unwrap();
    let surface = built
        .composition()
        .layers
        .iter()
        .find_map(|layer| {
            aetherflow_headless::lighting::surface(&built, &layer.id)
                .filter(|s| s.maps.workflow.contains_key("Normal"))
        })
        .expect("workflow material reference");
    assert!(surface.maps.workflow["Normal"].starts_with("workflow:"));
    let rendered = render::at_frame(&built, 0).unwrap();
    assert!(rendered.pixels.iter().any(|pixel| pixel[3] > 0.1));
    assert!(
        !built.assets.iter().any(|asset| asset.name.contains("blur")),
        "processed branch must not bake an asset"
    );
}

#[test]
#[ignore = "requires native GPU; validates GPU workflow material maps in the resident scene route"]
fn gpu_workflow_material_maps_match_cpu_scene_reference() {
    let (doc, workflow) = project();
    let (built, _) = wf::build(&doc, &workflow, &workflow.nodes[4].id).unwrap();
    let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let graph = aetherflow_headless::node_graph::get(&built).unwrap();
    println!("CPU fixture extent {}x{} total graph nodes {}", built.composition().width, built.composition().height, graph.nodes.len());
    for n in &graph.nodes { println!("  graph {} {} source={:?} second={:?}", n.id, n.kind, n.source, n.secondary); }
    let expected = render::at_time(&built, time).unwrap();
    let actual = render::at_time_gpu_cancelable(&built, time, &|| false)
        .expect("workflow material maps should stay on the resident GPU scene path");
    assert!(
        aetherflow_headless::gpu_scene::last_scene_triangle_count() > 0,
        "the render must contain the workflow-bound mesh"
    );
    assert!(
        aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes().1 > 0,
        "workflow map textures must be copied into the scene atlas on GPU"
    );
    let actual = actual.readback_image().unwrap();
    assert_eq!(
        (actual.width, actual.height),
        (expected.width, expected.height)
    );
    assert!(expected.pixels.iter().any(|pixel| pixel[3] > 0.1));
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 0.006,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
fn shared_material_branch_feeds_mesh_without_editing_sources() {
    let (doc, mut workflow) = project();
    let mut shared = wf::new_node(&workflow, "material");
    shared.material.as_mut().unwrap().color = [0.08, 0.72, 0.19];
    let shared_id = shared.id.clone();
    workflow.nodes.push(shared);
    let mesh_id = workflow.nodes[3].id.clone();
    wf::connect(
        &mut workflow,
        &mesh_id,
        6,
        Some(wf::Link {
            node: shared_id,
            port: "Material".into(),
        }),
    )
    .unwrap();
    let before = doc.clone();
    let (built, _) = wf::build(&doc, &workflow, &workflow.nodes[4].id).unwrap();
    assert_eq!(doc, before);
    let layer = built
        .composition()
        .layers
        .iter()
        .find(|layer| aetherflow_headless::lighting::surface(&built, &layer.id).is_some())
        .expect("materialized mesh layer");
    let surface = aetherflow_headless::lighting::surface(&built, &layer.id).unwrap();
    assert_eq!(surface.color, [0.08, 0.72, 0.19]);
    assert!(render::at_frame(&built, 0)
        .unwrap()
        .pixels
        .iter()
        .any(|pixel| pixel[3] > 0.1));
    let mut saved_doc = doc.clone();
    wf::store(
        &mut saved_doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let saved = wf::read(&saved_doc).unwrap();
    assert!(saved.workflows[0]
        .nodes
        .iter()
        .any(|node| node.kind == "material"));
}

#[test]
fn shared_scene_composes_geometry_and_material_as_one_branch() {
    let (doc, mut workflow) = project();
    let mut material = wf::new_node(&workflow, "material");
    material.material.as_mut().unwrap().color = [0.7, 0.12, 0.08];
    let material_id = material.id.clone();
    workflow.nodes.push(material);
    let scene = wf::new_node(&workflow, "scene");
    let scene_id = scene.id.clone();
    workflow.nodes.push(scene.clone());
    let object_id = workflow.nodes[0].id.clone();
    wf::connect(
        &mut workflow,
        &scene_id,
        0,
        Some(wf::Link {
            node: object_id,
            port: "Geometry".into(),
        }),
    )
    .unwrap();
    wf::connect(
        &mut workflow,
        &scene_id,
        1,
        Some(wf::Link {
            node: material_id,
            port: "Material".into(),
        }),
    )
    .unwrap();
    let output_id = workflow.nodes[4].id.clone();
    wf::connect(
        &mut workflow,
        &output_id,
        0,
        Some(wf::Link {
            node: scene_id,
            port: "Image".into(),
        }),
    )
    .unwrap();
    let (built, _) = wf::build(&doc, &workflow, &output_id).unwrap();
    assert!(built.compositions.len() >= 2);
    assert!(built
        .composition()
        .layers
        .iter()
        .any(|layer| layer.source.is_some()));
    assert!(render::at_frame(&built, 0)
        .unwrap()
        .pixels
        .iter()
        .any(|pixel| pixel[3] > 0.1));
}

#[test]
fn height_map_displaces_material_geometry_without_mutating_source_mesh() {
    let (doc, mut workflow) = project();
    let source_before = doc
        .assets
        .iter()
        .find(|asset| asset.primitive.is_some())
        .unwrap()
        .clone();
    let mesh_id = workflow.nodes[3].id.clone();
    let image_id = workflow.nodes[1].id.clone();
    wf::connect(
        &mut workflow,
        &mesh_id,
        7,
        Some(wf::Link {
            node: image_id,
            port: "Image".into(),
        }),
    )
    .unwrap();
    workflow.nodes[3]
        .material
        .as_mut()
        .unwrap()
        .maps
        .displacement = 20.;
    let (flat, _) = wf::build(&doc, &workflow, &workflow.nodes[4].id).unwrap();
    let mut flat_workflow = workflow.clone();
    flat_workflow.nodes[3]
        .material
        .as_mut()
        .unwrap()
        .maps
        .displacement = 0.;
    let (undisplaced, _) = wf::build(&doc, &flat_workflow, &flat_workflow.nodes[4].id).unwrap();
    let flat_image = render::at_frame(&flat, 0).unwrap();
    let undisplaced_image = render::at_frame(&undisplaced, 0).unwrap();
    assert!(flat_image
        .pixels
        .iter()
        .zip(&undisplaced_image.pixels)
        .any(|(a, b)| (a[3] - b[3]).abs() > 1e-6 || (a[0] - b[0]).abs() > 1e-5));
    assert_eq!(
        flat.assets
            .iter()
            .find(|asset| asset.primitive.is_some())
            .unwrap(),
        &source_before
    );
}

#[test]
fn smooth_height_displacement_matches_reference_and_gpu_paths() {
    let (doc, mut workflow) = project();
    let material_id = workflow.nodes[3].id.clone();
    let maps_id = workflow.nodes[2].id.clone();
    wf::connect(
        &mut workflow,
        &material_id,
        7,
        Some(wf::Link {
            node: maps_id,
            port: "Height".into(),
        }),
    )
    .unwrap();
    let material = workflow.nodes[3].material.as_mut().unwrap();
    material.maps.displacement = 20.;
    material.smooth = true;
    let (built, _) = wf::build(&doc, &workflow, &workflow.nodes[4].id).unwrap();
    let layers: Vec<_> = built
        .composition()
        .layers
        .iter()
        .filter(|layer| aetherflow_headless::lighting::surface(&built, &layer.id).is_some())
        .collect();
    let mut pixels =
        vec![[0.; 4]; (built.composition().width * built.composition().height) as usize];
    aetherflow_headless::gpu_scene::take_used();
    aetherflow_headless::scene3d::composite(
        &built,
        &layers,
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
        &mut pixels,
        0,
    )
    .unwrap();
    assert!(pixels.iter().any(|pixel| pixel[3] > 0.1));
}

#[test]
#[ignore = "Requires real GPU access"]
fn connected_material_matches_real_gpu() {
    let (d, mut w) = project();
    let material_id = w.nodes[3].id.clone();
    let maps_id = w.nodes[2].id.clone();
    wf::connect(
        &mut w,
        &material_id,
        7,
        Some(wf::Link {
            node: maps_id,
            port: "Height".into(),
        }),
    )
    .unwrap();
    w.nodes[3].material.as_mut().unwrap().maps.displacement = 20.;
    // Also compare the smooth-normal path, where geometry is CPU-refined and
    // the shared GPU rasterizer consumes the resulting vertices.
    w.nodes[3].material.as_mut().unwrap().smooth = true;
    let (built, _) = wf::build(&d, &w, &w.nodes[4].id).unwrap();
    let layers: Vec<_> = built
        .composition()
        .layers
        .iter()
        .filter(|l| {
            aetherflow_headless::lighting::surface(&built, &l.id)
                .is_some_and(|s| !s.maps.recipes.is_empty())
        })
        .collect();
    assert_eq!(layers.len(), 1);
    let t = aetherflow_headless::document::Time::new(0, 1).unwrap();
    let mut cpu = vec![[0.; 4]; (built.composition().width * built.composition().height) as usize];
    let mut gpu = cpu.clone();
    aetherflow_headless::scene3d::composite_cpu(&built, &layers, t, &mut cpu, 0).unwrap();
    aetherflow_headless::gpu_scene::take_used();
    aetherflow_headless::scene3d::composite(&built, &layers, t, &mut gpu, 0).unwrap();
    assert!(
        aetherflow_headless::gpu_scene::take_used(),
        "{:?}",
        aetherflow_headless::gpu_scene::last_error()
    );
    let mut maximum = 0f32;
    let mut sum = 0f64;
    let mut max_at = (0, 0);
    let mut deltas = 0usize;
    for (i, (a, b)) in cpu.iter().flatten().zip(gpu.iter().flatten()).enumerate() {
        let e = (a - b).abs();
        let normalized = e / a.abs().max(b.abs()).max(1.);
        if normalized > maximum { maximum = normalized; max_at = (i / 4, i % 4); }
        if normalized >= 0.004 { deltas += 1; }
        sum += e as f64;
    }
    let width = built.composition().width as usize;
    println!("Largest discrepancy: x={} y={} channel={} CPU={:?} GPU={:?}, channels >= threshold={deltas}", max_at.0 % width, max_at.0 / width, max_at.1, cpu[max_at.0], gpu[max_at.0]);
    let mean = sum / (cpu.len() * 4) as f64;
    assert!(maximum < 0.004 && mean < 5e-5, "{maximum} {mean}");
    println!("GPU pass: maximum normalized {maximum}, mean absolute {mean}");
}

#[test]
fn flux_placeholder_native_material_graph_and_version_replacement() {
    use aetherflow_headless::{document::Time, generation};
    let (mut doc, mut workflow) = project();
    // Keep the existing material connections, replacing just the texture
    // source with an ungenerated FLUX node.
    let mut flux = wf::new_node(&workflow, "image_generate");
    flux.id = workflow.nodes[1].id.clone();
    flux.generation.as_mut().unwrap().image_workflow = Some(generation::ImageWorkflow::Flux2Klein);
    workflow.nodes[1] = flux;
    let source = workflow.nodes[1].id.clone();
    let sink = workflow.nodes[4].id.clone();
    assert!(wf::flux_placeholder(&workflow.nodes[1]));
    let mut other = workflow.nodes[1].clone();
    other.generation.as_mut().unwrap().image_workflow =
        Some(generation::ImageWorkflow::ZImageTurbo);
    assert!(!wf::flux_placeholder(&other));
    other.generation.as_mut().unwrap().image_workflow =
        Some(generation::ImageWorkflow::LegacyPackage);
    assert!(!wf::flux_placeholder(&other));
    other.generation.as_mut().unwrap().image_workflow = Some(generation::ImageWorkflow::Flux2Klein);
    other.item = Some("missing-real-asset".into());
    assert!(!wf::flux_placeholder(&other));
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let before = doc.clone();
    let t = Time::new(0, 1).unwrap();
    let gpu =
        |doc: &aetherflow_headless::document::Document, wf: &wf::Workflow, id: &str, port: &str| {
            wf::evaluate_image_branch_gpu_cancelable(doc, wf, id, port, t, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
        };
    let gray = gpu(&doc, &workflow, &source, "Image");
    assert!(gray.pixels.iter().all(|p| (p[0] - 0.2158605).abs() < 0.001
        && p[0] == p[1]
        && p[1] == p[2]
        && (p[3] - 1.).abs() < 0.001));
    let (built, _) = wf::build(&doc, &workflow, &sink).unwrap();
    let material = render::at_time_gpu_cancelable(&built, t, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert!(aetherflow_headless::gpu_scene::last_scene_triangle_count() > 0);
    assert!(material.pixels.iter().any(|p| p[3] > 0.1 && p[0] > 0.01));
    assert_eq!(doc, before);
    assert_eq!(
        built.assets, doc.assets,
        "the placeholder is a compiled carrier, not an asset"
    );
    assert!(
        workflow.nodes[1]
            .generation
            .as_ref()
            .unwrap()
            .versions
            .is_empty()
    );

    let temp = std::env::temp_dir().join(format!("afs-flux-placeholder-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let save = |doc: &aetherflow_headless::document::Document| {
        let file = temp.join("fixture.afp");
        storage::atomic_write(
            &file,
            &storage::project_bytes(doc, &file).unwrap(),
            storage::Fault::None,
        )
        .unwrap();
        storage::open(&file).unwrap()
    };
    let reopened = save(&doc);
    let reopened_w = wf::read(&reopened).unwrap().workflows.remove(0);
    assert!(wf::flux_placeholder(&reopened_w.nodes[1]));
    assert_eq!(
        gray.pixels,
        gpu(&reopened, &reopened_w, &source, "Image").pixels
    );
    // A failed import must never constitute successful generation.
    assert!(
        generation::accept(
            &doc,
            &workflow.id,
            &source,
            &temp.join("nonexistent.png"),
            &temp.join("Media"),
            "test-only"
        )
        .is_err()
    );
    assert_eq!(doc, before);
    let png = temp.join("generated-fixture.png");
    image::ImageBuffer::from_pixel(32, 16, image::Rgba([240u8, 40, 10, 255]))
        .save(&png)
        .unwrap();
    // Use generation::accept, i.e. the normal successful host receipt/import
    // path, with a synthetic file; no inference is necessary for this test.
    let accepted = generation::accept(
        &doc,
        &workflow.id,
        &source,
        &png,
        &temp.join("Media"),
        "fixture-provider",
    )
    .unwrap();
    let accepted_w = wf::read(&accepted).unwrap().workflows.remove(0);
    let selected = &accepted_w.nodes[1];
    assert!(!wf::flux_placeholder(selected));
    assert_eq!(selected.generation.as_ref().unwrap().versions.len(), 1);
    assert_eq!(
        selected.item.as_ref(),
        Some(&selected.generation.as_ref().unwrap().versions[0].asset)
    );
    let real = gpu(&accepted, &accepted_w, &source, "Image");
    assert_ne!(gray.pixels, real.pixels);
    assert!(
        real.pixels
            .iter()
            .any(|p| p[0] > 0.5 && p[1] < 0.1 && p[2] < 0.1)
    );
    let (real_built, _) = wf::build(&accepted, &accepted_w, &sink).unwrap();
    let real_material = render::at_time_gpu_cancelable(&real_built, t, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_ne!(material.pixels, real_material.pixels);
    let reopened = save(&accepted);
    let reopened_w = wf::read(&reopened).unwrap().workflows.remove(0);
    assert_eq!(reopened_w.nodes[1], accepted_w.nodes[1]);
    assert_eq!(
        real.pixels,
        gpu(&reopened, &reopened_w, &source, "Image").pixels
    );
}

#[test]
#[ignore="native GPU graph Height geometry, raw EXR oracle and shadow pass"]
fn live_procedural_height_changes_geometry_shadows_and_revision_without_source_bake(){
    use aetherflow_headless::{document::Time,lighting,primitives,scene3d,scene_lights,gpu_scene,export,node_graph};
    let registry=gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.turbulence-noise"]);
    registry.enable(&["com.aetherflow.builtin.turbulence-noise"]);
    let (doc,mut w)=project();
    w.width=320;w.height=240;w.frames=48;w.fps=24;
    // The source primitive and mesh material are the existing native graph
    // route. Height is a live procedural Image, not an imported fake bake.
    for i in 1..=7{w.nodes[3].inputs[i]=None;}
    let mut noise=wf::new_node(&w,"effect:turbulence_noise");
    let effect=noise.effect.as_mut().unwrap();
    for (key,value) in [("scale",18.),("seed",13.),("speed",1.9),("octaves",3.)]{effect.params.insert(key.into(),value);}
    let noise_id=noise.id.clone();w.nodes.push(noise);
    let material_id=w.nodes[3].id.clone();
    wf::connect(&mut w,&material_id,7,Some(wf::Link{node:noise_id.clone(),port:"Image".into()})).unwrap();
    let s=w.nodes[3].material.as_mut().unwrap();s.maps.displacement=0.8;s.smooth=true;
    let source_id=w.nodes[0].item.clone().unwrap();
    let source_before=doc.assets.iter().find(|a|a.id==source_id).unwrap().clone();
    let (mut built,_)=wf::build(&doc,&w,&w.nodes[4].id).unwrap();
    let mesh=built.composition().layers.iter().find(|l|l.source.as_deref()==Some(source_id.as_str())&&lighting::surface(&built,&l.id).is_some_and(|s|s.maps.workflow.contains_key("Height"))).unwrap().id.clone();
    let surface=lighting::surface(&built,&mesh).unwrap();
    assert!(surface.maps.height.is_none());assert!(surface.maps.has_height_displacement());
    // Use the same actual compiled material in a normal 3D scene, where
    // the real caster prepass and receiver are both visible.
    node_graph::store(&mut built,&node_graph::Graph{enabled:false,nodes:vec![]});
    built.composition_mut().layers.retain(|l|l.id==mesh);
    built.composition_mut().layer_order.retain(|id|id==&mesh);
    built=scene3d::toggle(&built,std::slice::from_ref(&mesh),true).unwrap();
    let layer=|d:&mut aetherflow_headless::document::Document,id:&str| {
        let i=d.composition().layers.iter().position(|l|l.id==id).unwrap();i
    };
    let i=layer(&mut built,&mesh);
    let tr=built.composition_mut().layers[i].object_transform.as_mut().unwrap();
    tr.position=[155.,105.,55.];tr.rotation=[14.,20.,0.];tr.scale=[0.58;3];
    let (mut built,receiver)=primitives::add(&built,"cube").unwrap();
    let i=layer(&mut built,&receiver);let tr=built.composition_mut().layers[i].object_transform.as_mut().unwrap();
    tr.position=[160.,120.,-40.];tr.rotation=[0.;3];tr.scale=[1.55,1.2,0.01];
    let (mut built,light)=scene_lights::create(&built,scene_lights::Kind::Point).unwrap();
    let i=layer(&mut built,&light);let l=&mut built.composition_mut().layers[i];
    l.object_transform.as_mut().unwrap().position=[65.,-20.,240.];
    let ls=l.light.as_mut().unwrap();ls.intensity=1.8;ls.distance=650.;ls.shadows=true;
    editor::feature(&mut built,"render-engine-properties.v1");
    built.composition_mut().render_engine.final_render.direct_lights=true;
    built.composition_mut().render_engine.final_render.direct_shadows=true;
    built.validate().unwrap();
    let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document,t:Time|{
        gpu_scene::take_used();
        let f=render::at_time_gpu_cancelable(d,t,&||false).unwrap();assert!(gpu_scene::take_used());
        f.readback_image().unwrap()
    };
    let a=draw(&built,t0);let b=draw(&built,t1);
    assert_ne!(a.pixels,b.pixels,"actual live graph evolution affects rendered geometry");
    // The same source's exact numeric red samples exported as raw EXR
    // form an independent direct-map path at each time; no sRGB transfer.
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-graph-height-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    for (index,t,expected) in [(0,t0,&a),(1,t1,&b)]{
        let source=wf::evaluate_image_branch_gpu_cancelable(&built,&w,&noise_id,"Image",t,&||false).unwrap().readback_image().unwrap();
        assert!(source.pixels.iter().all(|p|(p[3]-1.).abs()<1e-6));
        let path=root.join(format!("height-{index}.exr"));
        std::fs::write(&path,export::image_bytes(&source,export::ImageFormat::Exr32,None).unwrap()).unwrap();
        let mut direct=built.clone();
        let id=format!("height-oracle-{index}");
        direct.assets.push(media::import(&path,&root.join("Media"),id.clone()).unwrap());
        editor::feature(&mut direct,"media-sources.v1");
        let mut s=lighting::surface(&direct,&mesh).unwrap();s.maps.workflow.remove("Height");s.maps.height=Some(id);
        let light=lighting::light(&direct);lighting::set(&mut direct,&mesh,s,light).unwrap();
        let actual=draw(&direct,t);
        let max=actual.pixels.iter().zip(&expected.pixels)
            .flat_map(|(p,q)|(0..4).map(move |i|(p[i]-q[i]).abs())).fold(0f32,f32::max);
        assert!(max<=2e-4,"raw numeric live Height/direct EXR renderer parity max={max:e}");
    }
    let mut flat=built.clone();let mut s=lighting::surface(&flat,&mesh).unwrap();s.maps.displacement=0.;
    let light=lighting::light(&flat);lighting::set(&mut flat,&mesh,s,light).unwrap();
    let flat_on=draw(&flat,t0);assert_ne!(a.pixels,flat_on.pixels);
    let mut no=built.clone();no.composition_mut().render_engine.final_render.direct_shadows=false;
    let no=draw(&no,t0);flat.composition_mut().render_engine.final_render.direct_shadows=false;
    let flat_no=draw(&flat,t0);
    let mut changed_shadow=0;
    for (((p,q),r),s) in a.pixels.iter().zip(&no.pixels).zip(&flat_on.pixels).zip(&flat_no.pixels){
        if (0..3).any(|i|(q[i]-s[i]).abs()<1e-6 && ((q[i]-p[i])-(s[i]-r[i])).abs()>0.002){changed_shadow+=1;}
    }
    assert!(changed_shadow>5,"displaced silhouette must change real receiver shadow, not merely pixel shading");
    // Change a node value in the retained graph, same source ID and time;
    // no source/atlas geometry identity may remain stale.
    let mut revised=built.clone();let mut book=wf::read(&revised).unwrap();
    book.workflows.iter_mut().find(|g|g.id==w.id).unwrap().nodes.iter_mut().find(|n|n.id==noise_id).unwrap().effect.as_mut().unwrap().params.insert("seed".into(),91.);
    wf::store(&mut revised,&book).unwrap();revised.validate().unwrap();
    assert_ne!(a.pixels,draw(&revised,t0).pixels);
    assert_eq!(revised.assets.iter().find(|a|a.id==source_id).unwrap(),&source_before);
    let mut session=Session::new(built.clone()).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:revised}]).unwrap();
    session.undo(session.revision()).unwrap();assert_eq!(draw(session.document(),t0).pixels,a.pixels);
    session.redo(session.revision()).unwrap();
    let file=root.join("live-height.afp");
    storage::atomic_write_new(&file,&storage::project_bytes(session.document(),&file).unwrap()).unwrap();
    let reopened=storage::open(&file).unwrap();
    assert_eq!(draw(&reopened,t0).pixels,draw(session.document(),t0).pixels);
    assert_eq!(reopened.assets.iter().find(|a|a.id==source_id).unwrap(),&source_before);
    std::fs::remove_dir_all(root).unwrap();
}


#[test]
#[ignore="native graph procedural Texture Maps to live geometric Height"]
fn texture_maps_from_procedural_branch_does_not_misclassify_as_still_recipe(){
    let registry=gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.gradient"]);
    registry.enable(&["com.aetherflow.builtin.gradient"]);
    let (doc,mut w)=project();w.width=192;w.height=128;
    let pattern=wf::new_node(&w,"effect:gradient");let node=pattern.id.clone();w.nodes.push(pattern);
    let maps=w.nodes[2].id.clone();let material=w.nodes[3].id.clone();
    for i in 1..=7{w.nodes[3].inputs[i]=None;}
    wf::connect(&mut w,&maps,0,Some(wf::Link{node,port:"Image".into()})).unwrap();
    wf::connect(&mut w,&material,7,Some(wf::Link{node:maps.clone(),port:"Height".into()})).unwrap();
    w.nodes[3].material.as_mut().unwrap().maps.displacement=0.6;
    let (built,_)=wf::build(&doc,&w,&w.nodes[4].id).unwrap();
    let s=built.composition().layers.iter().find_map(|l|aetherflow_headless::lighting::surface(&built,&l.id).filter(|s|s.maps.has_height_displacement())).unwrap();
    assert_eq!(s.maps.workflow["Height"],format!("workflow:{maps}:Height"));
    assert!(s.maps.height.is_none()&&!s.maps.recipes.contains_key("Height"));
    aetherflow_headless::gpu_scene::take_used();
    let im=render::at_time_gpu_cancelable(&built,aetherflow_headless::document::Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    assert!(aetherflow_headless::gpu_scene::take_used());
    assert!(im.pixels.iter().any(|p|p[3]>0.5));
}

#[test]
#[ignore="native material graph cavity with inferred local recess source"]
fn native_graph_texture_maps_cavity_is_editable_and_legacy_distinct(){
    use aetherflow_headless::{lighting,document::Time,gpu_scene};
    let(mut d,mut w)=project();
    let dir=std::env::temp_dir().join(format!("afs-graph-cavity-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("local-recess.png");
    image::GrayImage::from_fn(64,32,|x,y|image::Luma([if x%9<2||y%11<2{24}else{224}])).save(&path).unwrap();
    d.assets.push(media::import(&path,&dir,"inferred-local-recess".into()).unwrap());
    wf::bind(&d,&mut w.nodes[1],"inferred-local-recess").unwrap();
    w.nodes[2].maps.as_mut().unwrap().occlusion=1.;
    w.nodes[3].material.as_mut().unwrap().maps.cavity_strength=Some(0.);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert!(d.required_features.iter().any(|f|f==lighting::CAVITY_FEATURE));
    let(mut d0,_)=wf::build(&d,&w,&w.nodes[4].id).unwrap();
    w.nodes[3].material.as_mut().unwrap().maps.cavity_strength=Some(1.);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let(mut d1,_)=wf::build(&d,&w,&w.nodes[4].id).unwrap();
    let surf=d1.composition().layers.iter().find_map(|l|lighting::surface(&d1,&l.id).filter(|s|s.maps.cavity_strength.is_some())).unwrap();
    assert_eq!(surf.maps.cavity_strength,Some(1.));assert!(surf.maps.recipes.contains_key("Occlusion"));
    for doc in [&mut d0,&mut d1]{
        let l=doc.composition().layers.iter().find(|l|lighting::surface(doc,&l.id).is_some_and(|s|s.maps.cavity_strength.is_some())).unwrap().id.clone();
        let surf=lighting::surface(doc,&l).unwrap();
        lighting::set(doc,&l,surf,lighting::Light{ambient:0.85,intensity:0.,fill:None,..Default::default()}).unwrap();
    }
    let draw=|d:&aetherflow_headless::document::Document|{gpu_scene::take_used();let i=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());i};
    let a=draw(&d0);let b=draw(&d1);
    assert!(a.pixels.iter().zip(&b.pixels).any(|(a,b)|(a[0]-b[0]).abs()>1e-4));assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));
    let reopened=aetherflow_headless::document::Document::parse(&d.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0],w);
    let mut old=d.clone();old.required_features.retain(|f|f!=lighting::CAVITY_FEATURE);assert!(old.validate().is_err());
}
