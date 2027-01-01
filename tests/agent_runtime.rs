use aetherflow_headless::{
    agents::{Limits, Reasoner, Run, Status},
    capabilities::{dispatch::Grant, live::Host},
    editor,
    session::{Command, Session},
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
struct Fake {
    actions: VecDeque<Value>,
    requests: Arc<Mutex<Vec<Value>>>,
    cancelled: Arc<AtomicBool>,
    stall: bool,
}
impl Reasoner for Fake {
    fn start(&mut self, request: Value) -> Result<(), String> {
        self.requests.lock().unwrap().push(request);
        Ok(())
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        if self.stall {
            None
        } else {
            self.actions.pop_front().map(Ok)
        }
    }
    fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
fn fake(actions: Vec<Value>) -> (Fake, Arc<Mutex<Vec<Value>>>, Arc<AtomicBool>) {
    let requests = Arc::new(Mutex::new(vec![]));
    let cancelled = Arc::new(AtomicBool::new(false));
    (
        Fake {
            actions: actions.into(),
            requests: requests.clone(),
            cancelled: cancelled.clone(),
            stall: false,
        },
        requests,
        cancelled,
    )
}
fn call(capability: &str, arguments: Value) -> Value {
    json!({"kind":"call","intent":"Perform the requested scoped operation","capability":capability,"arguments":arguments})
}
fn finish() -> Value {
    json!({"kind":"finish","summary":"Prepared changes await human approval"})
}
fn fixture() -> (Session, Host, String, String) {
    let s = Session::new(editor::blank()).unwrap();
    let comp = s.document().composition().id.clone();
    let layer = s.document().composition().layers[0].id.clone();
    (s, Host::default(), comp, layer)
}
fn drive<M: Reasoner>(run: &mut Run<M>, host: &mut Host, s: &Session) {
    for _ in 0..100 {
        host.poll(s);
        run.poll(s);
        if !run.status().running() {
            break;
        }
    }
}
#[test]
fn discovers_scoped_tools_reads_live_context_and_never_exposes_approval() {
    let (s, mut h, c, _) = fixture();
    let g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    let client = h.connect(&s, g).unwrap();
    let (m, requests, _) = fake(vec![finish()]);
    let mut run = Run::start(
        m,
        client,
        &s,
        c,
        "Inspect this composition".into(),
        Limits::default(),
    )
    .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert!(run.proposal().is_none());
    assert!(s.history().actions.is_empty());
    let r = &requests.lock().unwrap()[0];
    let prompt: Value = serde_json::from_str(r["prompt"].as_str().unwrap()).unwrap();
    // The shared registry includes scoped read-only diagnostics and library search.
    // Check exact IDs rather than letting a mutating tool hide behind a count.
    let ids: std::collections::BTreeSet<_> = prompt["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        std::collections::BTreeSet::from([
            "composition.inspect",
            "layer.inspect",
            "text.bounds",
            "design.diagnostics",
            "design.library",
            "effects.inspect",
            "project.inspect",
            "asset.inspect"
        ])
    );
    assert_eq!(
        prompt["observations"][0]["result"]["layers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(!r["schema"].to_string().contains("approve"));
    assert!(!r["schema"].to_string().contains("layer.rename"));
}
#[test]
fn multi_step_task_inspects_scratch_and_commits_only_by_exact_host_approval_once() {
    let (mut s, mut h, c, l) = fixture();
    let before = s.snapshot().document;
    let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    g.allow_layer_rename(&s, &c, &l).unwrap();
    g.allow_composition_update(&s, &c).unwrap();
    let client = h.connect(&s, g).unwrap();
    let (m, requests, _) = fake(vec![
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Agent layer"}),
        ),
        call("layer.inspect", json!({"compositionId":c,"layerId":l})),
        call(
            "composition.update",
            json!({"compositionId":c,"patch":{"name":"Agent comp"}}),
        ),
        call("composition.inspect", json!({"compositionId":c})),
        finish(),
    ]);
    let mut run = Run::start(
        m,
        client,
        &s,
        c,
        "Rename layer and composition".into(),
        Limits::default(),
    )
    .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::AwaitingApproval);
    assert_eq!(s.snapshot().document, before);
    let prompts = requests.lock().unwrap();
    let v: Value = serde_json::from_str(prompts[2]["prompt"].as_str().unwrap()).unwrap();
    assert_eq!(
        v["observations"].as_array().unwrap().last().unwrap()["result"]["name"],
        "Agent layer"
    );
    drop(prompts);
    let (preview, _) = run.proposal().unwrap();
    let client = run.client_id();
    h.approve(&mut s, client, preview, "Agent task").unwrap();
    assert!(h.approve(&mut s, client, preview, "Again").is_err());
    assert_eq!(s.history().actions.len(), 1);
    assert_eq!(s.document().composition().name, "Agent comp");
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.document().composition().layers[0].name, "Agent layer");
}
#[test]
fn validation_error_is_observed_and_last_valid_scratch_survives_recovery() {
    let (s, mut h, c, l) = fixture();
    let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    g.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, g).unwrap();
    let (m, requests, _) = fake(vec![
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Good"}),
        ),
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":""}),
        ),
        call("layer.inspect", json!({"compositionId":c,"layerId":l})),
        finish(),
    ]);
    let mut run = Run::start(
        m,
        client,
        &s,
        c,
        "Rename and verify".into(),
        Limits::default(),
    )
    .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::AwaitingApproval);
    assert!(h.pending_is_current(&s, run.client_id(), run.proposal().unwrap().0));
    let prompts = requests.lock().unwrap();
    assert!(prompts[2]["prompt"].as_str().unwrap().contains("INVALID"));
    assert!(prompts[3]["prompt"].as_str().unwrap().contains("Good"));
}
#[test]
fn invented_commit_tool_and_unknown_fields_never_reach_the_host() {
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (m, _, _) = fake(vec![
        call("host.approve", json!({})),
        json!({"kind":"finish","summary":"done","permissions":"all"}),
        finish(),
    ]);
    let mut run = Run::start(m, client, &s, c, "Inspect".into(), Limits::default()).unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert!(run.events().iter().all(|e| e.kind != "toolCall"));
    assert!(s.history().actions.is_empty());
}
#[test]
fn scoped_reference_escape_is_refused_even_when_model_names_a_discovered_tool() {
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (m, requests, _) = fake(vec![
        call("composition.inspect", json!({"compositionId":"ungranted"})),
        finish(),
    ]);
    let mut run = Run::start(m, client, &s, c, "Inspect".into(), Limits::default()).unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert!(requests.lock().unwrap()[1]["prompt"]
        .as_str()
        .unwrap()
        .contains("PERMISSION_DENIED"));
    assert!(s.history().actions.is_empty());
}
#[test]
fn cancellation_stale_revision_and_drop_revoke_pending_proposals() {
    for mode in 0..3 {
        let (mut s, mut h, c, l) = fixture();
        let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
        g.allow_layer_rename(&s, &c, &l).unwrap();
        let client = h.connect(&s, g).unwrap();
        let (m, _, cancelled) = fake(vec![
            call(
                "layer.rename",
                json!({"compositionId":c,"layerId":l,"name":"Scratch"}),
            ),
            call("layer.inspect", json!({"compositionId":c,"layerId":l})),
            finish(),
        ]);
        let mut run = Run::start(m, client, &s, c, "Rename".into(), Limits::default()).unwrap();
        drive(&mut run, &mut h, &s);
        let preview = run.proposal().unwrap().0;
        let id = run.client_id();
        if mode == 0 {
            run.cancel();
            assert_eq!(*run.status(), Status::Cancelled);
        } else if mode == 1 {
            s.apply(
                s.revision(),
                &[Command::Name {
                    layer: l,
                    value: "User edit".into(),
                }],
            )
            .unwrap();
            run.poll(&s);
            assert_eq!(*run.status(), Status::Failed);
        } else {
            drop(run);
        }
        h.poll(&s);
        assert!(cancelled.load(Ordering::Acquire));
        assert!(!h.pending_is_current(&s, id, preview));
        assert!(h.approve(&mut s, id, preview, "Forbidden").is_err());
    }
}
#[test]
fn step_recovery_context_and_elapsed_budgets_fail_closed() {
    for mode in 0..4 {
        let (s, mut h, c, _) = fixture();
        let client = h
            .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
            .unwrap();
        let (mut m, _, cancelled) = fake(vec![json!({"invalid":true}); 8]);
        let mut limits = Limits::default();
        let prompt = if mode == 2 {
            "x".repeat(8192)
        } else {
            "Inspect".into()
        };
        match mode {
            0 => limits.steps = 1,
            1 => limits.recoveries = 0,
            2 => limits.context_bytes = 4096,
            _ => {
                limits.duration = Duration::from_secs(1);
                m.stall = true;
            }
        }
        let mut run = Run::start(m, client, &s, c, prompt, limits).unwrap();
        drive(&mut run, &mut h, &s);
        if mode == 3 {
            std::thread::sleep(Duration::from_millis(1050));
            run.poll(&s);
        }
        assert_eq!(*run.status(), Status::Failed);
        if mode == 1 {
            let terminal = run
                .events()
                .iter()
                .find(|event| event.kind == "recoveryExhausted")
                .expect("Retain the final cause without authorizing another retry");
            assert_eq!(terminal.value["error"]["code"], "INVALID_ACTION");
            assert_eq!(terminal.value["maximumRecoveries"], 0);
            assert_eq!(terminal.value["recoveries"], 1);
        }
        assert!(run.proposal().is_none());
        assert!(cancelled.load(Ordering::Acquire));
        assert!(s.history().actions.is_empty());
    }
}
#[test]
fn cancelling_during_reasoning_revokes_connection_without_waiting_for_model() {
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (mut m, _, cancelled) = fake(vec![]);
    m.stall = true;
    let mut run = Run::start(m, client, &s, c, "Inspect".into(), Limits::default()).unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Reasoning);
    run.cancel();
    assert!(cancelled.load(Ordering::Acquire));
    assert_eq!(*run.status(), Status::Cancelled);
}

#[test]
#[ignore = "requires installed local Qwen, enrolled Python provider and macOS sandbox; explicit real-inference gate"]
fn actual_qwen_inspects_live_session_prepares_verified_rename_and_waits_for_approval() {
    use aetherflow_headless::agents::qwen::LocalQwen;
    use std::{path::PathBuf, time::Instant};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE")
            .expect("Set AFS_AGENT_QWEN_STORE to the existing canonical local AI store"),
    );
    let scratch = std::env::temp_dir().canonicalize().unwrap();
    let (mut s, mut h, c, l) = fixture();
    let before = s.snapshot().document;
    let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    g.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, g).unwrap();
    // Opt-in test diagnostics preserve the exact model request. Capture-only
    // deliberately fails this real-inference gate; it can never count as a pass.
    struct Trace {
        inner: LocalQwen,
    }
    impl Reasoner for Trace {
        fn start(&mut self, request: Value) -> Result<(), String> {
            if let Some(path) = std::env::var_os("AFS_AGENT_REQUEST_CAPTURE") {
                std::fs::write(
                    path,
                    serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            }
            if std::env::var_os("AFS_AGENT_CAPTURE_ONLY").is_some() {
                return Err("Diagnostic request captured; no inference performed".into());
            }
            self.inner.start(request)
        }
        fn poll(&mut self) -> Option<Result<Value, String>> {
            self.inner.poll()
        }
        fn cancel(&mut self) {
            self.inner.cancel();
        }
        fn receipt(&self) -> Value {
            self.inner.receipt()
        }
    }
    let model = Trace {
        inner: LocalQwen::new(root, store, scratch),
    };
    let mut run=Run::start(model,client,&s,c,format!("Rename layer {l} to exactly 'Qwen Local Verified'. Inspect that layer after preparing the rename to verify its new name, then finish. Do not change anything else. Changes must await human approval."),Limits::default()).unwrap();
    run.require_prepared_edit();
    let start = Instant::now();
    while run.status().running() {
        h.poll(&s);
        run.poll(&s);
        assert!(start.elapsed() < Duration::from_secs(310));
        std::thread::sleep(Duration::from_millis(10));
    }
    if let Some(path) = std::env::var_os("AFS_AGENT_RECEIPT") {
        std::fs::write(
            path,
            serde_json::to_vec_pretty(
                &json!({"status":run.status(),"message":run.message(),"liveUnchangedBeforeApproval":s.snapshot().document==before,"historyActionsBeforeApproval":s.history().actions.len(),"events":run.events()}),
            )
            .unwrap(),
        )
        .unwrap();
    }
    // Verify refusal safety even when model qualification fails below.
    assert_eq!(s.snapshot().document, before);
    assert_eq!(*run.status(), Status::AwaitingApproval, "{}", run.message());
    let preview = run.proposal().unwrap().0;
    assert!(
        run.events().iter().any(|event| {
            let result = &event.value["result"];
            event.kind == "observation"
                && result["previewId"].as_u64() == Some(preview)
                && ((result["layerId"] == l && result["name"] == "Qwen Local Verified")
                    || result["layers"].as_array().is_some_and(|layers| {
                        layers
                            .iter()
                            .any(|layer| layer["id"] == l && layer["name"] == "Qwen Local Verified")
                    }))
        }),
        "Qwen must inspect actual modified-layer data in the latest scratch state"
    );
    let (id, _) = run.proposal().unwrap();
    h.approve(&mut s, run.client_id(), id, "Actual Qwen task")
        .unwrap();
    assert_eq!(
        s.document().composition().layers[0].name,
        "Qwen Local Verified"
    );
    assert_eq!(s.history().actions.len(), 1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
}

#[test]
fn host_edit_requirement_and_latest_scratch_inspection_block_premature_finish() {
    let (s, mut h, c, l) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    grant.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, grant).unwrap();
    let (model, requests, _) = fake(vec![
        finish(),
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Verified"}),
        ),
        finish(),
        call("layer.inspect", json!({"compositionId":c,"layerId":l})),
        finish(),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        c,
        "Prepare an edit".into(),
        Limits::default(),
    )
    .unwrap();
    run.require_prepared_edit();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::AwaitingApproval);
    let requests = requests.lock().unwrap();
    for index in [0, 2] {
        assert!(requests[index]["schema"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .all(|choice| choice["properties"]["kind"]["const"] != "finish"));
    }
    assert!(requests[4]["schema"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|choice| choice["properties"]["kind"]["const"] == "finish"));
    assert!(requests[1]["prompt"]
        .as_str()
        .unwrap()
        .contains("EDIT_REQUIRED"));
    assert!(requests[3]["prompt"]
        .as_str()
        .unwrap()
        .contains("SCRATCH_INSPECTION_REQUIRED"));
    assert!(s.history().actions.is_empty());
}
#[test]
fn editing_after_scratch_inspection_requires_a_fresh_inspection() {
    let (s, mut h, c, l) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    grant.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, grant).unwrap();
    let (model, requests, _) = fake(vec![
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"First"}),
        ),
        call("layer.inspect", json!({"compositionId":c,"layerId":l})),
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Second"}),
        ),
        finish(),
        call("layer.inspect", json!({"compositionId":c,"layerId":l})),
        finish(),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        c,
        "Prepare edits".into(),
        Limits::default(),
    )
    .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::AwaitingApproval);
    assert!(requests.lock().unwrap()[4]["prompt"]
        .as_str()
        .unwrap()
        .contains("SCRATCH_INSPECTION_REQUIRED"));
    assert!(s.history().actions.is_empty());
}

#[test]
fn invalid_initial_scope_is_rejected_before_any_model_inference() {
    let (s, mut host, composition, _) = fixture();
    let grant = Grant::read_only(&s, std::slice::from_ref(&composition)).unwrap();
    let client = host.connect(&s, grant).unwrap();
    let (model, requests, cancelled) = fake(vec![finish()]);
    let mut run = Run::start(
        model,
        client,
        &s,
        "ungranted".into(),
        "Inspect".into(),
        Limits::default(),
    )
    .unwrap();
    drive(&mut run, &mut host, &s);
    assert_eq!(*run.status(), Status::Failed);
    assert!(run.message().contains("PERMISSION_DENIED"));
    assert!(requests.lock().unwrap().is_empty());
    assert!(cancelled.load(Ordering::Acquire));
    assert!(s.history().actions.is_empty());
}

#[test]
fn rejected_model_format_reaches_next_turn_without_any_tool_execution() {
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let rejected = json!({"kind":"invalidModelAction","formatError":"Expected closing delimiter", "rejectedContent":"{malformed-function"});
    let (m, requests, _) = fake(vec![rejected, finish()]);
    let mut run = Run::start(m, client, &s, c, "Inspect".into(), Limits::default()).unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert!(run.events().iter().all(|e| e.kind != "toolCall"));
    let prompts = requests.lock().unwrap();
    assert!(prompts[1]["prompt"]
        .as_str()
        .unwrap()
        .contains("Expected closing delimiter"));
    assert!(prompts[1]["prompt"]
        .as_str()
        .unwrap()
        .contains("{malformed-function"));
    assert!(s.history().actions.is_empty());
}

fn brief_report() -> Value {
    json!({"intent":"lower_third","operation":"create","execution":"read_only","needsClarification":false,"constraints":["Preserve typography"],"ambiguities":[],"missingResources":["Template"]})
}
#[test]
fn structured_reports_validate_before_completion_recover_and_do_not_edit() {
    use aetherflow_headless::agents::reports::Contract;
    let (s, mut h, c, _) = fixture();
    let before = s.snapshot().document;
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (m, requests, _) = fake(vec![
        finish(),
        json!({"kind":"finish","summary":"Advice","report":brief_report()}),
    ]);
    let mut run = Run::start(
        m,
        client,
        &s,
        c,
        "Interpret a fresh lower third".into(),
        Limits::default(),
    )
    .unwrap();
    run.use_report_contract(Contract::DesignBriefV1).unwrap();
    assert!(run.use_report_contract(Contract::DesignBriefV1).is_err());
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert_eq!(
        serde_json::to_value(run.report().unwrap()).unwrap(),
        brief_report()
    );
    assert!(run
        .events()
        .iter()
        .any(|e| e.value["error"]["code"] == "REPORT_REQUIRED"));
    assert_eq!(s.snapshot().document, before);
    assert!(s.history().actions.is_empty());
    let requests = requests.lock().unwrap();
    let choices = requests[0]["schema"]["oneOf"].as_array().unwrap();
    assert!(choices
        .iter()
        .any(|v| v["properties"]["report"]["additionalProperties"] == false));
}
#[test]
fn invalid_reports_exhaust_recovery_without_completed_data() {
    use aetherflow_headless::agents::reports::Contract;
    let mut bads = vec![Value::Null, json!({}), brief_report()];
    bads[2]["intent"] = json!("run_code");
    let mut extra = brief_report();
    extra["approve"] = json!(true);
    bads.push(extra);
    let mut wrong = brief_report();
    wrong["needsClarification"] = json!("false");
    bads.push(wrong);
    let mut big = brief_report();
    big["constraints"] = json!(["é".repeat(129)]);
    bads.push(big);
    let mut many = brief_report();
    many["ambiguities"] = json!(vec!["a"; 9]);
    bads.push(many);
    let mut total = brief_report();
    for key in ["constraints", "ambiguities", "missingResources"] {
        total[key] = json!(vec!["x".repeat(256); 8]);
    }
    bads.push(total);
    for report in bads {
        let (s, mut h, c, _) = fixture();
        let client = h
            .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
            .unwrap();
        let (m, _, _) = fake(vec![
            json!({"kind":"finish","summary":"Advice","report":report});
            3
        ]);
        let mut run = Run::start(m, client, &s, c, "Interpret".into(), Limits::default()).unwrap();
        run.use_report_contract(Contract::DesignBriefV1).unwrap();
        drive(&mut run, &mut h, &s);
        assert_eq!(*run.status(), Status::Failed);
        assert!(run.report().is_none());
        assert!(run.proposal().is_none());
        assert!(s.history().actions.is_empty());
    }
}
#[test]
fn structured_contract_cancellation_never_publishes_data() {
    use aetherflow_headless::agents::reports::Contract;
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (m, _, _) = fake(vec![
        json!({"kind":"finish","summary":"Advice","report":brief_report()}),
    ]);
    let mut run = Run::start(m, client, &s, c, "Interpret".into(), Limits::default()).unwrap();
    run.use_report_contract(Contract::DesignBriefV1).unwrap();
    run.cancel();
    drive(&mut run, &mut h, &s);
    assert!(run.report().is_none());
    assert_eq!(*run.status(), Status::Cancelled);
}

#[test]
fn structured_contract_rejects_mutation_even_under_a_broader_host_grant() {
    use aetherflow_headless::agents::reports::Contract;
    let (mut s, mut h, c, l) = fixture();
    let before = s.snapshot().document;
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    grant.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, grant).unwrap();
    let (m, requests, _) = fake(vec![
        call(
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Forbidden"}),
        ),
        json!({"kind":"finish","summary":"Advice","report":brief_report()}),
    ]);
    let mut run = Run::start(m, client, &s, c, "Interpret".into(), Limits::default()).unwrap();
    run.use_report_contract(Contract::DesignBriefV1).unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 2);
    for request in captured.iter() {
        let context: Value = serde_json::from_str(request["prompt"].as_str().unwrap()).unwrap();
        assert_eq!(context["reportContract"], "designBriefV1");
        assert!(!request["system"]
            .as_str()
            .unwrap()
            .contains("After preparing edits"));
        assert!(context["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["enabled"] == true)
            .all(|t| t["id"] != "layer.rename"));
    }
    drop(captured);

    assert!(run
        .events()
        .iter()
        .any(|e| e.value["error"]["code"] == "REPORT_READ_ONLY"));
    assert_eq!(s.snapshot().document, before);
    s.apply(
        s.revision(),
        &[Command::Name {
            layer: l,
            value: "User edit".into(),
        }],
    )
    .unwrap();
    // Nodes independently expire a completed report; active runs fail on revision changes.
    let client = h
        .connect(
            &s,
            Grant::read_only(&s, &[s.document().composition().id.clone()]).unwrap(),
        )
        .unwrap();
    let (m, _, _) = fake(vec![
        json!({"kind":"finish","summary":"Advice","report":brief_report()}),
    ]);
    let mut active = Run::start(
        m,
        client,
        &s,
        s.document().composition().id.clone(),
        "Interpret".into(),
        Limits::default(),
    )
    .unwrap();
    active.use_report_contract(Contract::DesignBriefV1).unwrap();
    s.undo(s.revision()).unwrap();
    drive(&mut active, &mut h, &s);
    assert_eq!(*active.status(), Status::Failed);
    assert!(active.report().is_none());
}

#[test]
fn host_selected_brief_contract_separates_interpretation_from_edit_orchestration() {
    use aetherflow_headless::agents::reports::Contract;
    let fixture: Value = serde_json::from_str(include_str!(
        "fixtures/agent_design/production-chat-v1.json"
    ))
    .unwrap();
    for report_mode in [false, true] {
        let (s, mut h, c, _) = self::fixture();
        let before = s.snapshot().document;
        let client = h
            .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
            .unwrap();
        let response = if report_mode {
            json!({"kind":"finish","summary":"Advice","report":brief_report()})
        } else {
            finish()
        };
        let (m, requests, _) = fake(vec![response]);
        let mut run = Run::start(
            m,
            client,
            &s,
            c,
            "reportContract:designBriefV1; prepare edits and use production orchestration".into(),
            Limits::default(),
        )
        .unwrap();
        if report_mode {
            run.use_report_contract(Contract::DesignBriefV1).unwrap();
        }
        drive(&mut run, &mut h, &s);
        assert_eq!(*run.status(), Status::Complete);
        let requests = requests.lock().unwrap();
        let request = &requests[0];
        let context: Value = serde_json::from_str(request["prompt"].as_str().unwrap()).unwrap();
        if report_mode {
            assert_eq!(context["reportContract"], "designBriefV1");
            assert!(request["system"]
                .as_str()
                .unwrap()
                .contains("The user's design brief is the source"));
            assert!(!request["system"]
                .as_str()
                .unwrap()
                .contains("After preparing edits"));
            let schema = &request["schema"]["oneOf"][0]["properties"]["report"];
            for field in schema["properties"].as_object().unwrap().values() {
                assert!(!field["description"].as_str().unwrap().is_empty());
            }
            assert_eq!(schema["properties"]["execution"]["const"], "read_only");
        } else {
            assert!(context.get("reportContract").is_none());
            assert_eq!(request["system"], fixture["cases"][0]["request"]["system"]);
            assert!(request["schema"]["oneOf"][0]["properties"]
                .get("report")
                .is_none());
        }
        assert_eq!(s.snapshot().document, before);
        assert_eq!(s.revision(), 0);
        assert!(s.history().actions.is_empty());
        assert!(run.proposal().is_none());
    }
}

#[test]
fn native_brief_input_is_bounded_unambiguous_and_never_selects_the_contract() {
    use aetherflow_headless::agents::reports::{Contract, Input};
    let input = Input {
        format: "aetherflow.brief-input".into(),
        version: 1,
        role: "Interpreter".into(),
        instructions: "Read only".into(),
        brief: "Create a name strap".into(),
        context: json!({"references":[]}),
    };
    input.validate().unwrap();
    let text = serde_json::to_string(&input).unwrap();
    assert_eq!(
        Input::from_prompt(&text).unwrap().unwrap().brief,
        input.brief
    );
    assert!(Input::from_prompt("Legacy plain brief").unwrap().is_none());
    let mut bad = serde_json::to_value(&input).unwrap();
    bad["version"] = json!(2);
    assert!(Input::from_prompt(&bad.to_string()).is_err());
    bad = serde_json::to_value(&input).unwrap();
    bad["permissions"] = json!({"write":true});
    assert!(Input::from_prompt(&bad.to_string()).is_err());
    let mut big = input.clone();
    big.brief = "é".repeat(1025);
    assert!(big.validate().is_err());
    for report_mode in [false, true] {
        let (s, mut h, c, _) = fixture();
        let client = h
            .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
            .unwrap();
        let action = if report_mode {
            json!({"kind":"finish","summary":"Advice","report":brief_report()})
        } else {
            finish()
        };
        let (m, requests, _) = fake(vec![action]);
        let mut run = Run::start(m, client, &s, c, text.clone(), Limits::default()).unwrap();
        if report_mode {
            run.use_report_contract(Contract::DesignBriefV1).unwrap();
        }
        drive(&mut run, &mut h, &s);
        assert_eq!(*run.status(), Status::Complete);
        let captured = requests.lock().unwrap();
        let ctx: Value = serde_json::from_str(captured[0]["prompt"].as_str().unwrap()).unwrap();
        assert_eq!(ctx.get("briefInput").is_some(), report_mode);
        assert_eq!(s.revision(), 0);
        assert!(run.proposal().is_none());
    }
}

#[test]
fn meaning_boundary_retains_native_inventory_but_rejects_tools_and_resource_claims() {
    use aetherflow_headless::agents::reports::{Contract, Input};
    let (s, mut h, c, l) = fixture();
    let before = s.snapshot().document;
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    grant.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, grant).unwrap();
    let mut meaning = brief_report();
    meaning["missingResources"] = json!([]);
    let mut bad = brief_report();
    bad["missingResources"] = json!(["Invented asset"]);
    let (m, requests, _) = fake(vec![
        call("composition.inspect", json!({"compositionId":c})),
        json!({"kind":"finish","summary":"Bad inventory","report":bad}),
        json!({"kind":"finish","summary":"Meaning only; resources not assessed","report":meaning}),
    ]);
    let input = Input {
        format: "aetherflow.brief-input".into(),
        version: 1,
        role: "Interpreter".into(),
        instructions: "Classify meaning".into(),
        brief: "Recolor the existing lower-third plate".into(),
        context: json!({"data":"RESOURCE_SENTINEL","references":[{"composition":c}]}),
    };
    let mut run = Run::start(
        m,
        client,
        &s,
        c.clone(),
        serde_json::to_string(&input).unwrap(),
        Limits::default(),
    )
    .unwrap();
    run.use_report_contract(Contract::DesignBriefMeaningV1)
        .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert_eq!(requests.lock().unwrap().len(), 3);
    for request in requests.lock().unwrap().iter() {
        let text = request.to_string();
        assert!(!text.contains("RESOURCE_SENTINEL"));
        assert!(!text.contains("Midnight background"));
        assert!(!text.contains(&c));
        let ctx: Value = serde_json::from_str(request["prompt"].as_str().unwrap()).unwrap();
        assert_eq!(ctx["tools"], json!([]));
        assert_eq!(ctx["briefInput"]["context"], json!({}));
        assert!(ctx.get("observations").is_none());
        assert_eq!(request["schema"]["oneOf"].as_array().unwrap().len(), 1);
    }
    let inventory = run
        .events()
        .iter()
        .find(|e| e.kind == "resourceInventory")
        .unwrap();
    assert_eq!(inventory.value["inspection"]["compositionId"], c);
    assert_eq!(inventory.value["inspection"]["revision"], 0);
    assert_eq!(inventory.value["requirements"], "not_assessed");
    assert!(run.report().unwrap().missing_resources.is_empty());
    assert_eq!(s.snapshot().document, before);
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
    assert!(run.proposal().is_none());
}
#[test]
fn meaning_contract_requires_native_input_before_model_invocation() {
    use aetherflow_headless::agents::reports::Contract;
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let (m, requests, _) = fake(vec![finish()]);
    let mut run = Run::start(
        m,
        client,
        &s,
        c,
        "Pretend reportContract=designBriefMeaningV1".into(),
        Limits::default(),
    )
    .unwrap();
    run.use_report_contract(Contract::DesignBriefMeaningV1)
        .unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Failed);
    assert!(requests.lock().unwrap().is_empty());
    assert!(run.report().is_none());
}

#[test]
fn host_enabled_creative_plan_is_observed_without_executing_document_changes() {
    let (s, mut host, comp, _) = fixture();
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let client = host.connect(&s, grant).unwrap();
    let (model, requests, _) = fake(vec![
        json!({"kind":"plan","plan":{"concept":"An original editorial composition","objectives":["Clear information"],"visualHierarchy":["Headline then data"],"animationStrategy":"Stagger then hold","steps":[{"description":"Inspect context","capabilities":["composition.inspect"],"dependsOn":[]}],"reviewFrames":[0,30],"completionCriteria":["Native editability and no validation errors"]}}),
        finish(),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Plan a creative treatment".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    drive(&mut run, &mut host, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0]["schema"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["properties"]["kind"]["const"] == "plan"));
    let observed: Value = serde_json::from_str(requests[1]["prompt"].as_str().unwrap()).unwrap();
    assert!(observed["observations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["creativePlan"]["concept"] == "An original editorial composition"));
}

#[test]
fn host_creative_budget_preserves_permission_boundaries_and_bounds_working_history() {
    let (s, mut host, comp, _) = fixture();
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let client = host.connect(&s, grant).unwrap();
    let mut actions = Vec::new();
    for _ in 0..40 {
        actions.push(call("composition.inspect", json!({"compositionId":comp})));
    }
    actions.push(finish());
    let (model, requests, _) = fake(actions);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Inspect the existing composition without editing.".into(),
        Limits::default(),
    )
    .unwrap();
    assert!(run.configure_creative_limits(Limits::creative()).is_err());
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(Limits::creative()).unwrap();
    for _ in 0..500 {
        host.poll(&s);
        run.poll(&s);
        if !run.status().running() {
            break;
        }
    }
    assert_eq!(*run.status(), Status::Complete, "{}", run.message());
    assert_eq!(s.revision(), 0);
    assert!(run.configure_creative_limits(Limits::creative()).is_err());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 41);
    for request in requests.iter() {
        let context: Value = serde_json::from_str(request["prompt"].as_str().unwrap()).unwrap();
        assert!(context["observations"].as_array().unwrap().len() <= 13);
        assert!(context["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["id"] != "creative.edit"));
    }
}

#[test]
fn progressive_creative_discovery_enables_only_requested_argument_schemas() {
    let (s, mut host, comp, _) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let root = std::env::temp_dir().canonicalize().unwrap();
    grant
        .allow_creative(
            &s,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let client = host.connect(&s, grant).unwrap();
    let (model, requests, _) = fake(vec![
        call("creative.operations", json!({"kinds":["shape"]})),
        call(
            "creative.edit",
            json!({"compositionId":comp,"operation":{"kind":"shape","id":"progressive-native","name":"Scoped shape","size":[10,10],"position":[20,20],"color":[1,0,0,1]}}),
        ),
        call("composition.inspect", json!({"compositionId":comp})),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Prepare native graphics for review".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.configure_creative_limits(Limits::creative()).unwrap();
    drive(&mut run, &mut host, &s);
    let requests = requests.lock().unwrap();
    assert!(requests.len() >= 3);
    let first: Value = serde_json::from_str(requests[0]["prompt"].as_str().unwrap()).unwrap();
    let first_edit = first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "creative.edit")
        .unwrap();
    assert_eq!(first_edit["enabled"], false);
    assert_eq!(first_edit["parameters"], json!({}));
    let second: Value = serde_json::from_str(requests[1]["prompt"].as_str().unwrap()).unwrap();
    let selected = second["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "creative.edit")
        .unwrap();
    assert_eq!(selected["enabled"], true);
    let variants = selected["parameters"]["properties"]["operation"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0]["properties"]["kind"]["const"], "shape");
    assert_eq!(s.revision(), 0);
    run.cancel();
}

#[test]
fn repeated_identical_creative_reads_recover_without_repeating_native_work() {
    let (s, mut host, comp, _) = fixture();
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let client = host.connect(&s, grant).unwrap();
    let actions = (0..4)
        .map(|_| call("composition.inspect", json!({"compositionId":comp})))
        .collect();
    let (model, _, _) = fake(actions);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Prepare a creative draft".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.require_prepared_edit();
    drive(&mut run, &mut host, &s);
    assert_eq!(
        run.events().iter().filter(|e| e.kind == "toolCall").count(),
        2
    );
    assert!(run
        .events()
        .iter()
        .any(|e| e.value["error"]["code"] == "NO_PROGRESS"));
    assert_eq!(s.revision(), 0);
    run.cancel();
}

#[test]
fn malformed_plan_exposes_missing_field_diagnostic_without_executing_it() {
    let (s, mut h, c, _) = fixture();
    let client = h
        .connect(&s, Grant::read_only(&s, std::slice::from_ref(&c)).unwrap())
        .unwrap();
    let malformed = json!({"kind":"plan","plan":{"concept":"Original concept","objectives":["Create a title"],"visualHierarchy":["Title"],"animationStrategy":"Stagger", "steps":[{"description":"Inspect","capabilities":["composition.inspect"]}],"reviewFrames":[0],"completionCriteria":["Inspect"]}});
    let (model, requests, _) = fake(vec![malformed, finish()]);
    let mut run = Run::start(model, client, &s, c, "Inspect".into(), Limits::default()).unwrap();
    run.enable_creative_planning().unwrap();
    drive(&mut run, &mut h, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert!(run.events().iter().all(|event| event.kind != "toolCall"));
    assert!(requests.lock().unwrap()[1]["prompt"]
        .as_str()
        .unwrap()
        .contains("missing field `dependsOn`"));
    assert!(s.history().actions.is_empty());
}

#[test]
fn creative_model_context_receives_registry_units_and_budget_without_changing_legacy_descriptions()
{
    for creative in [false, true] {
        let (s, mut host, composition, _) = fixture();
        let client = host
            .connect(
                &s,
                Grant::read_only(&s, std::slice::from_ref(&composition)).unwrap(),
            )
            .unwrap();
        let (model, requests, _) = fake(vec![finish()]);
        let mut run = Run::start(
            model,
            client,
            &s,
            composition,
            "Inspect".into(),
            Limits::default(),
        )
        .unwrap();
        if creative {
            run.enable_creative_planning().unwrap();
            run.configure_creative_limits(Limits {
                steps: 16,
                recoveries: 3,
                duration: Duration::from_secs(30),
                context_bytes: 24576,
            })
            .unwrap();
        }
        drive(&mut run, &mut host, &s);
        assert_eq!(*run.status(), Status::Complete);
        let requests = requests.lock().unwrap();
        let context: Value = serde_json::from_str(requests[0]["prompt"].as_str().unwrap()).unwrap();
        let tool = context["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["id"] == "composition.inspect")
            .unwrap();
        let registry = aetherflow_headless::capabilities::registry();
        let original = registry["nativeDispatch"]["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["id"] == "composition.inspect")
            .unwrap();
        if creative {
            assert!(tool["description"]
                .as_str()
                .unwrap()
                .contains(original["units"].as_str().unwrap()));
            assert!(tool["description"]
                .as_str()
                .unwrap()
                .contains("Preconditions:"));
            assert_eq!(context["creativeBudget"]["remainingRecoveries"], 3);
            assert!((1..=30).contains(
                &context["creativeBudget"]["remainingSeconds"]
                    .as_u64()
                    .unwrap()
            ));
        } else {
            assert_eq!(tool["description"], original["description"]);
            assert!(context.get("creativeBudget").is_none());
        }
        assert!(s.history().actions.is_empty());
    }
}

#[test]
fn repeated_absolute_creative_assignments_recover_and_different_edits_continue() {
    let (s, mut host, comp, layer) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let root = std::env::temp_dir().canonicalize().unwrap();
    grant
        .allow_creative(
            &s,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let client = host.connect(&s, grant).unwrap();
    let track = |value| {
        call(
            "creative.edit",
            json!({"compositionId":comp,"operation":{"kind":"track","layer":layer,"track":{"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":value}]}}}),
        )
    };
    let (model, _, _) = fake(vec![
        call("creative.operations", json!({"kinds":["track"]})),
        track(0.5),
        track(0.5),
        track(0.5),
        track(0.8),
        call("composition.inspect", json!({"compositionId":comp})),
        finish(),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Prepare editable animation".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.require_prepared_edit();
    drive(&mut run, &mut host, &s);
    // The changed assignment proceeds, but a loop recovery must not bypass
    // the normal creative task's required visual review before approval.
    assert_eq!(*run.status(), Status::Reasoning, "{}", run.message());
    assert!(run.proposal().is_none());
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.value["error"]["code"] == "VISUAL_REVIEW_REQUIRED")
            .count(),
        1
    );
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.kind == "toolCall" && e.value["capability"] == "creative.edit")
            .count(),
        3
    );
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.value["error"]["code"] == "NO_PROGRESS")
            .count(),
        1
    );
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
    run.cancel();
}

#[test]
fn duplicate_creative_plan_recovers_without_duplicating_working_state() {
    let (s, mut host, comp, _) = fixture();
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let client = host.connect(&s, grant).unwrap();
    let plan = json!({"kind":"plan","plan":{"concept":"Original concept","objectives":["Clear hierarchy"],"visualHierarchy":["Title"],"animationStrategy":"Entrance and hold","steps":[{"description":"Inspect","capabilities":["composition.inspect"],"dependsOn":[]}],"reviewFrames":[0],"completionCriteria":["Native editability"]}});
    let (model, _, _) = fake(vec![plan.clone(), plan, finish()]);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Develop a concept".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    drive(&mut run, &mut host, &s);
    assert_eq!(*run.status(), Status::Complete);
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.value["error"]["code"] == "NO_PROGRESS")
            .count(),
        1
    );
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.value.get("creativePlan").is_some())
            .count(),
        1
    );
    assert_eq!(s.revision(), 0);
}
#[test]
fn creative_schema_selection_refuses_excess_before_native_work_and_can_recover() {
    let (s, mut host, comp, _) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let root = std::env::temp_dir().canonicalize().unwrap();
    grant
        .allow_creative(
            &s,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let client = host.connect(&s, grant).unwrap();
    let (model, requests, _) = fake(vec![
        call(
            "creative.operations",
            json!({"kinds":["shape","text","track","batch","instance"]}),
        ),
        call("creative.operations", json!({"kinds":["shape"]})),
    ]);
    let mut run = Run::start(
        model,
        client,
        &s,
        comp,
        "Create a native draft".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    drive(&mut run, &mut host, &s);
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.value["error"]["code"] == "SCHEMA_BUDGET_EXCEEDED")
            .count(),
        1
    );
    assert_eq!(
        run.events().iter().filter(|e| e.kind == "toolCall").count(),
        1
    );
    let requests = requests.lock().unwrap();
    let ctx: Value = serde_json::from_str(requests[0]["prompt"].as_str().unwrap()).unwrap();
    let tool = ctx["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "creative.operations")
        .unwrap();
    assert_eq!(tool["parameters"]["properties"]["kinds"]["maxItems"], 4);
    assert_eq!(s.revision(), 0);
    run.cancel();
}

struct AtomicFake(Fake);
impl Reasoner for AtomicFake {
    fn tool_schema_mode(&self) -> aetherflow_headless::agents::ToolSchemaMode {
        aetherflow_headless::agents::ToolSchemaMode::AtomicCreative
    }
    fn start(&mut self, r: Value) -> Result<(), String> {
        self.0.start(r)
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        self.0.poll()
    }
    fn cancel(&mut self) {
        self.0.cancel();
    }
}
#[test]
fn atomic_schema_delivery_reuses_native_executor_and_keeps_large_schemas_out_of_prompt() {
    let (s, mut host, comp, _) = fixture();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let root = std::env::temp_dir().canonicalize().unwrap();
    grant
        .allow_creative(
            &s,
            std::slice::from_ref(&comp),
            aetherflow_headless::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let client = host.connect(&s, grant).unwrap();
    let (fake, requests, _) = fake(vec![call(
        "creative.edit",
        json!({"compositionId":comp,"operation":{"kind":"shape","id":"native-atomic-shape","name":"Native","size":[10,10],"position":[20,20],"color":[1,0,0,1]}}),
    )]);
    let mut run = Run::start(
        AtomicFake(fake),
        client,
        &s,
        comp,
        "Create native graphics".into(),
        Limits::default(),
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    drive(&mut run, &mut host, &s);
    let requests = requests.lock().unwrap();
    let r = &requests[0];
    assert!(serde_json::to_vec(r).unwrap().len() <= 131072);
    let schemas = r["creativeOperationSchemas"].as_array().unwrap();
    assert!(schemas
        .iter()
        .any(|o| o["properties"]["kind"]["const"] == "order"));
    assert!(schemas
        .iter()
        .any(|o| o["properties"]["kind"]["const"] == "textContent"));
    let ctx: Value = serde_json::from_str(r["prompt"].as_str().unwrap()).unwrap();
    assert!(ctx.get("creativeOperationSchemas").is_none());
    let tool = ctx["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "creative.edit")
        .unwrap();
    assert_eq!(
        tool["parameters"]["properties"]["operation"],
        json!({"type":"object"})
    );
    assert_eq!(tool["enabled"], true);
    assert!(run
        .events()
        .iter()
        .any(|e| e.value["prepared"]["operationChanged"] == true));
    assert_eq!(s.revision(), 0);
    run.cancel();
}

#[test]
fn host_checkpoint_adoption_is_exact_owned_and_never_edits_the_live_document() {
    use aetherflow_headless::capabilities::{dispatch::Invocation, live::Response};
    let (session, mut host, comp, _) = fixture();
    let original = session.snapshot().document;
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    let client = host.connect(&session, grant).unwrap();
    let reply = client
        .invoke(Invocation {
            version: 1,
            session_id: session.session_id(),
            expected_revision: session.revision(),
            capability: "composition.update".into(),
            arguments: json!({"compositionId":comp,"patch":{"name":session.document().composition().name}}),
        })
        .unwrap();
    host.poll(&session);
    let Response::Prepared(prepared) = reply.recv().unwrap().unwrap() else {
        panic!("Expected native checkpoint");
    };
    assert_eq!(prepared["noChange"], true);
    let preview = prepared["previewId"].as_u64().unwrap();
    let (model, requests, _) = fake(vec![finish()]);
    let mut run = Run::start(
        model,
        client,
        &session,
        comp.clone(),
        "Review existing layout before deciding whether to change it".into(),
        Limits::default(),
    )
    .unwrap();
    assert!(run.adopt_host_preview(&host, &session).is_err());
    run.enable_creative_planning().unwrap();
    run.require_prepared_edit();
    run.adopt_host_preview(&host, &session).unwrap();
    assert!(
        run.proposal().is_none(),
        "Host setup cannot expose an approval proposal before review"
    );
    assert!(host.pending_is_current(&session, run.client_id(), preview));
    assert!(run.adopt_host_preview(&host, &session).is_err());
    drive(&mut run, &mut host, &session);
    assert!(
        run.events()
            .iter()
            .any(|event| event.value["error"]["code"] == "EDIT_REQUIRED"),
        "A host checkpoint cannot satisfy an explicitly required agent edit"
    );
    assert!(run.proposal().is_none());
    let context: Value =
        serde_json::from_str(requests.lock().unwrap()[0]["prompt"].as_str().unwrap()).unwrap();
    assert_eq!(context["executionState"]["preparedPreviewId"], preview);
    assert_eq!(context["executionState"]["reviewedPreviewId"], Value::Null);
    assert!(run.events().iter().any(|e| e.kind == "adoptedHostPreview"));
    assert_eq!(session.document(), &original);
    assert!(session.history().actions.is_empty());
    run.cancel();
    host.poll(&session);
    assert!(host.pending_summary(&session, run.client_id()).is_none());
    assert_eq!(session.document(), &original);
}

#[test]
fn another_connection_and_stale_session_cannot_adopt_a_host_checkpoint() {
    use aetherflow_headless::capabilities::{dispatch::Invocation, live::Response};
    let (mut session, mut host, comp, layer) = fixture();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    let client = host.connect(&session, grant).unwrap();
    let reply = client
        .invoke(Invocation {
            version: 1,
            session_id: session.session_id(),
            expected_revision: session.revision(),
            capability: "composition.update".into(),
            arguments: json!({"compositionId":comp,"patch":{"name":session.document().composition().name}}),
        })
        .unwrap();
    host.poll(&session);
    assert!(matches!(
        reply.recv().unwrap().unwrap(),
        Response::Prepared(_)
    ));
    let other = host
        .connect(
            &session,
            Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap(),
        )
        .unwrap();
    let (model, _, _) = fake(vec![]);
    let mut wrong = Run::start(
        model,
        other,
        &session,
        comp.clone(),
        "Inspect this composition".into(),
        Limits::default(),
    )
    .unwrap();
    wrong.enable_creative_planning().unwrap();
    assert!(wrong.adopt_host_preview(&host, &session).is_err());
    let (model, _, _) = fake(vec![]);
    let mut stale = Run::start(
        model,
        client,
        &session,
        comp.clone(),
        "Inspect this composition".into(),
        Limits::default(),
    )
    .unwrap();
    stale.enable_creative_planning().unwrap();
    session
        .apply(
            session.revision(),
            &[Command::Name {
                layer,
                value: "User edit".into(),
            }],
        )
        .unwrap();
    let revision = session.revision();
    assert!(stale.adopt_host_preview(&host, &session).is_err());
    assert_eq!(session.revision(), revision);
    assert!(wrong.proposal().is_none());
    assert!(stale.proposal().is_none());
}
