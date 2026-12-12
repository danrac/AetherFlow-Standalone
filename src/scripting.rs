//! Explicit trusted Python execution; never invoked by document loading or rendering.
//! The child proposes commands. Only the editor owner may validate/commit them.
use crate::{
    capabilities, error,
    session::{Command, Session, Snapshot},
    Result,
};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command as Process, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
pub const OUTPUT_LIMIT: usize = 1024 * 1024;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub version: u32,
    pub label: String,
    pub commands: Vec<Command>,
}
/// Command name only; callers can still choose an explicit interpreter path.
/// Python launcher/store aliases and dependency environments require native validation.
pub fn default_python_executable() -> &'static str {
    if cfg!(windows) {
        "python"
    } else {
        "python3"
    }
}

pub fn prepare(
    session: &Session,
    origin: &Snapshot,
    proposal: &Proposal,
) -> Result<capabilities::PreparedEdit> {
    if session.snapshot().session_id != origin.session_id {
        return Err(error(
            "SESSION_CONFLICT",
            "script",
            "The open project changed; run again",
        ));
    }
    if proposal.version != 1
        || proposal.commands.len() > 256
        || proposal.label.trim().is_empty()
        || proposal.label.chars().count() > 120
        || proposal.label.chars().any(char::is_control)
    {
        return Err(error(
            "SCRIPT_PROTOCOL",
            "script",
            "Expected version 1, a short action label and at most 256 commands",
        ));
    }
    capabilities::prepare(session, origin.revision, &proposal.commands)
}
fn reader(mut stream: impl Read + Send + 'static) -> mpsc::Receiver<std::io::Result<Vec<u8>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut data = vec![];
        let result = stream
            .by_ref()
            .take((OUTPUT_LIMIT + 1) as u64)
            .read_to_end(&mut data)
            .map(|_| data);
        let _ = tx.send(result);
    });
    rx
}
/// Isolated Python mode avoids implicit user-site imports; it is NOT a sandbox.
/// Child descendants and filesystem/network side effects cannot be undone.
pub fn run(
    python: &Path,
    script: &Path,
    input: Vec<u8>,
    cancel: Arc<AtomicBool>,
    timeout: Duration,
) -> Result<Proposal> {
    let fail = |message: &str| error("SCRIPT_PROCESS", "script", message);
    if input.len() > 4 * OUTPUT_LIMIT {
        return Err(fail("Script input exceeds 4 MiB"));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(error("CANCELLED", "script", "Script cancelled"));
    }
    let mut child = Process::new(python)
        .arg("-I")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| fail(&e.to_string()))?;
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = reader(child.stdout.take().unwrap());
    let err = reader(child.stderr.take().unwrap());
    let start = Instant::now();
    let mut stdout = None;
    let mut stderr = None;
    let result = (|| loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(error(
                "CANCELLED",
                "script",
                "Script cancelled; no edit applied",
            ));
        }
        if start.elapsed() > timeout {
            return Err(error(
                "SCRIPT_TIMEOUT",
                "script",
                "Script timed out; no edit applied",
            ));
        }
        for (rx, value) in [(&out, &mut stdout), (&err, &mut stderr)] {
            if value.is_none() {
                match rx.try_recv() {
                    Ok(Ok(bytes)) if bytes.len() <= OUTPUT_LIMIT => *value = Some(bytes),
                    Ok(Ok(_)) => {
                        return Err(error(
                            "SCRIPT_OUTPUT_LIMIT",
                            "script",
                            "Script output exceeds 1 MiB",
                        ));
                    }
                    Ok(Err(e)) => return Err(fail(&e.to_string())),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return Err(fail("Script pipe disconnected"));
                    }
                    Err(mpsc::TryRecvError::Empty) => (),
                }
            }
        }
        if let Some(status) = child.try_wait().map_err(|e| fail(&e.to_string()))? {
            if let (Some(output), Some(diagnostic)) = (&stdout, &stderr) {
                if !status.success() {
                    let message: String = String::from_utf8_lossy(diagnostic)
                        .chars()
                        .take(4096)
                        .collect();
                    return Err(fail(&format!("{status}: {message}")));
                }
                return serde_json::from_slice(output)
                    .map_err(|e| error("SCRIPT_PROTOCOL", "stdout", &e.to_string()));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
