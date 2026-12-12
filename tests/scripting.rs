use aetherflow_headless::{
    capabilities, editor, scripting,
    session::{Command, Session},
    storage,
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
fn execute(
    source: &str,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> aetherflow_headless::Result<scripting::Proposal> {
    let dir = std::env::temp_dir().join(format!(
        "afs-script-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.py");
    std::fs::write(&path, source).unwrap();
    let result = scripting::run(
        Path::new(scripting::default_python_executable()),
        &path,
        b"{}".to_vec(),
        cancel,
        timeout,
    );
    std::fs::remove_dir_all(dir).unwrap();
    result
}
#[test]
fn real_python_proposal_is_atomic_persistent_and_undoable() {
    let mut s = Session::new(editor::blank()).unwrap();
    let before = s.snapshot();
    let id = &before.document.composition().layers[0].id;
    let source = format!("import json\nprint(json.dumps({{'version':1,'label':'Script appearance','commands':[{{'op':'name','layer':{id:?},'value':'Scripted'}},{{'op':'opacity','layer':{id:?},'value':0.25}}]}}))");
    let proposal = execute(
        &source,
        Duration::from_secs(10),
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    let edit = scripting::prepare(&s, &before, &proposal).unwrap();
    assert_eq!(s.snapshot().document, before.document);
    capabilities::commit_named(&mut s, edit, &proposal.label).unwrap();
    assert_eq!(s.snapshot().document.composition().layers[0].opacity, 0.25);
    assert_eq!(s.history().actions, vec!["Script appearance"]);
    let bytes =
        storage::project_bytes(&s.snapshot().document, Path::new("/tmp/script.afp")).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("Scripted"));
    let path = std::env::temp_dir().join(format!("afs-script-save-{}.afp", std::process::id()));
    storage::atomic_write(&path, &bytes, storage::Fault::None).unwrap();
    let reopened = storage::open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(reopened, s.snapshot().document);
    let original_frame = aetherflow_headless::render::at_frame(&before.document, 0).unwrap();
    let rendered = aetherflow_headless::render::at_frame(&reopened, 0).unwrap();
    let peak_before = original_frame
        .pixels
        .iter()
        .map(|p| p[3])
        .fold(0.0_f32, f32::max);
    let peak_after = rendered.pixels.iter().map(|p| p[3]).fold(0.0_f32, f32::max);
    assert!(peak_before > 0.9);
    assert!((peak_after - 0.25).abs() < 0.005);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before.document);
    s.redo(s.revision()).unwrap();
    assert_eq!(
        s.snapshot().document.composition().layers[0].name,
        "Scripted"
    );
    let other = Session::new(before.document.clone()).unwrap();
    assert_eq!(
        scripting::prepare(&other, &before, &proposal)
            .err()
            .unwrap()
            .code,
        "SESSION_CONFLICT"
    );
    assert_eq!(
        scripting::prepare(&s, &before, &proposal)
            .err()
            .unwrap()
            .code,
        "REVISION_CONFLICT"
    );
    let now = s.snapshot();
    let mut broken = proposal;
    broken.commands.push(Command::RemoveLayer {
        layer: "missing".into(),
    });
    assert!(scripting::prepare(&s, &now, &broken).is_err());
    assert_eq!(s.snapshot().document, now.document);
}
#[test]
fn process_failures_limits_and_running_cancellation_return_without_edits() {
    for (source, code) in [
        ("raise RuntimeError('fixture failure')", "SCRIPT_PROCESS"),
        ("print('not JSON')", "SCRIPT_PROTOCOL"),
        ("print('x'*1100000)", "SCRIPT_OUTPUT_LIMIT"),
    ] {
        assert_eq!(
            execute(
                source,
                Duration::from_secs(10),
                Arc::new(AtomicBool::new(false))
            )
            .unwrap_err()
            .code,
            code
        );
    }
    assert_eq!(
        execute(
            "import time; time.sleep(5)",
            Duration::from_millis(150),
            Arc::new(AtomicBool::new(false))
        )
        .unwrap_err()
        .code,
        "SCRIPT_TIMEOUT"
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        signal.store(true, Ordering::Relaxed);
    });
    assert_eq!(
        execute(
            "import time; time.sleep(5)",
            Duration::from_secs(10),
            cancel
        )
        .unwrap_err()
        .code,
        "CANCELLED"
    );
}
