use aetherflow_headless::{
    editor, error, evaluate, export, render,
    session::{Command, Session},
    storage,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
};

fn open_render_project(
    path: &Path,
) -> aetherflow_headless::Result<(aetherflow_headless::document::Document, bool)> {
    let document = storage::open(path)?;
    let migration =
        aetherflow_headless::workflows::reconcile_graph_output_instances_for_open(&document)
            .map_err(|message| error("INVALID_WORKFLOW_BRIDGE", "project", &message))?;
    Ok(match migration {
        Some(document) => (document, true),
        None => (document, false),
    })
}

fn initial_project_path(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<Option<PathBuf>, String> {
    let mut project = None;
    for argument in args.into_iter().skip(1) {
        let Some(argument_text) = argument.to_str() else {
            return Err("bridge arguments must be valid UTF-8".into());
        };
        if matches!(
            argument_text,
            "--plugin-sandbox=required" | "--plugin-sandbox=legacy"
        ) {
            continue;
        }
        if argument_text.starts_with("--plugin-sandbox=") || argument_text.starts_with('-') {
            return Err(format!("unknown bridge argument: {argument_text}"));
        }
        if project.is_some() {
            return Err("bridge accepts at most one initial project path".into());
        }
        project = Some(PathBuf::from(argument));
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::{execute, initial_project_path, Request};
    use aetherflow_headless::{editor, session::Session, storage};
    use std::{ffi::OsString, path::PathBuf};

    #[test]
    fn sandbox_switch_does_not_replace_initial_project_argument() {
        let args = [
            OsString::from("afs-bridge"),
            OsString::from("--plugin-sandbox=required"),
            OsString::from("project.afp"),
        ];
        assert_eq!(
            initial_project_path(args).unwrap(),
            Some(PathBuf::from("project.afp"))
        );
    }

    #[test]
    fn protocol_open_reconciles_in_memory_and_undo_restores_previous_session() {
        use aetherflow_headless::workflows as wf;
        use serde_json::json;

        let mut document = aetherflow_headless::editor::blank();
        aetherflow_headless::editor::materialize_sources(&mut document).unwrap();
        let target_composition = document.composition().id.clone();
        let mut workflow = wf::new_workflow("bridge-open-migration", "Bridge Open Migration");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&document, &mut source, &document.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut effect = wf::new_node(&workflow, "effect:invert");
        effect.inputs = vec![Some(wf::Link {
            node: source_id,
            port: "Image".into(),
        })];
        let effect_id = effect.id.clone();
        workflow.nodes.push(effect);
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        document = wf::connect_timeline_input(
            &document,
            "bridge-open-migration",
            &target_id,
            0,
            &effect_id,
            "Image",
        )
        .unwrap();
        let mut book = wf::read(&document).unwrap();
        book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance
            .offset = [30.0, 0.0];
        document
            .extensions
            .insert(wf::EXT.into(), serde_json::to_value(book).unwrap());

        let path = std::env::temp_dir().join(format!(
            "afs-bridge-open-migration-{}.afp",
            std::process::id()
        ));
        let original_bytes = storage::project_bytes(&document, &path).unwrap();
        std::fs::write(&path, &original_bytes).unwrap();
        let previous = editor::demo();
        let mut session = Session::new(previous).unwrap();
        let initial = session.snapshot();
        session.saved(&initial);
        let before = initial.document;
        let mut pending = None;
        let mut targets = std::collections::HashMap::new();
        let request = Request {
            version: 1,
            id: json!(1),
            op: "open".into(),
            expected_revision: Some(0),
            commands: vec![],
            path: Some(path.display().to_string()),
            frame: None,
            composition_id: None,
            index: None,
        };

        let result = execute(&request, &mut session, &mut pending, &mut targets).unwrap();

        assert_eq!(result["revision"], 1);
        assert!(session.dirty());
        let opened = session.snapshot();
        let opened_bridges = wf::timeline_bridges(&opened.document).unwrap();
        let bridge = &opened_bridges.bridges[0];
        let wrapper = opened
            .document
            .compositions
            .iter()
            .find(|composition| {
                Some(composition.id.as_str()) == bridge.instance_composition.as_deref()
            })
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| Some(layer.id.as_str()) == bridge.instance_layer.as_deref())
            .unwrap();
        assert_eq!(inner.position[0], 30.0);
        assert_eq!(std::fs::read(&path).unwrap(), original_bytes);

        session.undo(session.revision()).unwrap();
        assert!(!session.dirty());
        assert_eq!(session.snapshot().document, before);
        assert_eq!(std::fs::read(&path).unwrap(), original_bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bridge_rejects_unknown_flags_and_extra_project_paths() {
        assert!(
            initial_project_path([OsString::from("afs-bridge"), OsString::from("--unknown")])
                .is_err()
        );
        assert!(initial_project_path([
            OsString::from("afs-bridge"),
            OsString::from("one.afp"),
            OsString::from("two.afp"),
        ])
        .is_err());
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    version: u32,
    id: Value,
    op: String,
    #[serde(default)]
    expected_revision: Option<u64>,
    #[serde(default)]
    commands: Vec<Command>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    frame: Option<i64>,
    #[serde(default)]
    composition_id: Option<String>,
    #[serde(default)]
    index: Option<usize>,
}
fn execute(
    r: &Request,
    s: &mut Session,
    pending: &mut Option<aetherflow_headless::capabilities::PreparedEdit>,
    targets: &mut std::collections::HashMap<String, storage::SaveTarget>,
) -> aetherflow_headless::Result<Value> {
    if r.version != 1 {
        return Err(error(
            "PROTOCOL_VERSION",
            "version",
            "only protocol 1 is supported",
        ));
    }
    let expected = || {
        r.expected_revision.ok_or_else(|| {
            error(
                "MISSING_REVISION",
                "expectedRevision",
                "query the current revision",
            )
        })
    };
    let path = || {
        r.path
            .as_deref()
            .ok_or_else(|| error("MISSING_PATH", "path", "path is required"))
    };
    match r.op.as_str() {
        "capabilities" => Ok(aetherflow_headless::capabilities::registry()),
        "history" => {
            Ok(serde_json::to_value(aetherflow_headless::capabilities::history(s)).unwrap())
        }
        "historyGoto" => {
            let index = r.index.ok_or_else(|| {
                error("MISSING_INDEX", "index", "Choose a retained history state")
            })?;
            let revision = aetherflow_headless::capabilities::history_goto(s, expected()?, index)?;
            Ok(json!({"revision":revision}))
        }
        "query" => {
            Ok(json!({"revision":s.revision(),"dirty":s.dirty(),"document":s.snapshot().document}))
        }
        "apply" => {
            aetherflow_headless::capabilities::apply(s, expected()?, &r.commands, None)?;
            Ok(json!({"revision":s.revision()}))
        }
        "prepare" => {
            *pending = None;
            let edit = aetherflow_headless::capabilities::prepare(s, expected()?, &r.commands)?;
            let summary = edit.summary();
            *pending = Some(edit);
            Ok(summary)
        }
        "commit" => {
            let edit = pending
                .take()
                .ok_or_else(|| error("NO_TRANSACTION", "commit", "prepare first"))?;
            let revision = aetherflow_headless::capabilities::commit(s, edit)?;
            Ok(json!({"revision":revision}))
        }
        "cancel" => {
            *pending = None;
            Ok(json!({"cancelled":true,"revision":s.revision()}))
        }
        "undo" => {
            s.undo(expected()?)?;
            Ok(json!({"revision":s.revision()}))
        }
        "redo" => {
            s.redo(expected()?)?;
            Ok(json!({"revision":s.revision()}))
        }
        "activate" => {
            if expected()? != s.revision() {
                return Err(error(
                    "REVISION_CONFLICT",
                    "expectedRevision",
                    "stale composition selection",
                ));
            }
            s.activate(r.composition_id.as_deref().ok_or_else(|| {
                error("MISSING_FIELD", "compositionId", "composition ID required")
            })?)?;
            Ok(
                json!({"revision":s.revision(),"compositionId":s.snapshot().document.composition().id}),
            )
        }
        "open" => {
            let (doc, _reconciled) = open_render_project(Path::new(path()?))?;
            s.apply(expected()?, &[Command::ReplaceDocument { document: doc }])?;
            Ok(json!({"revision":s.revision()}))
        }
        "save" => {
            if expected()? != s.revision() {
                return Err(error("REVISION_CONFLICT", "expectedRevision", "stale save"));
            }
            let snap = s.snapshot();
            let destination = path()?.to_string();
            if !targets.contains_key(&destination) {
                targets.insert(
                    destination.clone(),
                    storage::SaveTarget::new(destination.clone().into())?,
                );
            }
            targets
                .get_mut(&destination)
                .unwrap()
                .save(&snap.document, storage::Fault::None)?;
            s.saved(&snap);
            Ok(json!({"revision":s.revision(),"dirty":s.dirty()}))
        }
        "render" => {
            let document = s.snapshot().document;
            let time = evaluate::frame_time(document.composition(), r.frame.unwrap_or(0))?;
            let frame = render::at_time_gpu_cancelable(&document, time, &|| false)?;
            let bytes = export::gpu_image_bytes(
                &frame,
                export::ImageFormat::Png8,
                None,
                &std::sync::atomic::AtomicBool::new(false),
            )?;
            storage::atomic_write(Path::new(path()?), &bytes, storage::Fault::None)?;
            Ok(
                json!({"revision":s.revision(),"width":frame.width(),"height":frame.height(),"time":frame.time()}),
            )
        }
        _ => Err(error(
            "UNKNOWN_OPERATION",
            "op",
            "unknown protocol operation",
        )),
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    aetherflow_headless::app_profile::validate_startup().map_err(std::io::Error::other)?;
    aetherflow_headless::plugin_api::initialize_plugin_execution_policy_for_process(
        &std::env::args_os().collect::<Vec<_>>(),
    )?;
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences()?;
    let initial = initial_project_path(std::env::args_os())
        .map_err(std::io::Error::other)?
        .map(|path| open_render_project(&path).map(|(document, _)| document))
        .transpose()?
        .unwrap_or_else(editor::demo);
    let mut s = Session::new(initial)?;
    let mut pending = None;
    let mut targets = std::collections::HashMap::new();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    loop {
        let mut bytes = Vec::new();
        let n = (&mut input).take(1_048_577).read_until(b'\n', &mut bytes)?;
        if n == 0 {
            break;
        }
        if !bytes.ends_with(b"\n") || n > 1_048_576 {
            break;
        }
        let result = match serde_json::from_slice::<Request>(&bytes) {
            Ok(r) => match execute(&r, &mut s, &mut pending, &mut targets) {
                Ok(value) => json!({"version":1,"id":r.id,"ok":true,"result":value}),
                Err(e) => json!({"version":1,"id":r.id,"ok":false,"error":e}),
            },
            Err(e) => {
                json!({"version":1,"ok":false,"error":{"code":"INVALID_REQUEST","message":e.to_string()}})
            }
        };
        serde_json::to_writer(&mut output, &result)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
