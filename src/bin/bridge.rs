use aetherflow_headless::{
    editor, error, render,
    session::{Command, Session},
    storage,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, Read, Write},
    path::Path,
};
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
}
fn execute(
    r: &Request,
    s: &mut Session,
    pending: &mut Option<(u64, Vec<Command>)>,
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
        "query" => {
            Ok(json!({"revision":s.revision(),"dirty":s.dirty(),"document":s.snapshot().document}))
        }
        "apply" => {
            s.apply(expected()?, &r.commands)?;
            Ok(json!({"revision":s.revision()}))
        }
        "prepare" => {
            *pending = None;
            let rev = expected()?;
            if rev != s.revision() {
                return Err(error(
                    "REVISION_CONFLICT",
                    "expectedRevision",
                    "stale revision",
                ));
            }
            let mut scratch = Session::new(s.snapshot().document)?;
            scratch.apply(0, &r.commands)?;
            *pending = Some((rev, r.commands.clone()));
            Ok(json!({"prepared":true}))
        }
        "commit" => {
            let (rev, commands) = pending
                .take()
                .ok_or_else(|| error("NO_TRANSACTION", "commit", "prepare first"))?;
            s.apply(rev, &commands)?;
            Ok(json!({"revision":s.revision()}))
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
            let doc = storage::open(Path::new(path()?))?;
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
            let image = render::at_frame(&s.snapshot().document, r.frame.unwrap_or(0))?;
            storage::atomic_write(
                Path::new(path()?),
                &render::png_bytes(&image)?,
                storage::Fault::None,
            )?;
            Ok(
                json!({"revision":s.revision(),"width":image.width,"height":image.height,"time":image.time}),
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
    let initial = std::env::args()
        .nth(1)
        .map(|p| storage::open(Path::new(&p)))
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
