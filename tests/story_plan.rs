use aetherflow_headless::{
    agents::{
        design_plan::{Design, Layer, OptionPlan},
        story_plan::{GraphicWork, Output, Plan, Select, Transcript},
    },
    capabilities::{
        dispatch::{Grant, Invocation},
        live::{Host, Response},
    },
    captions::Cue,
    creative::{Operation, Resources},
    document::Time,
    editor, evaluate,
    language::{ResultData, Word},
    session::Session,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn transcript(source_id: &str, digest_char: char) -> Transcript {
    let words = [
        ("Start with the bridge.", 12_000, 14_500),
        ("Leave this aside.", 14_500, 15_000),
        ("The bridge reopened that evening.", 4_000, 7_000),
    ]
    .into_iter()
    .map(|(text, start_ms, end_ms)| Word {
        text: text.into(),
        start_ms,
        end_ms,
    });
    let mut words: Vec<_> = words.collect();
    words.sort_by_key(|word| word.start_ms);
    let cues = words
        .iter()
        .enumerate()
        .map(|(index, word)| Cue {
            id: format!("source-{index}"),
            start_ms: word.start_ms,
            end_ms: word.end_ms,
            text: word.text.clone(),
        })
        .collect();
    Transcript::from_results(
        source_id.into(),
        digest_char.to_string().repeat(64),
        300_000,
        &[ResultData {
            cues,
            words,
            language: "en".into(),
            model: "synthetic-timing-fixture".into(),
        }],
    )
    .unwrap()
}

fn plan(source: &Transcript) -> Plan {
    let select = |id: &str, first: usize, last: usize| Select {
        id: id.into(),
        first_word: source.words[first].id.clone(),
        last_word: source.words[last].id.clone(),
    };
    Plan {
        writing: None,
        version: 1,
        transcript_fingerprint: source.fingerprint.clone(),
        goal: "Introduce the bridge and say when it reopened.".into(),
        audience: "Town residents".into(),
        target_ms: 6000,
        outputs: BTreeSet::from([Output::Cut, Output::Captions]),
        selects: vec![select("A", 1, 2), select("B", 0, 0)],
        title_counts_in_target: None,
        graphics: vec![],
    }
}

fn graphic(kind: Output, selection: Option<&str>) -> GraphicWork {
    GraphicWork {
        id: "story-title".into(),
        kind,
        selection: selection.map(str::to_owned),
        seconds: 2,
        treatment: "Minimal title treatment".into(),
        copy_lines: vec!["The Bridge".into()],
        design: Some(Design {
            version: 1,
            message: "Minimal title treatment".into(),
            requirements: None,
            options: vec![OptionPlan {
                id: "story-title".into(),
                label: "Title".into(),
                size: [1920, 1080],
                seconds: 2,
                flow: None,
                layers: vec![
                    Layer::Rect {
                        id: "backing".into(),
                        position: [0., 0.],
                        size: [1920., 1080.],
                        color: "#071F34".into(),
                        motion: None,
                    },
                    Layer::Text {
                        id: "heading".into(),
                        position: [140., 190.],
                        text: "The Bridge".into(),
                        font_id: "sans".into(),
                        size: 88.,
                        color: "#FFFFFF".into(),
                        weight: 400,
                        motion: None,
                    },
                ],
            }],
            changed_options: vec![],
            copy_edits: vec![],
        }),
    }
}

#[test]
fn ripple_preserves_corrected_caption_and_native_source_offset_through_host_undo() {
    let source = transcript("interview", 'a');
    let mut proposal = plan(&source);
    let allowed = proposal.outputs.clone();
    let before_trim = proposal
        .compile(&source, &allowed, &BTreeMap::new(), "recut")
        .unwrap();
    let corrected = "The bridge reopened that night.";
    let manual = BTreeMap::from([(before_trim.captions[1].id.clone(), corrected.into())]);
    proposal.selects[0].last_word = source.words[1].id.clone();
    let recut = proposal
        .compile(&source, &allowed, &manual, "recut")
        .unwrap();

    assert_eq!(before_trim.captions[1].start_ms, 3000);
    assert_eq!(recut.captions[1].id, before_trim.captions[1].id);
    assert_eq!(recut.captions[1].text, corrected);
    assert_eq!(recut.cuts[1].text, "The bridge reopened that evening.");
    assert_eq!(
        (recut.captions[1].start_ms, recut.captions[1].end_ms),
        (2500, 5500)
    );
    assert_eq!(recut.captions[0].text, "Start with the bridge.");

    let mut project = editor::blank();
    let mut interview = project.composition().clone();
    interview.id = source.source_id;
    interview.layers[0].id = "interview-content".into();
    interview.layer_order = vec![interview.layers[0].id.clone()];
    interview.duration = Time::new(300, 1).unwrap();
    project.compositions.push(interview.clone());
    editor::feature(&mut project, "composition-instances.v1");
    let edit = project.composition_mut();
    edit.fps = Time::new(30, 1).unwrap();
    edit.duration = Time::new(6, 1).unwrap();
    edit.layers.clear();
    edit.layer_order.clear();
    let edit_id = edit.id.clone();
    let mut session = Session::new(project.clone()).unwrap();
    let mut grant = Grant::read_only(&session, &[edit_id.clone(), interview.id.clone()]).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&edit_id),
            Resources::new(
                &std::env::temp_dir().canonicalize().unwrap(),
                BTreeMap::new(),
            )
            .unwrap(),
            false,
        )
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let request: Invocation = serde_json::from_value(json!({
        "version": 1,
        "sessionId": session.session_id(),
        "expectedRevision": session.revision(),
        "capability": "creative.edit",
        "arguments": {
            "compositionId": edit_id,
            "operation": Operation::Batch { operations: recut.operations },
        }
    }))
    .unwrap();
    let reply = client.invoke(request).unwrap();
    host.poll(&session);
    let Response::Prepared(summary) = reply.try_recv().unwrap().unwrap() else {
        panic!("Expected a native scratch proposal");
    };
    let preview = summary["previewId"].as_u64().unwrap();
    assert_eq!(session.document(), &project);
    host.approve(&mut session, client.id(), preview, "Apply rough cut")
        .unwrap();
    let active = session.document().composition();
    let a = active
        .layers
        .iter()
        .find(|layer| layer.id == "recut-A")
        .unwrap();
    let b = active
        .layers
        .iter()
        .find(|layer| layer.id == "recut-B")
        .unwrap();
    let cut = evaluate::frame_time(active, 90 - 15).unwrap();
    assert!(evaluate::layer_active(
        a,
        evaluate::frame_time(active, 74).unwrap()
    ));
    assert!(!evaluate::layer_active(a, cut));
    assert!(evaluate::layer_active(b, cut));
    assert_eq!(
        evaluate::source_time(b, cut).unwrap(),
        Time::new(4, 1).unwrap()
    );
    assert!(!evaluate::layer_active(
        b,
        evaluate::frame_time(active, 165).unwrap()
    ));
    assert_eq!(session.document().compositions[1], interview);
    assert_eq!(session.history().actions, ["Apply rough cut"]);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.document(), &project);
}

#[test]
fn new_source_id_or_relinked_content_cannot_reuse_old_selects() {
    let original = transcript("interview", 'a');
    let proposal = plan(&original);
    for other in [
        transcript("another-interview", 'a'),
        transcript("interview", 'b'),
    ] {
        assert_eq!(other.words[0].id, original.words[0].id);
        assert!(proposal
            .compile(&other, &proposal.outputs, &BTreeMap::new(), "recut")
            .is_err());
    }
}

#[test]
fn cut_and_captions_cannot_add_unrequested_graphics() {
    let source = transcript("interview", 'a');
    let proposal = plan(&source);
    let allowed = proposal.outputs.clone();
    let result = proposal
        .compile(&source, &allowed, &BTreeMap::new(), "recut")
        .unwrap();
    assert!(result.graphics.is_empty());
    for (kind, anchor) in [
        (Output::OpeningTitle, None),
        (Output::SpeakerLabel, Some("B")),
    ] {
        let mut extra = proposal.clone();
        extra.graphics.push(graphic(kind.clone(), anchor));
        assert!(extra
            .compile(&source, &allowed, &BTreeMap::new(), "recut")
            .is_err());
        extra.outputs.insert(kind);
        assert!(extra
            .compile(&source, &allowed, &BTreeMap::new(), "recut")
            .is_err());
    }
}

#[test]
fn title_duration_must_be_resolved_before_a_preview_is_compiled() {
    let source = transcript("interview", 'a');
    let mut proposal = plan(&source);
    proposal.outputs.insert(Output::OpeningTitle);
    proposal.graphics.push(graphic(Output::OpeningTitle, None));
    let allowed = proposal.outputs.clone();
    let error = proposal
        .compile(&source, &allowed, &BTreeMap::new(), "recut")
        .err()
        .unwrap();
    assert!(
        error.contains("counts in the requested duration"),
        "{error}"
    );

    proposal.title_counts_in_target = Some(true);
    assert!(proposal
        .compile(&source, &allowed, &BTreeMap::new(), "recut")
        .is_err());
    proposal.title_counts_in_target = Some(false);
    let result = proposal
        .compile(&source, &allowed, &BTreeMap::new(), "recut")
        .unwrap();
    assert_eq!(result.actual_ms, 8000);
    assert_eq!(result.captions[0].start_ms, 2000);
    assert_eq!(result.captions[1].end_ms, 8000);
}

#[test]
#[ignore = "Native replay of an actual local-model report; real media/Metal/font required, no inference"]
#[cfg(target_os = "macos")]
fn replay_actual_story_report_through_measured_captions_apply_and_undo() {
    use aetherflow_headless::agents::{story_proposals, story_source};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    let receipt_path = std::path::PathBuf::from(std::env::var_os("AFS_STORY_REPLAY").unwrap());
    let root = std::path::PathBuf::from(std::env::var_os("AFS_STORY_RECEIPTS").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let receipt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
    let plan = Plan::parse(receipt["plan"].clone()).unwrap();
    let transcript: Transcript = serde_json::from_value(receipt["transcript"].clone()).unwrap();
    transcript.validate().unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("AFS_STORY_VIDEO_SOURCE").unwrap())
        .canonicalize()
        .unwrap();
    let raw = aetherflow_headless::media::run_helper(&[
        "probe".into(),
        path.to_string_lossy().into_owned(),
    ])
    .unwrap();
    let probe: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let (frame, _) = aetherflow_headless::media::decode_gpu_video_source_with_key_cancelable(
        &path,
        Time::new(0, 1).unwrap(),
        &|| false,
    )
    .unwrap();
    let item=serde_json::from_value(json!({"id":transcript.source_id,"type":"video","name":"Approved local replay source","path":path,"size":frame.display_size,"duration":probe["duration"],"colorLinear":[1,1,1,1]})).unwrap();
    let facts = story_source::verify(&item, &path, &AtomicBool::new(false)).unwrap();
    assert!(facts.matches_transcript(&transcript));
    let mut doc = editor::blank();
    doc.assets.push(item);
    editor::feature(&mut doc, "media-sources.v1");
    editor::feature(&mut doc, "project-items.v1");
    let before = doc.clone();
    let mut session = Session::new(doc).unwrap();
    let mut host = Host::default();
    let typography = serde_json::from_value(
        json!({"fontId":"caption-font","content":"","size":48,"weight":400,"color":[255,255,255,255]}),
    )
    .unwrap();
    let mut layout = aetherflow_headless::captions::Layout::default();
    layout.wrap_columns = 32;
    let mut fonts = BTreeMap::from([(
        "caption-font".into(),
        std::path::PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"),
    )]);
    if let Ok(graphic_fonts) = std::env::var("AFS_STORY_REPLAY_FONTS") {
        for (id, font) in
            serde_json::from_str::<BTreeMap<String, std::path::PathBuf>>(&graphic_fonts).unwrap()
        {
            assert!(fonts.insert(id, font).is_none());
        }
    }
    let resources = Resources::new(&root, fonts).unwrap();
    let compiled = plan
        .compile(&transcript, &plan.outputs, &BTreeMap::new(), "replay")
        .unwrap();
    let start = Instant::now();
    let mut proposal = story_proposals::Proposal::default();
    proposal
        .begin(
            &mut host,
            &session,
            story_proposals::Input {
                plan: &plan,
                transcript: &transcript,
                requested: &plan.outputs,
                manual: &BTreeMap::new(),
                namespace: "replay",
                fps: session.document().composition().fps,
                typography: &typography,
                layout: &layout,
                resources,
            },
        )
        .unwrap();
    while !proposal.ready() {
        host.poll(&session);
        proposal.poll(&mut host, &session);
        assert_eq!(session.document(), &before);
        assert!(
            proposal.pending() && start.elapsed() < Duration::from_secs(120),
            "{}",
            proposal.message
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let cues = proposal.cues.clone();
    assert!(!cues.is_empty());
    let image = proposal.rendered().unwrap().frame.readback_image().unwrap();
    std::fs::write(
        root.join("native-preview.png"),
        aetherflow_headless::render::png_bytes(&image).unwrap(),
    )
    .unwrap();
    assert_eq!(proposal.graphic_previews().len(), plan.graphics.len());
    for (id, preview) in proposal.graphic_previews() {
        let image = preview.frame.readback_image().unwrap();
        std::fs::write(
            root.join(format!("graphic-{id}.png")),
            aetherflow_headless::render::png_bytes(&image).unwrap(),
        )
        .unwrap();
    }
    let composition = proposal.apply(&mut host, &mut session).unwrap();
    assert_eq!(session.history().actions.len(), 1);
    let applied = session.snapshot().document;
    let comp = applied
        .compositions
        .iter()
        .find(|c| c.id == composition)
        .unwrap();
    let text = comp
        .layers
        .iter()
        .filter(|layer| layer.id.starts_with("replay-caption-"))
        .filter_map(|layer| aetherflow_headless::text::source(&applied, layer.source.as_deref()?))
        .collect::<Vec<_>>();
    assert_eq!(text.len(), cues.len());
    assert!(text
        .iter()
        .all(|style| style.size == 48. && style.weight == 400));
    let actual_words = text
        .iter()
        .flat_map(|style| style.content.split_whitespace())
        .collect::<Vec<_>>();
    let expected_words = compiled
        .cuts
        .iter()
        .flat_map(|cut| cut.text.split_whitespace())
        .collect::<Vec<_>>();
    assert_eq!(actual_words, expected_words);
    for (layer, cue) in comp
        .layers
        .iter()
        .filter(|layer| layer.id.starts_with("replay-caption-"))
        .zip(&cues)
    {
        let timing = layer.timing.as_ref().unwrap();
        assert_eq!(
            timing.in_point,
            Time::new(cue.start_ms as i64, 1000).unwrap()
        );
        assert_eq!(
            timing.out_point,
            Time::new(cue.end_ms as i64, 1000).unwrap()
        );
    }
    let handoffs =
        aetherflow_headless::agents::editorial_handoff::prepare(&plan, &compiled).unwrap();
    for graphic in handoffs {
        let prefix = format!(
            "replay-g-{}-",
            &aetherflow_headless::creative_knowledge::content_sha256(graphic.id.as_bytes())[..16]
        );
        let layers = comp
            .layers
            .iter()
            .filter(|layer| layer.id.starts_with(&prefix))
            .collect::<Vec<_>>();
        assert!(!layers.is_empty());
        for layer in &layers {
            let timing = layer.timing.as_ref().unwrap();
            assert_eq!(
                timing.in_point,
                Time::new(graphic.timeline_start_ms as i64, 1000).unwrap()
            );
            assert_eq!(
                timing.out_point,
                Time::new(graphic.timeline_end_ms as i64, 1000).unwrap()
            );
        }
        let text = layers
            .into_iter()
            .filter_map(|layer| {
                aetherflow_headless::text::source(&applied, layer.source.as_deref()?)
            })
            .map(|style| style.content.clone())
            .collect::<Vec<_>>();
        assert_eq!(text, graphic.copy_lines);
    }
    std::fs::write(
        root.join("applied-document.json"),
        serde_json::to_vec_pretty(&applied).unwrap(),
    )
    .unwrap();
    let mut inspection = applied.clone();
    inspection.active_composition = Some(composition);
    let project_path = root.join("Interview-60s-review.afp");
    let mut target = aetherflow_headless::storage::SaveTarget::new(project_path.clone()).unwrap();
    target
        .save(&inspection, aetherflow_headless::storage::Fault::None)
        .unwrap();
    let reopened = aetherflow_headless::storage::open(&project_path).unwrap();
    assert_eq!(reopened.composition().id, inspection.composition().id);
    assert_eq!(
        reopened.composition().layers,
        inspection.composition().layers
    );
    let reopened_session = Session::new(reopened).unwrap();
    assert!(
        reopened_session.history().actions.is_empty(),
        "Opening a saved cut must not reapply edits"
    );
    let audio_path = root.join("audio-inspection.json");
    std::fs::write(&audio_path, serde_json::to_vec(&inspection).unwrap()).unwrap();
    let audio = std::process::Command::new(aetherflow_headless::movie::helper().unwrap())
        .arg("audio-plan")
        .arg(audio_path)
        .output()
        .unwrap();
    assert!(audio.status.success());
    let audio: serde_json::Value = serde_json::from_slice(&audio.stdout).unwrap();
    let audio = audio.as_array().unwrap();
    assert_eq!(audio.len(), compiled.cuts.len());
    for (actual, cut) in audio.iter().zip(&compiled.cuts) {
        for (key, value) in [
            ("begin", cut.timeline_start_ms as f64 / 1000.),
            ("end", cut.timeline_end_ms as f64 / 1000.),
            (
                "offset",
                (cut.timeline_start_ms as f64 - cut.source_start_ms as f64) / 1000.,
            ),
        ] {
            assert!((actual[key].as_f64().unwrap() - value).abs() < 1e-6);
        }
    }
    session.undo(session.revision()).unwrap();
    assert_eq!(session.document(), &before);
    assert_eq!(facts.source_fingerprint, story_plan_fingerprint(&path));
    std::fs::write(root.join("acceptance.json"),serde_json::to_vec_pretty(&json!({"actualModelThisRun":false,"inferenceSource":receipt_path,"entryPoint":"native proposal replay of actual locally generated report","measuredCaptionFontSize":48,"wordsPreserved":true,"cueTimingsPreserved":true,"sourceUnchanged":true,"explicitApply":true,"oneUndo":true,"nativeAudioIntervalMapping":true,"nativeGui":"not_run","seconds":start.elapsed().as_secs_f64(),"cuts":compiled.cuts.len(),"captions":cues.len(),"actualMs":compiled.actual_ms,"verifiedGraphicCount":plan.graphics.len()})).unwrap()).unwrap();
    fn story_plan_fingerprint(path: &std::path::Path) -> String {
        aetherflow_headless::agents::story_plan::source_file_fingerprint(
            path,
            &AtomicBool::new(false),
        )
        .unwrap()
    }
}
