//! Explicit real-provider transport gate. Planning is scripted, not autonomous-design evidence.
use aetherflow_headless::{
    agents::{qwen::LocalQwen, Limits, Reasoner, Run, Status},
    capabilities::{dispatch::Grant, live::Host},
    creative, editor,
    session::Session,
    vision_review,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};
struct VisionHarness {
    provider: LocalQwen,
    actions: VecDeque<Value>,
    reviewing: bool,
}
impl Reasoner for VisionHarness {
    fn start(&mut self, _request: Value) -> Result<(), String> {
        self.reviewing = false;
        Ok(())
    }
    fn start_review(&mut self, request: &vision_review::Request) -> Result<(), String> {
        self.reviewing = true;
        self.provider.start_review(request)
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        if self.reviewing {
            self.provider.poll()
        } else {
            self.actions.pop_front().map(Ok)
        }
    }
    fn cancel(&mut self) {
        self.provider.cancel()
    }
    fn receipt(&self) -> Value {
        if self.reviewing {
            self.provider.receipt()
        } else {
            Value::Null
        }
    }
}
#[test]
#[ignore = "requires installed local LLaVA, enrolled Python provider, native GPU and macOS; explicit real-vision gate"]
fn actual_local_vision_reviews_general_native_scratch_through_existing_run() {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = PathBuf::from(
        std::env::var_os("AFS_AGENT_QWEN_STORE")
            .expect("Select the existing canonical local model store"),
    );
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("afs-general-vision-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let session = Session::new(editor::blank()).unwrap();
    let original = session.snapshot().document;
    let comp = session.document().composition().id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let call = |capability: &str, arguments: Value| json!({"kind":"call","intent":"Exercise bounded general visual transport","capability":capability,"arguments":arguments});
    let model = VisionHarness {
        provider: LocalQwen::new(project, store, root.clone()),
        reviewing: false,
        actions: VecDeque::from([
            call(
                "creative.edit",
                json!({"compositionId":comp,"operation":{"kind":"shape","id":"native-review-rectangle","name":"Native review geometry","position":[140,90],"size":[160,100],"color":[0.1,0.3,0.6,1]}}),
            ),
            call("composition.inspect", json!({"compositionId":comp})),
            call(
                "design.review",
                json!({"compositionId":comp,"frames":[0,15],"divisor":1,"focus":"Describe visible layout and geometry. These are sampled frames; do not invent continuous motion defects or measurements. This is a transport qualification, not subjective design acceptance."}),
            ),
            json!({"kind":"finish","summary":"Native generic frames received an actual local vision critique; prepared changes await human review."}),
        ]),
    };
    let mut run = Run::start(
        model,
        client,
        &session,
        comp,
        "Qualify general native visual review transport; do not claim autonomous planning.".into(),
        Limits {
            duration: Duration::from_secs(300),
            ..Default::default()
        },
    )
    .unwrap();
    run.enable_creative_planning().unwrap();
    run.require_prepared_edit();
    let start = Instant::now();
    while run.status().running() {
        host.poll(&session);
        run.poll(&session);
        assert!(start.elapsed() < Duration::from_secs(320));
        std::thread::sleep(Duration::from_millis(20));
    }
    let evidence = json!({"status":run.status(),"message":run.message(),"wallSeconds":start.elapsed().as_secs_f64(),"planning":"Scripted transport fixture; no autonomous creative-language-model success claimed","liveUnchanged":session.snapshot().document==original,"events":run.events()});
    if let Some(path) = std::env::var_os("AFS_CREATIVE_VISION_RECEIPT") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    eprintln!(
        "{}",
        json!({"status":run.status(),"wallSeconds":start.elapsed().as_secs_f64(),"planning":"scripted","vision":"real enrolled provider"})
    );
    assert_eq!(*run.status(), Status::AwaitingApproval, "{}", run.message());
    assert!(run
        .events()
        .iter()
        .any(|e| e.kind == "visionResult" && e.value["report"]["reviewed"] == true));
    assert_eq!(session.snapshot().document, original);
    drop(run);
    drop(host);
    std::fs::remove_dir_all(root).unwrap();
}
