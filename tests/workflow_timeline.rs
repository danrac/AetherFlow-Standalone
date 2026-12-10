#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use std::sync::atomic::AtomicBool;

use aetherflow_headless::{
    document::{Document, Time},
    editor, gpu_output, render,
    session::{Command, Session},
    workflows as wf,
};

fn gpu_rgba8(doc: &Document) -> Vec<u8> {
    let frame = render::at_time_gpu_cancelable(doc, Time::new(0, 1).unwrap(), &|| false).unwrap();
    gpu_output::pack_rgba(
        &frame,
        gpu_output::OutputOptions {
            format: gpu_output::OutputFormat::Rgba8,
            byte_order: gpu_output::ByteOrder::LittleEndian,
            transfer: gpu_output::TransferEncoding::Srgb,
            alpha: gpu_output::AlphaMode::Straight,
            alpha_zero_rgb: gpu_output::AlphaZeroRgb::Zero,
        },
        &AtomicBool::new(false),
    )
    .unwrap()
    .bytes
}

fn fixture() -> (Document, String, String) {
    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc).unwrap();
    let mut second_asset = doc.assets[0].clone();
    second_asset.id = "timeline-second-source".into();
    second_asset.name = "Second source".into();
    doc.assets.push(second_asset);
    let target = doc.composition().id.clone();
    {
        let composition = doc.composition_mut();
        composition.width = 8;
        composition.height = 8;
        composition.fps = Time::new(30_000, 1_001).unwrap();
        composition.duration = Time::new(120_000, 30_000).unwrap();
    }
    let mut workflow = wf::new_workflow("timeline-flow", "Timeline Flow");
    workflow.width = 8;
    workflow.height = 8;
    let mut comp_input = wf::new_node(&workflow, "composition");
    wf::bind(&doc, &mut comp_input, &target).unwrap();
    comp_input.timeline_inputs = vec![None, None];
    let target_node = comp_input.id.clone();
    workflow.nodes.push(comp_input);
    let mut source = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
    let source_node = source.id.clone();
    workflow.nodes.push(source);
    let mut effect = wf::new_node(&workflow, "effect:invert");
    effect.inputs = vec![Some(wf::Link {
        node: source_node.clone(),
        port: "Image".into(),
    })];
    workflow.nodes.push(effect);
    let mut second = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut second, "timeline-second-source").unwrap();
    workflow.nodes.push(second);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
    )
    .unwrap();
    (doc, target_node, source_node)
}

#[test]
fn generated_effect_mirror_edits_write_through_once_and_survive_rebuild_undo_and_reopen() {
    let (mut doc, target_node, _) = fixture();
    let mut book = wf::read(&doc).unwrap();
    let workflow = &mut book.workflows[0];
    let first_id = workflow
        .nodes
        .iter()
        .find(|node| node.kind == "effect")
        .unwrap()
        .id
        .clone();
    let mut second = wf::new_node(workflow, "effect:invert");
    second.inputs = vec![Some(wf::Link {
        node: first_id,
        port: "Image".into(),
    })];
    let second_id = second.id.clone();
    workflow.nodes.push(second);
    wf::store(&mut doc, &book).unwrap();

    let first =
        wf::connect_timeline_input(&doc, "timeline-flow", &target_node, 0, &second_id, "Image")
            .unwrap();
    let connected = wf::connect_timeline_input(
        &first,
        "timeline-flow",
        &target_node,
        1,
        &second_id,
        "Image",
    )
    .unwrap();
    let bridges = wf::timeline_bridges(&connected).unwrap().bridges;
    assert_eq!(bridges.len(), 2);
    assert_ne!(
        bridges[0].generated_composition,
        bridges[1].generated_composition
    );

    let current_book = wf::read(&connected).unwrap();
    let canonical_before = current_book.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == second_id)
        .unwrap()
        .effect
        .clone()
        .unwrap();
    let mut stale_before = canonical_before.clone();
    stale_before.amount += 0.1;
    assert!(wf::write_through_timeline_effect(
        &connected,
        &bridges[0].generated_composition,
        &[wf::TimelineEffectEdit {
            graph_node_id: second_id.clone(),
            before: stale_before,
            after: canonical_before.clone(),
        }],
    )
    .is_err());

    let mut graph = aetherflow_headless::node_graph::get_for_composition(
        &connected,
        &bridges[0].generated_composition,
    )
    .unwrap();
    let mirror = graph
        .nodes
        .iter_mut()
        .find(|node| node.id == second_id)
        .unwrap();
    assert_eq!(mirror.kind, "effect");
    let before = mirror.effect.clone().unwrap();
    assert_eq!(before, canonical_before);
    let mut after = before.clone();
    after.amount = 0.37;
    after.animation.insert(
        "amount".into(),
        aetherflow_headless::document::Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.2),
                },
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.8),
                },
            ],
        },
    );
    mirror.effect = Some(after.clone());
    let mut edited = connected.clone();
    aetherflow_headless::node_graph::store_for_composition(
        &mut edited,
        &bridges[0].generated_composition,
        &graph,
    );
    let rebuilt = wf::write_through_timeline_effect(
        &edited,
        &bridges[0].generated_composition,
        &[wf::TimelineEffectEdit {
            graph_node_id: second_id.clone(),
            before: before.clone(),
            after: after.clone(),
        }],
    )
    .unwrap()
    .unwrap();

    let stored = wf::read(&rebuilt).unwrap();
    let canonical = stored.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == second_id)
        .unwrap()
        .effect
        .as_ref()
        .unwrap();
    assert_eq!(canonical, &after);
    assert_ne!(
        canonical,
        stored.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id != second_id && node.kind == "effect")
            .unwrap()
            .effect
            .as_ref()
            .unwrap()
    );
    for bridge in wf::timeline_bridges(&rebuilt).unwrap().bridges {
        let graph = aetherflow_headless::node_graph::get_for_composition(
            &rebuilt,
            &bridge.generated_composition,
        )
        .unwrap();
        assert_eq!(
            graph
                .nodes
                .iter()
                .find(|node| node.id == second_id)
                .unwrap()
                .effect
                .as_ref(),
            Some(&after)
        );
    }

    let reopened = Document::parse(&rebuilt.serialize().unwrap()).unwrap();
    assert_eq!(wf::read(&reopened).unwrap(), stored);
    let mut session = Session::new(connected).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: reopened.clone(),
            }],
        )
        .unwrap();
    let applied_revision = session.revision();
    session.undo(applied_revision).unwrap();
    assert_eq!(
        wf::read(&session.snapshot().document).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == second_id)
            .unwrap()
            .effect
            .as_ref(),
        Some(&before)
    );
    session.redo(session.revision()).unwrap();
    assert_eq!(
        wf::read(&session.snapshot().document).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == second_id)
            .unwrap()
            .effect
            .as_ref(),
        Some(&after)
    );
}

#[test]
fn manual_composition_effects_are_not_workflow_mirrors() {
    let doc = editor::blank();
    let effect = aetherflow_headless::effects::default_effect("invert");
    let edits = [wf::TimelineEffectEdit {
        graph_node_id: "node-1".into(),
        before: effect.clone(),
        after: effect,
    }];
    assert!(
        wf::write_through_timeline_effect(&doc, &doc.composition().id, &edits)
            .unwrap()
            .is_none()
    );
}

#[test]
fn timeline_socket_materializes_one_canonical_layer_and_reconnect_preserves_edits() {
    let (doc, target_node, source_node) = fixture();
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let target = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap();
    let layer = target
        .layers
        .iter()
        .find(|layer| layer.id == bridge.layer_id)
        .unwrap();
    assert_eq!(target.layer_order.last(), Some(&bridge.layer_id));
    assert_eq!(
        layer.source.as_deref(),
        Some(bridge.generated_composition.as_str())
    );
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.generated_composition)
        .unwrap();
    assert_eq!(
        (
            generated.width,
            generated.height,
            generated.fps,
            generated.duration
        ),
        (target.width, target.height, target.fps, target.duration)
    );

    let mut edited = connected.clone();
    let parent = edited
        .compositions
        .iter_mut()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap()
        .layers
        .iter_mut()
        .find(|layer| layer.id == bridge.layer_id)
        .unwrap();
    parent.position = [3., 4.];
    parent.visible = false;
    parent.timing = Some(aetherflow_headless::document::LayerTiming {
        start: Time::new(1, 3).unwrap(),
        in_point: Time::new(2, 3).unwrap(),
        out_point: Time::new(4, 3).unwrap(),
    });
    editor::feature(&mut edited, "layer-timing.v1");
    assert!(wf::read(&edited).unwrap().workflows[0].nodes[0].timeline_inputs[0].is_some());
    let reconnected =
        wf::connect_timeline_input(&edited, "timeline-flow", &target_node, 0, "node-3", "Image")
            .unwrap();
    let updated = wf::timeline_bridges(&reconnected)
        .unwrap()
        .bridges
        .remove(0);
    assert_eq!(updated.connection_id, bridge.connection_id);
    assert_eq!(updated.layer_id, bridge.layer_id);
    assert_eq!(updated.generated_composition, bridge.generated_composition);
    let updated_parent = reconnected
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == bridge.layer_id)
        .unwrap();
    assert_eq!(updated_parent.position, [3., 4.]);
    assert!(!updated_parent.visible);
    assert_eq!(
        updated_parent.timing,
        edited
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap()
            .timing
    );
    assert_eq!(render::at_frame(&connected, 0).unwrap().width, 8);
}

#[test]
fn connected_layer_source_edits_survive_project_reopen() {
    let (doc, target_node, source_node) = fixture();
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Layer",
    )
    .unwrap();
    let bridge_before = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let generated_before = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge_before.generated_composition)
        .unwrap();
    let position_before = generated_before.layers[0].position;

    let mut book = wf::read(&connected).unwrap();
    let source = book.workflows[0]
        .nodes
        .iter_mut()
        .find(|node| node.id == source_node)
        .unwrap();
    source.instance.offset = [37., -12.];
    source.instance.transform.scale = [1.5, 0.75];
    source.instance.transform.rotation = 23.;
    source.instance.opacity = 0.65;
    let mut edited = connected;
    wf::store(&mut edited, &book).unwrap();

    let reopened = Document::parse(&edited.serialize().unwrap()).unwrap();
    let source = wf::read(&reopened).unwrap();
    let source = source.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == source_node)
        .unwrap();
    assert_eq!(source.instance.offset, [37., -12.]);
    assert_eq!(source.instance.transform.scale, [1.5, 0.75]);
    assert_eq!(source.instance.transform.rotation, 23.);
    assert_eq!(source.instance.opacity, 0.65);

    let bridge_after = wf::timeline_bridges(&reopened).unwrap().bridges.remove(0);
    assert_eq!(bridge_after.connection_id, bridge_before.connection_id);
    assert_eq!(bridge_after.layer_id, bridge_before.layer_id);
    assert_eq!(
        bridge_after.generated_composition,
        bridge_before.generated_composition
    );
    let generated = reopened
        .compositions
        .iter()
        .find(|composition| composition.id == bridge_after.generated_composition)
        .unwrap();
    assert!(generated.layers.iter().any(|layer| {
        layer.position == [position_before[0] + 37., position_before[1] - 12.]
            && layer.transform.scale == [1.5, 0.75]
            && layer.transform.rotation == 23.
            && layer.opacity == 0.65
    }));
    assert_eq!(render::at_frame(&reopened, 0).unwrap().width, 8);
}

#[test]
fn workflow_level_edits_refresh_the_materialized_timeline_composition() {
    let (doc, target_node, source_node) = fixture();
    let mut connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let before = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);

    let mut book = wf::read(&connected).unwrap();
    let workflow = &mut book.workflows[0];
    workflow.name = "Renamed Timeline Flow".into();
    workflow.width = 1280;
    workflow.height = 720;
    wf::store(&mut connected, &book).unwrap();

    let after = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    assert_eq!(after.connection_id, before.connection_id);
    assert_eq!(after.layer_id, before.layer_id);
    assert_eq!(after.generated_composition, before.generated_composition);
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == after.generated_composition)
        .unwrap();
    assert_eq!(generated.name, "Renamed Timeline Flow");
    assert_eq!(generated.width, connected.composition().width);
    assert_eq!(generated.height, connected.composition().height);
    connected.validate().unwrap();
}

fn animated_child_effect(kind: &str, id: &str) -> aetherflow_headless::document::Effect {
    let mut effect = aetherflow_headless::effects::default_effect(kind);
    effect.id = Some(id.into());
    effect.animation.insert(
        "amount".into(),
        aetherflow_headless::document::Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.15),
                },
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.85),
                },
            ],
        },
    );
    effect
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn source_refresh_preserves_generated_child_effect_stacks_per_bridge_and_reopens_undoably() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&[
        "studio.aetherflow.invert",
        "studio.aetherflow.hue",
        "studio.aetherflow.grayscale",
    ]);
    _gpu_registry.enable(&[
        "studio.aetherflow.invert",
        "studio.aetherflow.hue",
        "studio.aetherflow.grayscale",
    ]);
    let (mut doc, target_node, first_object) = fixture();
    editor::feature(&mut doc, "image-effects.v1");
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "effect-identities.v1");
    let mut book = wf::read(&doc).unwrap();
    let workflow = &mut book.workflows[0];
    let second_object = workflow
        .nodes
        .iter()
        .find(|node| node.kind == "object" && node.id != first_object)
        .unwrap()
        .id
        .clone();
    let effect_node = workflow
        .nodes
        .iter()
        .find(|node| node.kind == "effect")
        .unwrap()
        .id
        .clone();
    let mut composite = wf::new_node(workflow, "composite");
    composite.inputs = vec![
        Some(wf::Link {
            node: effect_node,
            port: "Image".into(),
        }),
        Some(wf::Link {
            node: second_object.clone(),
            port: "Layer".into(),
        }),
    ];
    let composite_id = composite.id.clone();
    workflow.nodes.push(composite);
    wf::store(&mut doc, &book).unwrap();

    let first = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &composite_id,
        "Image",
    )
    .unwrap();
    let connected = wf::connect_timeline_input(
        &first,
        "timeline-flow",
        &target_node,
        1,
        &composite_id,
        "Image",
    )
    .unwrap();
    let bridges = wf::timeline_bridges(&connected).unwrap().bridges;
    assert_eq!(bridges.len(), 2);
    let first_stack = vec![animated_child_effect("invert", "child-first-invert")];
    let second_stack = vec![animated_child_effect("grayscale", "child-second-gray")];
    let mut authored = connected.clone();
    for (bridge, first_effect, second_effect) in [
        (&bridges[0], first_stack.clone(), second_stack.clone()),
        (
            &bridges[1],
            vec![animated_child_effect("hue", "child-output-two-hue")],
            vec![animated_child_effect("invert", "child-output-two-invert")],
        ),
    ] {
        let composition = authored
            .compositions
            .iter_mut()
            .find(|composition| composition.id == bridge.generated_composition)
            .unwrap();
        let first_layer = bridge.child_layers.get(&first_object).unwrap();
        let second_layer = bridge.child_layers.get(&second_object).unwrap();
        composition
            .layers
            .iter_mut()
            .find(|layer| &layer.id == first_layer)
            .unwrap()
            .effects = first_effect;
        composition
            .layers
            .iter_mut()
            .find(|layer| &layer.id == second_layer)
            .unwrap()
            .effects = second_effect;
    }
    authored.validate().unwrap();
    let rendered_before = gpu_rgba8(&authored);

    // A workflow-level rename changes the bridge fingerprint and rebuilds the
    // generated graph without changing its pixels. Child effect stacks belong
    // to each generated output and must follow the exact source node identity.
    let mut changed_book = wf::read(&authored).unwrap();
    changed_book.workflows[0].name = "Refreshed with child effects".into();
    let mut refreshed = authored.clone();
    wf::store(&mut refreshed, &changed_book).unwrap();
    let after_bridges = wf::timeline_bridges(&refreshed).unwrap().bridges;
    assert_eq!(after_bridges.len(), 2);
    for (bridge, expected_first, expected_second) in [
        (&after_bridges[0], first_stack, second_stack),
        (
            &after_bridges[1],
            vec![animated_child_effect("hue", "child-output-two-hue")],
            vec![animated_child_effect("invert", "child-output-two-invert")],
        ),
    ] {
        let composition = refreshed
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.generated_composition)
            .unwrap();
        assert_eq!(
            composition
                .layers
                .iter()
                .find(|layer| layer.id == bridge.child_layers[&first_object])
                .unwrap()
                .effects,
            expected_first
        );
        assert_eq!(
            composition
                .layers
                .iter()
                .find(|layer| layer.id == bridge.child_layers[&second_object])
                .unwrap()
                .effects,
            expected_second
        );
    }
    assert_eq!(gpu_rgba8(&refreshed), rendered_before);

    let reopened = Document::parse(&refreshed.serialize().unwrap()).unwrap();
    for bridge in wf::timeline_bridges(&reopened).unwrap().bridges {
        let composition = reopened
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.generated_composition)
            .unwrap();
        assert!(!composition
            .layers
            .iter()
            .find(|layer| layer.id == bridge.child_layers[&first_object])
            .unwrap()
            .effects
            .is_empty());
        assert!(!composition
            .layers
            .iter()
            .find(|layer| layer.id == bridge.child_layers[&second_object])
            .unwrap()
            .effects
            .is_empty());
    }
    let mut session = Session::new(authored.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: reopened.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, authored);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, reopened);
}

#[test]
fn source_refresh_refuses_unproven_child_effect_ownership_atomically() {
    let (doc, target_node, source_node) = fixture();
    let mut connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    editor::feature(&mut connected, "image-effects.v1");
    editor::feature(&mut connected, "color-effects.v1");
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let child_layer = bridge.child_layers.get(&source_node).unwrap().clone();
    connected
        .compositions
        .iter_mut()
        .find(|composition| composition.id == bridge.generated_composition)
        .unwrap()
        .layers
        .iter_mut()
        .find(|layer| layer.id == child_layer)
        .unwrap()
        .effects = vec![aetherflow_headless::effects::default_effect("invert")];
    // Remove the only graph witness while leaving a non-empty layer stack.
    connected
        .extensions
        .get_mut(aetherflow_headless::node_graph::EXT)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove(&bridge.generated_composition);
    let before = connected.clone();
    let mut changed_book = wf::read(&connected).unwrap();
    changed_book.workflows[0].name = "Must refuse refresh".into();
    let error = wf::store(&mut connected, &changed_book).unwrap_err();
    assert!(
        error.contains("child effect ownership is unavailable"),
        "{error}"
    );
    assert_eq!(connected, before);
}

#[test]
fn referenced_composition_edits_refresh_sequencer_timeline_output() {
    let (mut doc, target_node, _) = fixture();
    editor::feature(&mut doc, "layer-timing.v1");
    let mut source_composition = doc.composition().clone();
    source_composition.id = editor::unique_layer_id(&doc);
    source_composition.name = "Sequencer source".into();
    for (index, layer) in source_composition.layers.iter_mut().enumerate() {
        layer.id = format!("sequencer-source-layer-{index}");
    }
    source_composition.layer_order = source_composition
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    let source_composition_id = source_composition.id.clone();
    doc.compositions.push(source_composition);

    let mut unrelated_composition = doc.composition().clone();
    unrelated_composition.id = editor::unique_layer_id(&doc);
    unrelated_composition.name = "Unrelated composition".into();
    for (index, layer) in unrelated_composition.layers.iter_mut().enumerate() {
        layer.id = format!("timeline-unrelated-layer-{index}");
    }
    unrelated_composition.layer_order = unrelated_composition
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    let unrelated_composition_id = unrelated_composition.id.clone();
    doc.compositions.push(unrelated_composition);

    let mut book = wf::read(&doc).unwrap();
    let workflow = &mut book.workflows[0];
    let mut source = wf::new_node(workflow, "composition");
    wf::bind(&doc, &mut source, &source_composition_id).unwrap();
    let source_id = source.id.clone();
    workflow.nodes.push(source);
    let mut sequencer = wf::new_node(workflow, "sequencer");
    sequencer.inputs = vec![Some(wf::Link {
        node: source_id,
        port: "Layer".into(),
    })];
    sequencer.sequencer_slots = vec![wf::SequencerSlot::default()];
    let sequencer_id = sequencer.id.clone();
    workflow.nodes.push(sequencer);
    wf::store(&mut doc, &book).unwrap();

    let mut connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &sequencer_id,
        "Image",
    )
    .unwrap();
    let before = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let initial_fingerprint = before.source_fingerprint.clone();
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == before.generated_composition)
        .unwrap();
    let sequence_id = generated.layers[0].source.clone().unwrap();
    let sequence_before = connected
        .compositions
        .iter()
        .find(|composition| composition.id == sequence_id)
        .unwrap();
    assert_eq!(sequence_before.duration, Time::new(4, 1).unwrap());
    let saved_before_edit = connected.clone();

    let unchanged_book = wf::read(&connected).unwrap();
    let mut idempotent = connected.clone();
    wf::store(&mut idempotent, &unchanged_book).unwrap();
    assert_eq!(
        wf::timeline_bridges(&idempotent).unwrap().bridges[0].source_fingerprint,
        initial_fingerprint
    );

    let mut unrelated_edit = idempotent;
    unrelated_edit
        .compositions
        .iter_mut()
        .find(|composition| composition.id == unrelated_composition_id)
        .unwrap()
        .layers[0]
        .opacity = 0.2;
    let unrelated_book = wf::read(&unrelated_edit).unwrap();
    wf::store(&mut unrelated_edit, &unrelated_book).unwrap();
    assert_eq!(
        wf::timeline_bridges(&unrelated_edit).unwrap().bridges[0].source_fingerprint,
        initial_fingerprint
    );

    let edited_source = connected
        .compositions
        .iter_mut()
        .find(|composition| composition.id == source_composition_id)
        .unwrap();
    edited_source.duration = Time::new(2, 1).unwrap();
    edited_source.layers[0].opacity = 0.35;
    let book = wf::read(&connected).unwrap();
    let mut refreshed = connected.clone();
    wf::store(&mut refreshed, &book).unwrap();

    let after = wf::timeline_bridges(&refreshed).unwrap().bridges.remove(0);
    assert_eq!(after.connection_id, before.connection_id);
    assert_eq!(after.layer_id, before.layer_id);
    assert_eq!(after.generated_composition, before.generated_composition);
    let sequence_after = refreshed
        .compositions
        .iter()
        .find(|composition| composition.id == sequence_id)
        .unwrap();
    assert_eq!(sequence_after.duration, Time::new(2, 1).unwrap());

    let reopened = Document::parse(&refreshed.serialize().unwrap()).unwrap();
    assert_eq!(
        wf::timeline_bridges(&reopened).unwrap().bridges[0].layer_id,
        before.layer_id
    );
    assert_eq!(
        reopened
            .compositions
            .iter()
            .find(|composition| composition.id == sequence_id)
            .unwrap()
            .duration,
        Time::new(2, 1).unwrap()
    );
    let mut session = Session::new(saved_before_edit.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: reopened.clone(),
            }],
        )
        .unwrap();
    assert_eq!(
        session
            .snapshot()
            .document
            .compositions
            .iter()
            .find(|composition| composition.id == sequence_id)
            .unwrap()
            .duration,
        Time::new(2, 1).unwrap()
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(
        session
            .snapshot()
            .document
            .compositions
            .iter()
            .find(|composition| composition.id == sequence_id)
            .unwrap()
            .duration,
        Time::new(4, 1).unwrap()
    );
    assert_eq!(
        saved_before_edit
            .compositions
            .iter()
            .find(|composition| composition.id == sequence_id)
            .unwrap()
            .duration,
        Time::new(4, 1).unwrap()
    );
    reopened.validate().unwrap();
}

#[test]
fn precomp_layer_output_can_feed_composition_input() {
    let (mut doc, target_node, source_node) = fixture();
    let mut book = wf::read(&doc).unwrap();
    let workflow = &mut book.workflows[0];
    let mut precomp = wf::new_node(workflow, "precomp");
    precomp.inputs = vec![Some(wf::Link {
        node: source_node,
        port: "Layer".into(),
    })];
    let precomp_node = precomp.id.clone();
    workflow.nodes.push(precomp);
    wf::store(&mut doc, &book).unwrap();

    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &precomp_node,
        "Layer",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let target = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap();
    let layer = target
        .layers
        .iter()
        .find(|layer| layer.id == bridge.layer_id)
        .unwrap();
    assert_eq!(
        layer.source.as_deref(),
        Some(bridge.generated_composition.as_str())
    );
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.generated_composition)
        .unwrap();
    assert_eq!(generated.layer_order.len(), 1);
    let nested = connected
        .compositions
        .iter()
        .find(|composition| composition.name == "Pre-comp")
        .unwrap();
    assert_eq!(nested.layer_order.len(), 1);
    assert_eq!(render::at_frame(&connected, 0).unwrap().width, 8);
}

#[test]
fn separate_sockets_roundtrip_and_disconnect_atomically() {
    let (doc, target_node, source_node) = fixture();
    let first = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let second =
        wf::connect_timeline_input(&first, "timeline-flow", &target_node, 1, "node-4", "Image")
            .unwrap();
    let bridges = wf::timeline_bridges(&second).unwrap();
    assert_eq!(bridges.bridges.len(), 2);
    assert_ne!(bridges.bridges[0].layer_id, bridges.bridges[1].layer_id);
    let reopened = Document::parse(&second.serialize().unwrap()).unwrap();
    assert_eq!(wf::timeline_bridges(&reopened).unwrap(), bridges);
    assert_eq!(wf::read(&reopened).unwrap(), wf::read(&second).unwrap());
    let first_bridge_before = bridges
        .bridges
        .iter()
        .find(|bridge| bridge.input == 0)
        .unwrap()
        .clone();
    let second_bridge_before = bridges
        .bridges
        .iter()
        .find(|bridge| bridge.input == 1)
        .unwrap()
        .clone();
    let reconnected = wf::connect_timeline_input(
        &reopened,
        "timeline-flow",
        &target_node,
        0,
        "node-3",
        "Image",
    )
    .unwrap();
    let after_reconnect = wf::timeline_bridges(&reconnected).unwrap();
    assert_eq!(
        after_reconnect
            .bridges
            .iter()
            .find(|bridge| bridge.input == 0)
            .unwrap()
            .connection_id,
        first_bridge_before.connection_id
    );
    assert_eq!(
        after_reconnect
            .bridges
            .iter()
            .find(|bridge| bridge.input == 0)
            .unwrap()
            .layer_id,
        first_bridge_before.layer_id
    );
    assert_eq!(
        after_reconnect
            .bridges
            .iter()
            .find(|bridge| bridge.input == 1)
            .unwrap(),
        &second_bridge_before
    );
    let first_bridge = bridges
        .bridges
        .iter()
        .find(|bridge| bridge.input == 0)
        .unwrap();
    let disconnected =
        wf::disconnect_timeline_input(&reconnected, "timeline-flow", &target_node, 0).unwrap();
    assert_eq!(
        wf::timeline_bridges(&disconnected).unwrap().bridges.len(),
        1
    );
    assert!(!disconnected
        .compositions
        .iter()
        .find(|composition| composition.id == first_bridge.target_composition)
        .unwrap()
        .layers
        .iter()
        .any(|layer| layer.id == first_bridge.layer_id));
    assert!(!disconnected
        .compositions
        .iter()
        .any(|composition| composition.id == first_bridge.generated_composition));
    assert!(disconnected
        .required_features
        .iter()
        .any(|feature| feature == wf::TIMELINE_BRIDGES_FEATURE));
    let disconnected =
        wf::disconnect_timeline_input(&disconnected, "timeline-flow", &target_node, 1).unwrap();
    assert!(wf::timeline_bridges(&disconnected)
        .unwrap()
        .bridges
        .is_empty());
    assert!(!disconnected
        .required_features
        .iter()
        .any(|feature| feature == wf::TIMELINE_BRIDGES_FEATURE));
}

#[test]
fn failed_or_rebound_connection_is_atomic_and_legacy_projects_stay_unlinked() {
    let (doc, target_node, source_node) = fixture();
    let before = doc.clone();
    assert!(
        wf::connect_timeline_input(&doc, "timeline-flow", &target_node, 0, "node-1", "Image")
            .is_err()
    );
    assert_eq!(doc, before);
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let mut workflow = wf::read(&connected).unwrap().workflows.remove(0);
    let mut other = connected.compositions[0].clone();
    other.id = "other-target-comp".into();
    assert!(wf::bind(&connected, &mut workflow.nodes[0], &other.id).is_err());
    let mut legacy = doc.clone();
    legacy
        .required_features
        .retain(|feature| feature != wf::TIMELINE_BRIDGES_FEATURE);
    assert!(legacy.validate().is_ok());
    let mut missing_feature = connected.clone();
    missing_feature
        .required_features
        .retain(|feature| feature != wf::TIMELINE_BRIDGES_FEATURE);
    assert!(missing_feature.validate().is_err());
}

#[test]
fn deleting_owner_preserves_child_composition_for_ordinary_duplicate() {
    let (doc, target_node, source_node) = fixture();
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let mut duplicated = connected.clone();
    let mut copy = duplicated
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap()
        .layers
        .iter()
        .find(|layer| layer.id == bridge.layer_id)
        .unwrap()
        .clone();
    copy.id = editor::unique_layer_id(&duplicated);
    let copy_id = copy.id.clone();
    let composition = duplicated
        .compositions
        .iter_mut()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap();
    composition.layer_order.push(copy_id.clone());
    composition.layers.push(copy);
    let deleted =
        wf::remove_timeline_layer(&duplicated, &bridge.target_composition, &bridge.layer_id)
            .unwrap();
    assert!(wf::timeline_bridges(&deleted).unwrap().bridges.is_empty());
    assert!(deleted
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap()
        .layers
        .iter()
        .any(|layer| layer.id == copy_id));
    assert!(deleted
        .compositions
        .iter()
        .any(|composition| composition.id == bridge.generated_composition));
    deleted.validate().unwrap();
}

#[test]
fn deleting_workflow_source_clears_its_timeline_bridges_atomically() {
    let (doc, target_node, source_node) = fixture();
    let mut book = wf::read(&doc).unwrap();
    let workflow = &mut book.workflows[0];
    let mut downstream = wf::new_node(workflow, "effect:invert");
    downstream.inputs = vec![Some(wf::Link {
        node: "node-3".into(),
        port: "Image".into(),
    })];
    let output_node = downstream.id.clone();
    workflow.nodes.push(downstream);
    let mut with_chain = doc.clone();
    wf::store(&mut with_chain, &book).unwrap();
    let connected = wf::connect_timeline_input(
        &with_chain,
        "timeline-flow",
        &target_node,
        0,
        &output_node,
        "Image",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let deleted = wf::remove_workflow_node(&connected, "timeline-flow", "node-3").unwrap();
    assert!(wf::timeline_bridges(&deleted).unwrap().bridges.is_empty());
    assert!(!deleted
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap()
        .layers
        .iter()
        .any(|layer| layer.id == bridge.layer_id));
    assert!(!wf::read(&deleted).unwrap().workflows[0]
        .nodes
        .iter()
        .any(|node| node.id == "node-3"));
    assert!(wf::read(&deleted).unwrap().workflows[0]
        .nodes
        .iter()
        .any(|node| node.id == source_node));
    deleted.validate().unwrap();
}

#[test]
fn semantic_upstream_edit_refreshes_live_output_and_unsupported_edits_are_atomic() {
    let (doc, target_node, _source_node) = fixture();
    let connected =
        wf::connect_timeline_input(&doc, "timeline-flow", &target_node, 0, "node-3", "Image")
            .unwrap();
    let original = render::rgba8(&render::at_frame(&connected, 0).unwrap());
    let original_bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);

    let mut changed_book = wf::read(&connected).unwrap();
    let effect = changed_book.workflows[0]
        .nodes
        .iter_mut()
        .find(|node| node.id == "node-3")
        .unwrap();
    effect.effect.as_mut().unwrap().enabled = false;
    let mut changed = connected.clone();
    wf::store(&mut changed, &changed_book).unwrap();
    let changed_bridge = wf::timeline_bridges(&changed).unwrap().bridges.remove(0);
    assert_eq!(changed_bridge.layer_id, original_bridge.layer_id);
    assert_eq!(
        changed_bridge.generated_composition,
        original_bridge.generated_composition
    );
    assert_ne!(
        changed_bridge.source_fingerprint,
        original_bridge.source_fingerprint
    );
    assert_ne!(
        original,
        render::rgba8(&render::at_frame(&changed, 0).unwrap())
    );

    let mut invalid_book = changed_book;
    invalid_book.workflows[0]
        .nodes
        .iter_mut()
        .find(|node| node.id == "node-3")
        .unwrap()
        .kind = "effect:roto_brush".into();
    let before_refusal = changed.clone();
    assert!(wf::store(&mut changed, &invalid_book).is_err());
    assert_eq!(changed, before_refusal);
}

#[test]
fn failed_bridge_refresh_leaves_document_byte_for_byte_unchanged() {
    let (doc, target_node, source_node) = fixture();
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();

    let mut missing_link = wf::read(&connected).unwrap();
    missing_link.workflows[0].nodes[0].timeline_inputs[0] = None;
    let before_missing_link = connected.clone();
    let mut after_missing_link = connected.clone();
    assert!(wf::store(&mut after_missing_link, &missing_link).is_err());
    assert_eq!(after_missing_link, before_missing_link);

    let second = wf::connect_timeline_input(
        &connected,
        "timeline-flow",
        &target_node,
        1,
        "node-4",
        "Image",
    )
    .unwrap();
    let mut broken_second = wf::read(&second).unwrap();
    broken_second.workflows[0].nodes[0].timeline_inputs[1]
        .as_mut()
        .unwrap()
        .port = "Unsupported".into();
    let before_second_failure = second.clone();
    let mut after_second_failure = second.clone();
    assert!(wf::store(&mut after_second_failure, &broken_second).is_err());
    assert_eq!(after_second_failure, before_second_failure);
}

#[test]
fn legacy_overlay_conversion_preserves_old_document_and_creates_canonical_layer() {
    let (mut legacy, target_node, _source_node) = fixture();
    let mut book = wf::read(&legacy).unwrap();
    let workflow = &mut book.workflows[0];
    let target = workflow
        .nodes
        .iter_mut()
        .find(|node| node.id == target_node)
        .unwrap();
    target.inputs = vec![None];
    wf::connect(
        workflow,
        &target_node,
        0,
        Some(wf::Link {
            node: "node-3".into(),
            port: "Image".into(),
        }),
    )
    .unwrap();
    wf::store(&mut legacy, &book).unwrap();
    let saved_legacy = legacy.clone();
    assert!(wf::timeline_bridges(&legacy).unwrap().bridges.is_empty());

    let converted =
        wf::convert_overlay_to_timeline(&legacy, "timeline-flow", &target_node, 0, 0).unwrap();
    assert_eq!(legacy, saved_legacy);
    let converted_book = wf::read(&converted).unwrap();
    let target = converted_book.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == target_node)
        .unwrap();
    assert!(target.inputs[0].is_none());
    assert!(target.timeline_inputs[0].is_some());
    let bridge = wf::timeline_bridges(&converted).unwrap().bridges.remove(0);
    assert!(converted
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap()
        .layers
        .iter()
        .any(|layer| layer.id == bridge.layer_id));
    converted.validate().unwrap();
}

#[test]
fn timeline_reorder_updates_only_connected_socket_order() {
    let (doc, target_node, source_node) = fixture();
    let book = wf::read(&doc).unwrap();
    let second_source = book.workflows[0]
        .nodes
        .iter()
        .find(|node| node.kind == "object" && node.id != source_node)
        .unwrap()
        .id
        .clone();
    let first = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let connected = wf::connect_timeline_input(
        &first,
        "timeline-flow",
        &target_node,
        1,
        &second_source,
        "Image",
    )
    .unwrap();
    let bridge_book = wf::timeline_bridges(&connected).unwrap();
    let first_bridge = bridge_book
        .bridges
        .iter()
        .find(|bridge| bridge.input == 0)
        .unwrap();
    let second_bridge = bridge_book
        .bridges
        .iter()
        .find(|bridge| bridge.input == 1)
        .unwrap();
    let first_layer = first_bridge.layer_id.clone();
    let second_layer = second_bridge.layer_id.clone();
    let original_rows: Vec<_> = connected
        .composition()
        .layer_order
        .iter()
        .filter(|id| id.as_str() != first_layer && id.as_str() != second_layer)
        .cloned()
        .collect();

    let mut reordered = connected.clone();
    let order = &mut reordered.composition_mut().layer_order;
    let a = order.iter().position(|id| id == &first_layer).unwrap();
    let b = order.iter().position(|id| id == &second_layer).unwrap();
    order.swap(a, b);
    let synced = wf::sync_timeline_input_order(&reordered, &reordered.composition().id).unwrap();
    let synced_workflow = wf::read(&synced).unwrap();
    let target = synced_workflow.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == target_node)
        .unwrap();
    let synced_bridges = wf::timeline_bridges(&synced).unwrap();
    let by_connection: std::collections::BTreeMap<_, _> = synced_bridges
        .bridges
        .iter()
        .map(|bridge| (bridge.connection_id.as_str(), bridge.layer_id.as_str()))
        .collect();
    assert_eq!(
        target.timeline_inputs[0]
            .as_ref()
            .map(|link| by_connection[link.connection_id.as_str()]),
        Some(second_layer.as_str())
    );
    assert_eq!(
        target.timeline_inputs[1]
            .as_ref()
            .map(|link| by_connection[link.connection_id.as_str()]),
        Some(first_layer.as_str())
    );
    let remaining: Vec<_> = synced
        .composition()
        .layer_order
        .iter()
        .filter(|id| id.as_str() != first_layer && id.as_str() != second_layer)
        .cloned()
        .collect();
    assert_eq!(remaining, original_rows);
    synced.validate().unwrap();
}

#[test]
fn connected_socket_reorder_swaps_canonical_rows_and_connection_identity() {
    let (doc, target_node, source_node) = fixture();
    let book = wf::read(&doc).unwrap();
    let second_source = book.workflows[0]
        .nodes
        .iter()
        .find(|node| node.kind == "object" && node.id != source_node)
        .unwrap()
        .id
        .clone();
    let first = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let connected = wf::connect_timeline_input(
        &first,
        "timeline-flow",
        &target_node,
        1,
        &second_source,
        "Image",
    )
    .unwrap();
    let before_bridges = wf::timeline_bridges(&connected).unwrap();
    let first_connection = before_bridges
        .bridges
        .iter()
        .find(|bridge| bridge.input == 0)
        .unwrap()
        .connection_id
        .clone();
    let second_connection = before_bridges
        .bridges
        .iter()
        .find(|bridge| bridge.input == 1)
        .unwrap()
        .connection_id
        .clone();
    let first_layer = before_bridges
        .bridges
        .iter()
        .find(|bridge| bridge.connection_id == first_connection)
        .unwrap()
        .layer_id
        .clone();
    let second_layer = before_bridges
        .bridges
        .iter()
        .find(|bridge| bridge.connection_id == second_connection)
        .unwrap()
        .layer_id
        .clone();
    let original_order = connected.composition().layer_order.clone();

    let reordered =
        wf::reorder_timeline_inputs(&connected, "timeline-flow", &target_node, 0, 1).unwrap();
    let mut expected_order = original_order;
    let a = expected_order
        .iter()
        .position(|id| id == &first_layer)
        .unwrap();
    let b = expected_order
        .iter()
        .position(|id| id == &second_layer)
        .unwrap();
    expected_order.swap(a, b);
    assert_eq!(reordered.composition().layer_order, expected_order);
    let reordered_book = wf::read(&reordered).unwrap();
    let links = &reordered_book.workflows[0]
        .nodes
        .iter()
        .find(|node| node.id == target_node)
        .unwrap()
        .timeline_inputs;
    assert_eq!(links[0].as_ref().unwrap().connection_id, second_connection);
    assert_eq!(links[1].as_ref().unwrap().connection_id, first_connection);
    reordered.validate().unwrap();
}

#[test]
fn composition_input_deletion_disconnects_owned_rows_atomically() {
    let (doc, target_node, source_node) = fixture();
    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges[0].clone();
    let deleted = wf::remove_workflow_node(&connected, "timeline-flow", &target_node).unwrap();
    assert!(wf::timeline_bridges(&deleted).unwrap().bridges.is_empty());
    assert!(!deleted
        .composition()
        .layers
        .iter()
        .any(|layer| layer.id == bridge.layer_id));
    assert!(wf::read(&deleted).unwrap().workflows[0]
        .nodes
        .iter()
        .all(|node| node.id != target_node));
    assert!(deleted.validate().is_ok());
}

#[test]
fn video_object_image_output_materializes_a_renderable_timeline_layer() {
    let (mut doc, target_node, _) = fixture();
    let video_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/media/Motion.mp4")
        .canonicalize()
        .unwrap();
    let mut video = doc.assets[0].clone();
    video.id = "timeline-video-source".into();
    video.name = "Motion.mp4".into();
    video.kind = "video".into();
    video.path = Some(video_path.display().to_string());
    video.duration = Some(4.0);
    video.size = [640.0, 360.0];
    video.primitive = None;
    video.shape = None;
    video.path_geometry = None;
    doc.assets.push(video.clone());
    editor::feature(&mut doc, "media-sources.v1");

    let mut workflow = wf::read(&doc).unwrap().workflows.remove(0);
    let mut source = wf::new_node(&workflow, "object");
    wf::bind(&doc, &mut source, &video.id).unwrap();
    let source_node = source.id.clone();
    workflow.nodes.push(source);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
    )
    .unwrap();

    let connected = wf::connect_timeline_input(
        &doc,
        "timeline-flow",
        &target_node,
        0,
        &source_node,
        "Image",
    )
    .unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let target = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.target_composition)
        .unwrap();
    assert!(target.layer_order.contains(&bridge.layer_id));
    let generated = connected
        .compositions
        .iter()
        .find(|composition| composition.id == bridge.generated_composition)
        .unwrap();
    let video_layer = generated
        .layers
        .iter()
        .find(|layer| layer.source.as_deref() == Some(video.id.as_str()))
        .expect("generated workflow composition should contain the video Object instance");
    assert_eq!(video_layer.size, video.size);
    assert_eq!(video_layer.source.as_deref(), Some(video.id.as_str()));
    assert_eq!(
        connected.assets.iter().find(|asset| asset.id == video.id),
        Some(&video)
    );
    assert_eq!(
        (
            generated.width,
            generated.height,
            generated.fps,
            generated.duration
        ),
        (target.width, target.height, target.fps, target.duration)
    );

    let rendered = render::at_frame(&connected, 0).unwrap();
    assert_eq!((rendered.width, rendered.height), (8, 8));
    assert!(rendered.pixels.iter().any(|pixel| pixel[3] > 0.0));
}

#[test]
fn text_asset_and_selected_comp_layer_feed_distinct_timeline_slots() {
    let (mut doc, target, _) = fixture();
    let mut item = doc.assets[0].clone();
    item.id = "title-asset".into();
    item.name = "Title".into();
    item.kind = "text".into();
    item.shape = None;
    item.path = Some(format!(
        "{}/examples/text3d/counter.svg",
        env!("CARGO_MANIFEST_DIR")
    ));
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "live-text.v1");
    doc.extensions.insert(
        aetherflow_headless::text::EXT.into(),
        serde_json::json!({"title-asset": aetherflow_headless::text::TextSource::default()}),
    );
    doc.assets.push(item);
    let mut source_comp = doc.composition().clone();
    source_comp.id = "title-source-comp".into();
    let mut title = source_comp.layers[0].clone();
    title.id = "title-source-layer".into();
    title.source = Some("title-asset".into());
    title.position = [1., 2.];
    title.opacity = 0.6;
    source_comp.layer_order = vec![title.id.clone()];
    source_comp.layers = vec![title];
    doc.compositions.push(source_comp);
    let mut book = wf::read(&doc).unwrap();
    let flow = &mut book.workflows[0];
    let mut text = wf::new_node(flow, "text_input");
    wf::bind(&doc, &mut text, "title-asset").unwrap();
    let text_id = text.id.clone();
    flow.nodes.push(text);
    let mut object = wf::new_node(flow, "object");
    wf::bind(&doc, &mut object, "title-source-comp").unwrap();
    object.object_layer = Some("title-source-layer".into());
    let object_id = object.id.clone();
    flow.nodes.push(object);
    let mut transform = wf::new_node(flow, "layer_transform");
    transform.inputs[0] = Some(wf::Link {
        node: object_id,
        port: "Layer".into(),
    });
    transform.instance.offset = [2., 1.];
    transform.instance.opacity = 0.5;
    let transform_id = transform.id.clone();
    flow.nodes.push(transform);
    wf::store(&mut doc, &book).unwrap();

    let mut connected =
        wf::connect_timeline_input(&doc, "timeline-flow", &target, 0, &text_id, "Layer").unwrap();
    connected = wf::connect_timeline_input(
        &connected,
        "timeline-flow",
        &target,
        1,
        &transform_id,
        "Layer",
    )
    .unwrap();
    let comp_for = |doc: &Document, node: &str| {
        wf::timeline_bridges(doc)
            .unwrap()
            .bridges
            .into_iter()
            .find(|bridge| bridge.source_node == node)
            .unwrap()
            .generated_composition
    };
    let selected = comp_for(&connected, &transform_id);
    let direct = comp_for(&connected, &text_id);
    let output = connected
        .compositions
        .iter()
        .find(|c| c.id == selected)
        .unwrap();
    assert_eq!(output.layers.len(), 1);
    assert_eq!(output.layers[0].source.as_deref(), Some("title-asset"));
    assert_eq!(output.layers[0].position, [3., 3.]);
    assert_eq!(output.layers[0].opacity, 0.3);
    assert_ne!(selected, direct);
    let reopened = Document::parse(&connected.serialize().unwrap()).unwrap();
    assert_eq!(comp_for(&reopened, &transform_id), selected);
}

#[test]
fn standalone_voronoi_and_composite_connect_as_timeline_layers() {
    let _gpu_registry =
        gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.voronoi-noise"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.voronoi-noise"]);
    let (mut doc, target, object) = fixture();
    let mut book = wf::read(&doc).unwrap();
    let flow = &mut book.workflows[0];
    let noise = wf::new_node(flow, "effect:voronoi");
    let noise_id = noise.id.clone();
    flow.nodes.push(noise);
    let mut composite = wf::new_node(flow, "composite");
    composite.inputs = vec![
        Some(wf::Link {
            node: object,
            port: "Layer".into(),
        }),
        Some(wf::Link {
            node: noise_id.clone(),
            port: "Image".into(),
        }),
    ];
    let composite_id = composite.id.clone();
    flow.nodes.push(composite);
    wf::store(&mut doc, &book).unwrap();
    let connected =
        wf::connect_timeline_input(&doc, "timeline-flow", &target, 0, &noise_id, "Image").unwrap();
    let connected = wf::connect_timeline_input(
        &connected,
        "timeline-flow",
        &target,
        1,
        &composite_id,
        "Image",
    )
    .unwrap();
    let bridges = wf::timeline_bridges(&connected).unwrap();
    for bridge in &bridges.bridges {
        let graph = aetherflow_headless::node_graph::get_for_composition(
            &connected,
            &bridge.generated_composition,
        )
        .unwrap();
        let noise = graph.nodes.iter().find(|node| node.id == noise_id).unwrap();
        assert!(noise.source.as_ref().is_some_and(|id| graph
            .nodes
            .iter()
            .any(|node| &node.id == id && node.kind == "source")));
    }
    assert_eq!(bridges.bridges.len(), 2);
    let mut preview = connected.clone();
    preview.active_composition = Some(bridges.bridges[0].generated_composition.clone());
    let rgba = gpu_rgba8(&preview);
    assert!(rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
    assert!(rgba.chunks_exact(4).any(|pixel| pixel[0] > 0));
    connected.validate().unwrap();
}

#[test]
fn standalone_voronoi_reconnect_does_not_materialize_orphan_project_items() {
    let _gpu_registry =
        gpu_test_support::GpuRegistry::new(&["com.aetherflow.builtin.voronoi-noise"]);
    _gpu_registry.enable(&["com.aetherflow.builtin.voronoi-noise"]);
    let (mut doc, target, _) = fixture();
    let mut book = wf::read(&doc).unwrap();
    let flow = &mut book.workflows[0];
    let noise = wf::new_node(flow, "effect:voronoi");
    let noise_id = noise.id.clone();
    flow.nodes.push(noise);
    wf::store(&mut doc, &book).unwrap();

    let connected =
        wf::connect_timeline_input(&doc, "timeline-flow", &target, 0, &noise_id, "Image").unwrap();
    let bridge = wf::timeline_bridges(&connected).unwrap().bridges.remove(0);
    let mut materialized = connected.clone();
    materialized.composition_mut().width = 12;
    wf::store(&mut materialized, &wf::read(&connected).unwrap()).unwrap();
    let rebuilt = materialized
        .compositions
        .iter()
        .find(|comp| comp.id == bridge.generated_composition)
        .unwrap();
    assert_eq!(rebuilt.width, 12);
    assert_eq!(
        wf::timeline_bridges(&materialized).unwrap().bridges[0].layer_id,
        bridge.layer_id
    );
    editor::materialize_sources(&mut materialized).unwrap();
    assert_eq!(materialized.assets.len(), connected.assets.len());

    materialized.active_composition = Some(bridge.generated_composition.clone());
    let disconnected =
        wf::disconnect_timeline_input(&materialized, "timeline-flow", &target, 0).unwrap();
    assert_eq!(
        disconnected.active_composition.as_deref(),
        Some(bridge.target_composition.as_str())
    );
    assert!(!disconnected
        .compositions
        .iter()
        .any(|c| c.id == bridge.generated_composition));

    let reconnected = wf::connect_timeline_input(
        &disconnected,
        "timeline-flow",
        &target,
        0,
        &noise_id,
        "Image",
    )
    .unwrap();
    let mut materialized_again = reconnected.clone();
    editor::materialize_sources(&mut materialized_again).unwrap();
    assert_eq!(materialized_again.assets.len(), doc.assets.len());
}
