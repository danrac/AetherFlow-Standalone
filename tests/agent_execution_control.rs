//! Captured stale-delete/control replay. Scripted providers are safety tests, not creative qualification.
use aetherflow_headless::{
    agents::{Limits, Reasoner, Run, Status, ToolSchemaMode},
    capabilities::{
        dispatch::{self, Grant, Invocation, Outcome},
        live::Host,
    },
    creative,
    document::Time,
    editor,
    session::Session,
};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::PathBuf,
    rc::Rc,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-execution-replay-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture(scratch: &Scratch) -> (Session, Grant, String) {
    let mut doc = editor::blank();
    let c = &mut doc.compositions[0];
    // Native settings captured from the failed infographic attempt; not a new design.
    c.width = 1920;
    c.height = 1080;
    c.fps = Time { num: 30, den: 1 };
    c.duration = Time { num: 300, den: 1 };
    assert!(c.layers.iter().any(|l| l.id == "solid-blue"));
    let session = Session::new(doc).unwrap();
    let comp = session.document().composition().id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            creative::Resources::new(&scratch.0, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    (session, grant, comp)
}
fn invocation(s: &Session, cap: &str, args: Value) -> Invocation {
    Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: s.revision(),
        capability: cap.into(),
        arguments: args,
    }
}
fn action(cap: &str, args: Value) -> Value {
    json!({"kind":"call","intent":"Replay recorded native control sequence","capability":cap,"arguments":args})
}
fn remove(comp: &str) -> Value {
    action(
        "creative.edit",
        json!({"compositionId":comp,"operation":{"kind":"remove","layer":"solid-blue"}}),
    )
}
fn inspect(comp: &str) -> Value {
    action("composition.inspect", json!({"compositionId":comp}))
}
fn shape(comp: &str, id: &str) -> Value {
    action(
        "creative.edit",
        json!({"compositionId":comp,"operation":{"kind":"shape","id":id,"name":"Disposable control fixture","size":[20,20],"position":[10,10],"color":[1,0,0,1]}}),
    )
}
struct Scripted {
    actions: VecDeque<Value>,
    pending: Option<Result<Value, String>>,
    requests: Rc<RefCell<Vec<Value>>>,
}
impl Reasoner for Scripted {
    fn tool_schema_mode(&self) -> ToolSchemaMode {
        ToolSchemaMode::AtomicCreative
    }
    fn start(&mut self, value: Value) -> Result<(), String> {
        self.requests.borrow_mut().push(value);
        self.pending = Some(self.actions.pop_front().ok_or("END_OF_REPLAY".into()));
        Ok(())
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        self.pending.take()
    }
    fn cancel(&mut self) {}
}
fn replay(
    name: &str,
    actions: impl FnOnce(&str) -> Vec<Value>,
    check: impl FnOnce(&Run<Scripted>, &[Value]),
) {
    let scratch = Scratch::new();
    let (session, grant, comp) = fixture(&scratch);
    let original = session.snapshot().document;
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let requests = Rc::new(RefCell::new(vec![]));
    let provider = Scripted {
        actions: actions(&comp).into(),
        pending: None,
        requests: requests.clone(),
    };
    let mut run=Run::start(provider,client,&session,comp,"Replay only the captured stale removal/inspection sequence on this disposable composition. A provider narrative cannot establish successful execution or completion.".into(),Limits::default()).unwrap();
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(Limits {
        steps: 32,
        recoveries: 4,
        duration: Duration::from_secs(10),
        context_bytes: 24576,
    })
    .unwrap();
    run.require_prepared_edit();
    let start = Instant::now();
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        assert!(start.elapsed() < Duration::from_secs(12));
    }
    assert_eq!(session.snapshot().document, original);
    assert_eq!(session.revision(), 0);
    assert_eq!(*run.status(), Status::Failed);
    assert!(
        run.proposal().is_none(),
        "Failed replay cannot offer false completion"
    );
    if let Some(root) = std::env::var_os("AFS_EXECUTION_REPLAY_OUTPUT") {
        let root = PathBuf::from(root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(format!("{name}.json")),serde_json::to_vec_pretty(&json!({"scope":"Scripted native control replay, not model creative qualification","status":run.status(),"message":run.message(),"liveUnchanged":true,"events":run.events(),"providerRequests":*requests.borrow()})).unwrap()).unwrap();
    }
    check(&run, &requests.borrow());
}
fn dispatches<M: Reasoner>(run: &Run<M>) -> usize {
    run.events()
        .iter()
        .filter(|e| e.kind == "mutationDispatch")
        .count()
}
#[test]
fn intended_removal_executes_directly_and_stale_retry_is_atomic() {
    let scratch = Scratch::new();
    let (session, grant, comp) = fixture(&scratch);
    let original = session.snapshot().document;
    let args = remove(&comp)["arguments"].clone();
    let call = invocation(&session, "creative.edit", args);
    let Outcome::Prepared(proposal) =
        dispatch::invoke(&session, &grant, &call, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected direct native edit")
    };
    assert_eq!(proposal.summary()["operationChanged"], true);
    let probe = invocation(
        &session,
        "composition.inspect",
        json!({"compositionId":comp,"stateOnly":true,"targetLayerId":"solid-blue"}),
    );
    let Outcome::Inspected(before) =
        dispatch::extend(&session, &grant, &proposal, &probe, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected exact native state")
    };
    assert_eq!(before["nativeExecutionState"]["target"]["exists"], false);
    let error = dispatch::extend(&session, &grant, &proposal, &call, &AtomicBool::new(false))
        .err()
        .unwrap();
    assert_eq!(error.code, "MISSING_OBJECT");
    let Outcome::Inspected(after) =
        dispatch::extend(&session, &grant, &proposal, &probe, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected state after rejection")
    };
    assert_eq!(before, after);
    assert_eq!(session.snapshot().document, original);
}
#[test]
fn stale_removal_with_interleaved_read_stops_before_repeated_dispatch() {
    replay(
        "stale-remove-interleaved",
        |c| {
            vec![
                remove(c),
                remove(c),
                inspect(c),
                {
                    let mut repeated = remove(c);
                    repeated["intent"] = json!("Different request label; same edit");
                    repeated
                },
                json!({"kind":"finish","summary":"False completion must never be accepted"}),
            ]
        },
        |run, requests| {
            assert!(run.message().contains("NO_PROGRESS"));
            assert_eq!(dispatches(run), 2);
            assert_eq!(
                run.events()
                    .iter()
                    .filter(|e| e.kind == "executionBlocked")
                    .count(),
                1
            );
            let context: Value =
                serde_json::from_str(requests.last().unwrap()["prompt"].as_str().unwrap()).unwrap();
            let state = &context["executionState"]["nativeExecution"];
            assert_eq!(state["lastEditOutcome"]["disposition"], "rejected");
            assert_eq!(state["lastEditOutcome"]["error"]["code"], "MISSING_OBJECT");
            assert_eq!(state["state"]["target"]["exists"], false);
        },
    );
}
#[test]
fn unrelated_material_edit_does_not_reset_missing_target_guard() {
    replay(
        "unrelated-progress",
        |c| {
            vec![
                remove(c),
                remove(c),
                shape(c, "other-layer"),
                inspect(c),
                remove(c),
            ]
        },
        |run, _| {
            assert!(run.message().contains("NO_PROGRESS"));
            assert_eq!(dispatches(run), 3);
            assert!(run.events().iter().any(|e| e.kind == "executionOutcome"
                && e.value["disposition"] == "changed"
                && e.value["action"]["operationKind"] == "shape"));
        },
    );
}
#[test]
fn verified_target_change_allows_a_legitimate_same_action_again() {
    replay(
        "legitimate-target-change",
        |c| {
            vec![
                remove(c),
                remove(c),
                inspect(c),
                shape(c, "solid-blue"),
                remove(c),
            ]
        },
        |run, _| {
            assert!(run.message().contains("END_OF_REPLAY"));
            assert_eq!(dispatches(run), 4);
            assert!(!run.events().iter().any(|e| e.kind == "executionBlocked"));
            let last = run
                .events()
                .iter()
                .rev()
                .find(|e| e.kind == "executionOutcome")
                .unwrap();
            assert_eq!(last.value["disposition"], "changed");
            assert_eq!(last.value["action"]["operationKind"], "remove");
        },
    );
}
#[test]
fn native_no_op_with_interleaved_inspection_is_not_material_progress() {
    replay(
        "no-op-interleaved",
        |c| {
            let set = action(
                "creative.edit",
                json!({"compositionId":c,"operation":{"kind":"property","layer":"solid-blue","property":"opacity","value":1}}),
            );
            vec![set.clone(), inspect(c), set.clone(), inspect(c), set]
        },
        |run, _| {
            assert!(run.message().contains("NO_PROGRESS"));
            assert_eq!(dispatches(run), 1);
            let outcome = run
                .events()
                .iter()
                .find(|e| e.kind == "executionOutcome")
                .unwrap();
            assert_eq!(outcome.value["disposition"], "noOp");
        },
    );
}
#[test]
fn a_fresh_preview_id_does_not_reset_an_unchanged_material_state() {
    replay(
        "fresh-preview-no-progress",
        |c| {
            let set = action(
                "composition.update",
                json!({"compositionId":c,"patch":{"width":1920}}),
            );
            vec![set.clone(), inspect(c), set.clone(), inspect(c), set]
        },
        |run, _| {
            assert!(run.message().contains("NO_PROGRESS"));
            assert_eq!(dispatches(run), 1);
            let outcome = run
                .events()
                .iter()
                .find(|e| e.kind == "executionOutcome")
                .unwrap();
            assert_eq!(outcome.value["disposition"], "noOp");
            assert!(outcome.value["previewId"].is_u64());
            assert_eq!(
                outcome.value["beforeTargetFingerprint"],
                outcome.value["afterTargetFingerprint"]
            );
        },
    );
}

#[path = "support/model_trace.rs"]
mod model_trace;
struct RecordedThenLocal {
    prefix: VecDeque<Value>,
    pending: Option<Value>,
    replayed: bool,
    actual: model_trace::TracedLocalModel,
}
impl Reasoner for RecordedThenLocal {
    fn tool_schema_mode(&self) -> ToolSchemaMode {
        self.actual.tool_schema_mode()
    }
    fn start(&mut self, request: Value) -> Result<(), String> {
        if let Some(action) = self.prefix.pop_front() {
            self.replayed = true;
            self.pending = Some(action);
            Ok(())
        } else {
            self.replayed = false;
            self.actual.start(request)
        }
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        if self.replayed {
            self.pending.take().map(Ok)
        } else {
            self.actual.poll()
        }
    }
    fn start_review(
        &mut self,
        request: &aetherflow_headless::vision_review::Request,
    ) -> Result<(), String> {
        self.actual.start_review(request)
    }
    fn receipt(&self) -> Value {
        if self.replayed {
            json!({"source":"Actual archived Gemma action replay","newInference":false})
        } else {
            self.actual.receipt()
        }
    }
    fn cancel(&mut self) {
        self.actual.cancel()
    }
}
#[test]
#[ignore = "requires actual captured failed receipt and enrolled Gemma26B; focused real-model execution-control replay, not a creative benchmark"]
fn real_gemma_replans_or_stops_on_captured_missing_target_state() {
    use aetherflow_headless::agents::qwen::LocalQwen;
    let source = PathBuf::from(
        std::env::var_os("AFS_REPLAY_SOURCE_RECEIPT").expect("Explicit actual failed receipt"),
    );
    let receipt: Value = serde_json::from_slice(&std::fs::read(&source).unwrap()).unwrap();
    let mut prefix = VecDeque::new();
    let mut found = false;
    for event in receipt["events"].as_array().unwrap() {
        if event["kind"] == "modelResult" {
            prefix.push_back(event["value"]["action"].clone());
        }
        if event["kind"] == "observation" && event["value"]["error"]["code"] == "MISSING_OBJECT" {
            found = true;
            break;
        }
    }
    assert!(found);
    assert_eq!(
        prefix.back().unwrap()["arguments"]["operation"]["kind"],
        "remove"
    );
    assert_eq!(
        prefix.back().unwrap()["arguments"]["operation"]["layer"],
        "solid-blue"
    );
    let output = PathBuf::from(
        std::env::var_os("AFS_CREATIVE_AGENT_OUTPUT").expect("Fresh output directory"),
    );
    assert!(!output.exists());
    std::fs::create_dir(&output).unwrap();
    let output = output.canonicalize().unwrap();
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE").expect("Existing enrolled model store"),
    );
    let session = Session::new(editor::blank()).unwrap();
    let original = session.snapshot().document;
    let comp = session.document().composition().id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            creative::Resources::new(&output, creative::system_fonts()).unwrap(),
            false,
        )
        .unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    let local = LocalQwen::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        store,
        output.clone(),
    )
    .with_model("gemma4:26b")
    .unwrap()
    .with_native_tools(false)
    .unwrap();
    let provider = RecordedThenLocal {
        prefix,
        pending: None,
        replayed: false,
        actual: model_trace::TracedLocalModel {
            inner: local,
            output: output.clone(),
            turn: 0,
            archived_review: false,
        },
    };
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let mut run = Run::start(
        provider,
        client,
        &session,
        comp,
        receipt["brief"].as_str().unwrap().into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(Limits {
        steps: 24,
        recoveries: 4,
        duration: Duration::from_secs(360),
        context_bytes: 24576,
    })
    .unwrap();
    run.require_prepared_edit();
    let start = Instant::now();
    let mut progress_after_real_inference = false;
    let mut seen_actual = false;
    let mut count = 0;
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        for event in &run.events()[count..] {
            if event.kind == "modelResult" && event.value["receipt"]["model"] == "gemma4:26b" {
                seen_actual = true;
            }
            if seen_actual
                && event.kind == "executionOutcome"
                && event.value["materialChanged"] == true
            {
                progress_after_real_inference = true;
            }
        }
        if run.events().len() != count {
            count = run.events().len();
            eprintln!(
                "captured-replay {:.1}s {}",
                start.elapsed().as_secs_f64(),
                run.events().last().unwrap().kind
            );
        }
        if progress_after_real_inference {
            run.cancel();
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(370));
        std::thread::sleep(Duration::from_millis(20));
    }
    let blocked = run.events().iter().any(|e| e.kind == "executionBlocked");
    let actual_calls = run
        .events()
        .iter()
        .filter(|e| e.kind == "modelResult" && e.value["receipt"]["model"] == "gemma4:26b")
        .count();
    let report = json!({"scope":"Focused replay of actual failing native sequence, then new Gemma inference; not an autonomous original infographic result","sourceReceipt":source,"model":"gemma4:26b","transport":"Original constrained JSON/progressive; no model or inference-configuration swap","recordedPrefixIsNewInference":false,"actualModelCalls":actual_calls,"wallSeconds":start.elapsed().as_secs_f64(),"status":run.status(),"message":run.message(),"verifiedMaterialProgressAfterRealInference":progress_after_real_inference,"repeatedEditBlockedBeforeDispatch":blocked,"creativeQualification":false,"liveUnchanged":session.snapshot().document==original,"events":run.events()});
    std::fs::write(
        output.join("replay-report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert_eq!(session.snapshot().document, original);
    assert!(actual_calls > 0, "Actual enrolled Gemma must be exercised");
    assert!(progress_after_real_inference||blocked,"Neither verified new material progress nor a controlled repeated-edit stop was demonstrated: {}",run.message());
    assert_ne!(
        *run.status(),
        Status::AwaitingApproval,
        "Focused replay cannot claim creative completion"
    );
}

#[test]
fn malformed_model_target_recovers_without_panicking_or_dispatching_a_mutation() {
    replay(
        "malformed-model-target",
        |c| {
            vec![
                action(
                    "creative.edit",
                    json!({"operation":{"kind":"remove","layer":"solid-blue"}}),
                ),
                inspect(c),
                json!({"kind":"finish","summary":"No successful edit occurred"}),
            ]
        },
        |run, _| {
            assert!(run.message().contains("END_OF_REPLAY"));
            assert_eq!(dispatches(run), 0);
            assert!(run.events().iter().any(
                |e| e.kind == "observation" && e.value["error"]["code"] == "INVALID_ARGUMENTS"
            ));
            assert!(run
                .events()
                .iter()
                .any(|e| e.kind == "observation" && e.value["error"]["code"] == "EDIT_REQUIRED"));
        },
    );
}
