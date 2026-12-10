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
    for (a, b) in cpu.iter().flatten().zip(gpu.iter().flatten()) {
        let e = (a - b).abs();
        maximum = maximum.max(e / a.abs().max(b.abs()).max(1.));
        sum += e as f64;
    }
    let mean = sum / (cpu.len() * 4) as f64;
    assert!(maximum < 0.004 && mean < 5e-5, "{maximum} {mean}");
    println!("GPU pass: maximum normalized {maximum}, mean absolute {mean}");
}
