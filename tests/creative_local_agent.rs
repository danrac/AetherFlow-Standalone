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
#[ignore = "requires enrolled Qwen/LLaVA, existing runtime store, macOS and native GPU; real unscripted creative qualification"]
fn local_models_design_animate_and_review_native_editable_title() {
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
    let package_bytes: &[u8] =
        if std::env::var("AFS_CREATIVE_AGENT_MODEL").as_deref() == Ok("qwen3.5:9b") {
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
    package.validate().unwrap();
    let model = LocalQwen::new(project, store, output.clone())
        .with_model(&package.manifest.model)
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
    let brief="Design an original professional four-second editorial title ident for the fictional studio ORBIT. Use native editable typography reading ORBIT, at least one native graphic shape and editable animation tracks. Develop the layout, colour palette, typography and motion timing independently. Use the existing active composition; you may change its settings. Discover fonts before text authoring. Render representative frames through design.review, inspect its actual advisory vision report, and run design.diagnostics. Revise if warranted. Preserve the source wording ORBIT. Finish with an honest summary for human approval. Do not claim an applied live edit.";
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
    run.configure_creative_limits(Limits::creative()).unwrap();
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
    let report = json!({"status":run.status(),"message":run.message(),"planning":"Actual enrolled local language model; no scripted actions, layout, colours or curves supplied","authorizationScope":"Existing active composition only; generic create/duplicate capabilities withheld by the host to match the explicit brief","brief":brief,"wallSeconds":start.elapsed().as_secs_f64(),"liveUnchangedBeforeApproval":session.snapshot().document==original,"proposal":proposal,"events":run.events()});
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
    if std::env::var("AFS_CREATIVE_AGENT_MODEL").as_deref() == Ok("qwen3.5:9b") {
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
        "Local ORBIT creative benchmark",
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
        (c.duration.seconds() - 4.).abs() < 1e-9,
        "The requested four-second duration is required"
    );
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
        c.layers.iter().any(|l| l
            .source
            .as_ref()
            .and_then(|id| aetherflow_headless::text::source(session.document(), id))
            .is_some_and(|t| t.content == "ORBIT")),
        "Native editable source text required"
    );
    storage::SaveTarget::new(output.join("project.afp"))
        .unwrap()
        .save(session.document(), storage::Fault::None)
        .unwrap();
    let reopened = storage::open(&output.join("project.afp")).unwrap();
    reopened.validate().unwrap();
    assert!(
        reopened.composition().layers.iter().any(|layer| layer
            .source
            .as_ref()
            .and_then(|id| aetherflow_headless::text::source(&reopened, id))
            .is_some_and(|text| text.content == "ORBIT")),
        "Editable source text must survive save/reopen"
    );
    assert_eq!(
        reopened.compositions,
        native_roundtrip::canonical_track_times(session.document()).compositions,
        "Native layers and animation must survive save/reopen with exactly equivalent rational times"
    );
    let complete = session.snapshot().document;
    session.undo(session.revision()).unwrap();
    assert_eq!(
        session.snapshot().document,
        original,
        "The complete task must undo atomically"
    );
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, complete);
    std::fs::write(output.join("native-validation.json"),serde_json::to_vec_pretty(&json!({"status":"pass","scope":"Existing active composition only; native creation/duplication excluded by host","durationSeconds":4,"editableText":"ORBIT","newNativeGraphicShape":true,"changingEditableAnimation":true,"saveReopen":true,"atomicUndoRedo":true,"sampledVisionReview":true,"humanAestheticApproval":"unverified"})).unwrap()).unwrap();
}

/// Diagnostic only: replay recorded native actions to capture a real request at
/// the onset of a loop. This never qualifies a model or supplies benchmark art.
#[test]
#[ignore = "operator diagnostic; requires a recorded receipt and fresh output directory"]
fn capture_recorded_creative_request() {
    use aetherflow_headless::agents::Reasoner;
    use serde_json::Value;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };
    struct Replay {
        actions: VecDeque<Value>,
        requests: Arc<Mutex<Vec<Value>>>,
    }
    impl Reasoner for Replay {
        fn start(&mut self, request: Value) -> Result<(), String> {
            self.requests.lock().unwrap().push(request);
            Ok(())
        }
        fn poll(&mut self) -> Option<Result<Value, String>> {
            self.actions.pop_front().map(Ok)
        }
        fn cancel(&mut self) {}
    }
    let receipt: Value = serde_json::from_slice(
        &std::fs::read(std::env::var_os("AFS_REPLAY_RECEIPT").unwrap()).unwrap(),
    )
    .unwrap();
    let count: usize = std::env::var("AFS_REPLAY_COUNT").unwrap().parse().unwrap();
    let output = PathBuf::from(std::env::var_os("AFS_CREATIVE_AGENT_OUTPUT").unwrap());
    assert!(!output.exists());
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    let actions: VecDeque<_> = receipt["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "modelResult")
        .take(count)
        .map(|e| e["value"]["action"].clone())
        .collect();
    assert_eq!(actions.len(), count);
    let requests = Arc::new(Mutex::new(vec![]));
    let model = Replay {
        actions,
        requests: requests.clone(),
    };
    let session = Session::new(editor::blank()).unwrap();
    let comp = session.document().composition().id.clone();
    let mut package = aetherflow_headless::agents::definitions::Package::parse(include_bytes!(
        "../examples/agents/creative-designer-qwen35.json"
    ))
    .unwrap();
    package.manifest.permissions.create_compositions = false;
    package
        .manifest
        .tools
        .retain(|id| !matches!(id.as_str(), "composition.create" | "composition.duplicate"));
    package.validate().unwrap();
    let grant = package.grant(&session, &comp, &[], Some(&output)).unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let mut run = Run::start(
        model,
        client,
        &session,
        comp,
        receipt["brief"].as_str().unwrap().into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(Limits::creative()).unwrap();
    run.require_prepared_edit();
    let started = Instant::now();
    while requests.lock().unwrap().len() <= count && run.status().running() {
        host.poll(&session);
        run.poll(&session);
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(2));
    }
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), count + 1);
    std::fs::write(
        output.join("request.json"),
        serde_json::to_vec_pretty(requests.last().unwrap()).unwrap(),
    )
    .unwrap();
    std::fs::write(
        output.join("replay-events.json"),
        serde_json::to_vec_pretty(run.events()).unwrap(),
    )
    .unwrap();
    run.cancel();
    assert_eq!(session.revision(), 0);
}
