//! Real, unscripted local creative-agent qualification. Never a default CI/model download.
use aetherflow_headless::{
    agents::{qwen::LocalQwen, Limits, Run, Status},
    capabilities::live::Host,
    editor,
    session::Session,
    storage,
};
use serde_json::json;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
#[path = "support/model_trace.rs"]
mod model_trace;
use model_trace::TracedLocalModel;
#[path = "support/native_roundtrip.rs"]
mod native_roundtrip;
#[test]
#[ignore = "requires an explicitly selected installed model and fresh output; actual unscripted native infographic qualification"]
fn local_models_design_animate_and_review_native_editable_infographic() {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE").expect("Select existing enrolled store"),
    );
    let output = PathBuf::from(
        std::env::var_os("AFS_CREATIVE_AGENT_OUTPUT")
            .expect("Select a fresh benchmark output directory"),
    );
    assert!(!output.exists(), "Never reuse/overwrite a benchmark output");
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    let mut session = Session::new(editor::blank()).unwrap();
    let original = session.snapshot().document;
    let comp = session.document().composition().id.clone();
    let package_bytes: &[u8] = if !matches!(
        std::env::var("AFS_CREATIVE_AGENT_MODEL").as_deref(),
        Ok("qwen2.5-coder:7b" | "qwen3-coder:30b")
    ) {
        include_bytes!("../examples/agents/creative-designer-qwen35.json")
    } else {
        include_bytes!("../examples/agents/creative-designer.json")
    };
    let mut package =
        aetherflow_headless::agents::definitions::Package::parse(package_bytes).unwrap();
    if let Ok(model) = std::env::var("AFS_CREATIVE_AGENT_MODEL") {
        package.manifest.model = model;
        package.validate().unwrap();
    }
    // The operator brief explicitly targets the existing composition. Narrow
    // the generic designer package rather than letting the model enlarge scope.
    package.manifest.permissions.create_compositions = false;
    package
        .manifest
        .tools
        .retain(|id| !matches!(id.as_str(), "composition.create" | "composition.duplicate"));
    for tool in &mut package.manifest.tools {
        if tool == "design.review" {
            *tool = "design.reviewRepresentative".into();
        }
    }
    // An original concept benchmark cannot retrieve an existing finished infographic.
    package
        .manifest
        .tools
        .retain(|id| !matches!(id.as_str(), "design.library" | "design.referenceImage"));
    package.validate().unwrap();
    let model = LocalQwen::new(project, store, output.clone())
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
    let grant = package.grant(&session, &comp, &[], Some(&output)).unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let suite: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../examples/creative-benchmarks/briefs.json"
    ))
    .unwrap();
    let brief = suite["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "infographic")
        .unwrap()["brief"]
        .as_str()
        .unwrap();

    let mut run = Run::start(
        model,
        client,
        &session,
        comp.clone(),
        brief.into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    let mut limits = Limits::creative();
    limits.duration = Duration::from_secs(1200);
    run.configure_creative_limits(limits).unwrap();
    run.require_prepared_edit();
    run.require_representative_review();
    let start = Instant::now();
    let mut recorded = 0;
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        if run.events().len() != recorded {
            recorded = run.events().len();
            let event = run.events().last().unwrap();
            eprintln!(
                "local-agent {:.1}s {} {}",
                start.elapsed().as_secs_f64(),
                event.kind,
                event
                    .value
                    .get("capability")
                    .unwrap_or(&serde_json::Value::Null)
            );
            std::fs::write(output.join("progress.json"),serde_json::to_vec_pretty(&json!({"status":run.status(),"message":run.message(),"wallSeconds":start.elapsed().as_secs_f64(),"events":run.events()})).unwrap()).unwrap();
        }
        assert!(start.elapsed() < Duration::from_secs(1210));
        std::thread::sleep(Duration::from_millis(20));
    }
    let proposal = run.proposal();
    let report = json!({"status":run.status(),"message":run.message(),"planning":"Actual enrolled local language model; no scripted actions, layout, colours or curves supplied","authorizationScope":"Existing active composition only; host selects an isolated existing scratch canvas; create/duplicate withheld as scope control, not a layout instruction","brief":brief,"wallSeconds":start.elapsed().as_secs_f64(),"liveUnchangedBeforeApproval":session.snapshot().document==original,"proposal":proposal,"events":run.events()});
    std::fs::write(
        output.join("local-agent-receipt.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert_eq!(session.snapshot().document, original);
    assert_eq!(*run.status(), Status::AwaitingApproval, "{}", run.message());
    assert!(run
        .events()
        .iter()
        .any(|e| e.kind == "visionResult" && e.value["report"]["reviewed"] == true));
    if !matches!(
        std::env::var("AFS_CREATIVE_AGENT_MODEL").as_deref(),
        Ok("qwen2.5-coder:7b" | "qwen3-coder:30b")
    ) {
        assert!(
            run.events().iter().any(|event| event.kind == "modelResult"
                && event.value["receipt"]["nativeImageInputCount"]
                    .as_u64()
                    .is_some_and(|n| n > 0)),
            "The enrolled vision-capable planner must actually receive native image inputs"
        );
    }
    let proposal = proposal.unwrap();
    let preview = proposal.0;
    // Trusted test-host approval only after the model has stopped. This is never model authority.
    host.approve(
        &mut session,
        run.client_id(),
        preview,
        "Local original revenue infographic benchmark",
    )
    .unwrap();
    session.document().validate().unwrap();
    let c = session
        .document()
        .compositions
        .iter()
        .find(|c| c.id == comp)
        .unwrap();
    assert_eq!(
        session.document().compositions.len(),
        original.compositions.len(),
        "Existing-composition scope must be preserved"
    );
    assert!(
        (c.duration.seconds() - 10.).abs() < 1e-9,
        "The requested ten-second duration is required"
    );
    assert_eq!([c.width, c.height], [1920, 1080]);
    assert!(
        (c.fps.seconds() - 30.).abs() < 1e-9,
        "Requested30fps is required"
    );
    let text_sources: Vec<_> = c
        .layers
        .iter()
        .filter_map(|layer| {
            layer
                .source
                .as_ref()
                .and_then(|id| aetherflow_headless::text::source(session.document(), id))
        })
        .collect();
    let combined = text_sources
        .iter()
        .map(|text| text.content.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let explicit_year_labels: Vec<_> = ["2023", "2024", "2025", "2026"]
        .into_iter()
        .map(|year| json!({"year":year,"present":combined.contains(year)}))
        .collect();
    let mut numbers = Vec::new();
    for source in &text_sources {
        let without_commas = source.content.replace(',', "");
        for token in without_commas.split(|c: char| !c.is_ascii_digit() && c != '.') {
            if let Ok(mut value) = token.parse::<f64>() {
                if value >= 1_000_000. {
                    value /= 1_000_000.;
                }
                numbers.push(value);
            }
        }
    }
    let explicit_value_labels:Vec<_>=[2.,3.5,5.,8.].into_iter().map(|expected|json!({"millions":expected,"present":numbers.iter().any(|actual|(*actual-expected).abs()<1e-9)})).collect();
    std::fs::write(output.join("native-data-evidence.json"),serde_json::to_vec_pretty(&json!({"scope":"Editable label evidence only; chart mapping and alternative valid label formats require independent evaluation","yearLabels":explicit_year_labels,"valueLabels":explicit_value_labels,"allText":combined,"nativeTextSources":text_sources})).unwrap()).unwrap();
    assert!(
        c.layers.iter().any(|layer| {
            let source = layer.source.as_ref().and_then(|id| {
                session
                    .document()
                    .assets
                    .iter()
                    .find(|asset| asset.id == *id)
            });
            let text = layer
                .source
                .as_ref()
                .and_then(|id| aetherflow_headless::text::source(session.document(), id));
            !original
                .composition()
                .layers
                .iter()
                .any(|existing| existing.id == layer.id)
                && text.is_none()
                && (layer.kind == "solid"
                    || layer.shape.is_some()
                    || source.is_some_and(|asset| {
                        asset.path_geometry.is_some() || asset.primitive.is_some()
                    }))
        }),
        "A newly authored native graphic shape is required"
    );
    assert!(
        c.layers.iter().any(|l| l
            .tracks
            .iter()
            .any(|t| t.keys.len() > 1
                && t.keys.windows(2).any(|pair| pair[0].value != pair[1].value))),
        "Native editable animation required"
    );
    assert!(
        !text_sources.is_empty(),
        "Infographic typography must remain native and editable"
    );
    storage::SaveTarget::new(output.join("project.afp"))
        .unwrap()
        .save(
            &storage::portable(session.document(), &output.join("project.afp")),
            storage::Fault::None,
        )
        .unwrap();
    let reopened = storage::open(&output.join("project.afp")).unwrap();
    reopened.validate().unwrap();
    let reopened_text: Vec<_> = reopened
        .composition()
        .layers
        .iter()
        .filter_map(|layer| {
            layer
                .source
                .as_ref()
                .and_then(|id| aetherflow_headless::text::source(&reopened, id))
        })
        .map(|source| source.content)
        .collect();
    assert_eq!(
        reopened_text,
        text_sources
            .iter()
            .map(|text| text.content.clone())
            .collect::<Vec<_>>(),
        "All native source labels must survive save/reopen"
    );
    assert_eq!(
        reopened.compositions,
        native_roundtrip::canonical_track_times(session.document()).compositions,
        "Native layers and animation must survive save/reopen with exactly equivalent rational times"
    );
    let frames_dir = output.join("final-frames");
    std::fs::create_dir(&frames_dir).unwrap();
    let render_grant = aetherflow_headless::capabilities::dispatch::Grant::read_only(
        &session,
        std::slice::from_ref(&comp),
    )
    .unwrap();
    let frame_count = (c.duration.seconds() * c.fps.seconds()).ceil() as i64;
    let mut rendered = Vec::new();
    for sample in 0..6 {
        let frame = (frame_count - 1) * sample / 5;
        let image = aetherflow_headless::capabilities::dispatch::preview_current(
            &session,
            &render_grant,
            &comp,
            frame,
            1,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap()
        .render(&std::sync::atomic::AtomicBool::new(false))
        .unwrap();
        let bytes = aetherflow_headless::export::gpu_image_bytes(
            &image,
            aetherflow_headless::export::ImageFormat::Png8,
            None,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let name = format!("frame-{frame:03}.png");
        std::fs::write(frames_dir.join(&name), bytes).unwrap();
        rendered.push(json!({"frame":frame,"file":name,"revision":session.revision()}));
    }
    std::fs::write(
        output.join("frame-manifest.json"),
        serde_json::to_vec_pretty(&rendered).unwrap(),
    )
    .unwrap();
    let complete = session.snapshot().document;
    session.undo(session.revision()).unwrap();
    assert_eq!(
        session.snapshot().document,
        original,
        "The complete task must undo atomically"
    );
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, complete);
    std::fs::write(output.join("native-validation.json"),serde_json::to_vec_pretty(&json!({"status":"pass","scope":"Actual local agent original infographic brief, not a template","durationSeconds":10,"dimensions":[1920,1080],"fps":30,"expectedYears":[2023,2024,2025,2026],"expectedDataMillions":[2,3.5,5,8],"newNativeGraphicShape":true,"changingEditableAnimation":true,"saveReopen":true,"atomicUndoRedo":true,"sampledVisionReview":true,"chartDataGeometry":"Requires independent evaluation of the model-chosen chart; labels alone are insufficient","humanAestheticApproval":"unverified","independentVisualReviewRequired":true})).unwrap()).unwrap();
}
