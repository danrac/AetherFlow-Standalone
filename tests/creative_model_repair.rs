//! Actual model qualification on a recorded failed composition, not a design template.
//! Test-only CPU pixel comparisons are independent oracles over native GPU readbacks.
use aetherflow_headless::{
    agents::{qwen::LocalQwen, Limits, Run, Status},
    capabilities::{
        dispatch::{self, Grant, Invocation, Outcome, PreparedInvocation},
        live::{Host, Response},
    },
    editor,
    session::Session,
    storage,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
#[path = "support/model_trace.rs"]
mod model_trace;
use model_trace::TracedLocalModel;
#[path = "support/native_roundtrip.rs"]
mod native_roundtrip;
fn invocation(session: &Session, capability: &str, arguments: Value) -> Invocation {
    Invocation {
        version: 1,
        session_id: session.session_id(),
        expected_revision: session.revision(),
        capability: capability.into(),
        arguments,
    }
}
fn write_json(path: &Path, value: &impl serde::Serialize) {
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}
fn save(session: &Session, path: &Path) {
    assert!(!path.exists());
    storage::SaveTarget::new(path.to_owned())
        .unwrap()
        .save(
            &storage::portable(session.document(), path),
            storage::Fault::None,
        )
        .unwrap();
}
fn recorded_input(receipt: &Value, output: &Path) -> Session {
    let mut session = Session::new(editor::blank()).unwrap();
    let comp = session.document().composition().id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(
                output,
                aetherflow_headless::creative::system_fonts(),
            )
            .unwrap(),
            false,
        )
        .unwrap();
    let mut selected = None;
    let mut pending: Option<PreparedInvocation> = None;
    let mut applied = vec![];
    let mut reached_review = false;
    for event in receipt["events"].as_array().unwrap() {
        if event["kind"] == "visionStarted" {
            reached_review = true;
            break;
        }
        if event["kind"] == "modelResult" {
            selected = Some(event["value"]["action"].clone());
        }
        if event["kind"] != "observation" || !event["value"]["prepared"].is_object() {
            continue;
        }
        let Some(action) = selected.take() else {
            continue;
        };
        if action["kind"] != "call" || action["capability"] != "creative.edit" {
            continue;
        }
        let args = action["arguments"].clone();
        assert_eq!(args["compositionId"], comp);
        let request = invocation(&session, "creative.edit", args.clone());
        let result = match &pending {
            Some(previous) => dispatch::extend(
                &session,
                &grant,
                previous,
                &request,
                &AtomicBool::new(false),
            ),
            None => dispatch::invoke(&session, &grant, &request, &AtomicBool::new(false)),
        }
        .unwrap();
        let Outcome::Prepared(next) = result else {
            panic!("Recorded successful input edit must prepare native state");
        };
        pending = Some(next);
        applied.push(args);
    }
    assert!(
        reached_review && !applied.is_empty(),
        "Use actual successful native edits before the first recorded review"
    );
    dispatch::commit(
        &mut session,
        &grant,
        pending.unwrap(),
        "Recorded failed-model input fixture",
        &AtomicBool::new(false),
    )
    .unwrap();
    write_json(
        &output.join("fixture-origin.json"),
        &json!({"source":"Actual prior model receipt; successful native edits before first vision review only","appliedNativeArguments":applied,"scriptedRepair":false}),
    );
    session
}
fn gpu_image(session: &Session, comp: &str, frame: i64) -> aetherflow_headless::render::Image {
    let grant = Grant::read_only(session, &[comp.into()]).unwrap();
    dispatch::preview_current(session, &grant, comp, frame, 1, &AtomicBool::new(false))
        .unwrap()
        .render(&AtomicBool::new(false))
        .unwrap()
        .readback_image()
        .unwrap()
}
fn visibility_oracle(
    session: &Session,
    comp: &str,
    text: &str,
    graphic: &str,
    frame: i64,
) -> Value {
    let full = gpu_image(session, comp, frame);
    let mut no_text = session.snapshot().document;
    let c = no_text
        .compositions
        .iter_mut()
        .find(|c| c.id == comp)
        .unwrap();
    c.layers.iter_mut().find(|l| l.id == text).unwrap().visible = false;
    let no_text = gpu_image(&Session::new(no_text).unwrap(), comp, frame);
    let mut only_text = session.snapshot().document;
    let c = only_text
        .compositions
        .iter_mut()
        .find(|c| c.id == comp)
        .unwrap();
    for l in &mut c.layers {
        if l.id != text {
            l.visible = false;
        }
    }
    let only_text = gpu_image(&Session::new(only_text).unwrap(), comp, frame);
    let mut no_graphic = session.snapshot().document;
    no_graphic
        .compositions
        .iter_mut()
        .find(|c| c.id == comp)
        .unwrap()
        .layers
        .iter_mut()
        .find(|l| l.id == graphic)
        .unwrap()
        .visible = false;
    let no_graphic = gpu_image(&Session::new(no_graphic).unwrap(), comp, frame);
    let mut ink = 0usize;
    let mut visible = 0usize;
    let mut graphic_pixels = 0usize;
    for (((p, n), t), g) in full
        .pixels
        .iter()
        .zip(&no_text.pixels)
        .zip(&only_text.pixels)
        .zip(&no_graphic.pixels)
    {
        let text_delta = (0..3).map(|i| (p[i] - n[i]).abs()).fold(0f32, f32::max);
        if t[3] > 0.5 {
            ink += 1;
            if text_delta > 0.08 {
                visible += 1;
            }
        }
        if (0..3).any(|i| (p[i] - g[i]).abs() > 0.03) {
            graphic_pixels += 1;
        }
    }
    json!({"frame":frame,"textInkPixels":ink,"substantialTextContributionPixels":visible,"textContributionFraction":if ink>0 {visible as f64/ink as f64}else{0.},"graphicContributionPixels":graphic_pixels,"scope":"Independent test-only contribution oracle over actual native GPU renders, not OCR or aesthetic certification"})
}
fn export_frames(session: &Session, comp: &str, output: &Path) {
    std::fs::create_dir(output).unwrap();
    let grant = Grant::read_only(session, &[comp.into()]).unwrap();
    for frame in [0, 48, 95] {
        let image =
            dispatch::preview_current(session, &grant, comp, frame, 1, &AtomicBool::new(false))
                .unwrap()
                .render(&AtomicBool::new(false))
                .unwrap();
        let bytes = aetherflow_headless::export::gpu_image_bytes(
            &image,
            aetherflow_headless::export::ImageFormat::Png8,
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        std::fs::write(output.join(format!("frame-{frame:03}.png")), bytes).unwrap();
    }
}
#[test]
#[ignore = "requires installed candidate model, explicit source receipt/output directory and native Metal; actual unscripted repair qualification"]
fn candidate_model_repairs_recorded_occlusion_without_a_prescribed_edit() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE").expect("Select existing model library"),
    );
    let output = PathBuf::from(
        std::env::var_os("AFS_CREATIVE_AGENT_OUTPUT").expect("Select new output directory"),
    );
    assert!(!output.exists());
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    let receipt_path = PathBuf::from(
        std::env::var_os("AFS_REPAIR_SOURCE_RECEIPT").expect("Select actual failed input receipt"),
    );
    let receipt: Value = serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
    let mut session = recorded_input(&receipt, &output);
    let original = session.snapshot().document;
    let comp = session.document().composition().id.clone();
    let title = session
        .document()
        .composition()
        .layers
        .iter()
        .find(|l| {
            l.source
                .as_ref()
                .and_then(|id| aetherflow_headless::text::source(session.document(), id))
                .is_some_and(|t| t.content == "ORBIT")
        })
        .unwrap()
        .id
        .clone();
    let graphic = session
        .document()
        .composition()
        .layers
        .iter()
        .find(|l| l.id != title && !l.tracks.is_empty())
        .unwrap()
        .id
        .clone();
    let before = visibility_oracle(&session, &comp, &title, &graphic, 48);
    write_json(&output.join("before-oracle.json"), &before);
    assert!(
        before["textContributionFraction"].as_f64().unwrap() < 0.01,
        "Input must independently establish occlusion"
    );
    export_frames(&session, &comp, &output.join("before-frames"));
    save(&session, &output.join("input-from-failed-model.afp"));
    let mut package = aetherflow_headless::agents::definitions::Package::parse(include_bytes!(
        "../examples/agents/creative-designer.json"
    ))
    .unwrap();
    package.manifest.model =
        std::env::var("AFS_CREATIVE_AGENT_MODEL").unwrap_or_else(|_| "mistral-small3.2:24b".into());
    package.manifest.permissions.create_compositions = false;
    package.manifest.permissions.composition_settings = false;
    for tool in &mut package.manifest.tools {
        if tool == "design.review" {
            *tool = "design.reviewRepresentative".into();
        }
    }
    package.manifest.tools.retain(|id| {
        !matches!(
            id.as_str(),
            "composition.create" | "composition.duplicate" | "composition.update"
        )
    });
    package.validate().unwrap();
    let mut grant = package.grant(&session, &comp, &[], Some(&output)).unwrap();
    for layer in &session.document().composition().layers {
        grant
            .protect(
                &session,
                dispatch::preservation::Target {
                    composition_id: comp.clone(),
                    layer_id: layer.id.clone(),
                    property: dispatch::preservation::Property::Tracks,
                },
            )
            .unwrap();
    }
    grant
        .protect(
            &session,
            dispatch::preservation::Target {
                composition_id: comp.clone(),
                layer_id: title.clone(),
                property: dispatch::preservation::Property::SourceText,
            },
        )
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let checkpoint=client.invoke(invocation(&session,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"property","layer":session.document().composition().layers[0].id,"property":"opacity","value":session.document().composition().layers[0].opacity}}))).unwrap();
    host.poll(&session);
    let Response::Prepared(checkpoint) = checkpoint.recv().unwrap().unwrap() else {
        panic!("Expected unchanged native checkpoint");
    };
    assert_eq!(checkpoint["noChange"], true);
    let model = LocalQwen::new(root, store, output.clone())
        .with_model(&package.manifest.model)
        .unwrap()
        .with_native_tools(std::env::var("AFS_CREATIVE_TOOL_TRANSPORT").as_deref() == Ok("native"))
        .unwrap();
    let model = TracedLocalModel {
        inner: model,
        output: output.clone(),
        turn: 0,
        archived_review: false,
    };
    let brief="Inspect this existing native composition and repair the title occlusion so the complete word ORBIT remains clearly readable in the opening, middle and closing frames. Keep the existing graphic visible after its intended entrance. Preserve the exact source wording, all existing layers and their existing animation tracks, composition settings and native editability. Do not add new content. Inspect actual rendered frames before choosing any repair. Choose the native edit independently; no particular layout, coordinates, styling or repair operation is prescribed. Review the changed frames again, run native diagnostics and leave an honest editable proposal for human approval.";
    let limits = Limits {
        steps: 24,
        recoveries: 2,
        duration: Duration::from_secs(900),
        context_bytes: 16384,
    };
    let mut run = Run::start(
        model,
        client,
        &session,
        comp.clone(),
        brief.into(),
        limits.clone(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(limits).unwrap();
    run.adopt_host_preview(&host, &session).unwrap();
    run.require_prepared_edit();
    run.require_representative_review();
    let start = Instant::now();
    let mut count = 0;
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        if run.events().len() != count {
            count = run.events().len();
            write_json(
                &output.join("progress.json"),
                &json!({"status":run.status(),"message":run.message(),"events":run.events(),"wallSeconds":start.elapsed().as_secs_f64()}),
            );
            if let Some(event) = run.events().last() {
                eprintln!(
                    "repair-agent {:.1}s {}",
                    start.elapsed().as_secs_f64(),
                    event.kind
                );
            }
        }
        assert!(start.elapsed() < Duration::from_secs(910));
        std::thread::sleep(Duration::from_millis(5));
    }
    write_json(
        &output.join("local-agent-receipt.json"),
        &json!({"brief":brief,"status":run.status(),"message":run.message(),"events":run.events(),"model":package.manifest.model,"sourceReceipt":receipt_path,"scriptedRepair":false}),
    );
    assert_eq!(
        session.document(),
        &original,
        "Model may only modify private scratch until test-host approval"
    );
    assert_eq!(*run.status(), Status::AwaitingApproval, "{}", run.message());
    let direct_images = run.events().iter().any(|event| {
        event.kind == "modelResult"
            && event.value["receipt"]["nativeImageInputCount"]
                .as_u64()
                .is_some_and(|n| n >= 2)
    });
    let reviewed_previews: BTreeSet<_> = run
        .events()
        .iter()
        .filter(|event| event.kind == "visionResult")
        .filter(|event| {
            event.value["receipt"]["calls"]
                .as_array()
                .is_some_and(|calls| !calls.is_empty())
        })
        .filter_map(|event| event.value["report"]["frameEvidence"][0]["previewId"].as_u64())
        .collect();
    assert!(
        reviewed_previews.len() >= 2,
        "Actual enrolled local vision must inspect both the original and changed native previews"
    );
    assert!(direct_images || package.manifest.model=="qwen3-coder:30b","Vision-capable planners must receive actual PNGs; the text-only30B uses the explicitly enrolled local vision role");
    let preview = run.proposal().unwrap().0;
    host.approve(
        &mut session,
        run.client_id(),
        preview,
        "Isolated model repair evaluation",
    )
    .unwrap();
    verify_repair(
        session,
        original,
        (comp, title, graphic),
        output,
        direct_images,
    );
}
fn verify_repair(
    mut session: Session,
    original: aetherflow_headless::document::Document,
    ids: (String, String, String),
    output: PathBuf,
    direct_planner_images: bool,
) {
    let (comp, title, graphic) = ids;
    session.document().validate().unwrap();
    let actual: BTreeSet<_> = session
        .document()
        .composition()
        .layers
        .iter()
        .map(|l| l.id.clone())
        .collect();
    let expected: BTreeSet<_> = original
        .composition()
        .layers
        .iter()
        .map(|l| l.id.clone())
        .collect();
    assert_eq!(actual, expected);
    for layer in &original.composition().layers {
        assert_eq!(
            session
                .document()
                .composition()
                .layers
                .iter()
                .find(|l| l.id == layer.id)
                .unwrap()
                .tracks,
            layer.tracks
        );
    }
    let word = session
        .document()
        .composition()
        .layers
        .iter()
        .find(|l| l.id == title)
        .unwrap()
        .source
        .as_ref()
        .and_then(|id| aetherflow_headless::text::source(session.document(), id))
        .unwrap();
    assert_eq!(word.content, "ORBIT");
    export_frames(&session, &comp, &output.join("after-frames"));
    save(&session, &output.join("candidate-repair.afp"));
    assert_eq!(
        storage::open(&output.join("candidate-repair.afp")).unwrap(),
        native_roundtrip::canonical_track_times(session.document())
    );
    let metrics: Vec<_> = [0, 48, 95]
        .into_iter()
        .map(|frame| visibility_oracle(&session, &comp, &title, &graphic, frame))
        .collect();
    write_json(&output.join("after-oracle.json"), &metrics);
    for metric in &metrics {
        assert!(metric["textInkPixels"].as_u64().unwrap() >= 80);
        assert!(
            metric["textContributionFraction"].as_f64().unwrap() >= 0.95,
            "Title still substantially occluded: {metric}"
        );
        if metric["frame"] != 0 {
            assert!(metric["graphicContributionPixels"].as_u64().unwrap() >= 200);
        }
    }
    let read = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    let Outcome::Inspected(diag) = dispatch::invoke(
        &session,
        &read,
        &invocation(
            &session,
            "design.diagnostics",
            json!({"compositionId":comp,"frames":[0,48,95]}),
        ),
        &AtomicBool::new(false),
    )
    .unwrap() else {
        panic!("Expected diagnostics");
    };
    assert_eq!(diag["boundsFormat"], "xyxy");
    let title_measurements: Vec<_> = diag["measurements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["layerId"] == title)
        .collect();
    assert_eq!(
        title_measurements.len(),
        3,
        "All sampled title bounds must actually be measured"
    );
    for row in title_measurements {
        let b = row["bounds"].as_array().unwrap();
        assert!(
            b[0].as_f64().unwrap() >= 0.
                && b[1].as_f64().unwrap() >= 0.
                && b[2].as_f64().unwrap() <= session.document().composition().width as f64
                && b[3].as_f64().unwrap() <= session.document().composition().height as f64
        );
    }
    let completed = session.snapshot().document;
    session.undo(session.revision()).unwrap();
    assert_eq!(session.document(), &original);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.document(), &completed);
    write_json(
        &output.join("native-validation.json"),
        &json!({"status":"pass","scope":"Focused repair of a recorded failed input; original general creative benchmark not established","sampledOnly":true,"actualNativeImageInput":direct_planner_images,"wordPreserved":"ORBIT","existingLayersAndTracksPreserved":true,"substantialVisibleTextAtAllSamples":true,"graphicRemainsVisible":true,"nativeEditable":true,"atomicUndoRedo":true,"humanAestheticApproval":"unverified","independentVisualReviewStillRequired":true}),
    );
}
#[test]
#[ignore = "requires an actual archived model proposal, source receipt and native Metal; no scripted repair"]
fn native_verifies_actual_model_selected_repair_proposal() {
    let output =
        PathBuf::from(std::env::var_os("AFS_CREATIVE_AGENT_OUTPUT").expect("New isolated output"));
    assert!(!output.exists());
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    let receipt: Value = serde_json::from_slice(
        &std::fs::read(
            std::env::var_os("AFS_REPAIR_SOURCE_RECEIPT").expect("Actual failed-input receipt"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut session = recorded_input(&receipt, &output);
    let original = session.snapshot().document;
    let comp = session.document().composition().id.clone();
    let title = session
        .document()
        .composition()
        .layers
        .iter()
        .find(|l| {
            l.source
                .as_ref()
                .and_then(|id| aetherflow_headless::text::source(session.document(), id))
                .is_some_and(|t| t.content == "ORBIT")
        })
        .unwrap()
        .id
        .clone();
    let graphic = session
        .document()
        .composition()
        .layers
        .iter()
        .find(|l| l.id != title && !l.tracks.is_empty())
        .unwrap()
        .id
        .clone();
    let before = visibility_oracle(&session, &comp, &title, &graphic, 48);
    write_json(&output.join("before-oracle.json"), &before);
    assert!(before["textContributionFraction"].as_f64().unwrap() < 0.01);
    export_frames(&session, &comp, &output.join("before-frames"));
    save(&session, &output.join("recorded-input.afp"));
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(
                &output,
                aetherflow_headless::creative::system_fonts(),
            )
            .unwrap(),
            false,
        )
        .unwrap();
    for layer in &session.document().composition().layers {
        grant
            .protect(
                &session,
                dispatch::preservation::Target {
                    composition_id: comp.clone(),
                    layer_id: layer.id.clone(),
                    property: dispatch::preservation::Property::Tracks,
                },
            )
            .unwrap();
    }
    grant
        .protect(
            &session,
            dispatch::preservation::Target {
                composition_id: comp.clone(),
                layer_id: title.clone(),
                property: dispatch::preservation::Property::SourceText,
            },
        )
        .unwrap();
    let proposal_path = PathBuf::from(
        std::env::var_os("AFS_MODEL_REPAIR_PROPOSAL").expect("Actual model operation JSON"),
    );
    let operation: Value = serde_json::from_slice(&std::fs::read(&proposal_path).unwrap()).unwrap();
    write_json(&output.join("actual-model-operation.json"), &operation);
    let Outcome::Prepared(prepared) = dispatch::invoke(
        &session,
        &grant,
        &invocation(
            &session,
            "creative.edit",
            json!({"compositionId":comp,"operation":operation}),
        ),
        &AtomicBool::new(false),
    )
    .unwrap() else {
        panic!("Actual model must prepare a native edit");
    };
    dispatch::commit(
        &mut session,
        &grant,
        prepared,
        "Trusted test-host application of archived actual-model proposal",
        &AtomicBool::new(false),
    )
    .unwrap();
    write_json(
        &output.join("qualification-scope.json"),
        &json!({"proposalSource":proposal_path,"scriptedRepair":false,"scope":"Actual model-selected operation executed by trusted native test host; not a completed iterative agent or original creative benchmark"}),
    );
    verify_repair(session, original, (comp, title, graphic), output, false);
}
