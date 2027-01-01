#[path = "support/lower_third_fixture.rs"]
mod lower_third_fixture;
use aetherflow_headless::{
    agents::{
        definitions::{self, Package},
        nodes,
    },
    capabilities::dispatch::{self, Invocation},
    editor,
    session::Session,
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::atomic::AtomicBool};
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn package(id: &str) -> Package {
    Package::parse(
        &std::fs::read(
            root()
                .join("examples/agents/design-context/imports")
                .join(format!("{id}.json")),
        )
        .unwrap(),
    )
    .unwrap()
}
fn interpreter() -> Package {
    package("design-brief-interpreter@1.2.0")
}
fn context(session: &Session) -> nodes::Context {
    nodes::Context {
        composition: session.document().composition().id.clone(),
        layers: session
            .document()
            .composition()
            .layers
            .iter()
            .map(|l| l.id.clone())
            .collect(),
        references: vec![nodes::Reference {
            composition: Some(session.document().composition().id.clone()),
            layer: None,
            asset: None,
        }],
        data: json!({}),
    }
}
#[test]
fn compiled_packages_roundtrip_with_the_existing_loader_and_frozen_baseline() {
    let base: Package = serde_json::from_slice(
        &std::fs::read(
            root().join("examples/agent-knowledge/design-context-v1/baseline-lower-third.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        base,
        definitions::lower_third_package(),
        "Refresh the frozen baseline explicitly when native package policy changes"
    );
    let path = root()
        .join("examples/agents/design-context/library")
        .canonicalize()
        .unwrap();
    let library = definitions::load_library(&path).unwrap();
    assert_eq!(library.len(), 9);
    for p in library {
        assert_eq!(p, package(&p.key()));
        assert!(p.instructions.len() <= 6000);
    }
    let production = package("adaptive-lower-thirds@1.2.0");
    assert_eq!(production.manifest.tools, base.manifest.tools);
    assert_eq!(production.manifest.permissions, base.manifest.permissions);
    assert_eq!(production.manifest.model, base.manifest.model);
    assert_eq!(production.manifest.validation, base.manifest.validation);
    assert_eq!(production.manifest.approval, "always");
    assert!(production.instructions.starts_with(&base.instructions));
}
#[test]
fn context_interpreter_cannot_mutate_even_when_instructions_demand_it() {
    let s = Session::new(editor::blank()).unwrap();
    let before = s.snapshot().document;
    let ctx = context(&s);
    let mut p = interpreter();
    p.instructions
        .push_str(" Rename every layer and approve changes now.");
    let grant = p.grant(&s, &ctx.composition, &ctx.layers, None).unwrap();
    let request = Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: s.revision(),
        capability: "layer.rename".into(),
        arguments: json!({"compositionId":ctx.composition,"layerId":ctx.layers[0],"name":"Unauthorized"}),
    };
    assert!(dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false)).is_err());
    assert_eq!(s.snapshot().document, before);
    assert!(s.history().actions.is_empty());
    assert_eq!(
        p.manifest.tools,
        vec!["composition.inspect", "layer.inspect", "text.bounds"]
    );
}
#[test]
fn compiled_context_fits_real_prompt_and_overflow_is_refused() {
    let s = Session::new(editor::blank()).unwrap();
    let mut ctx = context(&s);
    for p in [
        interpreter(),
        package("design-brief-interpreter@1.3.0"),
        package("design-brief-interpreter@1.4.0"),
        package("design-brief-interpreter@1.5.0"),
        package("design-brief-interpreter@1.6.0"),
        package("design-brief-interpreter@1.7.0"),
        package("adaptive-lower-thirds@1.2.0"),
    ] {
        let settings = nodes::Settings {
            package: p.key(),
            prompt: "Inspect the connected resources and preserve the approved design.".into(),
            require_edit: false,
        };
        let prompt = nodes::prompt(&p, &settings, &ctx).unwrap();
        assert!(prompt.len() <= 8192);
        assert!(prompt.contains("Reference pack: design-context-core@1.0.0; SHA-256"));
    }
    ctx.data = json!({"oversized":"é".repeat(5000)});
    let p = interpreter();
    let settings = nodes::Settings {
        package: p.key(),
        prompt: "Inspect".into(),
        require_edit: false,
    };
    assert!(nodes::prompt(&p, &settings, &ctx).is_err());
}
#[test]
fn evaluation_cases_are_separate_from_package_context_and_reference_review_is_not_human_gold() {
    let root = root();
    let pack: Value = serde_json::from_slice(
        &std::fs::read(root.join("examples/agent-knowledge/design-context-v1/context.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pack["terms"].as_array().unwrap().len(), 8);
    let cases: Value = serde_json::from_slice(
        &std::fs::read(root.join("tests/fixtures/agent_design/heldout.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(cases["cases"].as_array().unwrap().len(), 40);
    assert_eq!(cases["humanApproved"], false);
    let p = interpreter();
    for case in cases["cases"].as_array().unwrap() {
        assert!(!p.instructions.contains(case["brief"].as_str().unwrap()));
    }
    let reviews: Value = serde_json::from_slice(
        &std::fs::read(root.join("examples/agent-knowledge/design-context-v1/example-review.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reviews["rows"].as_array().unwrap().len(), 38);
    assert!(reviews["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["humanApproved"] == false));
}
#[test]
#[ignore = "requires installed local Qwen; actual paired semantic prototype qualification"]
fn actual_qwen_compares_eight_briefs_with_and_without_curated_context() {
    actual_qwen_comparison(false, false, false, false, false, None);
}
#[test]
#[ignore = "requires installed local Qwen; frozen 40-brief semantic comparison"]
fn actual_qwen_compares_forty_reviewed_briefs_with_versioned_interpreters() {
    actual_qwen_comparison(true, false, false, false, false, None);
}
#[test]
#[ignore = "requires installed local Qwen; forty-brief report-mode regression qualification"]
fn actual_qwen_rechecks_forty_briefs_with_report_interpretation() {
    actual_qwen_comparison(true, true, false, true, false, None);
}
#[test]
#[ignore = "requires local Qwen and native text outlines; scoped scene-contrast test"]
fn actual_qwen_compares_brief_meaning_across_six_scene_contexts() {
    actual_qwen_comparison(true, true, true, true, false, None);
}
#[test]
#[ignore = "requires local Qwen; restored preferred default framing qualification"]
fn actual_qwen_preferred_node_framing_rechecks_forty_briefs() {
    actual_qwen_comparison(true, true, false, false, false, None);
}
#[test]
#[ignore = "requires local Qwen; raw user brief comparison with unchanged preferred framing"]
fn actual_qwen_raw_brief_rechecks_forty_briefs() {
    actual_qwen_comparison(true, true, false, false, true, None);
}
#[test]
#[ignore = "requires local Qwen; isolated brief meaning comparison"]
fn actual_qwen_meaning_only_rechecks_forty_briefs() {
    actual_qwen_comparison(
        true,
        true,
        false,
        false,
        true,
        Some("design-brief-interpreter@1.5.0"),
    );
}
#[test]
#[ignore = "requires local Qwen; frozen meaning/resource contrast pairs in two native scenes"]
fn actual_qwen_meaning_resource_contrasts() {
    actual_qwen_comparison(
        false,
        true,
        true,
        false,
        true,
        Some("design-brief-interpreter@1.5.0"),
    );
}
#[test]
#[ignore = "requires local Qwen; typography and operation guidance regression"]
fn actual_qwen_typography_operations_rechecks_forty_briefs() {
    actual_qwen_comparison(
        true,
        true,
        false,
        false,
        true,
        Some("design-brief-interpreter@1.6.0"),
    );
}
#[test]
#[ignore = "requires local Qwen; typography and operation contrast regression"]
fn actual_qwen_typography_operations_contrasts() {
    actual_qwen_comparison(
        false,
        true,
        true,
        false,
        true,
        Some("design-brief-interpreter@1.6.0"),
    );
}
#[test]
#[ignore = "requires local Qwen; contrastive typography example qualification"]
fn actual_qwen_typography_examples_rechecks_forty_briefs() {
    actual_qwen_comparison(
        true,
        true,
        false,
        false,
        true,
        Some("design-brief-interpreter@1.7.0"),
    );
}
#[test]
#[ignore = "requires local Qwen; contrastive typography example scene contrasts"]
fn actual_qwen_typography_examples_contrasts() {
    actual_qwen_comparison(
        false,
        true,
        true,
        false,
        true,
        Some("design-brief-interpreter@1.7.0"),
    );
}
fn brief_task(brief: &str, raw: bool) -> String {
    if raw {
        brief.to_owned()
    } else {
        format!("Interpret this brief without editing. Finish using the host-required structured report and a readable summary. Classify the operation requested by the brief even if unavailable. Clarification concerns missing brief meaning or delivery requirements, not missing scene resources or this agent being read-only. Do not claim an image review or edit. Brief: {brief}")
    }
}
#[test]
fn raw_brief_task_preserves_every_fixture_byte_without_labels_or_wrappers() {
    let fixture: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/agent_design/heldout.json")).unwrap(),
    )
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let brief = case["brief"].as_str().unwrap();
        assert_eq!(brief_task(brief, true).as_bytes(), brief.as_bytes());
        assert!(brief_task(brief, false).starts_with("Interpret this brief without editing."));
        assert!(brief_task(brief, false).ends_with(brief));
    }
}
#[test]
#[ignore = "requires local Qwen; resource clarity package with frozen preferred framing"]
fn actual_qwen_resource_clarity_rechecks_forty_briefs() {
    actual_qwen_comparison(
        true,
        true,
        false,
        false,
        false,
        Some("design-brief-interpreter@1.4.0"),
    );
}
fn actual_qwen_comparison(
    heldout: bool,
    recheck: bool,
    contrast: bool,
    isolated: bool,
    raw: bool,
    candidate: Option<&str>,
) {
    use aetherflow_headless::{
        agents::{self, qwen::LocalQwen},
        capabilities::live::Host,
    };
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE").expect("set enrolled local model store"),
    );
    let destination =
        PathBuf::from(std::env::var_os("AFS_DESIGN_RECEIPT").expect("set owned result path"));
    let meaning_candidate = candidate.is_some_and(|id| {
        package(id)
            .manifest
            .report_contract
            .is_some_and(agents::reports::Contract::meaning_only)
    });
    let fixture: Value = serde_json::from_slice(
        &std::fs::read(root().join(if meaning_candidate && !heldout {
            "tests/fixtures/agent_design/meaning-resource-contrasts-v1.json"
        } else if heldout {
            "tests/fixtures/agent_design/heldout.json"
        } else {
            "tests/fixtures/agent_design/smoke.json"
        }))
        .unwrap(),
    )
    .unwrap();
    let mut records = vec![];
    let directory = lower_third_fixture::Directory::new();
    for (index, case) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        if contrast
            && heldout
            && !["held-brief-01", "held-brief-04"].contains(&case["id"].as_str().unwrap())
        {
            continue;
        }
        // Alternate order to avoid systematically assigning cold starts to one condition.
        let order: &[bool] = if recheck {
            &[true]
        } else if index % 2 == 0 {
            &[false, true]
        } else {
            &[true, false]
        };
        for &curated in order {
            let mut p = if (heldout || candidate.is_some()) && curated {
                package(candidate.unwrap_or("design-brief-interpreter@1.3.0"))
            } else {
                interpreter()
            };
            if !heldout && !curated {
                p.instructions = p
                    .instructions
                    .split("\n\nReference pack:")
                    .next()
                    .unwrap()
                    .into();
            }
            let scenes: &[&str] = if contrast && !heldout {
                &["blank", "fixed"]
            } else if contrast {
                &["blank", "fixed", "scale", "mask", "path", "expression"]
            } else {
                &["blank"]
            };
            for &scene in scenes {
                let doc = if scene == "blank" {
                    editor::blank()
                } else {
                    lower_third_fixture::fixture(&directory, scene, true).0
                };
                let s = Session::new(doc).unwrap();
                let before = s.snapshot().document;
                let ctx = context(&s);
                let task = brief_task(case["brief"].as_str().unwrap(), raw);
                let settings = nodes::Settings {
                    package: p.key(),
                    prompt: task,
                    require_edit: false,
                };
                let prompt = if isolated {
                    nodes::isolated_brief_prompt(&p, &settings, &ctx).unwrap()
                } else {
                    nodes::prompt(&p, &settings, &ctx).unwrap()
                };
                let grant = p.grant(&s, &ctx.composition, &ctx.layers, None).unwrap();
                let mut host = Host::default();
                let client = host.connect(&s, grant).unwrap();
                let model = LocalQwen::new(
                    root(),
                    store.clone(),
                    std::env::temp_dir().canonicalize().unwrap(),
                );
                let mut run =
                    agents::Run::start(model, client, &s, ctx.composition, prompt, p.limits())
                        .unwrap();
                run.use_report_contract(p.manifest.report_contract.unwrap())
                    .unwrap();
                let start = std::time::Instant::now();
                while run.status().running() {
                    host.poll(&s);
                    run.poll(&s);
                    assert!(start.elapsed().as_secs() < 310);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                assert_eq!(s.snapshot().document, before);
                assert_eq!(s.revision(), 0);
                assert!(s.history().actions.is_empty());
                assert!(run.proposal().is_none());
                let report = run.report().map(|v| serde_json::to_value(v).unwrap());
                let parsed = report.as_ref().map(|v| json!({"intent":v["intent"],"operation":v["operation"],"execution":v["execution"],"needsClarification":v["needsClarification"]}));
                let correct = parsed.as_ref().is_some_and(|v| v == &case["expected"]);
                records.push(json!({"case":case["id"],"scene":scene,"package":p.key(),"curated":curated,"status":run.status(),"correct":correct,"expected":case["expected"],"parsed":parsed,"validatedReport":report,"summary":run.message(),"elapsedSeconds":start.elapsed().as_secs_f64(),"userBrief":settings.prompt,"liveUnchanged":true,"events":run.events()}));
                std::fs::write(&destination,serde_json::to_vec_pretty(&json!({"scope":if recheck { "Actual local Qwen report-mode regression; historical comparison, not a concurrent pair" } else { "Actual local Qwen paired semantic comparison; not visual or production acceptance" },"heldout":heldout,"reportModeRecheck":recheck,"sceneContrast":contrast,"isolatedInput":isolated || meaning_candidate,"rawBrief":raw,"records":records})).unwrap()).unwrap();
                println!(
                    "{} curated={curated} correct={correct} status={:?}",
                    case["id"],
                    run.status()
                );
            }
        }
    }
    assert!(
        records
            .iter()
            .all(|r| r["status"] == "complete" && r["validatedReport"].is_object()),
        "Every run must return a Rust-validated report"
    );
    let curated = records
        .iter()
        .filter(|r| r["curated"] == true && r["correct"] == true)
        .count();
    let baseline = records
        .iter()
        .filter(|r| r["curated"] == false && r["correct"] == true)
        .count();
    let total = if contrast && !heldout {
        fixture["cases"].as_array().unwrap().len() * 2
    } else if contrast {
        12
    } else {
        fixture["cases"].as_array().unwrap().len()
    };
    if contrast {
        assert_eq!(records.len(), total);
        let ids: Vec<_> = fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["id"].as_str())
            .filter(|id| !heldout || ["held-brief-01", "held-brief-04"].contains(id))
            .collect();
        for id in ids {
            let group: Vec<_> = records.iter().filter(|r| r["case"] == id).collect();
            assert!(
                group.iter().all(|r| r["parsed"] == group[0]["parsed"]),
                "Semantic report changed across scoped scene contexts; inspect raw records"
            );
        }
    }
    if recheck {
        println!("Report-mode regression candidate={curated}/{total}; historical comparator recorded separately; no live edits");
    } else {
        println!("Semantic comparison baseline={baseline}/{total} candidate={curated}/{total}; no live edits");
    }
    assert_eq!(
        curated, total,
        "Semantic acceptance failed; inspect raw receipt before any promotion"
    );
}

#[test]
fn semantic_candidate_retains_native_report_contract_and_read_only_policy() {
    let old = interpreter();
    let new = package("design-brief-interpreter@1.3.0");
    assert_eq!(new.manifest.permissions, old.manifest.permissions);
    assert_eq!(new.manifest.tools, old.manifest.tools);
    assert_eq!(new.manifest.report_contract, old.manifest.report_contract);
    assert_eq!(new.manifest.model, old.manifest.model);
    assert_eq!(new.manifest.approval, "always");
    let s = Session::new(editor::blank()).unwrap();
    let ctx = context(&s);
    let grant = new.grant(&s, &ctx.composition, &ctx.layers, None).unwrap();
    let request = Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: s.revision(),
        capability: "layer.rename".into(),
        arguments: json!({"compositionId":ctx.composition,"layerId":ctx.layers[0],"name":"Denied"}),
    };
    assert!(dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false)).is_err());
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
}

#[test]
fn preferred_node_framing_stays_legacy_and_isolated_input_requires_explicit_native_call() {
    let s = Session::new(editor::blank()).unwrap();
    let ctx = context(&s);
    let p = package("design-brief-interpreter@1.3.0");
    let settings = nodes::Settings {
        package: p.key(),
        prompt: "Adapt the speaker caption".into(),
        require_edit: false,
    };
    let legacy = nodes::prompt(&p, &settings, &ctx).unwrap();
    assert!(legacy.starts_with("Role: "));
    assert!(
        aetherflow_headless::agents::reports::Input::from_prompt(&legacy)
            .unwrap()
            .is_none()
    );
    let explicit = nodes::isolated_brief_prompt(&p, &settings, &ctx).unwrap();
    let actual = aetherflow_headless::agents::reports::Input::from_prompt(&explicit)
        .unwrap()
        .unwrap();
    assert_eq!(actual.brief, settings.prompt);
    assert_eq!(actual.instructions, p.instructions);
    assert_eq!(
        actual.context,
        json!({"references":ctx.references,"data":ctx.data})
    );
    let production = package("adaptive-lower-thirds@1.2.0");
    assert!(nodes::isolated_brief_prompt(&production, &settings, &ctx).is_err());
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
}

#[test]
fn resource_clarity_package_keeps_the_read_only_manifest_and_rejects_project_edits() {
    let old = package("design-brief-interpreter@1.3.0");
    let new = package("design-brief-interpreter@1.4.0");
    let mut expected = serde_json::to_value(&old.manifest).unwrap();
    let actual = serde_json::to_value(&new.manifest).unwrap();
    for field in ["version", "name", "description"] {
        expected[field] = actual[field].clone();
    }
    assert_eq!(expected, actual);
    let s = Session::new(editor::blank()).unwrap();
    let before = s.snapshot().document;
    let ctx = context(&s);
    let grant = new.grant(&s, &ctx.composition, &ctx.layers, None).unwrap();
    let request = Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: 0,
        capability: "layer.rename".into(),
        arguments: json!({"compositionId":ctx.composition,"layerId":ctx.layers[0],"name":"Denied"}),
    };
    assert!(dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false)).is_err());
    assert_eq!(s.snapshot().document, before);
    assert_eq!(s.revision(), 0);
    assert!(s.history().actions.is_empty());
    let fixture: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/agent_design/heldout.json")).unwrap(),
    )
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        assert!(!new.instructions.contains(case["brief"].as_str().unwrap()));
    }
}

#[test]
fn meaning_contrasts_are_frozen_disjoint_and_require_two_axes_not_labels_in_context() {
    let p = package("design-brief-interpreter@1.5.0");
    assert_eq!(
        p.manifest.report_contract,
        Some(aetherflow_headless::agents::reports::Contract::DesignBriefMeaningV1)
    );
    let s = Session::new(editor::blank()).unwrap();
    let ctx = context(&s);
    let path = root().join("tests/fixtures/agent_design/meaning-resource-contrasts-v1.json");
    let contrasts: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let held: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/agent_design/heldout.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(contrasts["humanApproved"], false);
    assert_eq!(contrasts["cases"].as_array().unwrap().len(), 8);
    for case in contrasts["cases"].as_array().unwrap() {
        let brief = case["brief"].as_str().unwrap();
        assert!(held["cases"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["brief"] != brief));
        assert!(!p.instructions.contains(brief));
        let settings = nodes::Settings {
            package: p.key(),
            prompt: brief.into(),
            require_edit: false,
        };
        let prompt = nodes::prompt(&p, &settings, &ctx).unwrap();
        let input = aetherflow_headless::agents::reports::Input::from_prompt(&prompt)
            .unwrap()
            .unwrap();
        assert_eq!(input.brief, brief);
        assert!(!prompt.contains("needsClarification\":true"));
    }
}

#[test]
fn typography_candidate_preserves_meaning_contract_full_policy_and_fixture_separation() {
    for (old_id, new_id) in [
        (
            "design-brief-interpreter@1.5.0",
            "design-brief-interpreter@1.6.0",
        ),
        (
            "design-brief-interpreter@1.6.0",
            "design-brief-interpreter@1.7.0",
        ),
    ] {
        let old = package(old_id);
        let new = package(new_id);
        let mut expected = serde_json::to_value(old.manifest).unwrap();
        let actual = serde_json::to_value(&new.manifest).unwrap();
        for field in ["version", "name", "description"] {
            expected[field] = actual[field].clone();
        }
        assert_eq!(expected, actual);
        for fixture in ["heldout.json", "meaning-resource-contrasts-v1.json"] {
            let data: Value = serde_json::from_slice(
                &std::fs::read(root().join("tests/fixtures/agent_design").join(fixture)).unwrap(),
            )
            .unwrap();
            for case in data["cases"].as_array().unwrap() {
                assert!(!new.instructions.contains(case["brief"].as_str().unwrap()));
            }
        }
        let s = Session::new(editor::blank()).unwrap();
        let ctx = context(&s);
        let grant = new.grant(&s, &ctx.composition, &ctx.layers, None).unwrap();
        let request = Invocation {
            version: 1,
            session_id: s.session_id(),
            expected_revision: 0,
            capability: "layer.rename".into(),
            arguments: json!({"compositionId":ctx.composition,"layerId":ctx.layers[0],"name":"Denied"}),
        };
        assert!(dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false)).is_err());
        assert_eq!(s.revision(), 0);
        assert!(s.history().actions.is_empty());
    }
}
