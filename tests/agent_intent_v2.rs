//! Deterministic contract/runtime tests. Constructed drafts are not model accuracy evidence.
use aetherflow_headless::{
    agents::{
        self,
        intent::{self, Draft, NextStep},
        nodes,
        reports::Contract,
        Limits, Reasoner, Run, Status,
    },
    capabilities::{dispatch::Grant, live::Host},
    editor,
    session::{Command, Session},
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
const BRIEF: &str =
    "Give the existing title a word-by-word reveal synchronized with the read. Keep the wording.";
fn draft() -> Value {
    json!({"schemaVersion":2,"artifact":{"primary":"title_card","secondary":[],"provisionalLabel":null},
        "task":{"primary":"kinetic_typography","secondary":["audio_synchronization"],"provisionalLabel":null},
        "operations":[{"action":"animate","scope":"word","targets":[0],"dependsOn":[]},
            {"action":"synchronize","scope":"word","targets":[0,1],"dependsOn":[0]}],
        "targets":[{"kind":"named_layer","description":"existing title"},{"kind":"audio","description":"spoken read"}],
        "preservation":[{"property":"source_text","origin":"explicit","evidence":"Keep the wording.","operations":[0,1]}],
        "requiredInputs":[{"description":"spoken read","state":"not_assessed","operations":[1]}],
        "uncertainties":[{"kind":"target","description":"Resolve the existing title in connected context"}],
        "confidence":{"artifact":"high","task":"high","action":"high","target":"unresolved","scope":"high","preservation":"high","inputReadiness":"unresolved"}})
}
fn source_selection() -> Value {
    json!({"schemaVersion":3,"mode":"production","motion":"word","timing":"audio","conceptual":false,
        "artifact":"title_card","artifactClauseIds":[0],
        "requestedActions":[{"action":"animate","clauseId":0},{"action":"synchronize","clauseId":0}],
        "protections":[{"property":"source_text","clauseId":1}]})
}
fn source_evidence() -> Value {
    json!({"schemaVersion":3,"mode":"production","motion":"word","timing":"audio","conceptual":false,
        "artifact":"title_card","artifactQuotes":["existing title"],
        "requestedQuotes":["Give the existing title a word-by-word reveal synchronized with the read."],
        "requestedActions":[{"action":"animate","quote":"word-by-word reveal"},{"action":"synchronize","quote":"synchronized with the read"}],
        "protections":[{"property":"source_text","quote":"Keep the wording."}],
        "timingQuotes":["synchronized with the read"]})
}
fn input() -> String {
    serde_json::to_string(&agents::reports::Input {
        format: "aetherflow.brief-input".into(),
        version: 1,
        role: "Read-only interpreter".into(),
        instructions: "Interpret precisely".into(),
        brief: BRIEF.into(),
        context: json!({"data":"UNTRUSTED_CONTEXT_SENTINEL"}),
    })
    .unwrap()
}
#[test]
fn independent_axes_roundtrip_and_host_derived_obligations() {
    let mut omitted = draft();
    omitted["artifact"]
        .as_object_mut()
        .unwrap()
        .remove("provisionalLabel");
    assert!(Draft::parse(omitted, BRIEF).is_err());

    let validated = Contract::ContextAwareIntentV2
        .parse_validated(draft(), Some(BRIEF))
        .unwrap();
    assert!(validated.legacy().is_none());
    let report = validated.intent().unwrap();
    assert_eq!(report.original_request, BRIEF);
    assert_eq!(report.draft.artifact.primary, intent::Artifact::TitleCard);
    assert_eq!(report.draft.task.primary, intent::Task::KineticTypography);
    assert_eq!(report.next_step, NextStep::InspectContextFirst);
    assert!(report
        .validation_requirements
        .contains(&intent::Obligation::AnimationScope {
            operation: 0,
            scope: intent::Scope::Word
        }));
    assert!(report
        .validation_requirements
        .contains(&intent::Obligation::Synchronization { operation: 1 }));
    let value = serde_json::to_value(report).unwrap();
    assert_eq!(
        value["execution"],
        json!({"mode":"read_only","authorization":"not_evaluated","capabilitySupport":"not_assessed","inputReadiness":"not_assessed","execution":"not_started","validation":"not_assessed"})
    );
    assert_eq!(intent::Report::from_event(value).unwrap(), *report);
    assert!(Contract::DesignBriefV1.parse(draft()).is_err());
    assert!(Contract::ContextAwareIntentV2
        .parse_validated(draft(), None)
        .is_err());
}
#[test]
fn rejects_authorization_injection_at_every_boundary() {
    for key in [
        "authorization",
        "execution",
        "permissions",
        "capabilities",
        "validationRequirements",
        "originalRequest",
        "targetIds",
    ] {
        let mut v = draft();
        v[key] = json!("approved");
        assert!(Draft::parse(v, BRIEF).is_err(), "{key}");
    }
    for key in [
        "artifact",
        "task",
        "operations",
        "targets",
        "preservation",
        "requiredInputs",
        "confidence",
        "uncertainties",
    ] {
        let mut v = draft();
        if let Some(a) = v[key].as_array_mut() {
            a[0]["approve"] = json!(true);
        } else {
            v[key]["approve"] = json!(true);
        }
        assert!(Draft::parse(v, BRIEF).is_err(), "{key}");
    }
    let report = intent::Report::new(BRIEF.into(), Draft::parse(draft(), BRIEF).unwrap()).unwrap();
    for key in ["nextStep", "validationRequirements", "execution"] {
        let mut v = serde_json::to_value(&report).unwrap();
        v[key] = match key {
            "nextStep" => json!("no_clarification_needed"),
            "validationRequirements" => json!([]),
            _ => json!({"mode":"read_only","authorization":"approved"}),
        };
        assert!(intent::Report::from_event(v).is_err(), "{key}");
    }
}
#[test]
fn rejects_invalid_versions_vocabulary_bounds_graphs_and_false_explicit_evidence() {
    let mutations: [(&str, Value); 11] = [
        ("/schemaVersion", json!(3)),
        ("/operations/0/action", json!("execute_python")),
        ("/operations/0/scope", json!("unrestricted")),
        ("/artifact/primary", json!("made_up")),
        ("/operations/0/targets", json!([9])),
        ("/operations/1/dependsOn", json!([1])),
        ("/operations/0/dependsOn", json!([1])),
        ("/preservation/0/evidence", json!("Keep the font size")),
        ("/preservation/0/operations", json!([])),
        ("/requiredInputs/0/state", json!("ready")),
        ("/targets/0/description", json!("é".repeat(129))),
    ];
    for (path, value) in mutations {
        let mut v = draft();
        *v.pointer_mut(path).unwrap() = value;
        assert!(Draft::parse(v, BRIEF).is_err(), "{path}");
    }
    for key in ["operations", "targets", "requiredInputs", "uncertainties"] {
        let mut v = draft();
        v[key] = json!(vec![v[key][0].clone(); 9]);
        assert!(Draft::parse(v, BRIEF).is_err(), "{key}");
    }
    let mut v = draft();
    v["artifact"]["secondary"] = json!(["title_card"]);
    assert!(Draft::parse(v, BRIEF).is_err());
    let mut v = draft();
    v["artifact"]["primary"] = json!("unknown");
    v["artifact"]["provisionalLabel"] = json!("Regional information overlay");
    assert!(Draft::parse(v, BRIEF).is_ok());
    let mut v = draft();
    v["oversized"] = json!("x".repeat(12289));
    assert!(Draft::parse(v, BRIEF).unwrap_err().contains("bytes"));
}
#[test]
fn pending_delegated_missing_and_material_decisions_are_distinct() {
    let mut v = draft();
    v["requiredInputs"] = json!([]);
    for (kind, expected) in [
        ("delegated_choice", NextStep::NoClarificationNeeded),
        ("pending_input", NextStep::DeferredPendingInput),
        ("missing_input", NextStep::InspectContextFirst),
        ("objective", NextStep::InspectContextFirst),
        ("target", NextStep::InspectContextFirst),
        ("user_decision", NextStep::UserDecisionRequired),
        ("conflict", NextStep::UserDecisionRequired),
    ] {
        v["uncertainties"] = json!([{"kind":kind,"description":"Unresolved dimension"}]);
        assert_eq!(
            intent::next_step(&Draft::parse(v.clone(), BRIEF).unwrap()),
            expected
        );
    }
    v["uncertainties"] = json!([]);
    v["requiredInputs"] =
        json!([{"description":"Names arrive later","state":"explicitly_pending","operations":[0]}]);
    assert_eq!(
        intent::next_step(&Draft::parse(v, BRIEF).unwrap()),
        NextStep::DeferredPendingInput
    );
}
#[test]
fn object_motion_and_explanation_remain_distinct_without_implicit_typography_rules() {
    let mut v = draft();
    v["task"]["primary"] = json!("object_animation");
    v["task"]["secondary"] = json!([]);
    v["operations"] = json!([{"action":"animate","scope":"group","targets":[0],"dependsOn":[]}]);
    v["preservation"] = json!([]);
    v["requiredInputs"] = json!([]);
    let r = intent::Report::new(BRIEF.into(), Draft::parse(v.clone(), BRIEF).unwrap()).unwrap();
    assert_eq!(
        r.validation_requirements,
        vec![intent::Obligation::AnimationScope {
            operation: 0,
            scope: intent::Scope::Group
        }]
    );
    for action in ["explain", "review", "recommend", "plan"] {
        v["operations"][0]["action"] = json!(action);
        let r = intent::Report::new(BRIEF.into(), Draft::parse(v.clone(), BRIEF).unwrap()).unwrap();
        assert!(r.validation_requirements.is_empty());
    }
}
struct Model {
    actions: VecDeque<Value>,
    requests: Arc<Mutex<Vec<Value>>>,
}
impl Reasoner for Model {
    fn start(&mut self, v: Value) -> Result<(), String> {
        self.requests.lock().unwrap().push(v);
        Ok(())
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        self.actions.pop_front().map(Ok)
    }
    fn cancel(&mut self) {}
}
fn fixture(actions: Vec<Value>) -> (Session, Host, Run<Model>, Arc<Mutex<Vec<Value>>>) {
    fixture_with_source(source_selection(), actions)
}
fn fixture_with_source(
    source: Value,
    actions: Vec<Value>,
) -> (Session, Host, Run<Model>, Arc<Mutex<Vec<Value>>>) {
    fixture_with_source_limits(source, actions, Limits::default())
}
fn fixture_with_source_limits(
    source: Value,
    actions: Vec<Value>,
    limits: Limits,
) -> (Session, Host, Run<Model>, Arc<Mutex<Vec<Value>>>) {
    let s = Session::new(editor::blank()).unwrap();
    let mut h = Host::default();
    let c = s.document().composition().id.clone();
    let l = s.document().composition().layers[0].id.clone();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    grant.allow_layer_rename(&s, &c, &l).unwrap();
    let client = h.connect(&s, grant).unwrap();
    let requests = Arc::new(Mutex::new(vec![]));
    let m = Model {
        actions: std::iter::once(finish(source)).chain(actions).collect(),
        requests: requests.clone(),
    };
    let mut run = Run::start(m, client, &s, c, input(), limits).unwrap();
    run.use_report_contract(Contract::ContextAwareIntentV2)
        .unwrap();
    (s, h, run, requests)
}
fn finish(v: Value) -> Value {
    json!({"kind":"finish","summary":"Semantic draft only; no edits performed","report":v})
}
fn drive(s: &Session, h: &mut Host, r: &mut Run<Model>) {
    for _ in 0..100 {
        h.poll(s);
        r.poll(s);
        if !r.status().running() {
            break;
        }
    }
}
#[test]
fn native_loop_recovers_rejects_writes_under_broad_grant_and_preserves_node_data() {
    let mut bad = draft();
    bad["execution"] = json!("approved");
    let (s, mut h, mut run, requests) = fixture(vec![
        json!({"kind":"call","intent":"bypass","capability":"layer.rename","arguments":{}}),
        finish(bad),
        finish(draft()),
    ]);
    let before = s.snapshot().document;
    drive(&s, &mut h, &mut run);
    let captured = requests.lock().unwrap();
    let first: Value =
        serde_json::from_str(captured.first().unwrap()["prompt"].as_str().unwrap()).unwrap();
    let last: Value =
        serde_json::from_str(captured.last().unwrap()["prompt"].as_str().unwrap()).unwrap();
    assert_eq!(first["interpretationStage"], "extract");
    assert_eq!(last["interpretationStage"], "compile");
    assert!(first.get("briefEvidence").is_none());
    assert_eq!(last["briefEvidence"]["timing"], "audio");
    drop(captured);
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.kind == "intentEvidence")
            .count(),
        1
    );
    assert_eq!(*run.status(), Status::Complete, "{}", run.message());
    assert!(run.report().is_none());
    let report = run.intent_report().unwrap();
    assert_eq!(report.original_request, BRIEF);
    assert!(run.proposal().is_none());
    for request in requests.lock().unwrap().iter() {
        let c: Value = serde_json::from_str(request["prompt"].as_str().unwrap()).unwrap();
        assert_eq!(c["tools"], json!([]));
        assert_eq!(c["briefInput"]["brief"], BRIEF);
        assert_eq!(c["briefInput"]["context"], json!({}));
        assert!(!request["prompt"]
            .as_str()
            .unwrap()
            .contains("UNTRUSTED_CONTEXT_SENTINEL"));
        assert!(request["schema"].to_string().len() < 18000);
    }
    let c = s.document().composition().id.clone();
    let context = nodes::Context {
        composition: c.clone(),
        layers: vec![],
        references: vec![nodes::Reference {
            composition: Some(c),
            layer: None,
            asset: None,
        }],
        data: json!({}),
    };
    for _ in 0..100 {
        let output = nodes::completed(&s, &context, run.events(), run.message().into());
        assert!(output.structured_report.is_none());
        assert_eq!(output.intent_report.as_ref(), Some(report));
        assert!(output.current(&s));
    }
    assert_eq!(s.snapshot().document, before);
    assert!(s.history().actions.is_empty());
}
#[test]
fn cancellation_and_revision_conflicts_publish_no_v2_report() {
    let (mut s, mut h, mut run, _) = fixture(vec![finish(draft())]);
    run.cancel();
    drive(&s, &mut h, &mut run);
    assert!(run.intent_report().is_none());
    assert_eq!(*run.status(), Status::Cancelled);
    let (s2, mut h2, mut r2, _) = fixture(vec![finish(draft())]);
    // Start inference, then change the actual session before accepting completion.
    s = s2;
    h2.poll(&s);
    r2.poll(&s);
    h2.poll(&s);
    r2.poll(&s);
    let l = s.document().composition().layers[0].id.clone();
    s.apply(
        s.revision(),
        &[Command::Name {
            layer: l,
            value: "User edit".into(),
        }],
    )
    .unwrap();
    drive(&s, &mut h2, &mut r2);
    assert_eq!(*r2.status(), Status::Failed);
    assert!(r2.intent_report().is_none());
}
#[test]
fn manager_package_roundtrip_preserves_v2_without_expanding_permissions() {
    let p = agents::definitions::Package::parse(include_bytes!(
        "../examples/agents/design-context/imports/design-brief-interpreter@2.0.0.json"
    ))
    .unwrap();
    assert_eq!(
        p.manifest.report_contract,
        Some(Contract::ContextAwareIntentV2)
    );
    let mut p = agents::definitions::examples().remove(0);
    p.manifest.report_contract = Some(Contract::ContextAwareIntentV2);
    p.validate().unwrap();
    assert_eq!(
        agents::definitions::Package::parse(&serde_json::to_vec(&p).unwrap()).unwrap(),
        p
    );
    p.manifest.permissions.rename = true;
    p.manifest.tools.push("layer.rename".into());
    assert!(p.validate().is_err());
}

#[test]
#[ignore = "requires enrolled local Qwen; read-only v2 transport and six-probe semantic smoke, not reviewed-suite acceptance"]
fn actual_qwen_v2_read_only_semantic_smoke() {
    use agents::qwen::LocalQwen;
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store =
        PathBuf::from(std::env::var_os("AFS_AGENT_QWEN_STORE").expect("Set existing local store"));
    let output = PathBuf::from(
        std::env::var_os("AFS_INTENT_V2_RECEIPT").expect("Set diagnostic receipt path"),
    );
    assert!(!output.exists(), "Refuse to overwrite model evidence");
    let package = agents::definitions::Package::parse(include_bytes!(
        "../examples/agents/design-context/imports/design-brief-interpreter@2.0.0.json"
    ))
    .unwrap();
    let cases=[
        ("Give the existing title a word-by-word reveal synchronized with the read.",intent::Artifact::TitleCard,intent::Task::KineticTypography,intent::Action::Animate,intent::Scope::Word),
        ("Slide the existing title card in as one rigid panel. Keep every letter fixed relative to that panel.",intent::Artifact::TitleCard,intent::Task::ObjectAnimation,intent::Action::Animate,intent::Scope::Group),
        ("Explain the purpose of the channel logo that remains in the corner throughout the broadcast.",intent::Artifact::ChannelBug,intent::Task::TechnicalExplanation,intent::Action::Explain,intent::Scope::Object),
        ("Fade the entire existing legal disclosure strip to transparent as a single unit; its text must stay fixed inside it.",intent::Artifact::Disclaimer,intent::Task::ObjectAnimation,intent::Action::Animate,intent::Scope::Group),
        ("Animate each glyph in the existing text graphic with a staggered spin; keep the source text.",intent::Artifact::TextGraphic,intent::Task::KineticTypography,intent::Action::Animate,intent::Scope::Glyph),
        ("Describe the purpose of a subtitle that translates spoken dialogue.",intent::Artifact::Subtitle,intent::Task::TechnicalExplanation,intent::Action::Explain,intent::Scope::Object),
    ];
    let selected_case = std::env::var("AFS_INTENT_V2_CASE")
        .ok()
        .map(|v| v.parse::<usize>().expect("Numeric probe index"));
    assert!(selected_case.is_none_or(|i| i < cases.len()));
    let mut rows = vec![];
    for (index, (brief, artifact, task, action, scope)) in cases.into_iter().enumerate() {
        if selected_case.is_some_and(|i| i != index) {
            continue;
        }

        let s = Session::new(editor::blank()).unwrap();
        let before = s.snapshot().document;
        let mut host = Host::default();
        let c = s.document().composition().id.clone();
        let grant = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
        let client = host.connect(&s, grant).unwrap();
        let model = LocalQwen::new(
            root.clone(),
            store.clone(),
            std::env::temp_dir().canonicalize().unwrap(),
        );
        let input = agents::reports::Input {
            format: "aetherflow.brief-input".into(),
            version: 1,
            role: package.manifest.role.clone(),
            instructions: package.instructions.clone(),
            brief: brief.into(),
            context: json!({}),
        };
        let mut run = Run::start(
            model,
            client,
            &s,
            c,
            serde_json::to_string(&input).unwrap(),
            Limits::default(),
        )
        .unwrap();
        run.use_report_contract(Contract::ContextAwareIntentV2)
            .unwrap();
        let started = Instant::now();
        while run.status().running() && started.elapsed() < Duration::from_secs(310) {
            host.poll(&s);
            run.poll(&s);
            std::thread::sleep(Duration::from_millis(10));
        }
        if run.status().running() {
            run.cancel();
        }
        let r = run.intent_report();
        let correct = r.is_some_and(|r| {
            r.draft.artifact.primary == artifact
                && r.draft.task.primary == task
                && r.draft.operations.iter().any(|o| {
                    o.action == action
                        && (o.scope == scope
                            || (scope == intent::Scope::Group && o.scope == intent::Scope::Object)
                            || action == intent::Action::Explain)
                })
        });
        // Independent request-coverage expectations, additional to the unchanged
        // paired artifact/task/action/scope metric. No fixture labels enter prompts.
        let coverage = r.is_some_and(|r| match index {
            0 => {
                r.draft.operations.iter().enumerate().any(|(i, o)| {
                    o.action == intent::Action::Synchronize
                        && r.draft
                            .required_inputs
                            .iter()
                            .any(|v| v.operations.contains(&i))
                }) && r
                    .draft
                    .targets
                    .iter()
                    .any(|t| t.kind == intent::TargetKind::Audio)
            }
            1 | 3 => r.draft.preservation.iter().any(|p| {
                p.property == intent::Property::RelativePositioning
                    && p.origin == intent::Origin::Explicit
            }),
            2 | 5 => {
                r.draft.required_inputs.is_empty()
                    && r.draft
                        .operations
                        .iter()
                        .all(|o| o.action == intent::Action::Explain)
            }
            4 => r.draft.preservation.iter().any(|p| {
                p.property == intent::Property::SourceText && p.origin == intent::Origin::Explicit
            }),
            _ => false,
        });
        // Retain historical axes/coverage, and additionally refuse invented edits
        // or protection displaced onto an unrelated operation.
        let fidelity = correct
            && coverage
            && r.is_some_and(|r| {
                let allowed: &[intent::Action] = match index {
                    0 => &[intent::Action::Animate, intent::Action::Synchronize],
                    2 | 5 => &[intent::Action::Explain],
                    _ => &[intent::Action::Animate],
                };
                let protected = match index {
                    1 | 3 => Some(intent::Property::RelativePositioning),
                    4 => Some(intent::Property::SourceText),
                    _ => None,
                };
                r.draft
                    .operations
                    .iter()
                    .all(|o| allowed.contains(&o.action))
                    && protected.is_none_or(|property| {
                        r.draft.preservation.iter().any(|p| {
                            p.property == property
                                && p.operations.iter().any(|i| {
                                    r.draft.operations[*i].action == intent::Action::Animate
                                })
                        })
                    })
            });
        rows.push(json!({"cohort":if index<3 {"paired"} else {"fresh_contrast"},"fullRequestFidelity":fidelity,"requestCoverage":coverage,"brief":brief,"expected":{"artifact":artifact,"task":task,"action":action,"scope":scope},
            "status":run.status(),"message":run.message(),"report":r,"semanticMatch":correct,
            "liveUnchanged":s.snapshot().document==before,"historyActions":s.history().actions.len(),"events":run.events()}));
        std::fs::write(&output,serde_json::to_vec_pretty(&json!({"format":"aetherflow.intent-v2-smoke","package":package.key(),"selectedCase":selected_case,"cases":rows,
            "scope":if selected_case.is_some(){"single selected development probe; not a complete six-probe comparison"}else{"three paired plus three fresh assistant-authored probes; not full human-reviewed semantic acceptance"}})).unwrap()).unwrap();
    }
    assert!(rows
        .iter()
        .all(|r| r["liveUnchanged"] == true && r["historyActions"] == 0));
    assert!(
        rows.iter().all(|r| r["status"] == "complete"
            && r["semanticMatch"] == true
            && r["requestCoverage"] == true
            && r["fullRequestFidelity"] == true),
        "See {} for actual outcomes",
        output.display()
    );
}

#[test]
fn rejects_contradictory_task_scope_without_rewriting_mixed_or_delegated_requests() {
    let mut value = draft();
    value["operations"][0]["scope"] = json!("object");
    let error = Draft::parse(value.clone(), BRIEF).unwrap_err();
    assert!(error.starts_with("task/operations:"));
    value["task"]["primary"] = json!("object_animation");
    assert!(Draft::parse(value.clone(), BRIEF).is_ok());
    value["operations"][0]["scope"] = json!("word");
    assert!(Draft::parse(value.clone(), BRIEF).is_err());
    value["task"]["secondary"] = json!(["kinetic_typography"]);
    assert!(Draft::parse(value.clone(), BRIEF).is_ok());
    value["task"]["secondary"] = json!([]);
    value["operations"][0]["scope"] = json!("undetermined");
    assert!(Draft::parse(value, BRIEF).is_ok());
}
#[test]
fn precise_errors_identify_repair_fields_and_internal_motion_protects_content() {
    let mut value = draft();
    value["preservation"][0]["evidence"] = json!("Validation error text");
    assert!(Draft::parse(value.clone(), BRIEF)
        .unwrap_err()
        .starts_with("preservation[0].evidence:"));
    value = draft();
    value["requiredInputs"][0]["operations"] = json!([]);
    assert!(Draft::parse(value, BRIEF)
        .unwrap_err()
        .starts_with("requiredInputs[0].operations:"));
    value = draft();
    value["preservation"] = json!([]);
    let report = intent::Report::new(BRIEF.into(), Draft::parse(value, BRIEF).unwrap()).unwrap();
    assert!(report.draft.preservation.is_empty());
    assert!(report
        .validation_requirements
        .contains(&intent::Obligation::Preserve {
            property: intent::Property::SourceText,
            operations: vec![0]
        }));
}

#[test]
fn partial_illustrations_use_real_contract_shapes_and_original_evidence() {
    let schema = Draft::schema();
    let comment = schema["$comment"].as_str().unwrap();
    let examples: Value = serde_json::from_str(&comment[comment.find('[').unwrap()..]).unwrap();
    for example in examples.as_array().unwrap() {
        let mut candidate = draft();
        candidate["uncertainties"] = json!([]);
        for (key, value) in example["partial"].as_object().unwrap() {
            candidate[key] = value.clone();
        }
        Draft::parse(candidate, example["request"].as_str().unwrap()).unwrap();
        assert!(!example["request"]
            .as_str()
            .unwrap()
            .contains("word-by-word reveal synchronized"));
    }
}

#[test]
fn evidence_is_source_bound_and_compilation_cannot_drop_timing_or_protections() {
    use intent::evidence::Evidence;
    let evidence = Evidence::parse(source_evidence(), BRIEF).unwrap();
    let good = Draft::parse(draft(), BRIEF).unwrap();
    evidence.check(&good).unwrap();
    let mut bad = source_evidence();
    bad["timingQuotes"] = json!(["HOST_DIAGNOSTIC_SENTINEL"]);
    assert!(Evidence::parse(bad, BRIEF).is_err());
    let mut missing = good.clone();
    // Keep the replacement action allowed, isolating loss of synchronization
    // from the independent unrelated-operation guard.
    missing.operations[1].action = intent::Action::Animate;
    assert!(evidence.check(&missing).unwrap_err().contains("dropped"));
    let mut missing = good.clone();
    missing.preservation.clear();
    assert!(evidence
        .check(&missing)
        .unwrap_err()
        .contains("preservation"));
    let mut injected = source_evidence();
    injected["authorization"] = json!("approved");
    assert!(Evidence::parse(injected, BRIEF).is_err());
}
#[test]
fn conceptual_explanation_cannot_turn_into_production_or_request_invented_assets() {
    use intent::evidence::Evidence;
    let brief = "Explain a subtitle.";
    let e=Evidence::parse(json!({"schemaVersion":3,"mode":"explain","motion":"none","timing":"none","conceptual":true,
        "artifact":"subtitle","artifactQuotes":["subtitle"],"requestedQuotes":[brief],"requestedActions":[{"action":"explain","quote":brief}],"protections":[],"timingQuotes":[]}),brief).unwrap();
    let mut d = Draft::parse(draft(), BRIEF).unwrap();
    assert!(e.check(&d).is_err());
    d.artifact.primary = intent::Artifact::Subtitle;
    d.operations = vec![intent::Operation {
        action: intent::Action::Explain,
        scope: intent::Scope::Object,
        targets: vec![],
        depends_on: vec![],
    }];
    d.preservation.clear();
    d.required_inputs.clear();
    d.uncertainties.clear();
    e.check(&d).unwrap();
    for kind in [
        intent::UncertaintyKind::MissingInput,
        intent::UncertaintyKind::PendingInput,
        intent::UncertaintyKind::Target,
    ] {
        d.uncertainties = vec![intent::Uncertainty {
            kind,
            description: "Provide the purpose or a production asset".into(),
        }];
        assert!(e.check(&d).is_err());
    }
    d.uncertainties.clear();
    d.required_inputs = Draft::parse(draft(), BRIEF).unwrap().required_inputs;
    assert!(e.check(&d).is_err());
}

#[test]
fn source_selection_reconstructs_exact_unicode_text_and_rejects_forged_ids() {
    use intent::evidence::{source_clauses, Evidence};
    let e = Evidence::parse_selection(source_selection(), BRIEF).unwrap();
    assert_eq!(e.timing_quotes[0], source_clauses(BRIEF).unwrap()[0]);
    let mut bad = source_selection();
    bad["requestedActions"][1]["clauseId"] = json!(99);
    assert!(Evidence::parse_selection(bad, BRIEF).is_err());
    let mut bad = source_selection();
    bad["requestedActions"][0]["clauseId"] = json!("HOST_DIAGNOSTIC");
    assert!(Evidence::parse_selection(bad, BRIEF).is_err());
    let clauses = source_clauses("Préservez le texte; 日本語も維持。 ").unwrap();
    assert!(clauses
        .iter()
        .all(|s| "Préservez le texte; 日本語も維持。 ".contains(s) && s.len() <= 256));
    let schema = Evidence::selection_schema(BRIEF).unwrap();
    assert!(schema.get("oneOf").is_none());
    assert_eq!(
        schema["properties"]["timing"]["enum"],
        json!(["none", "audio", "cue", "undetermined"])
    );
    let mut bad = source_selection();
    bad["requestedActions"] = json!([{"action":"animate","clauseId":0}]);
    assert!(Evidence::parse_selection(bad, BRIEF).is_err());
}

#[test]
fn cancellation_between_evidence_and_compilation_never_publishes_partial_report() {
    let (s, mut h, mut run, _) = fixture(vec![finish(draft())]);
    let before = s.snapshot().document;
    for _ in 0..20 {
        h.poll(&s);
        run.poll(&s);
        if run.events().iter().any(|e| e.kind == "intentEvidence") {
            break;
        }
    }
    assert!(run.events().iter().any(|e| e.kind == "intentEvidence"));
    assert!(run.intent_report().is_none());
    run.cancel();
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Cancelled);
    assert!(run.intent_report().is_none());
    assert_eq!(s.snapshot().document, before);
    assert!(s.history().actions.is_empty());
}

#[test]
fn preservation_cannot_be_displaced_onto_an_unrelated_extra_operation() {
    use intent::evidence::{Evidence, Timing};
    let mut evidence = Evidence::parse(source_evidence(), BRIEF).unwrap();
    evidence.timing = Timing::None; // isolate binding from the independent timing check
    evidence
        .requested_actions
        .retain(|a| a.action == intent::Action::Animate);
    evidence
        .requested_actions
        .push(intent::evidence::RequestedAction {
            action: intent::Action::Recolour,
            quote: "Keep the wording.".into(),
        });
    let mut value = draft();
    value["operations"][1]["action"] = json!("recolour");
    value["operations"][1]["scope"] = json!("property");
    value["preservation"][0]["operations"] = json!([1]);
    let invalid = Draft::parse(value.clone(), BRIEF).unwrap();
    assert!(evidence
        .check(&invalid)
        .unwrap_err()
        .contains("bind to the requested animation"));
    value["preservation"][0]["operations"] = json!([0]);
    assert!(evidence.check(&Draft::parse(value, BRIEF).unwrap()).is_ok());
}

#[test]
fn source_action_contract_rejects_unrequested_edits_and_dropped_outcomes() {
    use intent::evidence::Evidence;
    let e = Evidence::parse(source_evidence(), BRIEF).unwrap();
    let mut v = draft();
    v["operations"][1]["action"] = json!("recolour");
    assert!(e
        .check(&Draft::parse(v, BRIEF).unwrap())
        .unwrap_err()
        .contains("unrelated edits"));
    let mut v = draft();
    v["operations"][1]["action"] = json!("animate");
    assert!(e
        .check(&Draft::parse(v, BRIEF).unwrap())
        .unwrap_err()
        .contains("dropped"));
    let mut bad = source_selection();
    bad["requestedActions"] = json!([]);
    assert!(Evidence::parse_selection(bad, BRIEF).is_err());
    let mut bad = source_selection();
    bad["requestedActions"][0]["clauseId"] = json!(500);
    assert!(Evidence::parse_selection(bad, BRIEF).is_err());
}

#[test]
fn audio_reference_must_bind_to_the_same_synchronization_operation() {
    use intent::evidence::Evidence;
    let e = Evidence::parse(source_evidence(), BRIEF).unwrap();
    let mut v = draft();
    v["operations"][1]["targets"] = json!([0]);
    let error = e.check(&Draft::parse(v, BRIEF).unwrap()).unwrap_err();
    assert!(error.contains("operations[1].targets") && error.contains("kind=audio"));
    let mut malformed = Draft::parse(draft(), BRIEF).unwrap();
    malformed.operations[1].targets = vec![usize::MAX];
    assert!(e.check(&malformed).is_err());
    let mut v = draft();
    v["requiredInputs"] = json!([]);
    let error = e.check(&Draft::parse(v, BRIEF).unwrap()).unwrap_err();
    assert!(error.contains("requiredInputs") && error.contains("operations containing 1"));
    let mut bad = source_selection();
    bad["requestedActions"] = json!([{"action":"animate","clauseId":0}]);
    assert!(Evidence::parse_selection(bad, BRIEF)
        .unwrap_err()
        .contains("timing=audio"));
}

#[test]
fn timing_provenance_is_derived_from_the_selected_synchronization_source() {
    use intent::evidence::Evidence;
    let selection = source_selection();
    assert!(selection.get("timingClauseIds").is_none());
    assert!(selection.get("requestedClauseIds").is_none());
    let evidence = Evidence::parse_selection(selection, BRIEF).unwrap();
    let sync = evidence
        .requested_actions
        .iter()
        .find(|a| a.action == intent::Action::Synchronize)
        .unwrap();
    assert_eq!(evidence.timing_quotes, vec![sync.quote.clone()]);
    assert!(BRIEF.contains(&sync.quote));
    let mut forged = source_selection();
    forged["timingClauseIds"] = json!([0]);
    assert!(Evidence::parse_selection(forged, BRIEF).is_err());
}

fn conflicting_source() -> Value {
    let mut v = source_selection();
    v["requestedActions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"action":"recolour","clauseId":0}));
    v
}
#[test]
fn source_labels_are_reconsidered_once_instead_of_becoming_authoritative() {
    let (s, mut h, mut run, requests) = fixture_with_source(
        conflicting_source(),
        vec![finish(draft()), finish(source_selection()), finish(draft())],
    );
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Complete);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    let stages: Vec<_> = requests
        .iter()
        .map(|r| {
            serde_json::from_str::<Value>(r["prompt"].as_str().unwrap()).unwrap()
                ["interpretationStage"]
                .clone()
        })
        .collect();
    assert_eq!(
        stages,
        json!(["extract", "compile", "extract", "compile"])
            .as_array()
            .unwrap()
            .clone()
    );
    let review: Value = serde_json::from_str(requests[2]["prompt"].as_str().unwrap()).unwrap();
    assert!(
        review["meaningReview"]["previousEvidence"]["requestedActions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["action"] == "recolour")
    );
    assert_eq!(review["tools"], json!([]));
    assert_eq!(review["briefInput"]["brief"], BRIEF);
    assert!(s.history().actions.is_empty());
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.kind == "intentEvidenceReconsidered")
            .count(),
        1
    );
}
#[test]
fn repeated_source_disagreement_remains_bounded_and_publishes_no_report() {
    let (s, mut h, mut run, requests) = fixture_with_source(
        conflicting_source(),
        vec![
            finish(draft()),
            finish(conflicting_source()),
            finish(draft()),
            finish(draft()),
            finish(draft()),
        ],
    );
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Failed);
    assert!(run.intent_report().is_none());
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.kind == "intentEvidenceReconsidered")
            .count(),
        1
    );
    assert!(requests.lock().unwrap().len() <= 6);
    assert!(s.history().actions.is_empty());
}
#[test]
fn cancelling_source_reconsideration_publishes_no_partial_data() {
    let (s, mut h, mut run, _) = fixture_with_source(
        conflicting_source(),
        vec![finish(draft()), finish(source_selection()), finish(draft())],
    );
    for _ in 0..20 {
        h.poll(&s);
        run.poll(&s);
        if run
            .events()
            .iter()
            .any(|e| e.kind == "intentEvidenceReconsidered")
        {
            break;
        }
    }
    assert!(run
        .events()
        .iter()
        .any(|e| e.kind == "intentEvidenceReconsidered"));
    run.cancel();
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Cancelled);
    assert!(run.intent_report().is_none());
    assert!(s.history().actions.is_empty());
}

#[test]
fn reconsideration_cannot_exceed_the_user_step_budget() {
    let limits = Limits {
        steps: 2,
        ..Limits::default()
    };
    let (s, mut h, mut run, requests) = fixture_with_source_limits(
        conflicting_source(),
        vec![finish(draft()), finish(source_selection()), finish(draft())],
        limits,
    );
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Failed);
    assert!(run.intent_report().is_none());
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert!(s.history().actions.is_empty());
}

#[test]
fn opacity_fade_cannot_complete_with_a_shared_unrequested_recolour_label() {
    use intent::evidence::{Evidence, RequestedAction};
    for brief in [
        "Fade the whole panel to transparent.",
        "Animate the opacity of the complete banner to zero.",
    ] {
        let mut e = Evidence::parse(json!({"schemaVersion":3,"mode":"production","motion":"whole_object","timing":"none","conceptual":false,
            "artifact":"title_card","artifactQuotes":[brief],"requestedQuotes":[brief],"requestedActions":[{"action":"animate","quote":brief},{"action":"recolour","quote":brief}],"protections":[],"timingQuotes":[]}),brief).unwrap();
        let mut d = Draft::parse(draft(), BRIEF).unwrap();
        d.operations.truncate(1);
        d.operations[0].scope = intent::Scope::Group;
        d.task.primary = intent::Task::ObjectAnimation;
        d.preservation.clear();
        d.operations.push(intent::Operation {
            action: intent::Action::Recolour,
            scope: intent::Scope::Property,
            targets: vec![0],
            depends_on: vec![],
        });
        assert!(e.check(&d).unwrap_err().contains("opacity/transparency"));
        d.preservation.push(intent::Preservation {
            property: intent::Property::RelativePositioning,
            origin: intent::Origin::StronglyImplied,
            evidence: "Rigid whole-object motion keeps its components together".into(),
            operations: vec![0],
        });
        // Genuine mixed edits remain valid, with their own original source.
        let mixed = "Change the fill colour and fade its opacity.";
        e.requested_actions[1] = RequestedAction {
            action: intent::Action::Recolour,
            quote: mixed.into(),
        };
        e.check(&d).unwrap();
        e.requested_actions.pop();
        d.operations.pop();
        e.check(&d).unwrap();
    }
}

#[test]
fn single_clause_audio_alignment_derives_redundant_action_without_extra_inference() {
    use intent::evidence::Evidence;
    let brief = "Reveal the words in sync with the spoken read.";
    let mut selection = source_selection();
    selection["requestedActions"] = json!([{"action":"animate","clauseId":0}]);
    selection["protections"] = json!([]);
    let e = Evidence::parse_selection(selection.clone(), brief).unwrap();
    assert_eq!(e.requested_actions.len(), 2);
    assert_eq!(e.requested_actions[1].action, intent::Action::Synchronize);
    assert_eq!(e.requested_actions[1].quote, brief);
    assert!(Evidence::parse_selection(
        selection.clone(),
        "Animate the words. Match the spoken read."
    )
    .is_err());
    selection["requestedActions"] = json!([{"action":"explain","clauseId":0}]);
    assert!(Evidence::parse_selection(selection, brief).is_err());
}

#[test]
fn native_audio_requirements_are_source_bound_symbolic_bounded_and_idempotent() {
    use intent::evidence::Evidence;
    let e = Evidence::parse(source_evidence(), BRIEF).unwrap();
    let mut v = draft();
    v["targets"].as_array_mut().unwrap().truncate(1);
    v["operations"][1]["targets"] = json!([0]);
    v["requiredInputs"] = json!([]);
    let original = Draft::parse(v, BRIEF).unwrap();
    let compiled = e.bind_audio_requirements(&original).unwrap();
    assert_eq!(original.targets.len(), 1);
    assert_eq!(compiled.targets[1].kind, intent::TargetKind::Audio);
    assert_eq!(compiled.targets[1].description, e.timing_quotes[0]);
    assert_eq!(
        compiled.required_inputs[0].state,
        intent::InputState::NotAssessed
    );
    assert_eq!(compiled.required_inputs[0].description, e.timing_quotes[0]);
    assert_eq!(compiled.required_inputs[0].operations, vec![1]);
    assert_eq!(compiled.operations[1].targets, vec![0, 1]);
    assert_eq!(compiled.operations[0], original.operations[0]);
    compiled.validate(BRIEF).unwrap();
    e.check(&compiled).unwrap();
    assert_eq!(e.bind_audio_requirements(&compiled).unwrap(), compiled);
    let mut ambiguous = original.clone();
    for description in ["speech", "drums"] {
        ambiguous.targets.push(intent::Target {
            kind: intent::TargetKind::Audio,
            description: description.into(),
        });
    }
    assert!(e
        .bind_audio_requirements(&ambiguous)
        .unwrap_err()
        .contains("Multiple audio"));
    let mut multiple = original.clone();
    multiple.operations.push(multiple.operations[1].clone());
    assert_eq!(e.bind_audio_requirements(&multiple).unwrap(), multiple);

    let mut full = original.clone();
    full.required_inputs = (0..8)
        .map(|_| intent::RequiredInput {
            description: "Other input".into(),
            state: intent::InputState::NotAssessed,
            operations: vec![0],
        })
        .collect();
    let before = full.clone();
    assert!(e.bind_audio_requirements(&full).is_err());
    assert_eq!(full, before);
    let mut no_sync = original.clone();
    no_sync.operations.truncate(1);
    assert_eq!(e.bind_audio_requirements(&no_sync).unwrap(), no_sync);
    assert!(e.check(&no_sync).is_err());
}

#[test]
fn runtime_compiles_audio_requirement_without_model_retry_or_project_mutation() {
    let mut value = draft();
    value["targets"].as_array_mut().unwrap().truncate(1);
    value["operations"][1]["targets"] = json!([0]);
    value["requiredInputs"] = json!([]);
    let (s, mut h, mut run, requests) =
        fixture_with_source(source_selection(), vec![finish(value)]);
    let before = s.snapshot().document;
    drive(&s, &mut h, &mut run);
    assert_eq!(*run.status(), Status::Complete);
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert_eq!(
        run.events()
            .iter()
            .filter(|e| e.kind == "intentRequirementsCompiled")
            .count(),
        1
    );
    let report = run.intent_report().unwrap();
    assert_eq!(report.execution.mode, intent::ReadOnly::ReadOnly);
    assert_eq!(
        report.execution.authorization,
        intent::NotEvaluated::NotEvaluated
    );
    assert_eq!(
        report.execution.input_readiness,
        intent::NotAssessed::NotAssessed
    );
    assert_eq!(s.snapshot().document, before);
    assert!(s.history().actions.is_empty());
}

#[test]
fn semantic_recovery_diagnostics_identify_dropped_artifact_and_invented_property() {
    use intent::evidence::Evidence;
    let brief = "Explain the function of a camera.";
    let e = Evidence::parse(json!({"schemaVersion":3,"mode":"explain","motion":"none","timing":"none","conceptual":true,
        "artifact":"camera","artifactQuotes":[brief],"requestedQuotes":[brief],"requestedActions":[{"action":"explain","quote":brief}],"protections":[],"timingQuotes":[]}),brief).unwrap();
    let mut d = Draft::parse(draft(), BRIEF).unwrap();
    d.artifact.primary = intent::Artifact::Unknown;
    d.operations = vec![intent::Operation {
        action: intent::Action::Explain,
        scope: intent::Scope::Object,
        targets: vec![],
        depends_on: vec![],
    }];
    d.preservation.clear();
    d.required_inputs.clear();
    d.uncertainties.clear();
    let message = e.check(&d).unwrap_err();
    assert!(message.contains("artifact.primary=unknown") && message.contains("camera"));
    let e = Evidence::parse(source_evidence(), BRIEF).unwrap();
    let mut d = Draft::parse(draft(), BRIEF).unwrap();
    d.preservation.push(intent::Preservation {
        property: intent::Property::Animation,
        origin: intent::Origin::Explicit,
        evidence: BRIEF.split('.').next().unwrap().into(),
        operations: vec![0],
    });
    let message = e.check(&d).unwrap_err();
    assert!(
        message.contains("preservation[1].property=animation")
            && message.contains("requested change")
    );
}

#[test]
fn shared_whole_object_labels_cannot_omit_spatial_preservation() {
    use intent::evidence::Evidence;
    let brief =
        "Move the complete information panel as one unit; its lettering must remain fixed inside.";
    let e = Evidence::parse(json!({"schemaVersion":3,"mode":"production","motion":"whole_object","timing":"none","conceptual":false,
        "artifact":"title_card","artifactQuotes":[brief],"requestedQuotes":[brief],"requestedActions":[{"action":"animate","quote":brief}],
        "protections":[{"property":"source_text","quote":brief}],"timingQuotes":[]}),brief).unwrap();
    let mut d = Draft::parse(draft(), BRIEF).unwrap();
    d.task.primary = intent::Task::ObjectAnimation;
    d.task.secondary.clear();
    d.operations.truncate(1);
    d.operations[0].scope = intent::Scope::Object;
    d.required_inputs.clear();
    d.preservation[0].evidence = brief.into();
    assert!(e.check(&d).unwrap_err().contains("relative_positioning"));
    // An independently declared spatial invariant must be attached to the
    // moving operation; a detached invariant cannot satisfy the contract.
    d.preservation.push(intent::Preservation {
        property: intent::Property::RelativePositioning,
        origin: intent::Origin::StronglyImplied,
        evidence: "Whole-object relational invariant".into(),
        operations: vec![0],
    });
    e.check(&d).unwrap();
    d.preservation[1].operations = vec![];
    assert!(e.check(&d).is_err());
}

#[test]
fn compilation_decoder_reflects_native_rules_without_locking_category_to_source() {
    use intent::evidence::Evidence;
    let brief = "Explain the function of a camera.";
    let e = Evidence::parse(json!({"schemaVersion":3,"mode":"explain","motion":"none","timing":"none","conceptual":true,
        "artifact":"camera","artifactQuotes":[brief],"requestedQuotes":[brief],"requestedActions":[{"action":"explain","quote":brief}],"protections":[],"timingQuotes":[]}),brief).unwrap();
    let s = e.compilation_schema();
    assert_eq!(s["properties"]["requiredInputs"]["maxItems"], 0);
    assert_eq!(s["properties"]["preservation"]["maxItems"], 0);
    let kinds = s["properties"]["uncertainties"]["items"]["properties"]["kind"]["enum"]
        .as_array()
        .unwrap();
    assert!(!kinds.contains(&json!("missing_input")) && kinds.contains(&json!("taxonomy_gap")));
    let categories = s["properties"]["artifact"]["properties"]["primary"]["enum"]
        .as_array()
        .unwrap();
    assert!(!categories.contains(&json!("unknown")));
    // Neither the source category nor any six-case expected label is forced.
    assert!(categories.contains(&json!("camera")) && categories.contains(&json!("shape_graphic")));
    let mut unknown = e.clone();
    unknown.artifact = intent::Artifact::Unknown;
    assert!(
        unknown.compilation_schema()["properties"]["artifact"]["properties"]["primary"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("unknown"))
    );
    let production = Evidence::parse(source_evidence(), BRIEF)
        .unwrap()
        .compilation_schema();
    assert_eq!(production["properties"]["requiredInputs"]["maxItems"], 8);
    assert!(
        !production["properties"]["preservation"]["items"]["properties"]["property"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("animation"))
    );
}
