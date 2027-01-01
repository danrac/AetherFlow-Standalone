use aetherflow_headless::{
    document::{Document, Time},
    editor, generation,
    render::{self, Image, ImageRole},
    session::{Command, Session},
    workflows as wf,
};
#[test]
fn generated_asset_is_undoable_portable_and_evaluates_without_runtime() {
    let root = std::env::temp_dir().join(format!("afs-generation-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let png = root.join("fixture.png");
    let image = Image {
        role: ImageRole::Color,
        width: 2,
        height: 2,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.25, 0.5, 0.75, 1.]; 4],
    };
    std::fs::write(&png, render::png_bytes(&image).unwrap()).unwrap();
    let exr = root.join("fixture.exr");
    std::fs::write(
        &exr,
        aetherflow_headless::export::image_bytes(
            &image,
            aetherflow_headless::export::ImageFormat::Exr32,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    for kind in ["image_generate", "hdri_generate"] {
        let mut doc = editor::blank();
        let mut w = wf::new_workflow("generation", "Generation fixture");
        w.width = 2;
        w.height = 2;
        let mut n = wf::new_node(&w, kind);
        n.generation.as_mut().unwrap().prompt = "Fixture contract test".into();
        let id = n.id.clone();
        w.nodes.push(n);
        let viewer = wf::new_node(&w, "image_output");
        let oid = viewer.id.clone();
        w.nodes.push(viewer);
        wf::connect(
            &mut w,
            &oid,
            0,
            Some(wf::Link {
                node: id.clone(),
                port: "Image".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        assert!(wf::build(&doc, &wf::read(&doc).unwrap().workflows[0], &oid).is_err());
        let original = doc.clone();
        let next = generation::accept(
            &doc,
            "generation",
            &id,
            if kind == "hdri_generate" { &exr } else { &png },
            &root,
            "fixture-not-model-inference",
        )
        .unwrap();
        let mut session = Session::new(doc).unwrap();
        session
            .apply(
                0,
                &[Command::ReplaceDocument {
                    document: next.clone(),
                }],
            )
            .unwrap();
        let reopened = Document::parse(&next.serialize().unwrap()).unwrap();
        let book = wf::read(&reopened).unwrap();
        let node = book.workflows[0].nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.generation.as_ref().unwrap().versions.len(), 1);
        let (built, _) = wf::build(&reopened, &book.workflows[0], &oid).unwrap();
        let frame = render::at_frame(&built, 0).unwrap();
        assert!(frame.pixels.iter().any(|p| p[2] > 0.7));
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, original);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, next);
        let again = generation::accept(
            &reopened,
            "generation",
            &id,
            if kind == "hdri_generate" { &exr } else { &png },
            &root,
            "second-fixture",
        )
        .unwrap();
        let versions = wf::read(&again).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .generation
            .as_ref()
            .unwrap()
            .versions
            .clone();
        assert_eq!(versions.len(), 2);
        assert_ne!(versions[0].asset, versions[1].asset);
        assert!(again.assets.iter().any(|a| a.id == versions[0].asset));
        assert!(generation::accept(&reopened, "generation", &id, &png, &root, "").is_err());
        let mut missing = reopened;
        missing
            .required_features
            .retain(|f| f != "generation-nodes.v1");
        assert!(missing.validate().is_err());
    }
}

#[test]
fn wan_recipe_has_layer_output_and_rejects_invalid_clip_settings() {
    let mut doc = editor::blank();
    let mut workflow = wf::new_workflow("wan-contract", "WAN contract");
    let generator = wf::new_node(&workflow, "wan_video_generate");
    assert_eq!(wf::inputs(&generator), vec!["Image", "Text"]);
    assert_eq!(wf::outputs(&generator), vec!["Layer", "Video"]);
    assert!(wf::source_has_port(&generator, "Image"));
    assert_eq!(
        generator
            .generation
            .as_ref()
            .unwrap()
            .video
            .as_ref()
            .unwrap()
            .frames,
        9
    );
    workflow.nodes.push(generator);
    let mut viewer = wf::new_node(&workflow, "image_output");
    viewer.inputs[0] = Some(wf::Link {
        node: workflow.nodes[0].id.clone(),
        port: "Layer".into(),
    });
    let output = viewer.id.clone();
    workflow.nodes.push(viewer);
    let mut book = wf::Book {
        version: 1,
        workflows: vec![workflow],
    };
    wf::store(&mut doc, &book).unwrap();
    let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert!(wf::build(&reopened, &book.workflows[0], &output).is_err());
    book.workflows[0].nodes[0]
        .generation
        .as_mut()
        .unwrap()
        .video
        .as_mut()
        .unwrap()
        .frames = 32;
    assert!(wf::store(&mut doc, &book).is_err());
}

#[test]
fn wan_quality_recipe_roundtrips_resolution_length_and_legacy_values() {
    let mut doc = editor::blank();
    let mut workflow = wf::new_workflow("wan-quality", "WAN Quality");
    let node = wf::new_node(&workflow, "wan_video_generate");
    let settings = node.generation.as_ref().unwrap();
    assert_eq!((settings.width, settings.height), (832, 480));
    workflow.nodes.push(node);
    let mut book = wf::Book {
        version: 1,
        workflows: vec![workflow],
    };
    for (width, height) in [(128, 128), (416, 240), (640, 368), (832, 480)] {
        let maximum = generation::wan_frame_limit(width, height).unwrap();
        let settings = book.workflows[0].nodes[0].generation.as_mut().unwrap();
        settings.width = width;
        settings.height = height;
        settings.video.as_mut().unwrap().frames = maximum;
        assert!(generation::wan_settings_ready(settings));
        wf::store(&mut doc, &book).unwrap();
        let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
        assert_eq!(wf::read(&reopened).unwrap(), book);
    }
    let settings = book.workflows[0].nodes[0].generation.as_mut().unwrap();
    settings.video.as_mut().unwrap().frames = 65;
    assert!(settings.valid()); // Preserve an authored recipe while a user changes resolution.
    assert!(!generation::wan_settings_ready(settings));
    let settings = settings.clone();
    wf::store(&mut doc, &book).unwrap();
    let scratch = std::env::temp_dir().join(format!("wan-invalid-workload-{}", std::process::id()));
    let result = generation::start("wan_video_generate", &settings, &scratch);
    assert!(result.is_err());
    assert!(!scratch.exists());
}

#[test]
fn wan_optional_text_socket_resolves_live_content_and_preserves_fallback() {
    let mut doc = editor::blank();
    let mut w = wf::new_workflow("inputs", "WAN inputs");
    let mut source = wf::new_node(&w, "text_input");
    source.item = Some("prompt".into());
    source.item_kind = "text".into();
    let source_id = source.id.clone();
    w.nodes.push(source);
    let mut wan = wf::new_node(&w, "wan_fast_video_generate");
    wan.generation.as_mut().unwrap().prompt = "Fallback stays saved".into();
    let id = wan.id.clone();
    w.nodes.push(wan);
    wf::connect(
        &mut w,
        &id,
        1,
        Some(wf::Link {
            node: source_id,
            port: "Text".into(),
        }),
    )
    .unwrap();
    doc.extensions.insert(aetherflow_headless::text::EXT.into(),serde_json::json!({"prompt":aetherflow_headless::text::TextSource {content:"The connected prompt".into(),..Default::default()}}));
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )
    .unwrap();
    assert_eq!(
        generation::workflow_prompt(&doc, "inputs", &id).unwrap(),
        "The connected prompt"
    );
    let settings = generation::workflow_settings(&doc, "inputs", &id).unwrap();
    assert_eq!(settings.prompt, "The connected prompt");
    assert!(settings.conditioning_png.is_none());
    assert_eq!(
        wf::read(&doc).unwrap().workflows[0].nodes[1]
            .generation
            .as_ref()
            .unwrap()
            .prompt,
        "Fallback stays saved"
    );
    doc.extensions
        .get_mut(aetherflow_headless::text::EXT)
        .unwrap()["prompt"]["content"] = serde_json::json!(" ");
    assert!(generation::workflow_settings(&doc, "inputs", &id).is_err());
    wf::connect(&mut w, &id, 1, None).unwrap();
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w],
        },
    )
    .unwrap();
    assert_eq!(
        generation::workflow_prompt(&doc, "inputs", &id).unwrap(),
        "Fallback stays saved"
    );
}

#[test]
fn old_wan_projects_gain_optional_sockets_and_text_is_not_picture_data() {
    let mut doc = editor::blank();
    let mut w = wf::new_workflow("legacy", "Legacy");
    let mut wan = wf::new_node(&w, "wan_video_generate");
    let id = wan.id.clone();
    wan.inputs.clear();
    w.nodes.push(wan);
    doc.extensions.insert(
        wf::EXT.into(),
        serde_json::to_value(wf::Book {
            version: 1,
            workflows: vec![w],
        })
        .unwrap(),
    );
    let book = wf::read(&doc).unwrap();
    assert_eq!(book.workflows[0].nodes[0].inputs, vec![None, None]);
    wf::check(&book).unwrap();
    let mut w = book.workflows[0].clone();
    let text = wf::new_node(&w, "text_input");
    let tid = text.id.clone();
    w.nodes.push(text);
    assert!(wf::connect(
        &mut w,
        &id,
        0,
        Some(wf::Link {
            node: tid,
            port: "Text".into()
        })
    )
    .is_err());
    let s = generation::Settings {
        conditioning_png: Some(vec![1, 2, 3]),
        ..Default::default()
    };
    assert!(serde_json::to_value(s)
        .unwrap()
        .get("conditioning_png")
        .is_none());
}

#[test]
fn generic_video_provider_controls_readiness_and_preserves_authored_recipe() {
    use generation::VideoWorkflow;
    let workflow = wf::new_workflow("providers", "Providers");
    let mut node = wf::new_node(&workflow, "video_generate");
    assert_eq!(node.kind, "video_generate");
    let settings = node.generation.as_mut().unwrap();
    settings.width = 416;
    settings.height = 256;
    settings.prompt = "Authored fallback".into();
    assert!(generation::video_settings_ready(&node.kind, settings));
    let original = settings.clone();
    wf::select_video_workflow(&mut node, VideoWorkflow::WanLegacy).unwrap();
    assert!(generation::video_settings_ready(
        &node.kind,
        node.generation.as_ref().unwrap()
    ));
    let mut expected = original.clone();
    expected.video_workflow = Some(VideoWorkflow::WanLegacy);
    assert_eq!(node.generation.as_ref().unwrap(), &expected);
    wf::select_video_workflow(&mut node, VideoWorkflow::WanFast).unwrap();
    assert_eq!(node.generation.as_ref().unwrap(), &original);
    assert!(generation::video_settings_ready(
        &node.kind,
        node.generation.as_ref().unwrap()
    ));
}

#[test]
fn saved_wan_aliases_migrate_without_changing_links_versions_or_authored_values() {
    use generation::VideoWorkflow;
    for (old_kind, selected) in [
        ("wan_video_generate", VideoWorkflow::WanLegacy),
        ("wan_fast_video_generate", VideoWorkflow::WanFast),
    ] {
        let mut doc = editor::blank();
        let mut workflow = wf::new_workflow("migration", "Migration");
        let mut source = wf::new_node(&workflow, "object");
        source.item_kind = "image".into();
        let link = wf::Link {
            node: source.id.clone(),
            port: "Layer".into(),
        };
        workflow.nodes.push(source);
        let mut node = wf::new_node(&workflow, old_kind);
        node.kind = old_kind.into(); // Reconstruct a genuinely pre-migration payload.
        node.name = "My saved video recipe".into();
        node.inputs[0] = Some(link);
        node.item = Some("retained-clip".into());
        let settings = node.generation.as_mut().unwrap();
        settings.video_workflow = None;
        settings.prompt = "Keep my prompt".into();
        settings.seed = 731;
        settings.width = 128;
        settings.height = 128;
        settings.video.as_mut().unwrap().frames = 65;
        settings.versions.push(generation::Version {
            asset: "retained-clip".into(),
            prompt: "Earlier prompt".into(),
            seed: 17,
            provider: "saved legacy provider".into(),
        });
        let original = node.clone();
        workflow.nodes.push(node);
        let value = serde_json::to_value(wf::Book {
            version: 1,
            workflows: vec![workflow],
        })
        .unwrap();
        doc.extensions.insert(wf::EXT.into(), value.clone());
        let book = wf::read(&doc).unwrap();
        let migrated = &book.workflows[0].nodes[1];
        let mut expected = original;
        expected.kind = "video_generate".into();
        expected.generation.as_mut().unwrap().video_workflow = Some(selected);
        assert_eq!(migrated, &expected);
        assert_eq!(
            doc.extensions[wf::EXT],
            value,
            "Reading never rewrites the source project"
        );
        wf::check(&book).unwrap();
        if selected == VideoWorkflow::WanLegacy {
            let mut edited = book.workflows[0].clone();
            let id = edited.nodes[1].id.clone();
            let link = edited.nodes[1].inputs[0].clone();
            assert!(wf::connect(&mut edited, &id, 0, link).is_err());
            // Existing unsupported links remain repairable without rendering them.
            let error = generation::workflow_settings(&doc, "migration", &id).unwrap_err();
            assert!(error.contains("does not support Image"), "{error}");
        }
        wf::store(&mut doc, &book).unwrap();
        assert_eq!(wf::read(&doc).unwrap(), book);
    }
}

#[test]
fn video_provider_switch_preserves_connections_and_refuses_incompatible_slots_atomically() {
    use generation::VideoWorkflow;
    let mut workflow = wf::new_workflow("typed-video", "Typed video");
    let mut still = wf::new_node(&workflow, "object");
    still.item_kind = "image".into();
    let still_id = still.id.clone();
    assert!(!wf::source_has_port(&still, "Video"));
    workflow.nodes.push(still);
    let mut video = wf::new_node(&workflow, "object");
    video.item_kind = "video".into();
    let video_id = video.id.clone();
    assert!(wf::source_has_port(&video, "Video"));
    workflow.nodes.push(video);
    let mut node = wf::new_node(&workflow, "video_generate");
    let id = node.id.clone();
    wf::select_video_workflow(&mut node, VideoWorkflow::OneToAll13bV1).unwrap();
    assert_eq!(wf::inputs(&node), vec!["Image", "Text", "Video"]);
    workflow.nodes.push(node);
    assert!(wf::connect(
        &mut workflow,
        &id,
        2,
        Some(wf::Link {
            node: still_id,
            port: "Layer".into()
        })
    )
    .is_err());
    wf::connect(
        &mut workflow,
        &id,
        2,
        Some(wf::Link {
            node: video_id,
            port: "Video".into(),
        }),
    )
    .unwrap();
    let node = workflow.nodes.last_mut().unwrap();
    let before = node.clone();
    assert!(wf::select_video_workflow(node, VideoWorkflow::WanFast).is_err());
    assert_eq!(node, &before);
    node.inputs[2] = None;
    wf::select_video_workflow(node, VideoWorkflow::WanFast).unwrap();
    node.inputs[0] = Some(wf::Link {
        node: "retained-image".into(),
        port: "Layer".into(),
    });
    let before = node.clone();
    assert!(wf::select_video_workflow(node, VideoWorkflow::WanLegacy).is_err());
    assert_eq!(node, &before);
}

#[test]
fn one_to_all_missing_original_inputs_refuses_before_creating_output_or_rendering_pixels() {
    use generation::VideoWorkflow;
    let mut doc = editor::blank();
    let mut workflow = wf::new_workflow("blocked", "Blocked provider");
    let mut node = wf::new_node(&workflow, "video_generate");
    wf::select_video_workflow(&mut node, VideoWorkflow::OneToAll13bV1).unwrap();
    let id = node.id.clone();
    let settings = node.generation.as_mut().unwrap();
    settings.width = 384;
    settings.height = 512;
    settings.video = Some(generation::VideoSettings {
        frames: 25,
        fps: 24,
    });
    settings.motion = Some(generation::MotionSettings::default());
    let settings = settings.clone();
    assert!(generation::video_settings_ready(&node.kind, &settings));
    let scratch =
        std::env::temp_dir().join(format!("afs-one-to-all-refused-{}", std::process::id()));
    assert!(!scratch.exists());
    let error = generation::start(&node.kind, &settings, &scratch)
        .err()
        .unwrap();
    assert!(
        error.contains("original Character Image/Motion Video"),
        "{error}"
    );
    assert!(!scratch.exists());
    workflow.nodes.push(node);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
    )
    .unwrap();
    let error = generation::workflow_settings(&doc, "blocked", &id).unwrap_err();
    assert!(error.contains("Connect Character Image"), "{error}");
}

#[test]
fn one_to_all_motion_window_pose_and_output_envelope_are_explicit_and_bounded() {
    use generation::{MotionSettings, ReferencePoseMode, VideoSettings};
    let mut settings = generation::Settings {
        width: 384,
        height: 512,
        video: Some(VideoSettings {
            frames: 25,
            fps: 24,
        }),
        video_workflow: Some(generation::VideoWorkflow::OneToAll13bV1),
        image_workflow: None,
        motion: Some(MotionSettings {
            start_frame: 127,
            end_frame: 184,
            subject_bbox: [0., 0., 1., 1.],
        }),
        ..Default::default()
    };
    assert!(generation::one_to_all_recipe_ready(&settings));
    assert!(
        generation::video_settings_ready("video_generate", &settings),
        "Exact body-motion recipe is admitted; required original bindings are validated separately"
    );
    settings.width = 512;
    assert!(!generation::one_to_all_recipe_ready(&settings));
    settings.width = 384;
    settings.video.as_mut().unwrap().frames = 21;
    assert!(!generation::one_to_all_recipe_ready(&settings));
    settings.video.as_mut().unwrap().frames = 25;
    settings.reference_pose_mode = ReferencePoseMode::ManualImported;
    assert!(
        !generation::one_to_all_recipe_ready(&settings),
        "Manual mode never falls back to automatic without an imported pose"
    );
    settings.reference_pose_mode = ReferencePoseMode::Automatic;
    let motion = settings.motion.as_mut().unwrap();
    motion.start_frame = 185;
    assert!(!motion.valid());
    motion.start_frame = 127;
    for bbox in [[0., 0., 0., 1.], [-0.1, 0., 1., 1.], [0., 0., f64::NAN, 1.]] {
        motion.subject_bbox = bbox;
        assert!(!motion.valid());
    }
    assert!(MotionSettings::default().valid());
}

#[test]
fn body18_import_requires_typed_normalized_visible_anchors_and_retains_missing_head_joints() {
    use generation::{ImportedReferencePose, ReferenceBodyJoint};
    let mut pose = ImportedReferencePose {
        reference_image_sha256: "a".repeat(64),
        body: [ReferenceBodyJoint::default(); 18],
    };
    for (index, joint) in pose.body.iter_mut().enumerate().take(14).skip(1) {
        *joint = ReferenceBodyJoint {
            position: [0.2 + index as f64 * 0.02, 0.5],
            visible: true,
            confidence: 1.,
        };
    }
    let bytes = serde_json::to_vec(&pose).unwrap();
    let decoded = ImportedReferencePose::parse_json(&bytes).unwrap();
    assert_eq!(decoded, pose);
    assert_eq!(decoded.body.iter().filter(|p| p.visible).count(), 13);
    for index in [0, 14, 15, 16, 17] {
        assert_eq!(decoded.body[index], ReferenceBodyJoint::default());
    }
    let mut wrong = serde_json::to_value(&pose).unwrap();
    wrong["body"][0]["visible"] = true.into();
    assert!(ImportedReferencePose::parse_json(&serde_json::to_vec(&wrong).unwrap()).is_err());
    wrong = serde_json::to_value(&pose).unwrap();
    wrong["body"][1]["position"][0] = 1.1.into();
    assert!(ImportedReferencePose::parse_json(&serde_json::to_vec(&wrong).unwrap()).is_err());
    wrong = serde_json::to_value(&pose).unwrap();
    wrong["extra"] = true.into();
    assert!(ImportedReferencePose::parse_json(&serde_json::to_vec(&wrong).unwrap()).is_err());
    assert!(ImportedReferencePose::parse_json(&vec![b' '; 32769]).is_err());
    pose.reference_image_sha256 = "not-an-image-digest".into();
    assert!(!pose.valid());
}

fn original_generation_fixture() -> (Document, wf::Book, String) {
    let mut doc = editor::blank();
    editor::feature(&mut doc, "media-sources.v1");
    let mut workflow = wf::new_workflow("originals", "Original inputs");
    for (id, kind, path, size) in [
        (
            "reference",
            "image",
            "/nonexistent-review-source/reference.png",
            [800., 1200.],
        ),
        (
            "motion",
            "video",
            "/nonexistent-review-source/source.mov",
            [1920., 1080.],
        ),
    ] {
        doc.assets.push(aetherflow_headless::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.into()),
            duration: None,
            id: id.into(),
            name: id.into(),
            kind: kind.into(),
            size,
            color_linear: [1.; 4],
        });
        let mut source = wf::new_node(&workflow, "object");
        source.item = Some(id.into());
        source.item_kind = kind.into();
        workflow.nodes.push(source);
    }
    let mut node = wf::new_node(&workflow, "video_generate");
    wf::select_video_workflow(&mut node, generation::VideoWorkflow::OneToAll13bV1).unwrap();
    node.inputs[0] = Some(wf::Link {
        node: workflow.nodes[0].id.clone(),
        port: "Layer".into(),
    });
    node.inputs[2] = Some(wf::Link {
        node: workflow.nodes[1].id.clone(),
        port: "Video".into(),
    });
    let id = node.id.clone();
    workflow.nodes.push(node);
    (
        doc,
        wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
        id,
    )
}

#[test]
fn original_input_resolution_is_metadata_only_and_never_ignores_graph_transforms_or_real_asset_type(
) {
    let (mut doc, mut book, id) = original_generation_fixture();
    // Nonexistent sources deliberately prove metadata resolution does not decode,
    // probe or hash files synchronously on the caller/UI thread.
    wf::store(&mut doc, &book).unwrap();
    let inputs = generation::workflow_original_inputs(&doc, "originals", &id).unwrap();
    assert_eq!(
        (inputs.reference.width, inputs.reference.height),
        (800, 1200)
    );
    assert_eq!((inputs.motion.width, inputs.motion.height), (1920, 1080));
    assert_eq!(inputs.motion.kind, "video");
    assert!(inputs.motion.file_identity().is_err());
    let reference = doc.assets.iter_mut().find(|a| a.id == "reference").unwrap();
    reference.size = [4096., 2048.];
    assert!(generation::workflow_original_inputs(&doc, "originals", &id).is_ok());
    doc.assets
        .iter_mut()
        .find(|a| a.id == "reference")
        .unwrap()
        .size = [4096., 2049.];
    assert!(generation::workflow_original_inputs(&doc, "originals", &id)
        .unwrap_err()
        .contains("bounded pixel envelope"));
    doc.assets
        .iter_mut()
        .find(|a| a.id == "reference")
        .unwrap()
        .size = [800., 1200.];
    let mut settings = generation::Settings {
        original_inputs: Some(inputs),
        ..Default::default()
    };
    assert!(serde_json::to_value(&settings)
        .unwrap()
        .get("original_inputs")
        .is_none());
    settings.reference_pose_mode = generation::ReferencePoseMode::Automatic;
    assert!(serde_json::to_value(&settings)
        .unwrap()
        .get("reference_pose_mode")
        .is_none());
    for instance in [
        wf::Instance {
            offset: [1., 0.],
            ..Default::default()
        },
        wf::Instance {
            opacity: 0.5,
            ..Default::default()
        },
    ] {
        book.workflows[0].nodes[1].instance = instance;
        wf::store(&mut doc, &book).unwrap();
        assert!(generation::workflow_original_inputs(&doc, "originals", &id)
            .unwrap_err()
            .contains("default transforms"));
    }
    book.workflows[0].nodes[1].instance = Default::default();
    let mut wrapper = wf::new_node(&book.workflows[0], "layer_transform");
    wrapper.inputs[0] = Some(wf::Link {
        node: book.workflows[0].nodes[0].id.clone(),
        port: "Layer".into(),
    });
    let wrapper_id = wrapper.id.clone();
    book.workflows[0].nodes.push(wrapper);
    book.workflows[0].nodes[2].inputs[0] = Some(wf::Link {
        node: wrapper_id,
        port: "Layer".into(),
    });
    wf::store(&mut doc, &book).unwrap();
    assert!(generation::workflow_original_inputs(&doc, "originals", &id)
        .unwrap_err()
        .contains("direct original"));
    book.workflows[0].nodes[2].inputs[0] = Some(wf::Link {
        node: book.workflows[0].nodes[0].id.clone(),
        port: "Layer".into(),
    });
    wf::store(&mut doc, &book).unwrap();
    doc.assets
        .iter_mut()
        .find(|a| a.id == "motion")
        .unwrap()
        .kind = "image".into();
    assert!(generation::workflow_original_inputs(&doc, "originals", &id)
        .unwrap_err()
        .contains("original video"));
}

#[test]
fn pending_original_file_identity_refuses_links_and_detects_replacement() {
    let root = std::env::temp_dir().join(format!("afs-original-identity-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("source.mov");
    std::fs::write(&path, b"codec-storage-fixture").unwrap();
    let path = path.canonicalize().unwrap();
    let input = generation::OriginalAssetInput {
        asset_id: "motion".into(),
        path: path.clone(),
        width: 1920,
        height: 1080,
        kind: "video".into(),
    };
    let before = input.file_identity().unwrap();
    std::fs::write(&path, b"different-codec-storage-fixture").unwrap();
    assert_ne!(input.file_identity().unwrap(), before);
    #[cfg(unix)]
    {
        let link = root.join("linked.mov");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let mut linked = input.clone();
        linked.path = link;
        assert!(linked.file_identity().is_err());
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// Run explicitly only after required validators and the parent GPU-go signal.
/// Inputs are the genuine node request fixture; no mocked inference or outputs.
#[test]
#[ignore = "requires explicit isolated profile, original assets, qualified One-to-All runtimes and a long native GPU inference job"]
fn run_real_one_to_all_original_inputs_review() {
    use aetherflow_headless::{storage, text};
    use std::{
        io::{Read, Write},
        path::PathBuf,
        time::{Duration, Instant},
    };
    let request_path =
        PathBuf::from(std::env::var_os("AFS_ONE_TO_ALL_REVIEW_REQUEST").expect(
            "Set AFS_ONE_TO_ALL_REVIEW_REQUEST to the genuine Sugi/manual-pose request JSON",
        ));
    let output = PathBuf::from(
        std::env::var_os("AFS_ONE_TO_ALL_REVIEW_OUTPUT")
            .expect("Set a fresh AFS_ONE_TO_ALL_REVIEW_OUTPUT diagnostic directory"),
    );
    assert!(
        std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some(),
        "Isolated profile required; never change production bindings"
    );
    aetherflow_headless::app_profile::validate_startup().unwrap();
    assert!(
        std::env::var_os("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT").is_some(),
        "Explicit source-authenticated candidate worker root required"
    );
    assert!(request_path.metadata().unwrap().len() <= 1024 * 1024);
    let request: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&request_path).unwrap()).unwrap();
    assert_eq!(request["protocol"], 1);
    assert_eq!(request["operation"], "one_to_all_generate");
    assert!(
        !output.exists() && output.is_absolute(),
        "Fresh absolute output only"
    );
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    fn probe_original_video(path: &std::path::Path) -> (f64, serde_json::Value) {
        let ffprobe = ["/opt/homebrew/bin/ffprobe", "/usr/local/bin/ffprobe"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
            .expect("Install the bounded FFprobe codec metadata helper");
        let mut child = std::process::Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,duration,avg_frame_rate,nb_frames:format=duration",
                "-of",
                "json",
            ])
            .arg(path)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Original-video metadata probe exceeded 30 seconds");
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        assert!(
            status.success(),
            "Original-video codec metadata probe refused the source"
        );
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take(65537)
            .read_to_end(&mut bytes)
            .unwrap();
        assert!(
            bytes.len() <= 65536,
            "Original-video metadata exceeds the bounded report size"
        );
        let metadata: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let streams = metadata["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1);
        let duration = streams[0]["duration"]
            .as_str()
            .and_then(|v| v.parse::<f64>().ok())
            .or_else(|| {
                metadata["format"]["duration"]
                    .as_str()
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .expect("Original video must have a measured codec duration");
        assert!(duration.is_finite() && duration > 0. && duration <= 86400.);
        (duration, metadata)
    }
    let mut doc = editor::blank();
    for feature in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
        editor::feature(&mut doc, feature);
    }
    {
        let comp = doc.composition_mut();
        comp.width = 384;
        comp.height = 512;
        comp.fps = Time::new(24, 1).unwrap();
        comp.duration = Time::new(25, 24).unwrap();
        comp.layers.clear();
        comp.layer_order.clear();
        comp.name = "Sugi motion-node review".into();
    }
    let mut workflow = wf::new_workflow("one-to-all-review", "Original motion input review");
    workflow.width = 384;
    workflow.height = 512;
    workflow.fps = 24;
    workflow.frames = 25;
    for (field, id, kind) in [
        ("reference", "review-reference", "image"),
        ("motion_source", "review-motion", "video"),
    ] {
        let source = &request[field];
        let path = PathBuf::from(source["path"].as_str().unwrap());
        assert_eq!(
            path.canonicalize().unwrap(),
            path,
            "Original source must be canonical"
        );
        let duration = if kind == "video" {
            let (duration, metadata) = probe_original_video(&path);
            assert_eq!(metadata["streams"][0]["width"], source["width"]);
            assert_eq!(metadata["streams"][0]["height"], source["height"]);
            std::fs::write(
                output.join("original-video-codec-metadata.json"),
                serde_json::to_vec_pretty(&metadata).unwrap(),
            )
            .unwrap();
            Some(duration)
        } else {
            None
        };
        doc.assets.push(aetherflow_headless::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration,
            id: id.into(),
            name: if kind == "image" {
                "Sugi original guide".into()
            } else {
                "Shoveling01 · original source video".into()
            },
            kind: kind.into(),
            size: [
                source["width"].as_f64().unwrap(),
                source["height"].as_f64().unwrap(),
            ],
            color_linear: [1.; 4],
        });
        let mut node = wf::new_node(&workflow, "object");
        node.item = Some(id.into());
        node.item_kind = kind.into();
        node.item_name = id.into();
        node.name = if kind == "image" {
            "Character Image · Sugi original guide".into()
        } else {
            "Motion Video · original Shoveling01".into()
        };
        node.position = if kind == "image" {
            [20., 20.]
        } else {
            [20., 300.]
        };
        workflow.nodes.push(node);
    }
    let prompt = request["prompt"].as_str().unwrap().to_owned();
    assert!(
        !prompt.trim().is_empty(),
        "This review exercises a real connected Text Input"
    );
    let draft = text::TextSource {
        content: prompt.clone(),
        size: 8.,
        ..Default::default()
    };
    let text_path = output.join("review-prompt.svg");
    std::fs::write(&text_path, text::outlined_text(&draft, 1920, 64).unwrap()).unwrap();
    doc.assets.push(aetherflow_headless::document::ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: Some(text_path.to_string_lossy().into_owned()),
        duration: None,
        id: "review-prompt".into(),
        name: "Editable generation prompt".into(),
        kind: "text".into(),
        size: [1920., 64.],
        color_linear: [1.; 4],
    });
    doc.extensions
        .insert(text::EXT.into(), serde_json::json!({"review-prompt":draft}));
    let mut text_node = wf::new_node(&workflow, "text_input");
    text_node.name = "Text Input · editable prompt".into();
    text_node.item = Some("review-prompt".into());
    text_node.item_kind = "text".into();
    text_node.position = [20., 160.];
    let text_id = text_node.id.clone();
    workflow.nodes.push(text_node);
    let mut generator = wf::new_node(&workflow, "video_generate");
    wf::select_video_workflow(&mut generator, generation::VideoWorkflow::OneToAll13bV1).unwrap();
    generator.name = "Video Generation · One-to-All".into();
    let generator_id = generator.id.clone();
    generator.position = [320., 100.];
    let settings = generator.generation.as_mut().unwrap();
    settings.width = request["width"].as_u64().unwrap() as u32;
    settings.height = request["height"].as_u64().unwrap() as u32;
    settings.video = Some(serde_json::from_value(request["video"].clone()).unwrap());
    settings.seed = request["seed"].as_u64().unwrap() as u32;
    settings.motion = Some(serde_json::from_value(request["motion"].clone()).unwrap());
    assert_eq!(settings.motion.as_ref().unwrap().start_frame, 127);
    assert_eq!(settings.motion.as_ref().unwrap().end_frame, 184);
    settings.reference_subject_bbox =
        Some(serde_json::from_value(request["reference_subject_bbox"].clone()).unwrap());
    settings.reference_pose_mode = generation::ReferencePoseMode::ManualImported;
    let pose = generation::ImportedReferencePose::parse_json(
        &serde_json::to_vec(&request["reference_pose"]).unwrap(),
    )
    .unwrap();
    assert_eq!(
        pose.body.iter().filter(|p| p.visible).count(),
        13,
        "Use only the supplied reviewed body anchors"
    );
    settings.reference_pose = Some(pose);
    settings.prompt = "Saved fallback; connected editable Text Input is authoritative".into();
    generator.inputs[0] = Some(wf::Link {
        node: workflow.nodes[0].id.clone(),
        port: "Layer".into(),
    });
    generator.inputs[1] = Some(wf::Link {
        node: text_id,
        port: "Text".into(),
    });
    generator.inputs[2] = Some(wf::Link {
        node: workflow.nodes[1].id.clone(),
        port: "Video".into(),
    });
    workflow.nodes.push(generator);
    let mut composition = wf::new_node(&workflow, "composition");
    composition.name = "Composition Input · generated timeline".into();
    composition.item = Some(doc.composition().id.clone());
    composition.item_kind = "composition".into();
    composition.item_name = doc.composition().name.clone();
    composition.position = [640., 100.];
    let composition_id = composition.id.clone();
    workflow.nodes.push(composition);
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![workflow],
        },
    )
    .unwrap();
    doc.validate().unwrap();
    let initial_project = output.join("Sugi Motion Inputs Before.afp");
    storage::SaveTarget::new(initial_project)
        .unwrap()
        .save(&doc, storage::Fault::None)
        .unwrap();
    let captured = generation::workflow_settings(&doc, "one-to-all-review", &generator_id).unwrap();
    assert_eq!(captured.prompt, prompt);
    assert!(captured.conditioning_png.is_none());
    assert!(captured.original_inputs.is_some());
    let job_directory = output.join("worker-job");
    let mut job = generation::start("video_generate", &captured, &job_directory).unwrap();
    let mut events = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output.join("node-progress.jsonl"))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(90 * 60);
    let result = loop {
        assert!(
            Instant::now() < deadline,
            "Real node exceeded its bounded deadline"
        );
        if let Some(event) = job.poll() {
            writeln!(events, "{}", serde_json::to_string(&event).unwrap()).unwrap();
            events.flush().unwrap();
            assert!(
                event.get("error").is_none(),
                "Real node worker failed: {event}"
            );
            if let Some(result) = event.get("result") {
                break result.clone();
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    drop(job);
    assert_eq!(result["file"], "result.mp4");
    let accepted = generation::accept(
        &doc,
        "one-to-all-review",
        &generator_id,
        &job_directory.join("result.mp4"),
        &output.join("Media"),
        result["provider"].as_str().unwrap(),
    )
    .unwrap();
    let mut session = Session::new(doc).unwrap();
    session
        .apply(0, &[Command::ReplaceDocument { document: accepted }])
        .unwrap();
    let bridged = wf::connect_timeline_input(
        &session.snapshot().document,
        "one-to-all-review",
        &composition_id,
        0,
        &generator_id,
        "Layer",
    )
    .unwrap();
    session
        .apply(
            session.revision(),
            &[Command::ReplaceDocument { document: bridged }],
        )
        .unwrap();
    let final_document = session.snapshot().document;
    let project = output.join("Sugi Motion Inputs Generated.afp");
    storage::SaveTarget::new(project.clone())
        .unwrap()
        .save(&final_document, storage::Fault::None)
        .unwrap();
    let reopened = storage::open(&project).unwrap();
    let book = wf::read(&reopened).unwrap();
    let generated = book.workflows[0]
        .nodes
        .iter()
        .find(|n| n.id == generator_id)
        .unwrap();
    assert_eq!(generated.generation.as_ref().unwrap().versions.len(), 1);
    assert_eq!(wf::timeline_bridges(&reopened).unwrap().bridges.len(), 1);
    std::fs::write(output.join("node-api-result.json"),serde_json::to_vec_pretty(&serde_json::json!({"status":"accepted_and_saved","project":project,"request_fixture":request_path,"generated_asset":generated.item,"worker_receipt":job_directory.join("receipt.json"),"scope":"One genuine experimental body-motion node API run; no visual-quality acceptance"})).unwrap()).unwrap();
}

#[test]
fn authored_image_model_selection_survives_roundtrip_and_old_nodes_inherit_default() {
    use aetherflow_headless::generation::{effective_image_workflow, ImageWorkflow, Settings};
    let original = Settings::default();
    let old = serde_json::to_value(&original).unwrap();
    assert!(old.get("image_workflow").is_none());
    let restored: Settings = serde_json::from_value(old).unwrap();
    assert_eq!(restored.image_workflow, None);
    for workflow in [
        ImageWorkflow::Flux2Klein,
        ImageWorkflow::LegacyPackage,
        ImageWorkflow::ZImageTurbo,
    ] {
        let mut settings = original.clone();
        settings.image_workflow = Some(workflow);
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(effective_image_workflow(&restored).unwrap(), workflow);
    }
    let mut invalid = serde_json::to_value(original).unwrap();
    invalid["image_workflow"] = "unregistered_model".into();
    assert!(serde_json::from_value::<Settings>(invalid).is_err());
}

#[test]
fn custom_generation_dimensions_enforce_backend_alignment_and_workload_caps() {
    use aetherflow_headless::generation::{
        image_resolution_limits, image_shape_ready, video_frame_limit_for, video_resolution_limits,
        ImageWorkflow, Settings, VideoWorkflow,
    };
    let flux = image_resolution_limits(ImageWorkflow::Flux2Klein);
    for shape in [
        (128, 128),
        (640, 384),
        (384, 640),
        (1024, 1024),
        (128, 1024),
    ] {
        assert!(flux.accepts(shape.0, shape.1));
    }
    for shape in [
        (127, 512),
        (513, 512),
        (1024, 1040),
        (u32::MAX, 128),
        (0, 128),
    ] {
        assert!(!flux.accepts(shape.0, shape.1));
    }
    let mut image = Settings {
        image_workflow: Some(ImageWorkflow::ZImageTurbo),
        ..Default::default()
    };
    assert!(!image_shape_ready(&image));
    image.image_workflow = Some(ImageWorkflow::LegacyPackage);
    image.width = 256;
    image.height = 256;
    assert!(!image_shape_ready(&image));
    for (workflow, accepted, refused, cap) in [
        (VideoWorkflow::WanLegacy, (512, 448), (513, 448), 49),
        (VideoWorkflow::WanFast, (512, 448), (512, 432), 49),
    ] {
        let settings = Settings {
            video_workflow: Some(workflow),
            ..Default::default()
        };
        assert_eq!(
            video_frame_limit_for("video_generate", &settings, accepted.0, accepted.1),
            Some(cap)
        );
        assert_eq!(
            video_frame_limit_for("video_generate", &settings, refused.0, refused.1),
            None
        );
        assert!(!video_resolution_limits(workflow).accepts(832, 512));
        assert!(!video_resolution_limits(workflow).accepts(u32::MAX, u32::MAX));
    }
    let motion = video_resolution_limits(VideoWorkflow::OneToAll13bV1);
    assert!(motion.accepts(384, 512));
    assert!(!motion.accepts(512, 384));
}

#[test]
fn typed_dimensions_persist_when_model_admission_refuses_them_before_work() {
    use generation::{ImageWorkflow, Settings, VideoSettings, VideoWorkflow};
    let root = std::env::temp_dir().join(format!(
        "afs-typed-generation-dimensions-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    for (kind, image_workflow, video_workflow, video) in [
        (
            "image_generate",
            Some(ImageWorkflow::Flux2Klein),
            None,
            None,
        ),
        (
            "video_generate",
            None,
            Some(VideoWorkflow::WanLegacy),
            Some(VideoSettings::default()),
        ),
        (
            "video_generate",
            None,
            Some(VideoWorkflow::WanFast),
            Some(VideoSettings::default()),
        ),
    ] {
        let mut doc = editor::blank();
        let mut workflow = wf::new_workflow("typed-dimensions", "Typed dimensions");
        let mut node = wf::new_node(&workflow, kind);
        let settings = Settings {
            width: 257,
            height: 1080,
            prompt: "An authored request".into(),
            image_workflow,
            video_workflow,
            video,
            ..Default::default()
        };
        assert!(settings.valid());
        if kind == "image_generate" {
            assert!(!generation::image_shape_ready(&settings));
        } else {
            assert!(!generation::video_settings_ready(kind, &settings));
        }
        node.generation = Some(settings.clone());
        workflow.nodes.push(node);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
        assert_eq!(
            wf::read(&reopened).unwrap().workflows[0].nodes[0]
                .generation
                .as_ref()
                .unwrap(),
            &settings
        );
        let output = root.join(format!("{}-{:?}", kind, video_workflow));
        assert!(!output.exists());
        let error = generation::start(kind, &settings, &output)
            .err()
            .expect("unsupported typed dimensions must refuse before a job");
        assert!(
            error.contains("dimensions") || error.contains("resolution"),
            "{error}"
        );
        assert!(!output.exists());
    }
    for (width, height) in [(0, 512), (4097, 512), (512, 0), (512, 4097)] {
        assert!(!Settings {
            width,
            height,
            ..Default::default()
        }
        .valid());
    }
    // The authored-schema expansion must not broaden the separate HDRI worker contract.
    let settings = Settings {
        width: 257,
        height: 1080,
        prompt: "A bright studio".into(),
        ..Default::default()
    };
    let package = root.join("nonexistent-package");
    let output = root.join("hdri-refused");
    let error = generation::start_in_package(&package, "hdri_generate", &settings, &output)
        .err()
        .unwrap();
    assert!(error.contains("HDRI dimensions"), "{error}");
    assert!(!output.exists());
    std::fs::remove_dir_all(root).unwrap();
}
