//! Native Creative Assistant Python subset. The worker cannot acquire native
//! authority; only the owner can extend a private validated journal.
use super::{invoke_view, Grant, Invocation, Outcome, PreparedInvocation, Session};
use crate::{error, Result};
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Read, Write}, process::{Child, Command, Stdio}, sync::{atomic::{AtomicBool, Ordering}, mpsc}, time::{Duration, Instant}};
const WORKER: &str = include_str!("creative_python_worker.py");
const MAX_LINE: usize = 32768;
const MAX_OUTPUT: usize = 16384;
const MAX_CALLS: usize = 32;
const MAX_WALL: Duration = Duration::from_secs(8);
/// Resolve only a bundled standalone interpreter. A bare development/test
/// binary may explicitly enroll the already packaged runtime through its host
/// environment; no app ever falls back to host Xcode/PATH or a model-chosen path.
fn runtime() -> Option<(std::path::PathBuf,std::path::PathBuf)> {
    if !cfg!(target_os="macos") || !std::path::Path::new("/usr/bin/sandbox-exec").is_file(){return None}
    let exe=std::env::current_exe().ok()?.canonicalize().ok()?;
    let macos=exe.parent()?;
    let root=if macos.file_name().is_some_and(|v|v=="MacOS")
        && macos.parent().and_then(|v|v.file_name()).is_some_and(|v|v=="Contents")
        && macos.parent()?.parent()?.extension().is_some_and(|v|v=="app") {
        macos.parent()?.join("Resources/assistant-runtime/python")
    } else if cfg!(debug_assertions) {
        std::path::PathBuf::from(std::env::var_os("AETHERFLOW_CREATIVE_PYTHON_DEV_ROOT")?)
    } else {return None};
    if !root.is_absolute() || root.canonicalize().ok()?!=root {return None}
    let python=root.join("bin/python3");
    if !python.is_file() || python.canonicalize().ok()?!=python || !root.join("lib/python3.12").is_dir(){return None}
    Some((root,python))
}
pub(super) fn available() -> bool { runtime().is_some() }
fn reject(message: &str) -> crate::Error { error("CREATIVE_SCRIPT_REJECTED","code",message) }
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
}
fn send(w: &mut impl Write, v: &Value) -> Result<()> {
    let bytes=serde_json::to_vec(v).map_err(|_|reject("could not encode worker message"))?;
    if bytes.len()>MAX_LINE {return Err(reject("worker message byte budget exceeded"))}
    w.write_all(&bytes).and_then(|_|w.write_all(b"\n")).and_then(|_|w.flush()).map_err(|_|reject("worker pipe closed"))
}
fn scrub(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(k,_)|!matches!(k.to_lowercase().as_str(),"path"|"filepath"|"sourcepath"|"directory"|"root"|"token"|"credential"|"authorization"|"endpoint")).map(|(k,v)|(k,scrub(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().map(scrub).collect()),
        v=>v
    }
}
fn permitted(name:&str)->bool {
    matches!(name,"creative.edit"|"creative.operations"|"composition.create"|"composition.update"|"composition.duplicate"|"composition.inspect"|"project.inspect"|"layer.inspect"|"asset.inspect"|"text.bounds"|"fonts.inspect"|"effects.inspect"|"design.diagnostics")
}
pub(super) fn run(session:&Session, grant:&Grant, previous:Option<&PreparedInvocation>, request:&Invocation, cancel:&AtomicBool)->Result<Outcome> {
    if !available() || !grant.creative_python || !grant.tool_allowed("creative.edit") {
        return Err(error("PERMISSION_DENIED","creative.python","Host did not enroll scoped Python execution"))
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input { code:String }
    let input:Input=serde_json::from_value(request.arguments.clone()).map_err(|_|reject("Expected a code string"))?;
    if input.code.len()>16384 {return Err(reject("script exceeds 16 KiB"))}
    let (runtime_root,python)=runtime().ok_or_else(||reject("bundled standalone Python unavailable; no host fallback"))?;
    let root=serde_json::to_string(runtime_root.to_str().ok_or_else(||reject("runtime root must be UTF-8"))?).map_err(|_|reject("runtime root encoding"))?;
    let executable=serde_json::to_string(python.to_str().ok_or_else(||reject("runtime executable must be UTF-8"))?).map_err(|_|reject("runtime executable encoding"))?;
    let policy=format!(r#"(version 1)(allow default)(deny network*)(deny file-write*)(deny process-fork)
(deny file-read-data (require-all (subpath "/Users") (require-not (subpath {root}))) (require-all (subpath "/Volumes") (require-not (subpath {root}))) (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/private/var/root") (subpath "/private/etc") (subpath "/Library/Keychains"))
(deny process-exec (require-not (literal {executable})))"#);
    let mut worker=Worker(Command::new("/usr/bin/sandbox-exec").arg("-p").arg(&policy).arg(&python).args(["-I","-S","-B","-c",WORKER])
        .env_clear().env("PATH","/usr/bin:/bin").env("LANG","C").current_dir("/")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_|reject("sandboxed runtime unavailable; did not execute"))?);
    let mut input_pipe=worker.0.stdin.take().ok_or_else(||reject("missing worker input"))?;
    let stdout=worker.0.stdout.take().ok_or_else(||reject("missing worker output"))?;
    let (tx,rx)=mpsc::sync_channel::<Result<Value>>(1);
    std::thread::spawn(move || {
        let mut reader=BufReader::new(stdout);
        loop {
            let mut buf=Vec::new();
            match reader.by_ref().take((MAX_LINE+1) as u64).read_until(b'\n',&mut buf) {
                Ok(0)=>break,
                Ok(n) if n<=MAX_LINE && buf.last()==Some(&b'\n') => {
                    let value=serde_json::from_slice(&buf).map_err(|_|reject("invalid worker message"));
                    if tx.send(value).is_err(){break}
                },
                _=>{let _=tx.send(Err(reject("worker exceeded message budget")));break}
            }
        }
    });
    send(&mut input_pipe,&json!({"code":input.code}))?;
    let deadline=Instant::now()+MAX_WALL;
    let mut branch:Option<PreparedInvocation>=None;
    let mut observations=Vec::new();
    let mut calls=0usize;
    let mut emitted_bytes=0usize;
    let mut resource_poll=Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {return Err(error("CANCELLED","creative.python","Script cancelled; previous scratch preserved"))}
        if Instant::now()>=deadline {return Err(reject("script time budget exhausted; previous scratch preserved"))}
        let m=match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(v)=>v?,
            Err(mpsc::RecvTimeoutError::Timeout)=>{
                if resource_poll.elapsed()>=Duration::from_millis(250) {
                    resource_poll=Instant::now();
                    // macOS address-space limits are unreliable with shared
                    // libraries; guard allocation primitives and monitor worker RSS.
                    if let Ok(output)=Command::new("/bin/ps").args(["-o","rss=","-p",&worker.0.id().to_string()]).env_clear().output() {
                        if String::from_utf8_lossy(&output.stdout).trim().parse::<u64>().unwrap_or(0)>128*1024 {
                            return Err(reject("worker RSS budget exceeded; previous scratch preserved"));
                        }
                    }
                }
                continue
            },
            Err(_)=>return Err(reject("worker closed without successful completion"))
        };
        match m["type"].as_str() {
            Some("error")=>return Err(reject(&m["error"].as_str().unwrap_or("worker rejected script").chars().take(1500).collect::<String>())),
            Some("done")=>{
                let mut receipt=json!({"nativeCalls":calls,"emitted":observations,"committed":false,"review":"Use the native render/diagnostic and explicit Apply route to inspect this exact scratch"});
                if let Some(mut p)=branch {
                    p.operation_changed=p.edit().scratch_document()!=previous.map(|v|v.edit().scratch_document()).unwrap_or_else(||session.document());
                    let created=p.created_compositions();
                    let doc=p.edit().scratch_document();
                    let mut edges=Vec::new();
                    for c in doc.compositions.iter().filter(|c|p.inspect_scope(grant,&c.id).is_ok()) {
                        for l in &c.layers {
                            if let Some(source)=l.source.as_ref().filter(|source|created.contains(source)) {
                                edges.push(json!({"parentCompositionId":c.id,"instanceLayerId":l.id,"sourceCompositionId":source}));
                            }
                        }
                    }
                    let uninstanced:Vec<&String>=created.iter().filter(|id|!edges.iter().any(|edge|edge["sourceCompositionId"].as_str()==Some(id.as_str()))).collect();
                    receipt["compositionGraph"]=json!({"createdCompositionIds":created,"instancesOfCreatedCompositions":edges,"createdCompositionsWithoutInstance":uninstanced,"meaning":"Read-only native graph facts, not automatic scene completion. If the brief requires a precomp in the parent, verify its actual instance edge and rendered parent view."});
                    p.script_receipt=Some(receipt);p.script_used=true;return Ok(Outcome::Prepared(p))
                }
                return Ok(Outcome::Inspected(json!({"scriptReceipt":receipt})))
            },
            Some("emit")=>{
                let value=scrub(m["value"].clone());
                emitted_bytes+=serde_json::to_vec(&value).map_err(|_|reject("invalid emitted value"))?.len();
                if emitted_bytes>MAX_OUTPUT || observations.len()>=64 {return Err(reject("script output budget exceeded"))}
                observations.push(value);
            },
            Some("call")=>{
                calls+=1;
                let name=m["name"].as_str().ok_or_else(||reject("native call name required"))?;
                if calls>MAX_CALLS || !permitted(name) || !grant.tool_allowed(name) || !m["arguments"].is_object() {return Err(reject("capability denied or script call budget exceeded"))}
                // Each native call consumes the ordinary grant and global journal
                // budgets. Only the local branch can be superseded. The host's
                // previous preview remains alive on any failure.
                let inner=Invocation{version:1,session_id:request.session_id,expected_revision:request.expected_revision,capability:name.to_owned(),arguments:m["arguments"].clone()};
                let outcome=invoke_view(session,grant,&inner,cancel,branch.as_ref().or(previous)).map_err(|e|{
                    let path=format!("script.call[{calls}].{name}.{}",e.path);
                    let kind=inner.arguments["operation"]["kind"].as_str().map(|v|format!(" (operation {v})")).unwrap_or_default();
                    error(&e.code,&path,&format!("Native call {calls} {name}{kind} was refused: {}. This script's private branch was discarded; the prior scratch is unchanged.",e.message))
                })?;
                let value=match outcome {
                    Outcome::Inspected(v)=>v,
                    Outcome::Prepared(p)=>{let summary=p.summary();branch=Some(p);summary},
                    Outcome::Review(_)=>return Err(reject("in-script inference or review denied; use ordinary native review after script"))
                };
                send(&mut input_pipe,&json!({"ok":true,"value":scrub(value)}))?;
            },
            _=>return Err(reject("invalid worker protocol"))
        }
    }
}
pub(super) fn schema()->Value {
    json!({"id":"creative.python","version":1,
        "description":"Execute a bounded Python subset for editable native layers: call(name, arguments), emit(value), bounded print logs, loops, variables, arithmetic and scalar f-strings. Use only call(\"capability.name\", argument_object) with its exact string capability ID; dotted names are not Python modules/methods. Each call returns one JSON object (native result or prepared summary), not an indexed list of prior calls. Keep a separate list if collecting loop results. For creative.edit use precisely compositionId and operation (singular); native operationSchema/operationSchemas are discovery metadata, never argument keys. Use creative.operations to discover needed operation kinds. Use kind rectangle with size, position and color for procedural rectangles; never fabricate custom points. Custom shape geometry requires its exact point fields. Shape color uses linear RGBA 0..1; text style color uses sRGB byte RGBA 0..255. Creating a precomp alone does not instance it: use instance in its parent with source set to created comp ID, then inspect the real graph. The receipt reports created comp/instance edges without changing them. Only granted native inspection/authoring commands may be used. Discovery and review remain ordinary native tools. All edits form one private atomic scratch update; a failed script preserves the previous scratch. No arbitrary files, network, imports, subprocess, render inference, commit, or permissions.",
        "parameters":{"type":"object","additionalProperties":false,"required":["code"],"properties":{"code":{"type":"string","maxLength":16384}}},
        "result":{"type":"object","properties":{"previewId":{"type":"integer"},"scriptReceipt":{"type":"object"}}},
        "permissions":["host-enrolled-scoped-creative-script"],"sideEffects":["Private native scratch journal only; normal validated native assets"],
        "preconditions":["Host-enrolled sandbox runtime and creative grant; native session/revision unchanged"],
        "undo":"One approved native task; failed script preserves old scratch",
        "limits":{"sourceBytes":16384,"calls":32,"workerWallSeconds":8,"emittedBytes":16384}})
}
