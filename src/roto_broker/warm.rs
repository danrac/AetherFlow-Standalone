//! Candidate persistent Roto v4 process manager. Not enabled by any production
//! entry point. No command/environment path is exposed to project inputs.
use super::*;
use std::os::fd::AsRawFd;
use std::process::{ChildStdin, ChildStdout};
use serde::Deserialize;

const JOBS: u64 = 8;
const IDLE: Duration = Duration::from_secs(23);
const LIFE: Duration = Duration::from_secs(178);
const STARTUP: Duration = Duration::from_secs(45);

struct DeadlineIo<'a, T> {
    pipe: &'a mut T,
    deadline: Instant,
    cancel: &'a AtomicBool,
    revoke: &'a AtomicBool,
}
fn nonblocking<T: AsRawFd>(pipe: &T) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    // SAFETY: only our owned child pipes are given to this function.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
impl<T:AsRawFd> DeadlineIo<'_, T> {
    fn bounded<U>(&mut self, ready:libc::c_short, mut operation: impl FnMut(&mut T) -> io::Result<U>) -> io::Result<U> {
        loop {
            if self.cancel.load(Ordering::Acquire) || self.revoke.load(Ordering::Acquire) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Roto warm job revoked"));
            }
            if Instant::now() >= self.deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "Roto warm pipe deadline"));
            }
            match operation(self.pipe) {
                Err(e) if e.kind()==io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind()==io::ErrorKind::WouldBlock => {
                    let mut fd=libc::pollfd {fd:self.pipe.as_raw_fd(),events:ready,revents:0};
                    let wait=self.deadline.saturating_duration_since(Instant::now()).as_millis().clamp(1,10) as libc::c_int;
                    // Readiness wakes immediately; cancel and deadline are checked
                    // again after at most 10ms even if the child is unresponsive.
                    if unsafe { libc::poll(&mut fd,1,wait) }<0 {
                        let error=io::Error::last_os_error();
                        if error.kind()!=io::ErrorKind::Interrupted {return Err(error);}
                    }
                },
                result => return result,
            }
        }
    }
}
impl<T: Read+AsRawFd> Read for DeadlineIo<'_, T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        // read_exact retries ErrorKind::Interrupted; preserve a terminal cancel.
        self.bounded(libc::POLLIN,|pipe| pipe.read(bytes)).map_err(terminal_cancel)
    }
}
impl<T: Write+AsRawFd> Write for DeadlineIo<'_, T> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bounded(libc::POLLOUT,|pipe| pipe.write(bytes)).map_err(terminal_cancel)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.bounded(libc::POLLOUT,|pipe| pipe.flush()).map_err(terminal_cancel)
    }
}
fn terminal_cancel(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::Interrupted { io::Error::other(PipeRevoked) } else { e }
}

#[derive(Debug)]
struct PipeRevoked;
impl std::fmt::Display for PipeRevoked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Roto warm pipe revoked")
    }
}
impl std::error::Error for PipeRevoked {}

fn restore_pipe_cancel(error: io::Error) -> io::Error {
    if error.get_ref().is_some_and(|cause| cause.is::<PipeRevoked>()) {
        io::Error::new(io::ErrorKind::Interrupted, error)
    } else {
        error
    }
}

pub(super) fn job_outcome(error: Option<&io::Error>) -> &'static str {
    match error.map(io::Error::kind) {
        None => "ok",
        Some(io::ErrorKind::Interrupted) => "cancel",
        Some(io::ErrorKind::TimedOut) => "timeout",
        Some(io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe) => "channel_closed",
        Some(io::ErrorKind::InvalidData) => "invalid_data",
        _ => "error",
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ready { protocol: u32, operation: String, session: String, max_jobs: u64 }

pub(super) struct Job {
    pub token: String,
    pub seed_ordinal: u32,
    pub reverse: bool,
    pub band: f64,
    pub refine_only: bool,
    pub frames: Vec<InputFrame>,
    pub strokes: Vec<WireStroke>,
    pub expected: Vec<(u32,u32,u32)>,
    pub cancel: Arc<AtomicBool>,
    pub seed_gate: Option<SeedGate>,
}
struct Worker {
    process: crate::plugin_api::WorkerProcess,
    stdin: ChildStdin,
    stdout: ChildStdout,
    session: String,
    started: Instant,
    sequence: u64,
    tokens: Vec<String>,
}
impl Worker {
    fn start(mut command: Command, checkpoint: Option<std::fs::File>, cancel: &AtomicBool, revoke: &AtomicBool) -> io::Result<Self> {
        if cancel.load(Ordering::Acquire) || revoke.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Roto warm startup cancelled"));
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(
            if super::warm_receipt::enabled() {Stdio::piped()} else {Stdio::null()});
        crate::plugin_api::configure_worker_process_group(&mut command);
        let mut process = crate::plugin_api::WorkerProcess::new(command.spawn()?);
        if let Some(stderr)=process.child.stderr.take() {
            let _=thread::Builder::new().name("roto-metric-drain".into())
                .spawn(move || super::warm_receipt::drain_worker_metrics(stderr));
        }
        let mut stdin = process.child.stdin.take().ok_or_else(|| invalid("Roto warm stdin unavailable"))?;
        let mut stdout = process.child.stdout.take().ok_or_else(|| invalid("Roto warm stdout unavailable"))?;
        nonblocking(&stdin)?;
        nonblocking(&stdout)?;
        let started = Instant::now();
        let deadline = started + STARTUP;
        let session = random_token()?;
        let mut writer = DeadlineIo {pipe:&mut stdin,deadline,cancel,revoke};
        let transfer=Instant::now();
        if let Some(mut checkpoint) = checkpoint {
            let length = checkpoint.metadata()?.len();
            if length != 184_416_285 { return Err(invalid("Roto checkpoint size changed")); }
            writer.write_all(&length.to_be_bytes())?;
            if io::copy(&mut Read::by_ref(&mut checkpoint).take(length), &mut writer)? != length {
                return Err(invalid("Roto checkpoint transmission truncated"));
            }
        }
        super::warm_receipt::record("checkpoint_transfer",transfer.elapsed(),0,false,false,"ok");
        write_header(&mut writer, &serde_json::json!({"protocol":4,"operation":"hello","session":session,"device":"mps"}))?;
        writer.flush()?;
        let mut reader = DeadlineIo {pipe:&mut stdout,deadline,cancel,revoke};
        let mut length=[0u8;4];
        reader.read_exact(&mut length)?;
        let length=u32::from_be_bytes(length) as usize;
        if length == 0 || length > MAX_HEADER_BYTES { return Err(invalid("Roto warm ready exceeds limit")); }
        let mut bytes=vec![0;length];
        reader.read_exact(&mut bytes)?;
        let ready: Ready=serde_json::from_slice(&bytes).map_err(|_| invalid("Invalid Roto warm ready"))?;
        if ready.protocol != 4 || ready.operation != "ready" || ready.session != session || ready.max_jobs != JOBS {
            return Err(invalid("Roto warm ready identity mismatch"));
        }
        Ok(Self {process,stdin,stdout,session,started,sequence:0,tokens:vec![]})
    }

    fn submit(&mut self, job: Job, revoke: &AtomicBool) -> io::Result<ValidatedResponse> {
        let deadline=self.started+LIFE;
        if self.sequence >= JOBS || Instant::now() >= deadline || self.tokens.contains(&job.token) {
            return Err(invalid("Roto warm worker expired or job token repeated"));
        }
        let mut writer=DeadlineIo{pipe:&mut self.stdin,deadline,cancel:&job.cancel,revoke};
        let mut reader=DeadlineIo{pipe:&mut self.stdout,deadline,cancel:&job.cancel,revoke};
        write_header(&mut writer,&serde_json::json!({"protocol":4,"operation":"begin","session":self.session,"sequence":self.sequence,"token":job.token}))?;
        write_request(&mut writer,&job.token,job.seed_ordinal,job.reverse,job.band,job.refine_only,&job.frames,&job.strokes)?;
        writer.flush()?;
        let result=read_seed_stream_with(&mut reader,&job.token,&job.expected,job.seed_ordinal,job.seed_gate,|attempt,retry| {
            write_header(&mut writer,&serde_json::json!({"protocol":3,"operation":"seed-decision","token":job.token,"attempt":attempt,"decision":if retry{"retry"}else{"accept"}}))?;
            writer.flush()
        })?;
        if job.cancel.load(Ordering::Acquire) || revoke.load(Ordering::Acquire) || Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::Interrupted,"Roto warm result revoked"));
        }
        // A successful response cannot close the channel early or append bytes.
        // Only its normal next request may authorize another response.
        if check_trailing_nonblocking(&mut self.stdout)? && self.sequence+1 < JOBS {
            return Err(invalid("Roto warm worker closed stream early"));
        }
        self.tokens.push(job.token);
        self.sequence+=1;
        Ok(result)
    }
}

enum Work {
    Job(Job,Instant,mpsc::SyncSender<io::Result<ValidatedResponse>>),
    Shutdown,
}
pub(super) struct Owner {
    sender: mpsc::SyncSender<Work>,
    revoked: Arc<AtomicBool>,
    retired_by_budget: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    attested: Option<Vec<String>>,
}
impl Owner {
    // Production admission when enabled must create this only from a freshly
    // obtained signed helper attestation and a verified checkpoint descriptor.
    // Option<File> is used solely to test framed behavior without 176 MiB.
    fn new(command: Command, checkpoint: Option<std::fs::File>) -> io::Result<Self> {
        Self::with_start(command,checkpoint,None)
    }
    fn with_start(command: Command, checkpoint: Option<std::fs::File>, eager: Option<(Instant,Arc<AtomicBool>)>) -> io::Result<Self> {
        let (sender, receiver)=mpsc::sync_channel(0);
        let revoked=eager.as_ref().map(|(_,stop)|stop.clone()).unwrap_or_default();
        let stop=revoked.clone();
        let retired_by_budget = Arc::new(AtomicBool::new(false));
        let terminal = retired_by_budget.clone();
        let handle=thread::Builder::new().name("roto-warm-owner".into()).spawn(move || {
            struct OwnerExit(Arc<AtomicBool>);
            impl Drop for OwnerExit {
                fn drop(&mut self) { self.0.store(true, Ordering::Release); }
            }
            // The UI lease must expire on idle, failed startup and every other
            // owner exit, not just when the viewer explicitly revokes it.
            let _lifetime = OwnerExit(stop.clone());
            let mut launch=Some((command,checkpoint));
            let mut worker: Option<Worker>=None;
            let mut ready=None;
            if let Some((entry,_))=eager {
                let Some((command,checkpoint))=launch.take() else { return; };
                let Ok(active)=Worker::start(command,checkpoint,&stop,&stop) else { return; };
                ready=Some(Instant::now());
                super::warm_receipt::record("entry_model_ready",entry.elapsed(),0,false,false,"ok");
                worker=Some(active);
            }
            let mut last=Instant::now();
            loop {
                if stop.load(Ordering::Acquire){break;}
                let elapsed=last.elapsed();
                if elapsed>=IDLE || worker.as_ref().is_some_and(|w|w.started.elapsed()>=LIFE){break;}
                let wait=Duration::from_millis(50).min(IDLE.saturating_sub(elapsed));
                let message=match receiver.recv_timeout(wait) {
                    Ok(message)=>message,
                    Err(mpsc::RecvTimeoutError::Timeout)=>continue,
                    Err(mpsc::RecvTimeoutError::Disconnected)=>break,
                };
                let Work::Job(job,requested,reply)=message else { break; };
                if stop.load(Ordering::Acquire) {
                    let _=reply.send(Err(invalid("Roto warm owner revoked")));
                    break;
                }
                if worker.is_none() {
                    let Some((command,checkpoint))=launch.take() else {
                        let _=reply.send(Err(invalid("Roto warm owner already used")));
                        break;
                    };
                    match Worker::start(command,checkpoint,&job.cancel,&stop).map_err(restore_pipe_cancel) {
                        Ok(active)=>worker=Some(active),
                        Err(error)=>{let _=reply.send(Err(error));break;}
                    }
                }
                let Some(active)=worker.as_mut() else { break; };
                let hit=ready.take().is_some_and(|at|at<=requested);
                let seq=active.sequence;
                super::warm_receipt::record("worker_wait",requested.elapsed(),seq,seq>0,hit,"ok");
                let begin=Instant::now();
                let result=active.submit(job,&stop).map_err(restore_pipe_cancel);
                let outcome=job_outcome(result.as_ref().err());
                super::warm_receipt::record("worker_job",begin.elapsed(),seq,seq>0,hit,outcome);
                let normal_limit = result.is_ok() && active.sequence >= JOBS
                    && !stop.load(Ordering::Acquire);
                let terminate = result.is_err() || active.sequence >= JOBS || stop.load(Ordering::Acquire);
                // On any failure, destroy the process group before notifying
                // the host. Never replay a submitted v4 job through v3.
                if terminate {
                    let reaped = active.process.terminate().is_ok();
                    if normal_limit && reaped {
                        terminal.store(true, Ordering::Release);
                        super::local_roto_stage("warm_job_budget_retired", Duration::ZERO, true);
                    }
                }
                let _=reply.send(result);
                last=Instant::now();
                if terminate { break; }
            }
            // WorkerProcess::drop kills the process group and reaps it on
            // idle timeout, disconnect and orderly owner shutdown.
        })?;
        Ok(Self{sender,revoked,retired_by_budget,handle:Some(handle),attested:None})
    }
    fn submit(&self,job:Job)->io::Result<ValidatedResponse> {
        if self.revoked.load(Ordering::Acquire){return Err(invalid("Roto warm owner revoked"));}
        let (reply, response)=mpsc::sync_channel(1);
        self.sender.send(Work::Job(job,Instant::now(),reply)).map_err(|_| invalid("Roto warm owner stopped"))?;
        response.recv().map_err(|_| invalid("Roto warm response disappeared"))?
    }
    fn shutdown(&mut self) {
        self.revoked.store(true, Ordering::Release);
        let _=self.sender.try_send(Work::Shutdown);
        if let Some(handle)=self.handle.take(){let _=handle.join();}
    }
}
impl Drop for Owner {
    fn drop(&mut self){ self.shutdown(); }
}

// Hard release gate: enable only after a *new* warm-capable helper and
// embedded worker are pinned by the production packaging and acceptance flow.
pub(super) const ENABLED_FOR_RELEASE: bool = false;
// This constant exists only in the separately signed local experiment.
pub(super) fn enabled() -> bool { ENABLED_FOR_RELEASE || super::LOCAL_COMBINED_ROTO_PINS.is_some() }

static OWNER: std::sync::OnceLock<std::sync::Mutex<Option<Owner>>> = std::sync::OnceLock::new();

static CURRENT_REVOKER: std::sync::OnceLock<std::sync::Mutex<std::sync::Weak<AtomicBool>>> =
    std::sync::OnceLock::new();

fn model_candidate() -> io::Result<PathBuf> {
    crate::runtime_locations::component_binding(crate::runtime_locations::ComponentId::RotoSamSmall)
        .map_err(io::Error::other)?
        .map(Ok)
        .unwrap_or_else(|| crate::roto_runtime::model_directory()
            .map(|root|root.join("sam2.1_hiera_small.pt")).map_err(io::Error::other))
}

fn admission_stamp() -> io::Result<Vec<String>> {
    let app=enrolled_roto_app_path()?;
    let contents=app.parent().and_then(Path::parent).ok_or_else(||invalid("Invalid Roto bundle location"))?;
    let paths=[
        contents.join("Resources/roto-sandbox-helper.sha256"),
        app.join("Contents/MacOS/afs-roto-sandbox"),
        app.join("Contents/Resources/roto-sandbox-bundle.json"),
        app.join("Contents/Resources/afs-roto/afs-roto"),
        app.join("Contents/Resources/roto-model/model-manifest.json"),
        model_candidate()?,
    ];
    paths.iter().map(|path| crate::media::gpu_source_cache_key(path).map_err(io::Error::other)).collect()
}

fn new_attested(eager: Option<(Instant, Arc<AtomicBool>)>, cancel: &AtomicBool) -> io::Result<Owner> {
    let stamp=admission_stamp()?;
    // Authentications are independent. Opening/hashing a checkpoint is not
    // authorization to launch a helper or send it any bytes.
    let (capability, checkpoint) = thread::scope(|scope| -> io::Result<_> {
        let checking = scope.spawn(|| {
            let started = Instant::now();
            let result = crate::roto_runtime::open_verified_broker_checkpoint_controlled(true, cancel);
            super::local_roto_stage("checkpoint_verify", started.elapsed(), result.is_ok());
            result
        });
        let capability = capability_status()?;
        let checkpoint = checking.join().map_err(|_| invalid("Roto checkpoint verification stopped"))?
            .map_err(io::Error::other)?.ok_or_else(|| invalid("Roto warm checkpoint unavailable"))?;
        Ok((capability, checkpoint))
    })?;
    if !capability.fallback_disabled { return Err(invalid("Roto warm device not qualified")); }
    let app=enrolled_roto_app_path()?;
    let helper=app.join("Contents/MacOS/afs-roto-sandbox");
    let manifest_path=app.join("Contents/Resources/roto-sandbox-bundle.json");
    let mut bytes=Vec::new();
    std::fs::File::open(&manifest_path)?.take(16_385).read_to_end(&mut bytes)?;
    if bytes.len()>16_384 { return Err(invalid("Roto warm manifest exceeds bound")); }
    let manifest:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|invalid("Roto warm manifest invalid"))?;
    if checkpoint_transport(&manifest)? != true || manifest["warm_worker_transport"].as_str() != Some("stdio-roto-warm-v4") {
        return Err(invalid("Roto warm transport is not signed and enrolled"));
    }
    let mut command=Command::new(&helper);
    command.arg("--warm-external-model");
    if cancel.load(Ordering::Acquire) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Roto warm enrollment cancelled"));
    }
    if admission_stamp()?!=stamp { return Err(invalid("Roto resources changed during warm enrollment")); }
    let mut owner=if let Some(eager)=eager {
        if eager.1.load(Ordering::Acquire) { return Err(invalid("Roto warm entry was cancelled")); }
        crate::runtime_locations::ensure_component_enabled(crate::runtime_locations::ComponentId::RotoSamSmall)
            .map_err(io::Error::other)?;
        Owner::with_start(command,Some(checkpoint),Some(eager))?
    } else { Owner::new(command,Some(checkpoint))? };
    owner.attested=Some(stamp);
    *CURRENT_REVOKER.get_or_init(||std::sync::Mutex::new(std::sync::Weak::new()))
        .lock().map_err(|_|invalid("Roto warm revocation state unavailable"))?=Arc::downgrade(&owner.revoked);
    Ok(owner)
}

// Called only by an explicit Roto entry. A single background attestation may
// be pending; the model-only hello carries no source data or paths.
static ENTRY_PENDING: AtomicBool=AtomicBool::new(false);
pub(super) fn prewarm(stop: Arc<AtomicBool>) -> bool {
    if !enabled() || ENTRY_PENDING.swap(true,Ordering::AcqRel) { return false; }
    if thread::Builder::new().name("roto-entry-prewarm".into()).spawn(move || {
        struct Pending { stop: Arc<AtomicBool>, owner_took_lease: bool }
        impl Drop for Pending {
            fn drop(&mut self) {
                if !self.owner_took_lease { self.stop.store(true, Ordering::Release); }
                ENTRY_PENDING.store(false,Ordering::Release);
            }
        }
        let mut pending = Pending { stop: stop.clone(), owner_took_lease: false };
        let entry=Instant::now();
        let slot=OWNER.get_or_init(||std::sync::Mutex::new(None));
        let Ok(mut slot)=slot.try_lock() else { return; };
        if stop.load(Ordering::Acquire) { return; }
        if crate::runtime_locations::ensure_component_enabled(crate::runtime_locations::ComponentId::RotoSamSmall).is_err() { return; }
        if slot.as_ref().is_some_and(|o|!o.revoked.load(Ordering::Acquire) && o.handle.as_ref().is_some_and(|h|!h.is_finished())) { return; }
        let Ok(mut revoker)=CURRENT_REVOKER.get_or_init(||std::sync::Mutex::new(std::sync::Weak::new())).lock() else { return; };
        *revoker=Arc::downgrade(&stop);
        drop(revoker);
        slot.take();
        let admission = Instant::now();
        let admitted = new_attested(Some((entry,stop.clone())), &stop);
        super::local_roto_stage("warm_enroll", admission.elapsed(), admitted.is_ok());
        if let Ok(owner) = admitted {
            if !stop.load(Ordering::Acquire) {
                *slot=Some(owner);
                pending.owner_took_lease = true;
            }
        }
    }).is_err() { ENTRY_PENDING.store(false,Ordering::Release); return false; }
    true
}

pub(super) fn try_run(job: Job) -> io::Result<ValidatedResponse> {
    if !enabled() { return Err(invalid("Roto warm transport is not released")); }
    crate::runtime_locations::ensure_component_enabled(crate::runtime_locations::ComponentId::RotoSamSmall)
        .map_err(io::Error::other)?;
    let slot=OWNER.get_or_init(||std::sync::Mutex::new(None));
    let lock_begin=Instant::now();
    let until=lock_begin+STARTUP;
    let mut slot=loop {
        match slot.try_lock() {
            Ok(slot)=>break slot,
            Err(std::sync::TryLockError::WouldBlock) if ENTRY_PENDING.load(Ordering::Acquire)
                && Instant::now()<until && !job.cancel.load(Ordering::Acquire) => thread::sleep(Duration::from_millis(10)),
            Err(_)=>return Err(invalid("Roto warm owner busy or cancelled")),
        }
    };
    super::local_roto_stage("warm_owner_wait", lock_begin.elapsed(), true);
    if slot.as_ref().is_some_and(|o|o.revoked.load(Ordering::Acquire) || o.handle.as_ref().is_some_and(|h|h.is_finished())) {
        slot.take();
    }
    if slot.is_none() {
        let begin = Instant::now();
        let admitted = new_attested(None, &job.cancel);
        super::local_roto_stage("warm_enroll", begin.elapsed(), admitted.is_ok());
        *slot = Some(admitted?);
    }
    let live_stamp=admission_stamp();
    if slot.as_ref().and_then(|owner|owner.attested.as_ref())!=live_stamp.as_ref().ok() {
        slot.take();
        return Err(invalid("Roto warm resources changed; review runtime before starting another job"));
    }
    let result=slot.as_ref().ok_or_else(||invalid("Roto warm owner unavailable"))?.submit(job);
    let resources_after=admission_stamp();
    if result.is_err() { slot.take(); return result; }
    if resources_after.as_ref().ok()!=live_stamp.as_ref().ok()
        || crate::runtime_locations::ensure_component_enabled(crate::runtime_locations::ComponentId::RotoSamSmall).is_err()
    {
        slot.take();
        return Err(invalid("Roto warm result discarded after runtime revocation"));
    }
    // The existing runtime still proves frame fingerprints and the Studio's
    // session/revision before authored assets can be published.
    result
}

/// Called only after Studio accepted an analysis result. Never predict a
/// failed or cancelled job will be replayed, and never overlap two children.
pub(super) fn completed_budget_requires_handoff() -> bool {
    OWNER.get().and_then(|slot| slot.try_lock().ok()).is_some_and(|slot| {
        slot.as_ref().is_some_and(|owner| owner.retired_by_budget.load(Ordering::Acquire))
    })
}

pub(super) fn revoke() {
    if let Some(registered)=CURRENT_REVOKER.get().and_then(|slot|slot.lock().ok()) {
        if let Some(stop)=registered.upgrade() { stop.store(true,Ordering::Release); }
    }
    if let Some(slot)=OWNER.get() {
        if let Ok(mut slot)=slot.try_lock() { slot.take(); }
    }
}

#[cfg(test)]
mod warm_owner_tests {
    use super::*;
    const FIXED_INERT_CHILD: &str = r#"
import json, struct, sys, time
src=sys.stdin.buffer; dst=sys.stdout.buffer
def load():
    n=struct.unpack('>I',src.read(4))[0]; return json.loads(src.read(n))
def send(obj, body=b''):
    obj=json.dumps(obj).encode(); dst.write(struct.pack('>I',len(obj))+obj+body); dst.flush()
hello=load()
assert hello['protocol']==4 and hello['device']=='mps'
send({'protocol':4,'operation':'ready','session':hello['session'],'max_jobs':8})
for index in range(8):
    b=load(); a=load()
    assert b['sequence']==index and b['session']==hello['session'] and a['token']==b['token']
    f=a['frames'][0]
    assert src.read(f['rgb_len'])==bytes(12)
    if sys.argv[1]=='hang': time.sleep(30)
    if sys.argv[1]=='eof': sys.exit(1)
    token=a['token'] if sys.argv[1]!='mismatch' else 'f'*32
    reply={'protocol':3,'operation':'complete','token':token,'alpha_ready':False,
           'frames':[{'ordinal':0,'width':2,'height':2,'alpha16_len':0,'selection8_len':4,
                      'absent':False,'presence_logit':1.0}]}
    send(reply,b'\xff\x00\x00\x00')
"#;
    fn owner(mode:&str)->Owner {
        let mut cmd=Command::new("/usr/bin/python3");
        cmd.args(["-I","-c",FIXED_INERT_CHILD,mode]);
        Owner::new(cmd,None).unwrap()
    }
    fn job(token:char,cancel:Arc<AtomicBool>)->Job {
        Job{token:token.to_string().repeat(32),seed_ordinal:0,reverse:false,band:6.0,
            refine_only:true,frames:vec![InputFrame{ordinal:0,width:2,height:2,rgb:vec![0;12],prior_mask:None}],
            strokes:vec![],expected:vec![(0,2,2)],cancel,seed_gate:None}
    }
    #[test]
    fn warm_entry_prepares_before_any_job_and_reaps_when_lease_replaced(){
        let marker=std::env::temp_dir().join(format!("afs-warm-eager-{}",random_token().unwrap()));
        let mut cmd=Command::new("/usr/bin/python3");
        let child=FIXED_INERT_CHILD.replace("for index in range(8):",
            "with open(sys.argv[2], 'x') as f: f.write(str(__import__('os').getpid()))\nfor index in range(8):");
        cmd.args(["-I","-c",&child,"ok"]).arg(&marker);
        let stop=Arc::new(AtomicBool::new(false));
        let mut owner=Owner::with_start(cmd,None,Some((Instant::now(),stop.clone()))).unwrap();
        let before=Instant::now();
        let pid=loop {
            if let Ok(raw)=std::fs::read_to_string(&marker) { if let Ok(pid)=raw.parse::<i32>() { break pid; } }
            assert!(before.elapsed()<Duration::from_secs(3));
            thread::sleep(Duration::from_millis(15));
        };
        assert_eq!(owner.submit(job('1',Arc::new(AtomicBool::new(false)))).unwrap().frames[0].selection8[0],255);
        stop.store(true,Ordering::Release);
        owner.shutdown();
        std::fs::remove_file(marker).unwrap();
        // Owned child was reaped: this check is read-only and follows join.
        assert_ne!(unsafe { libc::kill(pid,0) },0);
        assert!(owner.submit(job('2',Arc::new(AtomicBool::new(false)))).is_err());
    }
    #[test]
    fn warm_owner_failed_start_marks_entry_lease_inactive() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut owner = Owner::with_start(Command::new("/usr/bin/false"), None,
            Some((Instant::now(), stop.clone()))).unwrap();
        let started = Instant::now();
        while !stop.load(Ordering::Acquire) {
            assert!(started.elapsed() < Duration::from_secs(2), "dead startup kept an active lease");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(owner.submit(job('a', Arc::new(AtomicBool::new(false)))).is_err());
        owner.shutdown();
    }
    #[test]
    fn warm_owner_reuses_child_with_strict_sequence_and_clean_shutdown(){
        let mut owner=owner("ok");
        for token in ['1','2'] {
            let result=owner.submit(job(token,Arc::new(AtomicBool::new(false)))).unwrap();
            assert_eq!(result.frames[0].selection8,vec![255,0,0,0]);
        }
        let before=Instant::now();
        owner.shutdown();
        assert!(before.elapsed()<Duration::from_secs(2));
    }
    #[test]
    fn warm_owner_cancels_hung_child_and_does_not_retry(){
        let owner=owner("hang");
        let cancel=Arc::new(AtomicBool::new(false));
        let setter=cancel.clone();
        let trigger=thread::spawn(move||{
            thread::sleep(Duration::from_millis(250));
            setter.store(true,Ordering::Release);
        });
        let before=Instant::now();
        let err=owner.submit(job('1',cancel)).err().expect("canceled request");
        assert_eq!(err.kind(),io::ErrorKind::Interrupted);
        assert_eq!(job_outcome(Some(&err)), "cancel");
        assert!(!owner.retired_by_budget.load(Ordering::Acquire));
        assert!(before.elapsed()<Duration::from_secs(3));
        trigger.join().unwrap();
        assert!(owner.submit(job('2',Arc::new(AtomicBool::new(false)))).is_err());
    }
    #[test]
    fn warm_owner_marks_exactly_normal_budget_turnover_after_eight_results() {
        let mut worker = owner("ok");
        for step in 0..8 {
            let token = char::from_digit(step, 16).unwrap();
            worker.submit(job(token, Arc::new(AtomicBool::new(false)))).unwrap();
            assert_eq!(worker.retired_by_budget.load(Ordering::Acquire), step == 7);
        }
        assert!(worker.submit(job('a', Arc::new(AtomicBool::new(false)))).is_err());
        worker.shutdown();
        assert!(worker.retired_by_budget.load(Ordering::Acquire));
    }

    #[test]
    fn warm_owner_distinguishes_child_eof_from_cancel() {
        let owner=owner("eof");
        let err=owner.submit(job('1',Arc::new(AtomicBool::new(false)))).err().expect("child exited");
        assert_eq!(job_outcome(Some(&err)), "channel_closed");
        assert!(!owner.retired_by_budget.load(Ordering::Acquire));
        assert!(owner.submit(job('2',Arc::new(AtomicBool::new(false)))).is_err());
    }

    #[test]
    fn warm_owner_revokes_wrong_result_token(){
        let owner=owner("mismatch");
        assert!(owner.submit(job('1',Arc::new(AtomicBool::new(false)))).is_err());
        assert!(!owner.retired_by_budget.load(Ordering::Acquire));
        assert!(owner.submit(job('2',Arc::new(AtomicBool::new(false)))).is_err());
    }
}
