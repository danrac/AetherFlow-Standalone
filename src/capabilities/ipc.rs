//! Explicitly authorized loopback IPC. Studio remains the only live Session owner.
use super::{
    control::{self, Endpoint, Output, Request},
    live::Client,
};
use crate::{error, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
#[path="ipc_activity.rs"] mod activity;
#[path="ipc_diagnostics.rs"] mod diagnostics;
pub use activity::{ActivityEvent,ActivityStatus};
pub(crate) use activity::ActivityToken;
const MAX_REQUEST: usize = 131072;
const MAX_RESPONSE: usize = 33554432;
const MAX_WORKERS: usize = 4;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Configuration {
    version: u32,
    address: SocketAddr,
    token: String,
    session_id: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u32,
    token: String,
    request: Request,
}
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum WireResult {
    Ok { result: Output },
    Err { error: crate::Error },
}
fn io_error(e: std::io::Error) -> crate::Error {
    error("CONNECTION_ERROR", "ipc", &e.to_string())
}
fn framed_write(stream: &mut TcpStream, bytes: &[u8], limit: usize) -> Result<()> {
    if bytes.len() > limit {
        return Err(error(
            "LIMIT_EXCEEDED",
            "ipc",
            "IPC frame exceeds bounded transport",
        ));
    }
    stream
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .and_then(|_| stream.write_all(bytes))
        .map_err(io_error)
}
fn read_exact_cancel(
    stream: &mut TcpStream,
    bytes: &mut [u8],
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<()> {
    let mut at = 0;
    while at < bytes.len() {
        if cancel.load(Ordering::Acquire) {
            let _ = stream.shutdown(Shutdown::Both);
            return Err(error("CANCELLED", "ipc", "Request cancelled"));
        }
        if Instant::now() > deadline {
            return Err(error("TIMEOUT", "ipc", "IPC deadline exceeded"));
        }
        match stream.read(&mut bytes[at..]) {
            Ok(0) => return Err(error("SESSION_CLOSED", "ipc", "Peer disconnected")),
            Ok(n) => at += n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(io_error(e)),
        }
    }
    Ok(())
}
fn framed_read(
    stream: &mut TcpStream,
    limit: usize,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<u8>> {
    let mut header = [0; 4];
    read_exact_cancel(stream, &mut header, cancel, deadline)?;
    let len = u32::from_be_bytes(header) as usize;
    if len == 0 || len > limit {
        return Err(error("LIMIT_EXCEEDED", "ipc", "Invalid IPC frame size"));
    }
    let mut bytes = vec![0; len];
    read_exact_cancel(stream, &mut bytes, cancel, deadline)?;
    Ok(bytes)
}
fn same_secret(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |v, (a, b)| v | (a ^ b)) == 0
}
const MAX_ENDPOINT_BYTES: usize = 4096;

#[cfg(unix)]
fn read_private_endpoint(path: &Path) -> Result<Vec<u8>> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(io_error)?;
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file()
        || metadata.len() > MAX_ENDPOINT_BYTES as u64
        || metadata.mode() & 0o077 != 0
        || metadata.uid() != unsafe { libc::geteuid() }
    {
        return Err(error(
            "PERMISSION_DENIED",
            "endpoint",
            "Expected a bounded regular endpoint owned by this user and private (0600)",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_ENDPOINT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_ENDPOINT_BYTES {
        return Err(error(
            "LIMIT_EXCEEDED",
            "endpoint",
            "Endpoint file exceeds transport limit",
        ));
    }
    Ok(bytes)
}

#[cfg(not(unix))]
fn read_private_endpoint(_: &Path) -> Result<Vec<u8>> {
    Err(error(
        "UNSUPPORTED_PLATFORM",
        "endpoint",
        "This platform cannot verify private local endpoint enrollment",
    ))
}

/// The token file is never supplied to a model tool; only the local launcher reads it.
pub struct Remote {
    configuration: Configuration,
}
impl Remote {
    pub fn load(path: &Path) -> Result<Self> {
        let configuration: Configuration = serde_json::from_slice(&read_private_endpoint(path)?)
            .map_err(|e| error("INVALID_REQUEST", "endpoint", &e.to_string()))?;
        if configuration.version != 1
            || !configuration.address.ip().is_loopback()
            || configuration.token.len() != 72
        {
            return Err(error(
                "PERMISSION_DENIED",
                "endpoint",
                "Invalid local endpoint identity",
            ));
        }
        Ok(Self { configuration })
    }
}
impl Endpoint for Remote {
    fn execute(&mut self, request: &Request, cancel: &AtomicBool) -> Result<Output> {
        let mut stream =
            TcpStream::connect_timeout(&self.configuration.address, Duration::from_secs(2))
                .map_err(io_error)?;
        stream
            .set_read_timeout(Some(Duration::from_millis(50)))
            .map_err(io_error)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(io_error)?;
        let bytes = serde_json::to_vec(&Envelope {
            version: 1,
            token: self.configuration.token.clone(),
            request: request.clone(),
        })
        .map_err(|e| error("INVALID_REQUEST", "ipc", &e.to_string()))?;
        framed_write(&mut stream, &bytes, MAX_REQUEST)?;
        let bytes = framed_read(
            &mut stream,
            MAX_RESPONSE,
            cancel,
            Instant::now() + Duration::from_secs(125),
        )?;
        match serde_json::from_slice::<WireResult>(&bytes)
            .map_err(|e| error("INVALID_RESPONSE", "ipc", &e.to_string()))?
        {
            WireResult::Ok { result } => {
                if matches!(request, Request::Context)
                    && result.value["sessionId"] != serde_json::json!(self.configuration.session_id)
                {
                    return Err(error(
                        "SESSION_CONFLICT",
                        "endpoint",
                        "Endpoint session identity changed",
                    ));
                }
                Ok(result)
            }
            WireResult::Err { error } => Err(error),
        }
    }
}
pub struct Server {
    stop: Arc<AtomicBool>,
    activity: Arc<activity::ActivityLog>,
    client: Client,
    path: PathBuf,
    contents: Vec<u8>,
    pub session_id: u64,
}
impl Server {
    pub fn start(client: Client, path: &Path, session_id: u64) -> Result<Self> {
        Self::start_inner(client,path,session_id,None)
    }
    /// Studio owner only; failure journal is private local diagnostics and does not widen tool authority.
    pub fn start_with_project_diagnostics(client:Client,path:&Path,session_id:u64,document_id:&str)->Result<Self>{
        Self::start_inner(client,path,session_id,diagnostics::Journal::for_project(document_id))
    }
    fn start_inner(client:Client,path:&Path,session_id:u64,journal:Option<diagnostics::Journal>)->Result<Self>{
        if cfg!(windows) {
            return Err(error("UNSUPPORTED_PLATFORM","ipc","Windows private endpoint ACL enrollment is not yet verified; live IPC is disabled there"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| error("PERMISSION_DENIED", "endpoint", "Parent directory required"))?;
        if parent.canonicalize().ok().as_deref() != Some(parent) {
            return Err(error(
                "PERMISSION_DENIED",
                "endpoint",
                "Use a canonical host-selected endpoint directory",
            ));
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(io_error)?;
        listener.set_nonblocking(true).map_err(io_error)?;
        let token = format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        let contents = serde_json::to_vec(&Configuration {
            version: 1,
            address: listener.local_addr().map_err(io_error)?,
            token: token.clone(),
            session_id,
        })
        .unwrap();
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path).map_err(io_error)?;
        file.write_all(&contents)
            .and_then(|_| file.sync_all())
            .map_err(io_error)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread_client = client.clone();
        let activity=Arc::new(activity::ActivityLog::with_journal(journal));
        let thread_activity=activity.clone();
        let active = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if !peer.ip().is_loopback()
                            || active
                                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                                    if n < MAX_WORKERS {
                                        Some(n + 1)
                                    } else {
                                        None
                                    }
                                })
                                .is_err()
                        {
                            continue;
                        }
                        let active = active.clone();
                        let client = thread_client.clone();
                        let token = token.clone();
                        let stop = thread_stop.clone();
                        let activity=thread_activity.clone();
                        std::thread::spawn(move || {
                            if let Err(failure)=serve_one(stream,&client,&token,&stop,&activity){
                                // Never log an endpoint, bearer, request arguments,
                                // or OS error text. A transport fault is diagnosable
                                // without disclosing any project or authorization.
                                eprintln!("Native MCP IPC request transport ended: {}",failure.code);
                            }
                            active.fetch_sub(1, Ordering::AcqRel);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => break,
                }
            }
            // Unexpected listener shutdown also retires session-only activity.
            thread_activity.close();
        });
        Ok(Self {
            stop,
            activity,
            client,
            path: path.into(),
            contents,
            session_id,
        })
    }
    /// Artist-facing sanitized activity, only for this exact still-authorized
    /// native project session. No persistence and no raw request contents.
    pub fn activity_snapshot(&self,current_session_id:u64)->Vec<ActivityEvent>{
        if current_session_id!=self.session_id{self.activity.close();return vec![]}
        if self.stop.load(Ordering::Acquire)||self.client.is_cancelled(){self.activity.close();return vec![]}
        self.activity.snapshot()
    }
    pub fn client_id(&self) -> u64 {
        self.client.id()
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.activity.close();
        self.client.cancel();
        if read_private_endpoint(&self.path).ok().as_deref() == Some(self.contents.as_slice()) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
fn serve_one(
    mut stream: TcpStream,
    client: &Client,
    token: &str,
    stop: &Arc<AtomicBool>,
    activity:&Arc<activity::ActivityLog>,
) -> Result<()> {
    // Darwin accept inherits O_NONBLOCK from the nonblocking listener.
    // A timeout alone does not clear it: a large authenticated response can
    // partially write, return WouldBlock and disconnect an otherwise healthy
    // client. Each bounded worker owns its accepted stream; restore blocking
    // mode before using the existing read/write deadlines.
    stream.set_nonblocking(false).map_err(io_error)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(io_error)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(io_error)?;
    let bytes = framed_read(
        &mut stream,
        MAX_REQUEST,
        stop,
        Instant::now() + Duration::from_secs(5),
    )?;
    let envelope: Envelope = serde_json::from_slice(&bytes)
        .map_err(|e| error("INVALID_REQUEST", "ipc", &e.to_string()))?;
    if envelope.version != 1 || !same_secret(&envelope.token, token) {
        return Err(error(
            "PERMISSION_DENIED",
            "ipc",
            "Connection authorization failed",
        ));
    }
    // Only an authenticated request can create an artist-visible event.
    // A closed grant is never allowed to resurrect retired history.
    let mut event=if client.is_cancelled(){None}else{activity.begin(&envelope.request)};
    // A short-lived monitor observes EOF/cancellation while GPU work runs away
    // from the owner. There is no second live document or UI-thread wait.
    let mut monitor = stream.try_clone().map_err(io_error)?;
    monitor
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(io_error)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let watch_cancel = cancel.clone();
    let watch_done = done.clone();
    let watch_stop = stop.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut byte = [0];
        while !watch_done.load(Ordering::Acquire) {
            if watch_stop.load(Ordering::Acquire) || Instant::now() > deadline {
                watch_cancel.store(true, Ordering::Release);
                break;
            }
            match monitor.read(&mut byte) {
                Ok(_) => {
                    watch_cancel.store(true, Ordering::Release);
                    break;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => {
                    watch_cancel.store(true, Ordering::Release);
                    break;
                }
            }
        }
    });
    let scoped_client = client.request_scope(cancel.clone(),event.as_ref().map(|e|e.token()));
    let client = &scoped_client;
    let result: Result<Output> = (|| {
        if let Some((session, revision, preview)) = envelope.request.render_origin() {
            control::await_reply(
                client.validate(session, revision, preview)?,
                &cancel,
                Duration::from_secs(10),
            )?;
        }
        let response = control::await_reply(
            control::submit(client, &envelope.request)?,
            &cancel,
            Duration::from_secs(10),
        )?;
        let output = control::encode_response(response, &envelope.request, &cancel)?;
        if let Some((session, revision, preview)) = envelope.request.render_origin() {
            control::await_reply(
                client.validate(session, revision, preview)?,
                &cancel,
                Duration::from_secs(10),
            )?;
        }
        Ok(output)
    })();
    done.store(true, Ordering::Release);
    let (result,mut terminal)=match result{
        Ok(result)=>{let outcome=activity::completed(&envelope.request,result.prepared);(WireResult::Ok{result},(ActivityStatus::Completed,outcome))},
        Err(error)=>{let terminal=activity::failed(&error.code);activity.record_failure(&envelope.request,&error);(WireResult::Err{error},terminal)},
    };
    let bytes = serde_json::to_vec(&result)
        .map_err(|e| error("INVALID_RESPONSE", "ipc", &e.to_string()))?;
    if bytes.len()>MAX_RESPONSE{
        // Authorization already succeeded. Report the bound using a small
        // typed reply rather than closing the peer without any response.
        let limit=error("LIMIT_EXCEEDED","ipc","IPC response exceeds bounded transport");activity.record_failure(&envelope.request,&limit);let failure=WireResult::Err{error:limit};
        let small=serde_json::to_vec(&failure).map_err(|_|error("INVALID_RESPONSE","ipc","Cannot encode transport limit response"))?;
        terminal=(ActivityStatus::Failed,"Response exceeds limit");
        let sent=framed_write(&mut stream,&small,MAX_RESPONSE);
        if let Some(event)=event.as_mut(){event.finish(terminal.0,terminal.1);}
        return sent;
    }
    let sent=framed_write(&mut stream, &bytes, MAX_RESPONSE);
    // A successful native operation is not a completed delivered command
    // if the reply itself failed. Do not imply rollback of an applied edit.
    if sent.is_err()&&terminal.0==ActivityStatus::Completed{activity.record_failure(&envelope.request,&error("CONNECTION_ERROR","ipc","Response not delivered"));terminal=(ActivityStatus::Failed,"Response not delivered");}
    if let Some(event)=event.as_mut(){event.finish(terminal.0,terminal.1);}
    sent
}

#[cfg(all(test,unix))]
mod diagnostic_gate_tests {
    use super::*;
    #[test]fn authenticated_save_refusal_is_persisted_with_native_reason(){
        use crate::{capabilities::{dispatch::Grant,live::Host},session::{Session,Command}};
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-ipc-failure-gate-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
        let mut owner=Session::new(crate::editor::blank()).unwrap();let comp=owner.document().composition().id.clone();let sid=owner.session_id();
        let mut grant=Grant::read_only(&owner,&[comp]).unwrap();grant.allow_save_new(&owner,root.join("not-written.afp")).unwrap();
        let mut host=Host::default();let client=host.connect(&owner,grant).unwrap();let endpoint=root.join("connection.json");let diag=root.join("diagnostics");
        let server=Server::start_inner(client,&endpoint,sid,Some(diagnostics::Journal::new(diag.clone(),"project-private"))).unwrap();
        // Exact original failure: new unassigned asset without a refreshed grant.
        let mut d=owner.document().clone();let src=root.join("private-name.png");image::RgbaImage::from_pixel(2,2,image::Rgba([0,0,0,255])).save(&src).unwrap();
        d.assets.push(crate::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(src.to_string_lossy().into_owned()),duration:None,id:"asset-private".into(),name:"Artist private name".into(),kind:"image".into(),size:[2.;2],color_linear:[1.;4]});for f in ["project-items.v1","media-sources.v1"]{crate::editor::feature(&mut d,f);}
        owner.apply(0,&[Command::ReplaceDocument{document:d}]).unwrap();let rev=owner.revision();let (tx,rx)=std::sync::mpsc::channel();let worker=std::thread::spawn(move||{let mut remote=Remote::load(&endpoint).unwrap();tx.send(remote.execute(&Request::Save{session:sid,revision:rev},&AtomicBool::new(false))).unwrap();});
        let start=Instant::now();let result=loop{host.poll_mut(&mut owner);match rx.try_recv(){Ok(v)=>break v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};assert_eq!(result.unwrap_err().code,"PERMISSION_DENIED");worker.join().unwrap();
        let bytes=std::fs::read_to_string(diag.join("native-mcp-failures.json")).unwrap();let v:serde_json::Value=serde_json::from_str(&bytes).unwrap();assert_eq!(v[0]["operation"],"Saving project");assert_eq!(v[0]["sourceRevision"],rev);assert_eq!(v[0]["reason"],"Whole-project read scope incomplete");assert!(!bytes.contains("private-name"));assert!(!bytes.contains("project-private"));assert!(!root.join("not-written.afp").exists());drop(server);let _=std::fs::remove_dir_all(root);
    }
}
