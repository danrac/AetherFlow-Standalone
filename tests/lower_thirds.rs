use aetherflow_headless::{
    capabilities::dispatch::{self, Grant, Invocation, Outcome},
    document::{Document, Key, Time, Track},
    editor,
    production::{self, Binding, MaskBinding, Request, Variation},
    session::{Command, Session},
};
use serde_json::json;
use std::{path::PathBuf, sync::atomic::AtomicBool};
#[path = "support/lower_third_fixture.rs"]
mod lower_third_fixture;
use lower_third_fixture::{bezier_rect, fixture, outline, rect, Directory};
fn add_clipped_text_mask(doc: &mut Document, binding: &mut Binding) {
    let background = &doc.composition().layers[0];
    let mut mask = background.masks.first().cloned().unwrap_or_else(|| {
        serde_json::from_value(json!({"id":"text-reveal","name":"Reveal","shape":bezier_rect(20.,60.),"inverted":false,"enabled":true,"mode":"add","opacity":1.,"feather":0.,"expansion":0.})).unwrap()
    });
    mask.id = Some("text-reveal".into());
    mask.shape = bezier_rect(20., 60.);
    let mut track = background
        .tracks
        .iter()
        .find(|t| t.property == "mask/reveal/path")
        .cloned()
        .unwrap_or_else(|| Track {
            property: "mask/text-reveal/path".into(),
            interpolation: "linear".into(),
            keys: [Time::new(0, 1).unwrap(), Time::new(1, 3).unwrap()]
                .into_iter()
                .map(|time| Key {
                    time,
                    value: json!([]),
                    tangents: None,
                })
                .collect(),
        });
    track.property = "mask/text-reveal/path".into();
    for key in &mut track.keys {
        key.value = aetherflow_headless::mask_animation::path_value(&bezier_rect(
            if key.time.num == 0 { 1. } else { 20. },
            60.,
        ))
        .unwrap();
    }
    for feature in ["mask-identities.v1", "animated-masks.v1", "bezier-paths.v1"] {
        editor::feature(doc, feature);
    }
    doc.composition_mut().layers[1].masks.push(mask);
    doc.composition_mut().layers[1].tracks.push(track);
    binding.masks.push(MaskBinding {
        layer_id: "person".into(),
        mask_id: "text-reveal".into(),
    });
}
fn variants() -> Vec<Variation> {
    vec![
        Variation {
            name: "Jordan Lee".into(),
            title: "Motion Designer".into(),
        },
        Variation {
            name: "Alexandria Catherine Montgomery-Wellington de Silva".into(),
            title: "Production Director".into(),
        },
        Variation {
            name: "Sam Rivera".into(),
            title: "Studio Lead".into(),
        },
    ]
}
#[test]
fn outlined_bounds_are_real_geometry_and_revision_scoped() {
    let dir = Directory::new();
    let (d, b) = fixture(&dir, "fixed", false);
    let bounds = production::text_bounds(&d, &b.composition_id, "person", 6).unwrap();
    assert_eq!(bounds["sourceInkBounds"], json!([0., 0., 120., 20.]));
    assert_eq!(
        bounds["compositionInkBounds"],
        json!([50., 100., 120., 20.])
    );
    assert!(production::text_bounds(&d, &b.composition_id, "person", 12).is_err());
}
#[test]
fn duplicate_remaps_parenting_and_mattes_without_mutating_shared_assets() {
    let dir = Directory::new();
    let (mut d, b) = fixture(&dir, "fixed", false);
    d.composition_mut().layers[2].matte = Some(aetherflow_headless::document::TrackMatte {
        layer: "person".into(),
        mode: "alpha".into(),
    });
    editor::feature(&mut d, "blend-mattes.v1");
    d.extensions.insert(
        aetherflow_headless::parenting::EXT.into(),
        json!({"job":{"parent":"person","offset":[1.,0.,0.,1.,0.,0.]}}),
    );
    editor::feature(&mut d, "layer-parenting.v1");
    let original = d.clone();
    let mut s = Session::new(d).unwrap();
    s.apply(
        0,
        &[Command::DuplicateComposition {
            source: b.composition_id,
            id: "copy".into(),
            name: "Copy".into(),
        }],
    )
    .unwrap();
    assert_eq!(s.document().assets, original.assets);
    assert_eq!(s.document().compositions[0], original.compositions[0]);
    assert_eq!(
        s.document().compositions[1].layers[2]
            .matte
            .as_ref()
            .unwrap()
            .layer,
        "copy.l1"
    );
    assert_eq!(
        aetherflow_headless::parenting::link(s.document(), "copy.l2")
            .unwrap()
            .parent
            .as_deref(),
        Some("copy.l1")
    );
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, original);
}
#[test]
fn five_layout_constructions_preserve_height_typography_tracks_and_source() {
    for kind in ["fixed", "scale", "mask", "path", "expression"] {
        let dir = Directory::new();
        let (mut d, b) = fixture(&dir, kind, false);
        let original = d.clone();
        production::duplicate(&mut d, &b.composition_id, "copy", "Variant").unwrap();
        outline(&mut d, &dir, "new-name", "A different long name", 460., 20.);
        let id = production::mapped_layer(&d, &b.composition_id, "copy", "person").unwrap();
        d.compositions[1]
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .source = Some("new-name".into());
        production::fit(&mut d, &b, "copy").unwrap_or_else(|e| panic!("{kind}: {e:?}"));
        assert_eq!(d.compositions[0], original.compositions[0]);
        assert_eq!(d.compositions[1].layers[0].size[1], 90.);
        assert!(d.compositions[1].layers[0].size[0] > 500.);
        assert_eq!(
            d.compositions[1].layers[0].expressions,
            original.compositions[0].layers[0].expressions
        );
        production::validate_fit(&d, &b, "copy").unwrap();
        d.validate().unwrap();
    }
}
#[test]
fn impossible_layout_and_unknown_owner_metadata_fail_without_live_edits() {
    let dir = Directory::new();
    let (d, b) = fixture(&dir, "fixed", false);
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        0,
        &[Command::DuplicateComposition {
            source: b.composition_id.clone(),
            id: "copy".into(),
            name: "Copy".into(),
        }],
    )
    .unwrap();
    let mut candidate = s.snapshot().document;
    outline(&mut candidate, &dir, "impossible", "Impossible", 1500., 20.);
    candidate.compositions[1].layers[1].source = Some("impossible".into());
    let before = candidate.compositions[0].clone();
    assert!(production::fit(&mut candidate, &b, "copy").is_err());
    assert_eq!(candidate.compositions[0], before);
    let mut unknown = d;
    unknown.extensions.insert(
        "org.example.owner".into(),
        json!({"person":{"arbitraryReference":"job"}}),
    );
    assert!(production::duplicate(&mut unknown, &b.composition_id, "new", "New").is_err());
}
#[test]
fn production_requires_separate_scoped_creation_and_file_permissions() {
    let dir = Directory::new();
    let (d, b) = fixture(&dir, "fixed", false);
    let s = Session::new(d).unwrap();
    let mut g = Grant::read_only(&s, std::slice::from_ref(&b.composition_id)).unwrap();
    let req = Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: 0,
        capability: "production.lowerThird".into(),
        arguments: serde_json::to_value(Request {
            binding: b.clone(),
            variations: variants(),
        })
        .unwrap(),
    };
    assert!(dispatch::invoke(&s, &g, &req, &AtomicBool::new(false)).is_err());
    g.allow_lower_third(&s, &b.composition_id, &dir.0).unwrap();
    assert!(dispatch::invoke(&s, &g, &req, &AtomicBool::new(false)).is_err());
}
fn check_native_frame(image: &aetherflow_headless::gpu_frame::GpuFrame, frame: i64, index: usize) {
    // Explicit independent readback oracle; production rendering stays native GPU.
    let oracle = image.readback_image().unwrap();
    let mut white_max = None;
    let mut blue_max = None;
    for y in 0..oracle.height {
        for x in 0..oracle.width {
            let p = oracle.pixels[(y * oracle.width + x) as usize];
            if p[3] > 0.9 && p[0] > 0.9 && p[1] > 0.9 && p[2] > 0.9 {
                white_max = Some(white_max.map_or(x, |v: u32| v.max(x)));
            }
            if p[3] > 0.9 && p[0] < 0.1 && p[1] < 0.1 && p[2] > 0.9 {
                blue_max = Some(blue_max.map_or(x, |v: u32| v.max(x)));
            }
        }
    }
    if frame >= 6 {
        assert!(white_max.is_some());
        assert!(blue_max.unwrap() > white_max.unwrap());
        if index == 1 {
            assert!(
                white_max.unwrap() > 280,
                "The long actual name must extend beyond the original plate"
            );
        }
    }
}

#[test]
#[ignore = "requires an installed font and native GPU; typography/production render qualification"]
fn actual_three_variations_across_five_templates_commit_once_and_undo() {
    for kind in ["fixed", "scale", "mask", "path", "expression"] {
        let dir = Directory::new();
        let (d, b) = fixture(&dir, kind, true);
        let mut s = Session::new(d).unwrap();
        let before = s.snapshot().document;
        let mut grant = Grant::read_only(&s, std::slice::from_ref(&b.composition_id)).unwrap();
        grant.allow_composition_create(&s).unwrap();
        grant
            .allow_lower_third(&s, &b.composition_id, &dir.0)
            .unwrap();
        let request = Invocation {
            version: 1,
            session_id: s.session_id(),
            expected_revision: 0,
            capability: "production.lowerThird".into(),
            arguments: serde_json::to_value(Request {
                binding: b.clone(),
                variations: variants(),
            })
            .unwrap(),
        };
        let Outcome::Prepared(edit) =
            dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false))
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"))
        else {
            panic!()
        };
        let ids = edit.summary()["compositionIds"].as_array().unwrap().clone();
        assert_eq!(s.snapshot().document, before);
        for (index, id) in ids.iter().enumerate() {
            let report = edit
                .inspect(&s, &grant, id.as_str().unwrap(), &AtomicBool::new(false))
                .unwrap();
            assert_eq!(report["layers"].as_array().unwrap().len(), 3);
            for frame in [0, 3, 6, 11] {
                let image = edit
                    .preview(
                        &s,
                        &grant,
                        id.as_str().unwrap(),
                        frame,
                        1,
                        &AtomicBool::new(false),
                    )
                    .unwrap()
                    .render(&AtomicBool::new(false))
                    .unwrap();
                check_native_frame(&image, frame, index);
                if let Some(path) = std::env::var_os("AFS_LOWER_THIRD_CAPTURE") {
                    let path = PathBuf::from(path);
                    std::fs::create_dir_all(&path).unwrap();
                    let bytes = aetherflow_headless::export::gpu_image_bytes(
                        &image,
                        aetherflow_headless::export::ImageFormat::Png8,
                        None,
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                    std::fs::write(
                        path.join(format!("{kind}-variation-{}-frame-{frame}.png", index + 1)),
                        bytes,
                    )
                    .unwrap();
                }
            }
        }
        dispatch::commit(
            &mut s,
            &grant,
            edit,
            "Three adaptive variations",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(s.history().actions.len(), 1);
        assert_eq!(s.document().compositions.len(), 4);
        assert_eq!(s.document().compositions[0], before.compositions[0]);
        for id in ids {
            let id = id.as_str().unwrap();
            production::validate_fit(s.document(), &b, id).unwrap();
            let l = production::mapped_layer(&before, &b.composition_id, id, "person").unwrap();
            let source = s
                .document()
                .compositions
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .layers
                .iter()
                .find(|x| x.id == l)
                .unwrap()
                .source
                .as_ref()
                .unwrap();
            assert_eq!(
                aetherflow_headless::text::source(s.document(), source)
                    .unwrap()
                    .size,
                24.
            );
        }
        s.undo(s.revision()).unwrap();
        assert_eq!(s.snapshot().document, before);
    }
}

#[test]
#[ignore = "requires installed local Qwen, a real font and native GPU; explicit Phase 5 qualification"]
fn actual_qwen_prepares_three_variations_renders_scratch_and_commits_once() {
    use aetherflow_headless::{
        agents::{self, nodes, qwen::LocalQwen},
        capabilities::live::{Host, Response},
    };
    let dir = Directory::new();
    let kind = std::env::var("AFS_AGENT_TEMPLATE_KIND").unwrap_or_else(|_| "mask".into());
    assert!(
        ["fixed", "scale", "mask", "path", "expression"].contains(&kind.as_str()),
        "Unknown qualification fixture"
    );
    let condition =
        std::env::var("AFS_AGENT_CONTEXT_CONDITION").unwrap_or_else(|_| "baseline".into());
    assert!(
        ["baseline", "curated"].contains(&condition.as_str()),
        "Unknown context condition"
    );
    let (mut d, mut b) = fixture(&dir, &kind, true);
    // A real, deliberately clipped text mask. The source stays unchanged;
    // only copied variations may be corrected after actual vision review.
    add_clipped_text_mask(&mut d, &mut b);
    let mut session = Session::new(d).unwrap();
    let before = session.snapshot().document;
    let package = if condition == "curated" {
        agents::definitions::Package::parse(include_bytes!(
            "../examples/agents/design-context/imports/adaptive-lower-thirds@1.2.0.json"
        ))
        .unwrap()
    } else {
        agents::definitions::lower_third_package()
    };
    package.validate().unwrap();
    let context = nodes::Context {
        composition: b.composition_id.clone(),
        layers: session
            .document()
            .composition()
            .layers
            .iter()
            .map(|l| l.id.clone())
            .collect(),
        references: vec![nodes::Reference {
            composition: Some(b.composition_id.clone()),
            layer: None,
            asset: None,
        }],
        data: json!({}),
    };
    let task=format!("Create exactly three lower-third variations with these names and titles: {}. Inspect the actual template/layers to identify the editable name and title, blue background and reveal mask. Use frame 6 as the fully revealed reference. Use production.lowerThird with its binding object. Preserve font size and graphic height. After preparation inspect ALL THREE returned compositionIds in the SAME latest preview, then finish awaiting human approval. Use production.review for actual local vision and native mask evidence. The source has an unintended clipped name mask; fix only the variations using production.correctMasks when nativeIssues reports clipping. After corrections inspect all three again and review the exact latest scratch. Vision critiques are advisory; human GPU review remains required.",serde_json::to_string(&variants()).unwrap());
    let settings = nodes::Settings {
        package: package.key(),
        prompt: task,
        require_edit: true,
    };
    if let Some(path) = std::env::var_os("AFS_EXPORT_AGENT_FIXTURE") {
        use aetherflow_headless::workflows as wf;
        let root = PathBuf::from(path);
        std::fs::create_dir_all(&root).unwrap();
        let mut fixture = session.snapshot().document;
        for asset in &mut fixture.assets {
            if let Some(path) = &asset.path {
                let target = root.join(format!("{}.svg", asset.id));
                std::fs::copy(path, &target).unwrap();
                asset.path = Some(target.to_string_lossy().into_owned());
            }
        }
        let mut workflow = wf::new_workflow("vision-production", "Lower-third Vision Production");
        let mut reference = wf::new_node(&workflow, "resource_ref");
        wf::bind(&fixture, &mut reference, &b.composition_id).unwrap();
        reference.position = [30., 70.];
        workflow.nodes.push(reference);
        let mut agent = wf::new_node(&workflow, "agent");
        agent.agent = Some(settings.clone());
        agent.position = [370., 70.];
        workflow.nodes.push(agent);
        wf::connect(
            &mut workflow,
            "node-2",
            0,
            Some(wf::Link {
                node: "node-1".into(),
                port: "CompositionRef".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut fixture,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        fixture.validate().unwrap();
        std::fs::write(
            root.join("vision-lower-third.json"),
            serde_json::to_vec_pretty(&fixture).unwrap(),
        )
        .unwrap();
    }
    let prompt = nodes::prompt(&package, &settings, &context).unwrap();
    let grant = package
        .grant(&session, &b.composition_id, &context.layers, Some(&dir.0))
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE").expect("set existing local AI store"),
    );
    let model = LocalQwen::new(root, store, std::env::temp_dir().canonicalize().unwrap());
    let mut run = agents::Run::start(
        model,
        client.clone(),
        &session,
        b.composition_id.clone(),
        prompt,
        package.limits(),
    )
    .unwrap();
    run.require_prepared_edit();
    let start = std::time::Instant::now();
    let mut logged_events = 0;
    let mut early_approval_refused = false;
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        if logged_events != run.events().len() {
            logged_events = run.events().len();
            if let Some(path) = std::env::var_os("AFS_AGENT_RECEIPT") {
                std::fs::write(path, serde_json::to_vec_pretty(&json!({"templateKind":kind,"condition":condition,"packageVersion":package.manifest.version,"status":run.status(),"message":run.message(),"events":run.events(),"elapsedSeconds":start.elapsed().as_secs_f64(),"liveUnchangedBeforeApproval":session.snapshot().document==before,"historyBeforeApproval":session.history().actions.len()})).unwrap()).unwrap();
            }
        }
        if !early_approval_refused {
            if let Some(preview) = run
                .events()
                .iter()
                .find_map(|e| e.value["prepared"]["previewId"].as_u64())
            {
                assert_eq!(
                    host.approve(&mut session, run.client_id(), preview, "Premature approval")
                        .unwrap_err()
                        .code,
                    "VISUAL_REVIEW_REQUIRED"
                );
                assert!(host.pending_is_current(&session, run.client_id(), preview));
                early_approval_refused = true;
            }
        }
        assert!(start.elapsed().as_secs() < 1210);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if let Some(path) = std::env::var_os("AFS_AGENT_RECEIPT") {
        std::fs::write(path,serde_json::to_vec_pretty(&json!({"templateKind":kind,"condition":condition,"packageVersion":package.manifest.version,"status":run.status(),"message":run.message(),"events":run.events(),"liveUnchangedBeforeApproval":session.snapshot().document==before,"historyBeforeApproval":session.history().actions.len()})).unwrap()).unwrap();
    }
    assert!(early_approval_refused);
    assert_eq!(session.snapshot().document, before);
    assert_eq!(
        *run.status(),
        agents::Status::AwaitingApproval,
        "{}",
        run.message()
    );
    assert!(
        run.events()
            .iter()
            .filter(|e| e.kind == "visionResult")
            .count()
            >= 2,
        "Correction must be reviewed again"
    );
    assert!(run
        .events()
        .iter()
        .any(|e| e.kind == "toolCall" && e.value["capability"] == "production.correctMasks"));
    let (preview, _) = run.proposal().unwrap();
    let ids = run.prepared_compositions().to_vec();
    assert_eq!(ids.len(), 3);
    for id in &ids {
        assert!(run.events().iter().any(|e| e.kind == "observation"
            && e.value["result"]["compositionId"] == *id
            && e.value["result"]["previewId"].as_u64() == Some(preview)));
    }
    let capture = std::env::var_os("AFS_LOWER_THIRD_CAPTURE").map(PathBuf::from);
    if let Some(dir) = &capture {
        std::fs::create_dir_all(dir).unwrap();
    }
    for (index, id) in ids.iter().enumerate() {
        for frame in [0, 3, 6, 11] {
            let reply = client.preview(preview, id.clone(), frame, 1).unwrap();
            host.poll(&session);
            let Response::Preview(request) = reply.recv().unwrap().unwrap() else {
                panic!()
            };
            let image = request.render(&AtomicBool::new(false)).unwrap();
            check_native_frame(&image, frame, index);
            if let Some(dir) = &capture {
                let bytes = aetherflow_headless::export::gpu_image_bytes(
                    &image,
                    aetherflow_headless::export::ImageFormat::Png8,
                    None,
                    &AtomicBool::new(false),
                )
                .unwrap();
                std::fs::write(
                    dir.join(format!("variation-{}-frame-{frame}.png", index + 1)),
                    bytes,
                )
                .unwrap();
            }
        }
    }
    host.approve(
        &mut session,
        run.client_id(),
        preview,
        "Three adaptive lower-thirds",
    )
    .unwrap();
    assert_eq!(session.history().actions.len(), 1);
    assert_eq!(session.document().compositions[0], before.compositions[0]);
    let output = nodes::completed(&session, &context, run.events(), run.message().into());
    for (index, id) in ids.iter().enumerate() {
        let c = session
            .document()
            .compositions
            .iter()
            .find(|c| &c.id == id)
            .unwrap();
        for (original, expected) in [
            ("person", variants()[index].name.clone()),
            ("job", variants()[index].title.clone()),
        ] {
            let mapped =
                production::mapped_layer(&before, &b.composition_id, id, original).unwrap();
            let l = c.layers.iter().find(|l| l.id == mapped).unwrap();
            assert_eq!(
                aetherflow_headless::text::source(session.document(), l.source.as_ref().unwrap())
                    .unwrap()
                    .content,
                expected
            );
        }
        assert!(output
            .references
            .iter()
            .any(|r| r.composition.as_ref() == Some(id)));
        production::validate_fit(session.document(), &b, id).unwrap();
        assert!(production::mask_clipping(session.document(), &b, id)
            .unwrap()
            .is_empty());
        // Independent expected visibility oracle: at the hold frame the repaired
        // text mask must be pixel-identical to the same native scene without it.
        let mut visible = session.snapshot().document;
        visible.active_composition = Some(id.clone());
        let time = Time {
            num: b.frame,
            den: 12,
        };
        let actual =
            aetherflow_headless::render::at_time_gpu_preview_cancelable(&visible, time, 1, &|| {
                false
            })
            .unwrap()
            .readback_image()
            .unwrap();
        let name = production::mapped_layer(&before, &b.composition_id, id, "person").unwrap();
        let owner = visible
            .compositions
            .iter_mut()
            .find(|c| &c.id == id)
            .unwrap()
            .layers
            .iter_mut()
            .find(|l| l.id == name)
            .unwrap();
        owner
            .masks
            .retain(|m| m.id.as_deref() != Some("text-reveal"));
        owner.tracks.retain(|t| {
            aetherflow_headless::mask_animation::address(&t.property)
                .is_none_or(|(id, _)| id != "text-reveal")
        });
        let expected =
            aetherflow_headless::render::at_time_gpu_preview_cancelable(&visible, time, 1, &|| {
                false
            })
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!(actual.pixels.len(), expected.pixels.len());
        assert!(
            actual
                .pixels
                .iter()
                .zip(&expected.pixels)
                .all(|(a, b)| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.000001)),
            "Repaired text mask still clips native GPU pixels"
        );
    }
    for _ in 0..100 {
        assert!(output.current(&session));
    }
    assert_eq!(session.history().actions.len(), 1);
    let committed = session.snapshot().document;
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    assert!(!output.current(&session));
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, committed);
    assert!(!output.current(&session));
    let reopened = Session::new(Document::parse(&committed.serialize().unwrap()).unwrap()).unwrap();
    assert_eq!(reopened.snapshot().document, committed);
    assert!(!output.current(&reopened));
    assert!(reopened.history().actions.is_empty());
    if let Some(path) = std::env::var_os("AFS_AGENT_RECEIPT") {
        let mut receipt: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        receipt["nativeAssertionsComplete"] = json!(true);
        receipt["singleCommitUndoRedoReopenNoReplay"] = json!(true);
        receipt["checkedNativeFrames"] = json!(12);
        std::fs::write(path, serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
    }
}

#[test]
fn required_right_margin_cannot_be_silently_clipped_at_canvas_edge() {
    let dir = Directory::new();
    let (mut doc, b) = fixture(&dir, "fixed", false);
    production::duplicate(&mut doc, &b.composition_id, "copy", "Copy").unwrap();
    outline(&mut doc, &dir, "edge-name", "Long edge name", 1180., 20.);
    doc.compositions[1].layers[1].source = Some("edge-name".into());
    assert!(production::fit(&mut doc, &b, "copy")
        .unwrap_err()
        .message
        .contains("margins"));
}

#[test]
fn background_padding_must_not_overlap_unrelated_artwork() {
    let dir = Directory::new();
    let (mut doc, b) = fixture(&dir, "fixed", false);
    let mut logo = doc.composition().layers[0].clone();
    logo.id = "brand".into();
    logo.position = [800., 105.];
    logo.size = [20., 20.];
    logo.shape = Some(rect(20., 20.));
    doc.composition_mut().layer_order.push(logo.id.clone());
    doc.composition_mut().layers.push(logo);
    production::duplicate(&mut doc, &b.composition_id, "copy", "Copy").unwrap();
    outline(&mut doc, &dir, "long-name", "Long name", 740., 20.);
    doc.compositions[1].layers[1].source = Some("long-name".into());
    assert!(production::fit(&mut doc, &b, "copy")
        .unwrap_err()
        .message
        .contains("unrelated artwork"));
}

#[test]
fn mask_owner_conflict_reports_actual_scoped_bindings_without_edits() {
    let dir = Directory::new();
    let (doc, mut binding) = fixture(&dir, "mask", false);
    let before = doc.clone();
    binding.masks = vec![MaskBinding {
        layer_id: "person".into(),
        mask_id: "reveal".into(),
    }];
    let error = production::prepare(
        &doc,
        &Request {
            binding,
            variations: variants(),
        },
        &dir.0,
    )
    .unwrap_err();
    assert_eq!(error.code, "DESIGN_CONFLICT");
    assert!(error.message.contains("\"layerId\":\"plate\""));
    assert!(error.message.contains("\"maskId\":\"reveal\""));
    assert_eq!(doc, before);
}

#[test]
fn discovery_exposes_only_live_scoped_text_background_and_mask_ids() {
    let dir = Directory::new();
    let (doc, binding) = fixture(&dir, "mask", false);
    let s = Session::new(doc).unwrap();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&binding.composition_id)).unwrap();
    grant.allow_composition_create(&s).unwrap();
    grant
        .allow_lower_third(&s, &binding.composition_id, &dir.0)
        .unwrap();
    let discovery = dispatch::discover(&s, &grant).unwrap();
    let tool = discovery["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "production.lowerThird")
        .unwrap();
    let fields = &tool["parameters"]["properties"]["binding"]["oneOf"][0]["properties"];
    assert_eq!(fields["compositionId"]["const"], binding.composition_id);
    assert_eq!(fields["nameLayerId"]["enum"], json!(["person", "job"]));
    assert_eq!(fields["backgroundLayerId"]["enum"], json!(["plate"]));
    assert_eq!(fields["masks"]["minItems"], 1);
    assert_eq!(
        fields["masks"]["const"],
        json!([{"layerId":"plate","maskId":"reveal"}])
    );
    assert_eq!(
        fields["masks"]["items"]["oneOf"][0]["properties"]["layerId"]["const"],
        "plate"
    );
    assert_eq!(
        fields["masks"]["items"]["oneOf"][0]["properties"]["maskId"]["const"],
        "reveal"
    );
    assert_eq!(tool["resourceScope"]["sessionId"], s.session_id());
    let mut duplicate = binding.clone();
    duplicate.masks.push(duplicate.masks[0].clone());
    assert!(production::prepare(
        s.document(),
        &Request {
            binding: duplicate,
            variations: variants()
        },
        &dir.0
    )
    .unwrap_err()
    .message
    .contains("exactly once"));
    s.snapshot();
}

#[test]
fn native_text_mask_correction_preserves_typography_and_refuses_replay() {
    for kind in ["fixed", "scale", "mask", "path", "expression"] {
        let dir = Directory::new();
        let (mut d, mut b) = fixture(&dir, kind, false);
        add_clipped_text_mask(&mut d, &mut b);
        production::duplicate(&mut d, &b.composition_id, "copy", "Copy").unwrap();
        production::fit(&mut d, &b, "copy").unwrap();
        let mut session = Session::new(d).unwrap();
        let before = session.snapshot().document;
        assert_eq!(
            production::mask_clipping(session.document(), &b, "copy")
                .unwrap()
                .len(),
            1
        );
        let command = Command::RepairLowerThirdMasks {
            binding: b.clone(),
            composition: "copy".into(),
        };
        session
            .apply_named(
                session.revision(),
                std::slice::from_ref(&command),
                "Correct clipped mask",
            )
            .unwrap();
        assert!(production::mask_clipping(session.document(), &b, "copy")
            .unwrap()
            .is_empty());
        assert_eq!(session.document().compositions[0], before.compositions[0]);
        assert!(session.apply(session.revision(), &[command]).is_err());
        assert_eq!(session.history().actions.len(), 1);
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, before);
    }
}

#[path = "support/long_name_fixture.rs"]
mod long_name_fixture;
#[test]
fn production_batch_cardinality_is_bounded_and_legacy_three_still_valid() {
    let dir = Directory::new();
    let (_, binding) = fixture(&dir, "fixed", false);
    for count in [0, 1, 2, 3, 4] {
        let request = Request {
            binding: binding.clone(),
            variations: vec![variants()[0].clone(); count],
        };
        assert_eq!(
            production::variation_count(&request).is_ok(),
            (1..=3).contains(&count)
        );
    }
}
#[test]
#[ignore = "Real font/GPU independent long-name revision qualification; no model"]
fn native_single_long_name_revision_timed_previews_apply_undo() {
    use aetherflow_headless::capabilities::live::{Host, Response};
    let dir = Directory::new();
    let (doc, b) = long_name_fixture::make(&dir);
    let mut session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let mut host = Host::default();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&b.composition_id)).unwrap();
    grant.allow_composition_create(&session).unwrap();
    grant
        .allow_lower_third(&session, &b.composition_id, &dir.0)
        .unwrap();
    let client = host.connect(&session, grant).unwrap();
    let invocation = Invocation {
        version: 1,
        session_id: session.session_id(),
        expected_revision: session.revision(),
        capability: "production.lowerThird".into(),
        arguments: serde_json::to_value(Request {
            binding: b.clone(),
            variations: vec![Variation {
                name: long_name_fixture::NAME.into(),
                title: "Designer".into(),
            }],
        })
        .unwrap(),
    };
    let reply = client.invoke(invocation).unwrap();
    host.poll(&session);
    let Response::Prepared(summary) = reply.recv().unwrap().unwrap() else {
        panic!()
    };
    let preview = summary["previewId"].as_u64().unwrap();
    let target = summary["compositionIds"][0].as_str().unwrap().to_owned();
    assert_eq!(summary["compositionIds"].as_array().unwrap().len(), 1);
    let capture = std::env::var_os("AFS_LONG_NAME_RECEIPTS").map(PathBuf::from);
    if let Some(root) = &capture {
        std::fs::create_dir_all(root).unwrap();
        // Keep an inspectable disposable source project after temporary outline
        // cleanup; never repoint or copy assets in the live session.
        let assets = root.join("fixture-assets");
        std::fs::create_dir_all(&assets).unwrap();
        let mut fixture = before.clone();
        for item in &mut fixture.assets {
            if let Some(source) = item.path.as_ref().map(PathBuf::from) {
                if source.is_file() {
                    let target = assets.join(source.file_name().unwrap());
                    std::fs::copy(&source, &target).unwrap();
                    item.path = Some(target.to_string_lossy().into());
                }
            }
        }
        fixture.validate().unwrap();
        std::fs::write(
            root.join("two-options-disposable.afp"),
            fixture.serialize().unwrap(),
        )
        .unwrap();
        std::fs::write(
            root.join("prepared.json"),
            serde_json::to_vec_pretty(&summary).unwrap(),
        )
        .unwrap();
    }
    for frame in long_name_fixture::FRAMES {
        let r = client.preview(preview, target.clone(), frame, 1).unwrap();
        host.poll(&session);
        let Response::Preview(request) = r.recv().unwrap().unwrap() else {
            panic!()
        };
        let image = request.render(&AtomicBool::new(false)).unwrap();
        let (white, blue) = long_name_fixture::pixel_bounds(&image);
        if (12..72).contains(&frame) {
            let w = white.expect("Hold must show real text");
            let b = blue.unwrap();
            assert!(
                w[0] > b[0] && w[2] < b[2] && w[1] > b[1] && w[3] < b[3],
                "No text may clip the fitted backing at frame {frame}"
            );
        } else {
            assert!(
                white.is_none(),
                "Text visibility must preserve authored entrance/exit timing"
            );
        }
        if frame == 0 || frame >= 84 {
            assert!(blue.is_none(), "Entrance/exit endpoint must be empty");
        }
        if let Some(root) = &capture {
            std::fs::write(
                root.join(format!("b-frame-{frame:03}.png")),
                aetherflow_headless::export::gpu_image_bytes(
                    &image,
                    aetherflow_headless::export::ImageFormat::Png8,
                    None,
                    &AtomicBool::new(false),
                )
                .unwrap(),
            )
            .unwrap();
        }
        assert_eq!(session.snapshot().document, before);
    }
    host.approve(
        &mut session,
        client.id(),
        preview,
        "Only B: long guest name",
    )
    .unwrap();
    let result = long_name_fixture::verify(&before, &session.snapshot().document, &b, &target);
    assert_eq!(session.history().actions.len(), 1);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    if let Some(root) = capture {
        std::fs::write(
            root.join("native-acceptance.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "Real font outline qualification of impossible canvas fit; no inference"]
fn native_impossible_long_name_refuses_without_live_edits() {
    let dir = Directory::new();
    let (doc, b) = long_name_fixture::make(&dir);
    let session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&b.composition_id)).unwrap();
    grant.allow_composition_create(&session).unwrap();
    grant
        .allow_lower_third(&session, &b.composition_id, &dir.0)
        .unwrap();
    let mut host = aetherflow_headless::capabilities::live::Host::default();
    let client = host.connect(&session, grant).unwrap();
    let reply = client
        .invoke(Invocation {
            version: 1,
            session_id: session.session_id(),
            expected_revision: session.revision(),
            capability: "production.lowerThird".into(),
            arguments: serde_json::to_value(Request {
                binding: b,
                variations: vec![Variation {
                    name: "W".repeat(70),
                    title: "Designer".into(),
                }],
            })
            .unwrap(),
        })
        .unwrap();
    host.poll(&session);
    let Err(error) = reply.recv().unwrap() else {
        panic!("Impossible fit must be refused");
    };
    assert_eq!(error.code, "DESIGN_CONFLICT");
    assert_eq!(session.snapshot().document, before);
    assert!(session.history().actions.is_empty());
}
