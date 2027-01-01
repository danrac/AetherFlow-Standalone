use aetherflow_headless::{document::Document, editor, render, session::Command, workflows as wf};
fn fixture() -> (Document, wf::Workflow) {
    let mut d = editor::blank();
    editor::materialize_sources(&mut d).unwrap();
    let mut w = wf::new_workflow("test", "Independent workflow");
    w.width = 8;
    w.height = 8;
    let mut source = wf::new_node(&w, "object");
    wf::bind(&d, &mut source, &d.assets[0].id).unwrap();
    w.nodes.push(source);
    w.nodes.push(wf::new_node(&w, "effect:invert"));
    w.nodes.push(wf::new_node(&w, "image_output"));
    wf::connect(
        &mut w,
        "node-2",
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Layer".into(),
        }),
    )
    .unwrap();
    wf::connect(
        &mut w,
        "node-3",
        0,
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into(),
        }),
    )
    .unwrap();
    (d, w)
}
#[test]
fn independent_workflow_builds_renderable_output_and_roundtrips() {
    let (mut d, w) = fixture();
    assert_eq!(wf::outputs(&w.nodes[0]), vec!["Layer"]);
    let original = d.composition().clone();
    let b = wf::Book {
        version: 1,
        workflows: vec![w.clone()],
    };
    wf::store(&mut d, &b).unwrap();
    assert_eq!(d.composition(), &original);
    assert_eq!(
        wf::read(&Document::parse(&d.serialize().unwrap()).unwrap()).unwrap(),
        b
    );
    let (out, id) = wf::build(&d, &w, "node-3").unwrap();
    assert_ne!(id, original.id);
    assert_eq!(&out.compositions[0], &original);
    let image = render::at_frame(&out, 0).unwrap();
    let c = d.assets[0].color_linear;
    for pixel in image.pixels {
        for i in 0..3 {
            assert!((pixel[i] - (1. - c[i] as f32)).abs() < 1e-6);
        }
    }
}

#[test]
fn generated_image_output_bridges_as_a_versioned_timeline_layer() {
    use aetherflow_headless::generation;
    use std::path::PathBuf;

    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc).unwrap();
    let target_composition = doc.composition().id.clone();
    let mut workflow = wf::new_workflow("generated-layer-bridge", "Generated Layer Bridge");
    let generator = wf::new_node(&workflow, "image_generate");
    let generator_id = generator.id.clone();
    workflow.nodes.push(generator);
    let mut target = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut target, &target_composition).unwrap();
    let target_id = target.id.clone();
    workflow.nodes.push(target);
    let hdri_generator = wf::new_node(&workflow, "hdri_generate");
    let hdri_generator_id = hdri_generator.id.clone();
    workflow.nodes.push(hdri_generator);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();

    let ungenerated =
        wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &generator_id, "Image")
            .expect_err("an empty generator must not create a broken composition layer");
    assert!(ungenerated.contains("Generate an output"), "{ungenerated}");
    let ungenerated_hdri = wf::connect_timeline_input(
        &doc,
        &workflow.id,
        &target_id,
        0,
        &hdri_generator_id,
        "Image",
    )
    .expect_err("an empty HDRI generator must not create a broken layer");
    assert!(
        ungenerated_hdri.contains("Generate an output"),
        "{ungenerated_hdri}"
    );

    let directory = std::env::temp_dir().join(format!(
        "afs-generated-layer-bridge-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let first_output =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/media/Gradient.png");
    let second_output =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/roto/astronaut.png");
    let doc = generation::accept(
        &doc,
        &workflow.id,
        &generator_id,
        &first_output,
        &directory,
        "test-provider",
    )
    .unwrap();
    let selected_asset = wf::read(&doc).unwrap().workflows[0].nodes[0]
        .generation
        .as_ref()
        .unwrap()
        .versions[0]
        .asset
        .clone();
    assert_eq!(
        wf::read(&doc).unwrap().workflows[0].nodes[0]
            .item
            .as_deref(),
        Some(selected_asset.as_str()),
        "generation::accept persists the selected asset as a version"
    );

    let connected =
        wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &generator_id, "Image")
            .expect("an Image Generator's saved output must connect to a timeline layer");
    let bridge_before = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    assert_eq!(bridge_before.source_port, "Image");
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge_before.generated_composition)
        .unwrap();
    let child_id = &bridge_before.child_layers[&generator_id];
    assert!(generated
        .layers
        .iter()
        .any(|layer| layer.id == *child_id
            && layer.source.as_deref() == Some(selected_asset.as_str())));

    // `generation::accept` is the same persistence path used when a new
    // provider result is accepted. The bridge compiler refreshes the generated
    // layer while retaining its public connection and target-layer identities.
    let updated = generation::accept(
        &connected,
        &workflow.id,
        &generator_id,
        &second_output,
        &directory,
        "test-provider",
    )
    .unwrap();
    let bridge_after = wf::timeline_bridges(&updated).unwrap().bridges.remove(0);
    assert_eq!(bridge_after.connection_id, bridge_before.connection_id);
    assert_eq!(bridge_after.layer_id, bridge_before.layer_id);
    assert_eq!(
        bridge_after.generated_composition,
        bridge_before.generated_composition
    );
    let updated_node = wf::read(&updated)
        .unwrap()
        .workflows
        .remove(0)
        .nodes
        .remove(0);
    let versions = &updated_node.generation.as_ref().unwrap().versions;
    let latest_asset = versions.last().unwrap().asset.clone();
    assert_eq!(updated_node.item.as_deref(), Some(latest_asset.as_str()));
    let generated = updated
        .compositions
        .iter()
        .find(|composition| composition.id == bridge_after.generated_composition)
        .unwrap();
    let child_id = &bridge_after.child_layers[&generator_id];
    assert!(generated.layers.iter().any(
        |layer| layer.id == *child_id && layer.source.as_deref() == Some(latest_asset.as_str())
    ));

    let reopened = Document::parse(&updated.serialize().unwrap()).unwrap();
    reopened.validate().unwrap();
    let reopened_bridge = wf::timeline_bridges(&reopened).unwrap().bridges.remove(0);
    assert_eq!(reopened_bridge, bridge_after);

    let mut invalid_version = doc.clone();
    let mut invalid_book = wf::read(&invalid_version).unwrap();
    invalid_book.workflows[0].nodes[0]
        .generation
        .as_mut()
        .unwrap()
        .versions
        .clear();
    wf::store(&mut invalid_version, &invalid_book).unwrap();
    let error = wf::connect_timeline_input(
        &invalid_version,
        &workflow.id,
        &target_id,
        0,
        &generator_id,
        "Image",
    )
    .expect_err("an unversioned item must not masquerade as a generated output");
    assert!(error.contains("saved generated version"), "{error}");

    // Duplicating the linked layer creates an ordinary second reference. A
    // disconnect removes only the bridge-owned row and keeps that duplicate
    // and its source composition alive.
    let linked = updated
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .unwrap()
        .layers
        .iter()
        .find(|layer| layer.id == bridge_after.layer_id)
        .unwrap()
        .clone();
    let mut duplicated = updated.clone();
    let mut duplicate = linked;
    let duplicate_id = editor::unique_layer_id(&duplicated);
    duplicate.id = duplicate_id.clone();
    duplicate.name.push_str(" copy");
    duplicated
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .unwrap()
        .layers
        .push(duplicate);
    let composition = duplicated
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .unwrap();
    composition.layer_order.push(duplicate_id.clone());
    duplicated.validate().unwrap();
    let disconnected =
        wf::disconnect_timeline_input(&duplicated, &workflow.id, &target_id, 0).unwrap();
    assert!(wf::timeline_bridges(&disconnected)
        .unwrap()
        .bridges
        .is_empty());
    let target = disconnected
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .unwrap();
    assert!(!target
        .layers
        .iter()
        .any(|layer| layer.id == bridge_after.layer_id));
    assert!(target.layers.iter().any(|layer| layer.id == duplicate_id));
    assert!(disconnected
        .compositions
        .iter()
        .any(|composition| composition.id == bridge_after.generated_composition));

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn composition_and_precomp_outputs_bridge_as_nested_layers_and_reject_cycles() {
    use aetherflow_headless::document::Time;

    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc).unwrap();
    let source_composition = doc.composition().clone();
    let source_composition_id = source_composition.id.clone();
    let mut target_composition = source_composition.clone();
    target_composition.id = "bridge-target-composition".into();
    target_composition.name = "Bridge Target".into();
    target_composition.layers.clear();
    target_composition.layer_order.clear();
    target_composition.duration = Time::new(48, 24).unwrap();
    let target_composition_id = target_composition.id.clone();
    doc.compositions.push(target_composition);

    let mut workflow = wf::new_workflow("composition-layer-bridge", "Composition Layer Bridge");
    let mut source = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut source, &source_composition_id).unwrap();
    let source_id = source.id.clone();
    workflow.nodes.push(source);
    let effect = wf::new_node(&workflow, "effect:invert");
    let effect_id = effect.id.clone();
    workflow.nodes.push(effect);
    let mut target = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut target, &target_composition_id).unwrap();
    target.timeline_inputs.resize(2, None);
    let target_id = target.id.clone();
    workflow.nodes.push(target);
    wf::connect(
        &mut workflow,
        &effect_id,
        0,
        Some(wf::Link {
            node: source_id.clone(),
            port: "Layer".into(),
        }),
    )
    .unwrap();
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let direct_connected =
        wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &source_id, "Layer")
            .expect("a bound Composition Input must be usable as a nested timeline layer");
    let connected = wf::connect_timeline_input(
        &direct_connected,
        &workflow.id,
        &target_id,
        1,
        &effect_id,
        "Image",
    )
    .expect("a bound Composition upstream through an effect must remain bridgeable");
    let bridge = wf::timeline_bridges(&connected)
        .unwrap()
        .bridges
        .into_iter()
        .find(|bridge| bridge.input == 0)
        .unwrap();
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.generated_composition)
        .unwrap();
    assert!(generated
        .layers
        .iter()
        .any(|layer| layer.source.as_deref() == Some(&source_composition_id)));
    let target = connected
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition_id)
        .unwrap();
    assert_eq!(target.duration, Time::new(48, 24).unwrap());
    assert_eq!(
        connected
            .compositions
            .iter()
            .find(|composition| composition.id == source_composition_id)
            .unwrap()
            .duration,
        source_composition.duration
    );

    // The standard Pre-comp node's Layer output takes the same bridge path.
    let mut precomp_workflow = wf::new_workflow("precomp-layer-bridge", "Pre-comp Layer Bridge");
    let mut object = wf::new_node(&precomp_workflow, "object");
    wf::bind(&connected, &mut object, &connected.assets[0].id).unwrap();
    let object_id = object.id.clone();
    precomp_workflow.nodes.push(object);
    let precomp = wf::new_node(&precomp_workflow, "precomp");
    let precomp_id = precomp.id.clone();
    precomp_workflow.nodes.push(precomp.clone());
    let mut nested_target = wf::new_node(&precomp_workflow, "composition");
    wf::bind(&connected, &mut nested_target, &target_composition_id).unwrap();
    let nested_target_id = nested_target.id.clone();
    precomp_workflow.nodes.push(nested_target);
    wf::connect(
        &mut precomp_workflow,
        &precomp_id,
        0,
        Some(wf::Link {
            node: object_id,
            port: "Layer".into(),
        }),
    )
    .unwrap();
    let mut before_precomp = connected.clone();
    let mut book = wf::read(&before_precomp).unwrap();
    book.workflows.push(precomp_workflow.clone());
    wf::store(&mut before_precomp, &book).unwrap();
    let precomp_doc = wf::connect_timeline_input(
        &before_precomp,
        &precomp_workflow.id,
        &nested_target_id,
        0,
        &precomp_id,
        "Layer",
    )
    .unwrap();
    let precomp_bridge_index = wf::timeline_bridges(&precomp_doc)
        .unwrap()
        .bridges
        .iter()
        .position(|bridge| bridge.workflow_id == precomp_workflow.id)
        .expect("Pre-comp source should own its own timeline bridge");
    let precomp_bridge = wf::timeline_bridges(&precomp_doc)
        .unwrap()
        .bridges
        .remove(precomp_bridge_index);
    let precomp_layer = precomp_doc
        .compositions
        .iter()
        .find(|composition| composition.id == precomp_bridge.generated_composition)
        .unwrap()
        .layers
        .iter()
        .find(|layer| layer.id == precomp_bridge.child_layers[&precomp_id])
        .unwrap();
    assert!(precomp_doc
        .compositions
        .iter()
        .any(|composition| composition.id == precomp_layer.source.as_deref().unwrap()));

    // Existing mappings and their authored node/port IDs survive the new bridge.
    let old_links=wf::timeline_bridges(&before_precomp).unwrap().bridges;
    let new_links=wf::timeline_bridges(&precomp_doc).unwrap().bridges;
    assert_eq!(new_links.len(),old_links.len()+1);
    for old in &old_links {assert!(new_links.iter().any(|new|new==old));}
    let mut session=aetherflow_headless::session::Session::new(before_precomp.clone()).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:precomp_doc.clone()}]).unwrap();
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before_precomp);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&precomp_doc);
    let mut reopened=Document::parse(&precomp_doc.serialize().unwrap()).unwrap();
    assert_eq!(reopened,precomp_doc);
    let mut visible=precomp_doc.clone();
    visible.active_composition=Some(target_composition_id.clone());
    reopened.active_composition=Some(target_composition_id.clone());
    let frame=render::at_frame(&visible,0).unwrap();
    assert!(frame.pixels.iter().any(|p|p[3]>0.));
    assert_eq!(render::at_frame(&reopened,0).unwrap().pixels,frame.pixels);
    
    // A Composition Input that already contains the target composition cannot
    // form a new recursive edge back into that target.
    let mut cycle_doc = doc.clone();
    let mut cycle_target_composition = source_composition.clone();
    cycle_target_composition.id = "cycle-target-composition".into();
    cycle_target_composition.name = "Cycle Target".into();
    cycle_target_composition.layers.clear();
    cycle_target_composition.layer_order.clear();
    let cycle_target_composition_id = cycle_target_composition.id.clone();
    cycle_doc.compositions.push(cycle_target_composition);
    let (_, Command::ReplaceDocument { document }) =
        editor::instance(&cycle_doc, &cycle_target_composition_id).unwrap()
    else {
        panic!("composition instance should produce a document replacement")
    };
    cycle_doc = document;

    let mut cycle_workflow = wf::new_workflow("composition-cycle", "Composition Cycle");
    let mut cycle_source = wf::new_node(&cycle_workflow, "composition");
    wf::bind(&cycle_doc, &mut cycle_source, &source_composition_id).unwrap();
    let cycle_source_id = cycle_source.id.clone();
    cycle_workflow.nodes.push(cycle_source);
    let mut cycle_target = wf::new_node(&cycle_workflow, "composition");
    wf::bind(&cycle_doc, &mut cycle_target, &cycle_target_composition_id).unwrap();
    let cycle_target_id = cycle_target.id.clone();
    cycle_workflow.nodes.push(cycle_target);
    wf::store(
        &mut cycle_doc,
        &wf::Book {
            version: 1,
            workflows: vec![cycle_workflow.clone()],
        },
    )
    .unwrap();
    let before = cycle_doc.clone();
    let error = wf::connect_timeline_input(
        &cycle_doc,
        &cycle_workflow.id,
        &cycle_target_id,
        0,
        &cycle_source_id,
        "Layer",
    )
    .expect_err("recursive composition source must be refused");
    assert!(error.to_ascii_lowercase().contains("cycle"), "{error}");
    assert_eq!(cycle_doc, before, "cycle refusal must be atomic");
}

#[test]
#[ignore = "writes an isolated local review fixture when AFS_BRIDGE_REVIEW_OUTPUT is set"]
fn write_generated_image_nested_composition_bridge_review_fixture() {
    use aetherflow_headless::{generation, storage};
    use std::path::PathBuf;

    let output = PathBuf::from(
        std::env::var_os("AFS_BRIDGE_REVIEW_OUTPUT").expect("isolated review project path"),
    );
    assert!(
        !output.exists(),
        "preserve an existing review fixture rather than replacing it"
    );
    let project_root = output.parent().expect("review project parent");
    std::fs::create_dir_all(project_root).unwrap();
    let media_root = project_root.join("GeneratedMedia");
    std::fs::create_dir_all(&media_root).unwrap();

    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc).unwrap();
    let source_composition_id = doc.composition().id.clone();
    let mut target_composition = doc.composition().clone();
    target_composition.id = "runtime-connect-review-target".into();
    target_composition.name = "Bridge Review · Target Composition".into();
    target_composition.layers.clear();
    target_composition.layer_order.clear();
    let target_composition_id = target_composition.id.clone();
    doc.compositions.push(target_composition);
    editor::feature(&mut doc, "composition-instances.v1");

    let mut workflow = wf::new_workflow("runtime-connect-review", "Runtime Connect Review");
    let generator = wf::new_node(&workflow, "image_generate");
    let generator_id = generator.id.clone();
    workflow.nodes.push(generator);

    let mut composition_source = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut composition_source, &source_composition_id).unwrap();
    let composition_source_id = composition_source.id.clone();
    workflow.nodes.push(composition_source);

    let mut object_source = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut object_source, &doc.assets[0].id).unwrap();
    let object_source_id = object_source.id.clone();
    workflow.nodes.push(object_source);

    let precomp = wf::new_node(&workflow, "precomp");
    let precomp_id = precomp.id.clone();
    workflow.nodes.push(precomp);

    let mut target = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut target, &target_composition_id).unwrap();
    target.timeline_inputs.resize(3, None);
    let target_id = target.id.clone();
    workflow.nodes.push(target);
    wf::connect(
        &mut workflow,
        &precomp_id,
        0,
        Some(wf::Link {
            node: object_source_id,
            port: "Layer".into(),
        }),
    )
    .unwrap();
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();

    let image = std::env::var_os("AFS_BRIDGE_REVIEW_IMAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/media/Gradient.png")
        });
    let provider = std::env::var("AFS_BRIDGE_REVIEW_PROVIDER")
        .unwrap_or_else(|_| "repository-gradient-review-fixture".into());
    doc = generation::accept(
        &doc,
        &workflow.id,
        &generator_id,
        &image,
        &media_root,
        &provider,
    )
    .unwrap();
    doc = wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &generator_id, "Image")
        .unwrap();
    doc = wf::connect_timeline_input(
        &doc,
        &workflow.id,
        &target_id,
        1,
        &composition_source_id,
        "Layer",
    )
    .unwrap();
    doc = wf::connect_timeline_input(&doc, &workflow.id, &target_id, 2, &precomp_id, "Layer")
        .unwrap();
    doc = wf::reorder_timeline_inputs(&doc, &workflow.id, &target_id, 0, 2).unwrap();
    doc.validate().unwrap();
    let bridge_book = wf::timeline_bridges(&doc).unwrap();
    assert_eq!(bridge_book.bridges.len(), 3);
    storage::atomic_write(
        &output,
        &storage::project_bytes(&doc, &output).unwrap(),
        storage::Fault::None,
    )
    .unwrap();
    let reopened = storage::open(&output).unwrap();
    reopened.validate().unwrap();
    assert_eq!(
        wf::timeline_bridges(&reopened).unwrap().bridges,
        bridge_book.bridges
    );
    assert_eq!(
        reopened
            .compositions
            .iter()
            .find(|composition| composition.id == target_composition_id)
            .unwrap()
            .layer_order
            .len(),
        3
    );
}

#[test]
fn gpu_large_workflow_canvas_requires_project_feature_and_survives_edit_build_roundtrip() {
    let (mut doc, mut workflow) = fixture();
    workflow.width = 3840;
    workflow.height = 2160;
    let large_book = wf::Book {
        version: 1,
        workflows: vec![workflow.clone()],
    };

    // Standalone books and documents without the explicit capability retain
    // the old admission limit.
    assert!(wf::store(&mut doc, &large_book).is_err());
    assert!(wf::connect(
        &mut workflow,
        "node-2",
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Layer".into(),
        }),
    )
    .is_err());

    let no_feature_doc = doc.clone();
    editor::feature(&mut doc, "gpu-large-canvas.v1");
    wf::store(&mut doc, &large_book).unwrap();
    doc.validate().unwrap();
    let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert!(reopened
        .required_features
        .iter()
        .any(|feature| feature == "gpu-large-canvas.v1"));
    assert_eq!(wf::read(&reopened).unwrap(), large_book);

    let mut edited_workflow = wf::read(&reopened).unwrap().workflows[0].clone();
    wf::connect_in_document(
        &reopened,
        &mut edited_workflow,
        "node-2",
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Layer".into(),
        }),
    )
    .unwrap();
    let mut edited_document = reopened.clone();
    wf::store(
        &mut edited_document,
        &wf::Book {
            version: 1,
            workflows: vec![edited_workflow.clone()],
        },
    )
    .unwrap();
    let edited_reopened = Document::parse(&edited_document.serialize().unwrap()).unwrap();
    assert_eq!(
        wf::read(&edited_reopened).unwrap().workflows[0],
        edited_workflow
    );
    edited_reopened.validate().unwrap();
    let (built, _) = wf::build(&no_feature_doc, &edited_workflow, "node-3").unwrap();
    assert!(built
        .required_features
        .iter()
        .any(|feature| feature == "gpu-large-canvas.v1"));
    assert_eq!(
        (built.composition().width, built.composition().height),
        (3840, 2160)
    );
    built.validate().unwrap();
}

#[test]
fn gpu_large_workflow_canvas_keeps_side_and_pixel_caps() {
    let (mut doc, workflow) = fixture();
    editor::feature(&mut doc, "gpu-large-canvas.v1");

    let mut oversized_side = workflow.clone();
    oversized_side.width = 8193;
    oversized_side.height = 2048;
    assert!(wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![oversized_side],
        }
    )
    .is_err());

    let mut oversized_pixels = workflow;
    oversized_pixels.width = 4097;
    oversized_pixels.height = 4097;
    assert!(wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![oversized_pixels],
        }
    )
    .is_err());
}

#[test]
#[ignore = "requires native GPU; validates an uncapped UHD workflow through document roundtrip and resident rendering"]
fn gpu_uncapped_uhd_workflow_roundtrips_and_renders_resident_frame() {
    let (mut doc, mut workflow) = fixture();
    workflow.width = 3840;
    workflow.height = 2160;
    editor::feature(&mut doc, "gpu-large-canvas.v1");
    workflow.nodes.retain(|node| node.id == "node-1");
    let source_id = workflow.nodes[0].id.clone();
    let output = wf::new_node(&workflow, "image_output");
    let output_id = output.id.clone();
    workflow.nodes.push(output);
    wf::connect_in_document(
        &doc,
        &mut workflow,
        &output_id,
        0,
        Some(wf::Link {
            node: source_id.clone(),
            port: "Layer".into(),
        }),
    )
    .unwrap();
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0], workflow);
    reopened.validate().unwrap();

    let frame = wf::evaluate_image_branch_gpu_cancelable(
        &reopened,
        &workflow,
        &source_id,
        "Layer",
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
        &|| false,
    )
    .unwrap();
    assert_eq!([frame.width(), frame.height()], [3840, 2160]);
    let pixels = frame.readback_image().unwrap();
    let expected = doc.assets[0].color_linear;
    for index in [(1080 * 3840 + 1920) as usize] {
        for (channel, expected_channel) in expected.iter().enumerate().take(3) {
            assert!(
                (pixels.pixels[index][channel] - *expected_channel as f32).abs() < 1e-5,
                "pixel {index} channel {channel}: got {}, expected {}",
                pixels.pixels[index][channel],
                expected[channel] as f32,
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn workflow_image_branch_returns_owned_resident_frame_with_metadata() {
    let (doc, mut workflow) = fixture();
    workflow.width = 8;
    workflow.height = 8;
    let original_doc = doc.serialize().unwrap();
    let original_workflow = workflow.clone();
    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();

    let frame =
        wf::evaluate_image_branch_gpu_cancelable(&doc, &workflow, "node-1", "Layer", time, &|| {
            false
        })
        .unwrap();

    assert_eq!((frame.width(), frame.height()), (8, 8));
    assert_eq!(frame.time(), time);
    assert_eq!(frame.role(), render::ImageRole::Color);
    assert_eq!(
        frame.depth(),
        aetherflow_headless::precision::depth(&doc) as u8
    );
    frame.wait_for_gpu_completion().unwrap();
    assert_eq!(doc.serialize().unwrap(), original_doc);
    assert_eq!(workflow, original_workflow);
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn workflow_image_branch_preserves_numeric_data_role() {
    let (doc, mut workflow) = fixture();
    workflow.nodes.truncate(1);
    let source_id = workflow.nodes[0].id.clone();
    let maps = wf::new_node(&workflow, "texture_maps");
    let maps_id = maps.id.clone();
    workflow.nodes.push(maps);
    wf::connect(
        &mut workflow,
        &maps_id,
        0,
        Some(wf::Link {
            node: source_id,
            port: "Layer".into(),
        }),
    )
    .unwrap();
    let time = aetherflow_headless::document::Time::new(1, 2).unwrap();

    let frame = wf::evaluate_image_branch_gpu_cancelable(
        &doc,
        &workflow,
        &maps_id,
        "Normal",
        time,
        &|| false,
    )
    .unwrap();

    assert_eq!(frame.role(), render::ImageRole::Normal);
    assert_eq!(frame.time(), time);
    assert_eq!(
        frame.depth(),
        aetherflow_headless::precision::depth(&doc) as u8
    );
    frame.wait_for_gpu_completion().unwrap();
}
#[test]
fn presets_relink_by_unique_name_and_reject_cycles_and_wrong_ports_atomically() {
    let (d, mut w) = fixture();
    let bytes = wf::preset(&w).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(json["workflow"]["nodes"][0]["item"].is_null());
    assert_eq!(
        wf::import(&bytes, &d).unwrap().nodes[0].item,
        w.nodes[0].item
    );
    let mut other = d.clone();
    other.assets[0].name = "Different".into();
    assert!(wf::import(&bytes, &other).unwrap().nodes[0].item.is_none());
    let before = w.clone();
    assert!(wf::connect(
        &mut w,
        "node-2",
        0,
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into()
        })
    )
    .is_err());
    assert_eq!(w, before);
    assert!(wf::connect(
        &mut w,
        "node-2",
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Audio".into()
        })
    )
    .is_err());
    assert_eq!(w, before);
    let mut unbound = before;
    unbound.nodes[0].item = None;
    assert!(wf::build(&d, &unbound, "node-3").is_err());
}

#[test]
fn composition_input_accepts_dynamic_layers_and_feeds_viewer_or_render() {
    let mut d = editor::blank();
    {
        let c = d.composition_mut();
        c.width = 8;
        c.height = 8;
        let l = &mut c.layers[0];
        l.position = [0., 0.];
        l.size = [8., 8.];
        l.tracks.clear();
        l.color_linear = [0., 0., 1., 1.];
    }
    editor::materialize_sources(&mut d).unwrap();
    let mut a = d.assets[0].clone();
    a.id = "red-input".into();
    a.name = "Red".into();
    a.size = [4., 4.];
    a.color_linear = [1., 0., 0., 1.];
    d.assets.push(a);
    let original = d.composition().clone();
    let mut w = wf::new_workflow("comp-workflow", "Composition inputs");
    w.width = 8;
    w.height = 8;
    let mut comp = wf::new_node(&w, "composition");
    wf::bind(&d, &mut comp, &original.id).unwrap();
    comp.inputs = vec![None; 2];
    w.nodes.push(comp);
    let mut object = wf::new_node(&w, "object");
    wf::bind(&d, &mut object, "red-input").unwrap();
    w.nodes.push(object);
    w.nodes.push(wf::new_node(&w, "image_output"));
    wf::connect(
        &mut w,
        "node-1",
        0,
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into(),
        }),
    )
    .unwrap();
    wf::connect(
        &mut w,
        "node-3",
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        }),
    )
    .unwrap();
    for sink in ["image_output", "render_output"] {
        w.nodes[2].kind = sink.into();
        let (output, _) = wf::build(&d, &w, "node-3").unwrap();
        assert_eq!(output.compositions[0], original);
        let im = render::at_frame(&output, 0).unwrap();
        assert_eq!(im.pixels[0], [0., 0., 1., 1.]);
        assert_eq!(im.pixels[3 * 8 + 3], [1., 0., 0., 1.]);
    }
    assert!(wf::bind(&d, &mut w.nodes[0], "red-input").is_err());
    w.nodes[0].inputs.resize(9, None);
    assert!(wf::check(&wf::Book {
        version: 1,
        workflows: vec![w]
    })
    .is_err());
}

#[test]
fn batch_outputs_are_named_independent_snapshots_and_reject_broken_branches() {
    let (d, mut w) = fixture();
    w.nodes[2].kind = "render_output".into();
    w.nodes[2].name = "Cool".into();
    let mut n = wf::new_node(&w, "render_output");
    n.name = "Original".into();
    let id = n.id.clone();
    w.nodes.push(n);
    wf::connect(
        &mut w,
        &id,
        0,
        Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        }),
    )
    .unwrap();
    let saved = d.clone();
    let batch = wf::render_batch(&d, &w).unwrap();
    assert_eq!(d, saved);
    assert_eq!(batch.len(), 2);
    assert_ne!(batch[0].0, batch[1].0);
    let a = render::at_frame(&batch[0].1, 0).unwrap();
    let b = render::at_frame(&batch[1].1, 0).unwrap();
    assert_ne!(a.pixels, b.pixels);
    let mut edited = d.clone();
    edited.assets[0].color_linear = [0.2, 0.3, 0.4, 1.];
    assert_eq!(render::at_frame(&batch[1].1, 0).unwrap().pixels, b.pixels);
    assert_ne!(
        render::at_frame(&wf::render_batch(&edited, &w).unwrap()[1].1, 0)
            .unwrap()
            .pixels,
        b.pixels
    );
    w.name = "../../Delivery".into();
    assert!(wf::render_batch(&d, &w)
        .unwrap()
        .iter()
        .all(|(name, _)| !name.contains('/') && !name.contains('.')));
    w.nodes.last_mut().unwrap().inputs[0] = None;
    assert!(wf::render_batch(&d, &w).is_err());
}

#[test]
fn picture_sequence_cuts_trim_and_snapshots_are_exact() {
    let mut d = editor::blank();
    editor::materialize_sources(&mut d).unwrap();
    let mut red = d.assets[0].clone();
    red.id = "red".into();
    red.name = "Red".into();
    red.color_linear = [1., 0., 0., 1.];
    red.size = [8., 8.];
    let mut blue = red.clone();
    blue.id = "blue".into();
    blue.name = "Blue".into();
    blue.color_linear = [0., 0., 1., 1.];
    d.assets.extend([red, blue]);
    let mut w = wf::new_workflow("seq", "Cuts");
    w.width = 8;
    w.height = 8;
    w.frames = 6;
    for source in ["red", "blue"] {
        let mut n = wf::new_node(&w, "object");
        wf::bind(&d, &mut n, source).unwrap();
        w.nodes.push(n);
    }
    let mut n = wf::new_node(&w, "sequence");
    n.inputs = vec![
        Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        }),
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into(),
        }),
    ];
    n.segments = vec![
        wf::Segment { trim: 2, frames: 3 },
        wf::Segment { trim: 0, frames: 3 },
    ];
    w.nodes.push(n);
    let mut out = wf::new_node(&w, "render_output");
    out.inputs[0] = Some(wf::Link {
        node: "node-3".into(),
        port: "Image".into(),
    });
    w.nodes.push(out);
    wf::store(
        &mut d,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )
    .unwrap();
    let reopened = Document::parse(&d.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0], w);
    let original = d.clone();
    let (built, _) = wf::build(&d, &w, "node-4").unwrap();
    assert_eq!(d, original);
    for frame in 0..6 {
        let color = if frame < 3 {
            [1., 0., 0., 1.]
        } else {
            [0., 0., 1., 1.]
        };
        assert!(render::at_frame(&built, frame)
            .unwrap()
            .pixels
            .iter()
            .all(|p| *p == color));
    }
    let seq = built
        .compositions
        .iter()
        .find(|c| c.name == "Picture Sequence")
        .unwrap();
    let t = aetherflow_headless::evaluate::source_time(
        &seq.layers[0],
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
    )
    .unwrap();
    assert_eq!(t, aetherflow_headless::document::Time::new(2, 24).unwrap());
    d.assets
        .iter_mut()
        .find(|a| a.id == "red")
        .unwrap()
        .color_linear = [0., 1., 0., 1.];
    assert_eq!(
        render::at_frame(&built, 0).unwrap().pixels[0],
        [1., 0., 0., 1.]
    );
    assert_eq!(
        render::at_frame(&wf::build(&d, &w, "node-4").unwrap().0, 0)
            .unwrap()
            .pixels[0],
        [0., 1., 0., 1.]
    );
    let again = Document::parse(&built.serialize().unwrap()).unwrap();
    assert_eq!(
        render::at_frame(&again, 3).unwrap().pixels,
        render::at_frame(&built, 3).unwrap().pixels
    );
    let mut moved = w.clone();
    moved.nodes[0].instance.offset[0] = 100.;
    assert_ne!(
        render::at_frame(&wf::build(&original, &moved, "node-4").unwrap().0, 0)
            .unwrap()
            .pixels,
        render::at_frame(&built, 0).unwrap().pixels
    );
    let mut dissolved = w.clone();
    dissolved.nodes[2].overlap_frames = 1;
    let dissolve = wf::build(&original, &dissolved, "node-4").unwrap().0;
    let mid = render::at_time(
        &dissolve,
        aetherflow_headless::document::Time::new(5, 48).unwrap(),
    )
    .unwrap();
    for p in mid.pixels {
        assert!(
            (p[0] - 0.5).abs() < 0.005 && (p[2] - 0.5).abs() < 0.005 && p[3] == 1.,
            "{p:?}"
        );
    }
    assert_eq!(
        render::at_frame(&dissolve, 3).unwrap().pixels[0],
        [0., 0., 1., 1.]
    );
    assert_eq!(
        Document::parse(&dissolve.serialize().unwrap()).unwrap(),
        dissolve
    );
    assert_eq!(
        dissolve.extensions["org.aetherflow.audio-fades.v1"]
            .as_object()
            .unwrap()
            .len(),
        1
    );
    dissolved.nodes[2].overlap_frames = 2;
    assert!(wf::build(&d, &dissolved, "node-4").is_err());
    w.nodes[2].sequence_audio = true;
    let audio = wf::build(&d, &w, "node-4").unwrap().0;
    let route = &audio.extensions["org.aetherflow.audio-routing.v1"][&audio.composition().id];
    assert_eq!(route.as_array().unwrap().len(), 1);
    let layer = audio
        .composition()
        .layers
        .iter()
        .find(|l| l.id == route[0].as_str().unwrap())
        .unwrap();
    assert_eq!(
        audio
            .compositions
            .iter()
            .find(|c| Some(&c.id) == layer.source.as_ref())
            .unwrap()
            .layers
            .len(),
        2
    );
    assert_eq!(Document::parse(&audio.serialize().unwrap()).unwrap(), audio);
    let mut processed = w.clone();
    let mut effect = wf::new_node(&processed, "effect:invert");
    effect.inputs[0] = Some(wf::Link {
        node: "node-3".into(),
        port: "Image".into(),
    });
    processed.nodes[3].inputs[0] = Some(wf::Link {
        node: effect.id.clone(),
        port: "Image".into(),
    });
    processed.nodes.push(effect);
    assert!(wf::build(&d, &processed, "node-4")
        .unwrap_err()
        .contains("directly"));
    let mut legacy = serde_json::to_value(&w).unwrap();
    for n in legacy["nodes"].as_array_mut().unwrap() {
        n.as_object_mut().unwrap().remove("sequence_audio");
    }
    let legacy: wf::Workflow = serde_json::from_value(legacy).unwrap();
    assert!(!legacy.nodes[2].sequence_audio);
    w.nodes[2].segments[0].frames = 7;
    assert!(wf::build(&d, &w, "node-4").is_err());
}

#[test]
fn picture_sequence_composition_trim_uses_seconds_across_frame_rates() {
    use aetherflow_headless::document::Time;
    let d = editor::demo();
    let mut w = wf::new_workflow("timing", "Timing");
    w.width = d.composition().width;
    w.height = d.composition().height;
    w.fps = 30;
    w.frames = 15;
    let mut source = wf::new_node(&w, "composition");
    wf::bind(&d, &mut source, &d.composition().id).unwrap();
    w.nodes.push(source);
    let mut seq = wf::new_node(&w, "sequence");
    seq.inputs = vec![Some(wf::Link {
        node: "node-1".into(),
        port: "Image".into(),
    })];
    seq.segments = vec![wf::Segment {
        trim: 10,
        frames: 15,
    }];
    w.nodes.push(seq);
    let mut output = wf::new_node(&w, "image_output");
    output.inputs[0] = Some(wf::Link {
        node: "node-2".into(),
        port: "Image".into(),
    });
    w.nodes.push(output);
    let (built, _) = wf::build(&d, &w, "node-3").unwrap();
    for frame in [14, 0, 7, 0] {
        assert_eq!(
            render::at_frame(&built, frame).unwrap().pixels,
            render::at_time(&d, Time::new(frame + 10, 30).unwrap())
                .unwrap()
                .pixels
        );
    }
    w.nodes[1].segments[0].trim = 216000;
    assert!(wf::build(&d, &w, "node-3")
        .unwrap_err()
        .contains("duration"));
}

fn sequencer_fixture() -> (Document, wf::Workflow, Vec<String>) {
    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc).unwrap();
    editor::feature(&mut doc, "composition-instances.v1");
    let base = doc.composition().clone();
    let durations = [
        aetherflow_headless::document::Time::new(1, 2).unwrap(),
        aetherflow_headless::document::Time::new(2, 3).unwrap(),
        aetherflow_headless::document::Time::new(1, 4).unwrap(),
    ];
    let colors = [[1., 0., 0., 1.], [0., 1., 0., 1.], [0., 0., 1., 1.]];
    let mut source_ids = Vec::new();
    for (index, duration) in durations.into_iter().enumerate() {
        let mut source = base.clone();
        source.id = format!("sequencer-source-{index}");
        source.name = format!("Source {index}");
        source.width = 8;
        source.height = 8;
        source.duration = duration;
        source.fps = aetherflow_headless::document::Time::new([24, 25, 60][index], 1).unwrap();
        let mut color_asset = doc.assets[0].clone();
        color_asset.id = format!("sequencer-color-{index}");
        color_asset.name = format!("Sequencer Color {index}");
        color_asset.kind = "solid".into();
        color_asset.size = [8., 8.];
        color_asset.color_linear = colors[index];
        doc.assets.push(color_asset);
        let old_ids: Vec<_> = source.layers.iter().map(|layer| layer.id.clone()).collect();
        let new_ids: Vec<_> = old_ids
            .iter()
            .map(|id| format!("sequencer-source-{index}-{id}"))
            .collect();
        for layer in &mut source.layers {
            layer.id = format!("sequencer-source-{index}-{}", layer.id);
        }
        for id in &mut source.layer_order {
            if let Some((_, new)) = old_ids.iter().zip(&new_ids).find(|(old, _)| *old == id) {
                *id = new.clone();
            }
        }
        let mut solid = source.layers.remove(0);
        solid.id = format!("sequencer-source-{index}-solid");
        solid.name = format!("Source color {index}");
        solid.kind = "solid".into();
        solid.source = Some(format!("sequencer-color-{index}"));
        solid.position = [0., 0.];
        solid.size = [8., 8.];
        solid.color_linear = colors[index];
        source.layers = vec![solid.clone()];
        source.layer_order = vec![solid.id];
        source_ids.push(source.id.clone());
        doc.compositions.push(source);
    }

    let mut workflow = wf::new_workflow("sequencer-test", "Sequencer Test");
    workflow.width = 8;
    workflow.height = 8;
    workflow.fps = 30;
    workflow.frames = 30;
    for (index, source_id) in source_ids.iter().enumerate() {
        let mut node = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut node, source_id).unwrap();
        assert_eq!(node.id, format!("node-{}", index + 1));
        workflow.nodes.push(node);
    }
    let mut sequencer = wf::new_node(&workflow, "sequencer");
    sequencer.inputs = source_ids
        .iter()
        .enumerate()
        .map(|(index, _)| {
            Some(wf::Link {
                node: format!("node-{}", index + 1),
                port: "Image".into(),
            })
        })
        .collect();
    sequencer.sequencer_slots = vec![wf::SequencerSlot::default(); source_ids.len()];
    let sequencer_id = sequencer.id.clone();
    workflow.nodes.push(sequencer);
    let mut output = wf::new_node(&workflow, "image_output");
    output.inputs[0] = Some(wf::Link {
        node: sequencer_id,
        port: "Image".into(),
    });
    workflow.nodes.push(output);
    (doc, workflow, source_ids)
}

#[test]
fn duration_sequencer_materializes_ordered_full_source_layers_and_roundtrips() {
    use aetherflow_headless::document::Time;

    let (doc, mut workflow, source_ids) = sequencer_fixture();
    let colors = [[1., 0., 0., 1.], [0., 1., 0., 1.], [0., 0., 1., 1.]];
    for (index, source_id) in source_ids.iter().enumerate() {
        let mut source_doc = doc.clone();
        source_doc.active_composition = Some(source_id.clone());
        assert_eq!(
            render::at_frame(&source_doc, 0).unwrap().pixels[0],
            colors[index]
        );
    }
    let sequencer = workflow
        .nodes
        .iter_mut()
        .find(|node| node.kind == "sequencer")
        .unwrap();
    // The UI's reorder operation moves the link and slot together.
    wf::reorder_sequencer_slots(sequencer, 0, 2).unwrap();

    let sequencer = sequencer.clone();
    let schedule = wf::sequencer_schedule(&doc, &workflow, &sequencer).unwrap();
    assert_eq!(schedule[0].start, Time::new(0, 1).unwrap());
    assert_eq!(schedule[1].start, Time::new(2, 3).unwrap());
    assert_eq!(schedule[2].start, Time::new(11, 12).unwrap());
    assert_eq!(schedule[2].end, Time::new(17, 12).unwrap());
    assert_eq!(schedule[2].source_duration, Time::new(1, 2).unwrap());

    let (built, _) = wf::build(&doc, &workflow, "node-5").unwrap();
    let sequence = built
        .compositions
        .iter()
        .find(|composition| composition.name == "Sequencer")
        .unwrap();
    assert_eq!(sequence.duration, Time::new(17, 12).unwrap());
    let layers: Vec<_> = sequence
        .layer_order
        .iter()
        .map(|id| {
            sequence
                .layers
                .iter()
                .find(|layer| &layer.id == id)
                .unwrap()
        })
        .collect();
    assert_eq!(layers.len(), 3);
    assert_eq!(layers[0].source.as_deref(), Some(source_ids[1].as_str()));
    assert_eq!(layers[1].source.as_deref(), Some(source_ids[2].as_str()));
    assert_eq!(layers[2].source.as_deref(), Some(source_ids[0].as_str()));
    assert_eq!(
        layers[0].timing.as_ref().unwrap().start,
        Time::new(0, 1).unwrap()
    );
    assert_eq!(
        layers[0].timing.as_ref().unwrap().out_point,
        Time::new(2, 3).unwrap()
    );
    assert_eq!(
        layers[2].timing.as_ref().unwrap().out_point,
        Time::new(17, 12).unwrap()
    );
    let mut sequence_doc = built.clone();
    sequence_doc.active_composition = Some(sequence.id.clone());
    assert_eq!(
        render::at_frame(&sequence_doc, 0).unwrap().pixels[0],
        colors[1]
    );
    assert_eq!(
        render::at_frame(&sequence_doc, 21).unwrap().pixels[0],
        colors[2]
    );
    assert_eq!(
        render::at_frame(&sequence_doc, 28).unwrap().pixels[0],
        colors[0]
    );
    assert_eq!(render::at_frame(&built, 0).unwrap().pixels[0], colors[1]);
    assert_eq!(render::at_frame(&built, 21).unwrap().pixels[0], colors[2]);
    assert_eq!(render::at_frame(&built, 28).unwrap().pixels[0], colors[0]);

    let mut longer = doc.clone();
    longer
        .compositions
        .iter_mut()
        .find(|composition| composition.id == source_ids[1])
        .unwrap()
        .duration = Time::new(1, 1).unwrap();
    let refreshed = wf::sequencer_schedule(
        &longer,
        &workflow,
        workflow
            .nodes
            .iter()
            .find(|node| node.kind == "sequencer")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(refreshed[2].start, Time::new(5, 4).unwrap());
    assert_eq!(
        wf::sequencer_duration(&refreshed).unwrap(),
        Time::new(7, 4).unwrap()
    );
    let (refreshed_doc, _) = wf::build(&longer, &workflow, "node-5").unwrap();
    assert_eq!(
        refreshed_doc
            .compositions
            .iter()
            .find(|composition| composition.name == "Sequencer")
            .unwrap()
            .duration,
        Time::new(7, 4).unwrap()
    );

    let mut saved = doc.clone();
    wf::store(
        &mut saved,
        &wf::Book {
            version: 1,
            workflows: vec![workflow.clone()],
        },
    )
    .unwrap();
    let reopened = Document::parse(&saved.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0], workflow);
}

#[test]
fn sequencer_reorder_moves_frame_offset_with_its_source() {
    let (_, workflow, _) = sequencer_fixture();
    let mut sequencer = workflow
        .nodes
        .iter()
        .find(|node| node.kind == "sequencer")
        .unwrap()
        .clone();
    sequencer.sequencer_slots[0].frame_offset = -30;
    sequencer.sequencer_slots[1].frame_offset = 15;
    let source = sequencer.inputs[0].as_ref().unwrap().node.clone();
    wf::reorder_sequencer_slots(&mut sequencer, 0, 2).unwrap();
    assert_eq!(sequencer.inputs[2].as_ref().unwrap().node, source);
    assert_eq!(sequencer.sequencer_slots[2].frame_offset, -30);
    assert_eq!(sequencer.sequencer_slots[0].frame_offset, 15);
    let before = sequencer.clone();
    assert!(wf::reorder_sequencer_slots(&mut sequencer, 3, 0).is_err());
    assert_eq!(sequencer, before);
}

#[test]
fn sequencer_frame_offsets_preserve_source_duration_and_clip_negative_starts() {
    use aetherflow_headless::{document::Time, evaluate};

    let (doc, mut workflow, source_ids) = sequencer_fixture();
    let sequencer = workflow
        .nodes
        .iter_mut()
        .find(|node| node.kind == "sequencer")
        .unwrap();
    sequencer.sequencer_slots[1].frame_offset = -30;
    sequencer.sequencer_slots[2].frame_offset = 15;
    let sequencer = sequencer.clone();
    let schedule = wf::sequencer_schedule(&doc, &workflow, &sequencer).unwrap();
    assert_eq!(schedule[0].start, Time::new(0, 1).unwrap());
    assert_eq!(schedule[0].end, Time::new(1, 2).unwrap());
    assert_eq!(schedule[1].start, Time::new(-1, 2).unwrap());
    assert_eq!(schedule[1].end, Time::new(1, 6).unwrap());
    assert_eq!(schedule[1].source_duration, Time::new(2, 3).unwrap());
    assert_eq!(schedule[2].start, Time::new(5, 3).unwrap());
    assert_eq!(schedule[2].end, Time::new(23, 12).unwrap());

    let (built, _) = wf::build(&doc, &workflow, "node-5").unwrap();
    let sequence = built
        .compositions
        .iter()
        .find(|c| c.name == "Sequencer")
        .unwrap();
    assert_eq!(sequence.duration, Time::new(23, 12).unwrap());
    let negative = sequence
        .layers
        .iter()
        .find(|layer| layer.source.as_deref() == Some(source_ids[1].as_str()))
        .unwrap();
    let timing = negative.timing.as_ref().unwrap();
    assert_eq!(timing.start, Time::new(-1, 2).unwrap());
    assert_eq!(timing.in_point, Time::new(0, 1).unwrap());
    assert_eq!(timing.out_point, Time::new(1, 6).unwrap());
    assert_eq!(
        evaluate::source_time(negative, Time::new(0, 1).unwrap()).unwrap(),
        Time::new(1, 2).unwrap()
    );
    assert!(!evaluate::layer_enabled(negative, Time::new(1, 6).unwrap()));
    let positive = sequence
        .layers
        .iter()
        .find(|layer| layer.source.as_deref() == Some(source_ids[2].as_str()))
        .unwrap();
    assert!(!evaluate::layer_enabled(positive, Time::new(1, 2).unwrap()));
    assert!(evaluate::layer_enabled(positive, Time::new(5, 3).unwrap()));
    render::at_frame(&built, 0).unwrap();
}

#[test]
fn local_layer_stack_builds_without_editing_sources() {
    let (d, mut w) = fixture();
    w.nodes.truncate(1);
    let source = w.nodes[0].item.clone().unwrap();
    let mut second = wf::new_node(&w, "object");
    wf::bind(&d, &mut second, &source).unwrap();
    second.instance.offset = [2., 1.];
    second.instance.transform.scale = [0.5, 0.5];
    w.nodes.push(second);
    let mut stack = wf::new_node(&w, "layer_stack");
    stack.inputs = vec![
        Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        }),
        Some(wf::Link {
            node: "node-2".into(),
            port: "Image".into(),
        }),
    ];
    w.nodes.push(stack);
    for (kind, source) in [("canvas", "node-3"), ("image_output", "node-4")] {
        let mut n = wf::new_node(&w, kind);
        n.inputs[0] = Some(wf::Link {
            node: source.into(),
            port: "Image".into(),
        });
        w.nodes.push(n);
    }
    let before = d.clone();
    let (built, _) = wf::build(&d, &w, "node-5").unwrap();
    assert_eq!(d, before);
    let map = &built.extensions["org.aetherflow.node-instances.v1"];
    let first = built
        .composition()
        .layers
        .iter()
        .find(|l| l.id == map["node-1"].as_str().unwrap())
        .unwrap();
    let second = built
        .composition()
        .layers
        .iter()
        .find(|l| l.id == map["node-2"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        second.position,
        [first.position[0] + 2., first.position[1] + 1.]
    );
    assert_eq!(second.transform.scale, [0.5, 0.5]);
    assert_eq!(built.assets, d.assets);
    render::at_frame(&built, 0).unwrap();
    let mut saved = d.clone();
    wf::store(
        &mut saved,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )
    .unwrap();
    let reopened = Document::parse(&saved.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap().workflows[0], w);
}

#[test]
fn precomp_builds_an_ordered_project_composition_instance() {
    let (doc, mut workflow) = fixture();
    workflow.nodes.truncate(1);
    let first_source = workflow.nodes[0].item.clone().unwrap();
    let mut second = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut second, &first_source).unwrap();
    second.name = "Second precomp layer".into();
    second.instance.offset = [13., 7.];
    workflow.nodes.push(second);

    let mut precomp = wf::new_node(&workflow, "precomp");
    precomp.inputs = vec![
        Some(wf::Link {
            node: "node-1".into(),
            port: "Layer".into(),
        }),
        Some(wf::Link {
            node: "node-2".into(),
            port: "Layer".into(),
        }),
    ];
    workflow.nodes.push(precomp);
    let mut output = wf::new_node(&workflow, "image_output");
    output.inputs[0] = Some(wf::Link {
        node: "node-3".into(),
        port: "Layer".into(),
    });
    workflow.nodes.push(output);

    let original = doc.clone();
    let (built, output_id) = wf::build(&doc, &workflow, "node-4").unwrap();
    assert_eq!(
        doc, original,
        "building a Pre-comp does not mutate the source project"
    );
    let node_instances = &built.extensions["org.aetherflow.node-instances.v1"];
    let outer_layer_id = node_instances["node-3"].as_str().unwrap();
    let outer_layer = built
        .compositions
        .iter()
        .find(|composition| composition.id == output_id)
        .unwrap()
        .layers
        .iter()
        .find(|layer| layer.id == outer_layer_id)
        .unwrap();
    let precomp_id = outer_layer.source.as_deref().unwrap();
    let precomp_composition = built
        .compositions
        .iter()
        .find(|composition| composition.id == precomp_id)
        .unwrap();
    assert_eq!(precomp_composition.name, "Pre-comp");
    assert_eq!(precomp_composition.layer_order.len(), 2);
    let child_layers: Vec<_> = precomp_composition
        .layer_order
        .iter()
        .map(|id| {
            precomp_composition
                .layers
                .iter()
                .find(|layer| &layer.id == id)
                .unwrap()
        })
        .collect();
    assert_eq!(
        child_layers[0].source.as_deref(),
        Some(first_source.as_str())
    );
    assert_eq!(
        child_layers[1].source.as_deref(),
        Some(first_source.as_str())
    );
    assert_eq!(child_layers[0].name, "Midnight background");
    assert_eq!(child_layers[1].name, "Second precomp layer");
    assert_eq!(
        [
            child_layers[1].position[0] - child_layers[0].position[0],
            child_layers[1].position[1] - child_layers[0].position[1],
        ],
        [13., 7.],
        "the Pre-comp preserves each source layer's position offset"
    );
    assert_eq!(render::at_frame(&built, 0).unwrap().width, 8);
}

#[test]
fn precomp_reuses_its_bound_project_composition() {
    let (mut doc, mut workflow) = fixture();
    workflow.nodes.truncate(1);
    let source_item = workflow.nodes[0].item.clone().unwrap();

    let mut authored_precomp = doc.composition().clone();
    authored_precomp.id = editor::unique_layer_id(&doc);
    authored_precomp.name = "Authored Pre-comp".into();
    doc.compositions.push(authored_precomp.clone());

    let mut precomp = wf::new_node(&workflow, "precomp");
    wf::bind(&doc, &mut precomp, &authored_precomp.id).unwrap();
    let precomp_node_id = precomp.id.clone();
    precomp.inputs = vec![Some(wf::Link {
        node: "node-1".into(),
        port: "Layer".into(),
    })];
    workflow.nodes.push(precomp);

    let mut output = wf::new_node(&workflow, "image_output");
    output.inputs[0] = Some(wf::Link {
        node: precomp_node_id.clone(),
        port: "Layer".into(),
    });
    workflow.nodes.push(output);

    let (built, output_id) = wf::build(&doc, &workflow, "node-3").unwrap();
    let precomp = built
        .compositions
        .iter()
        .find(|composition| composition.id == authored_precomp.id)
        .expect("the Pre-comp node should update its bound project composition");
    assert_eq!(precomp.name, "Authored Pre-comp");
    assert_eq!(precomp.layer_order.len(), 1);
    assert_eq!(precomp.layers.len(), 1);
    assert_eq!(
        precomp.layers[0].source.as_deref(),
        Some(source_item.as_str())
    );
    assert!(built
        .compositions
        .iter()
        .any(|composition| composition.id == output_id));
}
