//! Bounded in-process requests. Studio alone drains this queue with its live
//! Session. Workers cannot send approvals, grants, or raw application commands.
#[path="hdri_jobs.rs"] mod hdri_jobs;
use super::{
    dispatch::{self, Grant, Invocation, Outcome, PreparedInvocation, PreviewRequest},
    Session,
};
use crate::{error, Result};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
};
static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);
const QUEUE_LIMIT: usize = 16;
const CLIENT_LIMIT: usize = 8;
const FRAME_REQUEST_LIMIT: usize = 8;
const ORDINARY_INSPECTION_BYTES:usize=1024*1024;
// Only an authenticated mailbox Poll yielding a real accepted image-bearing
// artist prompt can use this larger response envelope. Its canonical images
// already passed per-image, total decoded byte, dimensions and count checks.
// Base64 rounds each image separately (at most four extra bytes each), and
// bounded prompt/history text may at worst double under JSON escaping.
const MAILBOX_IMAGE_BASE64_TOTAL:usize=super::external_prompts::MAX_ATTACHMENT_TOTAL_BYTES.div_ceil(3)*4
    +super::external_prompts::MAX_ATTACHMENTS*4;
const MAILBOX_IMAGE_RESPONSE_BYTES:usize=MAILBOX_IMAGE_BASE64_TOTAL+64*1024;
fn inspected_response_limit(image_poll:bool,value:&Value)->usize{
    if !image_poll||value["status"]!="accepted"{return ORDINARY_INSPECTION_BYTES;}
    let Some(images)=value["imageAttachments"].as_array().filter(|v|!v.is_empty()&&v.len()<=super::external_prompts::MAX_ATTACHMENTS)else{return ORDINARY_INSPECTION_BYTES;};
    let max_one=super::external_prompts::MAX_ATTACHMENT_BYTES.div_ceil(3)*4;
    let total=images.iter().try_fold(0usize,|sum,image|{
        let data=image["dataBase64"].as_str()?;
        if image["mimeType"]!="image/png"||data.is_empty()||data.len()>max_one{return None;}
        sum.checked_add(data.len())
    });
    if total.is_some_and(|n|n<=MAILBOX_IMAGE_BASE64_TOTAL){MAILBOX_IMAGE_RESPONSE_BYTES}else{ORDINARY_INSPECTION_BYTES}
}

pub enum Response {
    Inspected(Value),
    Prepared(Value),
    Preview(PreviewRequest),
    Review(crate::vision_review::Request),
}
pub type Reply = mpsc::Receiver<Result<Response>>;
enum Request {
    Context,
    ExternalPrompt {session:u64,adapter:String,action:super::external_prompts::ClientAction},
    SetFrame {
        session: u64,
        revision: u64,
        frame: i64,
    },
    Validate {
        session: u64,
        revision: u64,
        preview: u64,
    },
    Commit {
        session: u64,
        revision: u64,
        preview: u64,
        label: String,
    },
    CommitQuick {session:u64,revision:u64,preview:u64,label:String},
    CommitScoped {session:u64,revision:u64,preview:u64,label:String,evidence_id:String},
    ImportAuthorized {session:u64,revision:u64,ids:Vec<String>},
    ImportGenerated {session:u64,revision:u64,ids:Vec<String>},
    RegisterGenerated {session:u64,revision:u64,id:String,sha256:String},
    StartHdri{session:u64,revision:u64,composition:String,prompt:String},
    HdriJob{session:u64,revision:u64,id:String,cancel:bool},
    Save {
        session: u64,
        revision: u64,
    },
    Undo {
        session: u64,
        revision: u64,
        redo: bool,
    },
    Discard,
    Activate {
        session: u64,
        revision: u64,
        composition: String,
    },
    Reviewed(crate::vision_review::Evidence),
    Discover,
    ReferenceAnalysis { composition:String, brief:String },
    Invoke(Invocation),
    Extend {
        preview: u64,
        invocation: Invocation,
    },
    Inspect {
        preview: u64,
        composition: String,
        layer: Option<String>,
    },
    Preview {
        preview: u64,
        composition: String,
        frame: i64,
        divisor: u32,
    },
}
struct Envelope {
    client: u64,
    request: Request,
    cancel: Arc<AtomicBool>,
    reply: mpsc::SyncSender<Result<Response>>,
    activity:Option<super::ipc::ActivityToken>,
}
#[derive(Clone)]
pub struct Client {
    id: u64,
    tx: mpsc::SyncSender<Envelope>,
    cancel: Arc<AtomicBool>,
    activity:Option<super::ipc::ActivityToken>,
}
impl Client {
    pub(crate) fn request_scope(&self, cancel: Arc<AtomicBool>,activity:Option<super::ipc::ActivityToken>) -> Self {
        Self {
            id: self.id,
            tx: self.tx.clone(),
            cancel,
            activity,
        }
    }
    pub(crate) fn is_cancelled(&self)->bool{self.cancel.load(Ordering::Acquire)}
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    fn submit(&self, request: Request) -> Result<Reply> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(error("CANCELLED", "client", "Tool connection cancelled"));
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .try_send(Envelope {
                client: self.id,
                request,
                cancel: self.cancel.clone(),
                reply: tx,
                activity:self.activity.clone(),
            })
            .map_err(|e| {
                error(
                    match e {
                        mpsc::TrySendError::Full(_) => "QUEUE_FULL",
                        mpsc::TrySendError::Disconnected(_) => "SESSION_CLOSED",
                    },
                    "queue",
                    "Tool request was not queued",
                )
            })?;
        Ok(rx)
    }
    pub(crate) fn record_review(&self, evidence: crate::vision_review::Evidence) -> Result<Reply> {
        self.submit(Request::Reviewed(evidence))
    }
    pub fn set_frame(&self, session: u64, revision: u64, frame: i64) -> Result<Reply> {
        self.submit(Request::SetFrame {
            session,
            revision,
            frame,
        })
    }
    pub fn external_prompt(&self,session:u64,adapter:String,action:super::external_prompts::ClientAction)->Result<Reply>{
        self.submit(Request::ExternalPrompt{session,adapter,action})
    }
    pub fn context(&self) -> Result<Reply> {
        self.submit(Request::Context)
    }
    pub fn validate(&self, session: u64, revision: u64, preview: u64) -> Result<Reply> {
        self.submit(Request::Validate {
            session,
            revision,
            preview,
        })
    }
    pub fn commit_task(
        &self,
        session: u64,
        revision: u64,
        preview: u64,
        label: String,
    ) -> Result<Reply> {
        self.submit(Request::Commit {
            session,
            revision,
            preview,
            label,
        })
    }
    pub fn commit_task_quick(&self,session:u64,revision:u64,preview:u64,label:String)->Result<Reply>{self.submit(Request::CommitQuick{session,revision,preview,label})}
    pub fn commit_task_scoped(&self,session:u64,revision:u64,preview:u64,label:String,evidence_id:String)->Result<Reply>{self.submit(Request::CommitScoped{session,revision,preview,label,evidence_id})}
    pub fn start_hdri(&self,session:u64,revision:u64,composition:String,prompt:String)->Result<Reply>{self.submit(Request::StartHdri{session,revision,composition,prompt})}
    pub fn hdri_job(&self,session:u64,revision:u64,id:String,cancel:bool)->Result<Reply>{self.submit(Request::HdriJob{session,revision,id,cancel})}
    pub fn register_generated(&self,session:u64,revision:u64,id:String,sha256:String)->Result<Reply>{
        self.submit(Request::RegisterGenerated{session,revision,id,sha256})
    }
    pub fn import_generated(&self,session:u64,revision:u64,ids:Vec<String>)->Result<Reply>{
        self.submit(Request::ImportGenerated{session,revision,ids})
    }
    pub fn import_authorized(&self,session:u64,revision:u64,ids:Vec<String>)->Result<Reply>{
        self.submit(Request::ImportAuthorized{session,revision,ids})
    }
    pub fn save(&self, session: u64, revision: u64) -> Result<Reply> {
        self.submit(Request::Save { session, revision })
    }
    pub fn undo_task(&self, session: u64, revision: u64, redo: bool) -> Result<Reply> {
        self.submit(Request::Undo {
            session,
            revision,
            redo,
        })
    }
    pub fn activate(&self, session: u64, revision: u64, composition: String) -> Result<Reply> {
        self.submit(Request::Activate {
            session,
            revision,
            composition,
        })
    }
    pub fn discard(&self) -> Result<Reply> {
        self.submit(Request::Discard)
    }
    pub fn discover(&self) -> Result<Reply> {
        self.submit(Request::Discover)
    }
    pub(crate) fn reference_analysis(&self, composition:String, brief:String) -> Result<Reply> {
        self.submit(Request::ReferenceAnalysis{composition,brief})
    }
    fn validate_invocation(request: &Invocation) -> Result<()> {
        if serde_json::to_vec(&request.arguments)
            .map_err(|e| error("INVALID_ARGUMENTS", "arguments", &e.to_string()))?
            .len()
            > 65536
        {
            return Err(error(
                "LIMIT_EXCEEDED",
                "arguments",
                "Arguments exceed 64 KiB",
            ));
        }
        Ok(())
    }
    pub fn invoke(&self, request: Invocation) -> Result<Reply> {
        Self::validate_invocation(&request)?;
        self.submit(Request::Invoke(request))
    }
    pub fn extend(&self, preview: u64, invocation: Invocation) -> Result<Reply> {
        Self::validate_invocation(&invocation)?;
        self.submit(Request::Extend {
            preview,
            invocation,
        })
    }
    pub fn inspect(
        &self,
        preview: u64,
        composition: String,
        layer: Option<String>,
    ) -> Result<Reply> {
        self.submit(Request::Inspect {
            preview,
            composition,
            layer,
        })
    }
    pub fn preview(
        &self,
        preview: u64,
        composition: String,
        frame: i64,
        divisor: u32,
    ) -> Result<Reply> {
        self.submit(Request::Preview {
            preview,
            composition,
            frame,
            divisor,
        })
    }
}
struct Connection {
    grant: Grant,
    cancel: Arc<AtomicBool>,
    pending: Option<PreparedInvocation>,
    save: Option<crate::storage::SaveTarget>,
    last_write: Option<u64>,
    can_undo: bool,
    can_redo: bool,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct PendingGeneratedImport {
    session:u64,revision:u64,
    cancel:Arc<AtomicBool>,
    worker_cancel:Arc<AtomicBool>,
    receiver:mpsc::Receiver<Result<dispatch::generated_import::Batch>>,
    reply:mpsc::SyncSender<Result<Response>>,
}
impl Drop for PendingGeneratedImport {
    fn drop(&mut self){self.worker_cancel.store(true,Ordering::Release);}
}
pub struct Host {
    tx: mpsc::SyncSender<Envelope>,
    rx: mpsc::Receiver<Envelope>,
    connections: BTreeMap<u64, Connection>,
    generated_imports: BTreeMap<u64,PendingGeneratedImport>,
    hdri:Option<hdri_jobs::Pending>,
    native_generation_busy:bool,
    view: Value,
    requested_frame: Option<i64>,
    saved_target: Option<(u64, std::path::PathBuf, crate::storage::SaveTarget)>,
    accepted_preview:Option<dispatch::AcceptedPreview>,
    viewer_policy:Option<dispatch::ViewerPolicy>,
    external_prompt:Option<super::external_prompts::Mailbox>,
}
impl Default for Host {
    fn default() -> Self {
        let (tx, rx) = mpsc::sync_channel(QUEUE_LIMIT);
        Self {
            tx,
            rx,
            connections: BTreeMap::new(),
            generated_imports: BTreeMap::new(),
            hdri:None,native_generation_busy:false,
            view: Value::Null,
            saved_target: None,
            accepted_preview:None,
            viewer_policy:None,
            external_prompt:None,
            requested_frame: None,
        }
    }
}
impl Host {
    /// Studio marks only the explicitly authorized external IPC connection.
    /// Ordinary internal/headless clients do not receive artist prompts.
    pub fn attach_external_prompt(&mut self,client:u64,session:&Session)->Result<()>{
        let c=self.connections.get(&client).ok_or_else(||error("SESSION_CLOSED","externalAssistant","Assistant connection closed"))?;
        c.grant.check(session)?;c.grant.inspect(&session.document().composition().id)?;self.external_prompt=Some(super::external_prompts::Mailbox::new(client,session));Ok(())
    }
    /// Only an explicit full-project read grant may keep the artist mailbox
    /// across composition selection. The mailbox still cancels stale prompts.
    pub fn attach_external_project_prompt(&mut self,client:u64,session:&Session)->Result<()>{
        let c=self.connections.get(&client).ok_or_else(||error("SESSION_CLOSED","externalAssistant","Assistant connection closed"))?;
        c.grant.require_project_read(session)?;
        self.external_prompt=Some(super::external_prompts::Mailbox::new_project(client,session));Ok(())
    }
    pub fn external_prompt_status(&mut self,session:&Session)->super::external_prompts::Status{
        self.external_prompt.as_mut().map_or(super::external_prompts::Status::Unavailable,|m|m.status(session,std::time::Instant::now()))
    }
    fn current_prompt_selection(&self,session:&Session)->Option<super::external_prompts::SelectionContext>{
        let selection:super::external_prompts::SelectionContext=serde_json::from_value(self.view.get("selectionContext")?.clone()).ok()?;
        selection.current_origin(session).then_some(selection)
    }
    fn send_scoped_prompt(&mut self,session:&Session,text:String,history:Vec<super::external_prompts::HistoryMessage>,history_claim:Option<&str>,images:Vec<super::external_prompts::ImageAttachment>,vision_claim:Option<&str>)->Result<()>{
        let m=self.external_prompt.as_ref().ok_or_else(||error("ASSISTANT_UNAVAILABLE","externalAssistant","No assistant is waiting for messages"))?;
        let client=self.connections.get(&m.client).ok_or_else(||error("SESSION_CLOSED","externalAssistant","Assistant connection closed"))?;
        client.grant.check(session)?;client.grant.inspect(&session.document().composition().id)?;
        let selection=self.current_prompt_selection(session);
        self.external_prompt.as_mut().unwrap().queue_with_selection(session,text,history,history_claim,images,vision_claim,selection,std::time::Instant::now())
    }
    pub fn send_external_prompt(&mut self,session:&Session,text:String)->Result<()>{self.send_scoped_prompt(session,text,vec![],None,vec![],None)}
    pub fn external_prompt_vision_claim(&mut self,session:&Session)->Option<String>{
        self.external_prompt.as_mut()?.vision_claim(session,std::time::Instant::now()).map(str::to_owned)
    }
    pub fn send_external_prompt_with_images(&mut self,session:&Session,text:String,history:Vec<super::external_prompts::HistoryMessage>,history_claim:Option<&str>,images:Vec<super::external_prompts::ImageAttachment>,vision_claim:&str)->Result<()>{
        self.send_scoped_prompt(session,text,history,history_claim,images,Some(vision_claim))
    }
    pub fn external_prompt_history_claim(&mut self,session:&Session)->Option<String>{
        self.external_prompt.as_mut()?.history_claim(session,std::time::Instant::now()).map(str::to_owned)
    }
    pub fn send_external_prompt_with_history(&mut self,session:&Session,text:String,history:Vec<super::external_prompts::HistoryMessage>,claim:&str)->Result<()>{
        self.send_scoped_prompt(session,text,history,Some(claim),vec![],None)
    }
    pub fn cancel_external_prompt(&mut self){if let Some(m)=self.external_prompt.as_mut(){m.cancel();}}
    pub fn take_external_prompt_terminal(&mut self,session:&Session)->Option<Option<String>>{
        self.external_prompt.as_mut()?.take_terminal(session,std::time::Instant::now())
    }
    /// Called only by actual Studio parked Shaded timeline owner. Synthetic
    /// headless view metadata is insufficient; unsafe routes explicitly clear.
    pub fn set_authored_viewer(&mut self,session:&Session,frame:i64,divisor:u32,parked:bool){
        self.viewer_policy=if parked&&matches!(divisor,1|2|4)&&crate::evaluate::frame_time(session.document().composition(),frame).is_ok(){
            Some(dispatch::ViewerPolicy{session:session.session_id(),revision:session.revision(),composition:session.document().composition().id.clone(),frame,divisor})
        }else{None};
    }
    pub fn take_accepted_preview(&mut self)->Option<dispatch::AcceptedPreview>{self.accepted_preview.take().filter(|p|!p.expired())}
    pub fn take_requested_frame(&mut self) -> Option<i64> {
        self.requested_frame.take()
    }
    pub fn take_saved_target(
        &mut self,
    ) -> Option<(u64, std::path::PathBuf, crate::storage::SaveTarget)> {
        self.saved_target.take()
    }
    pub fn set_view(
        &mut self,
        session: &Session,
        frame: i64,
        selection: Vec<String>,
        project_item: Option<String>,
    ) {
        let context=super::external_prompts::SelectionContext::capture(session,frame,&selection);
        let identity = serde_json::json!([session.revision(),session.document().composition().id,frame,context.as_ref().map(|v|&v.selected_layer_ids)]);
        let mut hash = 14695981039346656037u64;
        for byte in identity.to_string().bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(1099511628211);
        }
        self.view = serde_json::json!({"sessionId":session.session_id(),"revision":session.revision(),"compositionId":session.document().composition().id,"frame":frame,"selectedLayerIds":selection,"projectItemId":project_item,"selectionFingerprint":format!("{hash:016x}"),"selectionContext":context});
    }
    pub fn connect(&mut self, session: &Session, grant: Grant) -> Result<Client> {
        grant.check(session)?;
        self.connections
            .retain(|_, c| !c.cancel.load(Ordering::Acquire));
        if self.connections.len() >= CLIENT_LIMIT {
            return Err(error(
                "LIMIT_EXCEEDED",
                "clients",
                "At most eight internal clients",
            ));
        }
        let id = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.connections.insert(
            id,
            Connection {
                save: grant
                    .save_path
                    .clone()
                    .map(crate::storage::SaveTarget::new)
                    .transpose()?,
                grant,
                cancel: cancel.clone(),
                pending: None,
                last_write: None,
                can_undo: false,
                can_redo: false,
            },
        );
        Ok(Client {
            id,
            tx: self.tx.clone(),
            cancel,
            activity:None,
        })
    }
    /// Trusted owner UI only: reconcile one completed managed-file import.
    /// No Request variant can call this, and other scoped clients remain unchanged.
    pub fn admit_owner_project_imports(&mut self,session:&Session,client:u64,before:&crate::document::Document,revision_before:u64,ids:&[String],directory:&std::path::Path)->Result<()> {
        let c=self.connections.get_mut(&client).ok_or_else(||error("SESSION_CLOSED","client","Tool connection closed"))?;
        if c.cancel.load(Ordering::Acquire){return Err(error("SESSION_CLOSED","client","Tool connection closed"));}
        c.grant.admit_owner_project_imports(session,before,revision_before,ids,directory)?;
        // Never carry forward stale scratch/visual acceptance across owner revision.
        if c.pending.as_ref().is_some_and(|p|!p.is_current(session)){c.pending=None;}
        Ok(())
    }
    pub fn cancel_all(&mut self) {
        if let Some(j)=&self.hdri{j.cancel();}
        self.connections.clear();
        self.generated_imports.clear();
        self.external_prompt=None;
    }
    pub fn disconnect(&mut self, id: u64) {
        if let Some(j)=&self.hdri{if j.client==id{j.cancel();}}
        self.connections.remove(&id);
        self.generated_imports.remove(&id);
        if self.external_prompt.as_ref().is_some_and(|m|m.client==id){self.external_prompt=None;}
    }
    fn start_generated_import(&mut self,owner:&Session,client:u64,origin:u64,revision:u64,ids:Vec<String>,cancel:Arc<AtomicBool>,reply:mpsc::SyncSender<Result<Response>>){
        let result=(||->Result<(mpsc::Receiver<Result<dispatch::generated_import::Batch>>,Arc<AtomicBool>)>{
            check_origin(owner,origin,revision)?;
            if self.generated_imports.contains_key(&client){return Err(error("BUSY","generatedImages","One generated-image batch per connection"));}
            let c=self.connections.get(&client).ok_or_else(||error("SESSION_CLOSED","client","Connection closed"))?;
            if c.pending.is_some(){return Err(error("NO_TRANSACTION","generatedImages","Commit or discard current scratch first"));}
            if c.cancel.load(Ordering::Acquire)||cancel.load(Ordering::Acquire){return Err(error("CANCELLED","generatedImages","Connection revoked"));}
            let job=c.grant.generated_image_job(owner,&ids)?;
            let (tx,rx)=mpsc::sync_channel(1);let worker_cancel=Arc::new(AtomicBool::new(false));let worker_flag=worker_cancel.clone();let connection_cancel=c.cancel.clone();
            std::thread::Builder::new().name("generated-image-import".into()).spawn(move||{
                let result=job.prepare(&worker_flag,&connection_cancel);
                let _=tx.send(result);
            }).map_err(|e|error("ASSET_IO","generatedImages",&e.to_string()))?;
            Ok((rx,worker_cancel))
        })();
        match result{
            Ok((receiver,worker_cancel))=>{self.generated_imports.insert(client,PendingGeneratedImport{session:origin,revision,cancel,worker_cancel,receiver,reply});},
            Err(e)=>{let _=reply.try_send(Err(e));}
        }
    }
    fn poll_generated_imports(&mut self,owner:&mut Session){
        let clients=self.generated_imports.keys().copied().collect::<Vec<_>>();
        for client in clients{
            let mut pending=self.generated_imports.remove(&client).unwrap();
            let result=(||->Option<Result<Response>>{
                let c=match self.connections.get_mut(&client){Some(c)=>c,None=>return Some(Err(error("SESSION_CLOSED","generatedImages","Connection closed")))};
                if pending.cancel.load(Ordering::Acquire)||c.cancel.load(Ordering::Acquire){return Some(Err(error("CANCELLED","generatedImages","Connection revoked")));}
                if let Err(e)=check_origin(owner,pending.session,pending.revision){return Some(Err(e));}
                if c.pending.is_some(){return Some(Err(error("REVISION_CONFLICT","generatedImages","Another scratch transaction started")));}
                let batch=match pending.receiver.try_recv(){
                    Ok(Ok(v))=>v,Ok(Err(e))=>return Some(Err(e)),
                    Err(mpsc::TryRecvError::Empty)=>return None,
                    Err(_)=>return Some(Err(error("ASSET_IO","generatedImages","Generated-image worker stopped")))
                };
                Some(c.grant.finish_generated_images(owner,pending.revision,batch,&pending.cancel,&c.cancel).map(|value|{
                    c.last_write=Some(owner.revision());c.can_undo=true;c.can_redo=false;Response::Inspected(value)
                }))
            })();
            if let Some(result)=result{let _=pending.reply.try_send(result);}else{self.generated_imports.insert(client,pending);}
        }
    }
    pub fn set_native_generation_busy(&mut self,busy:bool){self.native_generation_busy=busy;}
    pub fn hdri_generation_busy(&self)->bool{self.hdri.as_ref().is_some_and(|j|j.busy())}
    fn poll_hdri(&mut self,owner:&Session){
        let Some(j)=self.hdri.as_mut() else{return};
        if !j.busy(){return}
        let current=owner.session_id()==j.session&&owner.revision()==j.revision&&owner.document().composition().id==j.composition
            &&self.connections.get(&j.client).is_some_and(|c|!c.cancel.load(Ordering::Acquire)&&c.grant.check(owner).is_ok());
        if !current{j.cancel();}
        let Some(result)=j.poll() else{return};
        if j.cancelled(){j.finish_error("Project changed, connection revoked or generation cancelled".into());return}
        match result{
            Ok(done)=>{
                let Some(c)=self.connections.get_mut(&j.client)else{j.cancel();j.finish_error("Connection closed".into());return};
                match c.grant.register_generated_publication(owner,&done.id,&done.sha256){
                    Ok(_)=>j.finish_success(done),Err(e)=>j.finish_error(e.to_string()),
                }
            },
            Err(e)=>j.finish_error(e.to_string()),
        }
    }
    /// No blocking receive, model inference, pixel rendering, or commit here.
    pub fn poll(&mut self, session: &Session) -> usize {
        self.poll_owner(Owner::Read(session))
    }
    pub fn poll_mut(&mut self, session: &mut Session) -> usize {
        self.poll_owner(Owner::Write(session))
    }
    fn poll_owner(&mut self, mut owner: Owner<'_>) -> usize {
        if let Some(session)=owner.get_mut(){self.poll_generated_imports(session);}
        let session = owner.get();
        self.poll_hdri(session);
        if self.external_prompt.as_ref().is_some_and(|m|self.connections.get(&m.client).is_none_or(|c|c.cancel.load(Ordering::Acquire))){self.external_prompt=None;}
        if let Some(m)=self.external_prompt.as_mut(){m.update(session,std::time::Instant::now());}
        if self.accepted_preview.as_ref().is_some_and(dispatch::AcceptedPreview::expired){self.accepted_preview=None;}
        for c in self.connections.values_mut() {
            if let Some(p)=c.pending.as_ref(){p.expire_delivered();}
            if c.cancel.load(Ordering::Acquire)
                || c.pending.as_ref().is_some_and(|p| !p.is_current(session))
            {
                c.pending = None;
            }
        }
        let mut count = 0;
        while count < FRAME_REQUEST_LIMIT {
            let Ok(envelope) = self.rx.try_recv() else {
                break;
            };
            count += 1;
            let Envelope{client,request,cancel,reply,activity}=envelope;
            if !cancel.load(Ordering::Acquire){if let Some(activity)=activity{activity.working();}}
            let request=match request{
                Request::ImportGenerated{session,revision,ids}=>{
                    if let Some(owner)=owner.get_mut(){self.start_generated_import(owner,client,session,revision,ids,cancel,reply);}else{let _=reply.try_send(Err(error("PERMISSION_DENIED","owner","Mutable owner pump required")));}
                    continue;
                }
                request=>request
            };
            if self.generated_imports.contains_key(&client){
                match &request{
                    Request::Context|Request::Discover=>{},
                    Request::Discard=>{self.generated_imports.remove(&client);},
                    _=>{let _=reply.try_send(Err(error("BUSY","generatedImages","Wait for or discard the running generated-image import")));continue;}
                }
            }
            let image_poll=matches!(&request,Request::ExternalPrompt{action:super::external_prompts::ClientAction::Poll,..});
            let result = if cancel.load(Ordering::Acquire) {
                Err(error("CANCELLED", "client", "Tool connection cancelled"))
            } else {
                match request {
                    request @ (Request::Commit { .. }|Request::CommitQuick { .. }|Request::CommitScoped { .. }
                    | Request::ImportAuthorized { .. }
                    | Request::Save { .. }
                    | Request::Undo { .. }
                    | Request::Activate { .. }
                    | Request::SetFrame { .. }) => match owner.get_mut() {
                        Some(session) => self.execute_mut(session, client, request, &cancel),
                        None => Err(error(
                            "PERMISSION_DENIED",
                            "owner",
                            "Mutable owner pump required",
                        )),
                    },
                    request => self.execute(owner.get(), client, request),
                }
            };
            let result = result.and_then(|v| {
                if let Response::Inspected(value) = &v {
                    if serde_json::to_vec(value)
                        .map_err(|e| error("INVALID_ARGUMENTS", "result", &e.to_string()))?
                        .len()
                        > inspected_response_limit(image_poll,value)
                    {
                        return Err(error(
                            "LIMIT_EXCEEDED",
                            "result",
                            if inspected_response_limit(image_poll,value)>ORDINARY_INSPECTION_BYTES{"Artist message exceeds bounded image transport"}else{"Inspection exceeds 1 MiB"},
                        ));
                    }
                }
                Ok(v)
            });
            let _ = reply.try_send(result);
        }
        count
    }
    fn execute(&mut self, session: &Session, id: u64, request: Request) -> Result<Response> {
        let owner_capture=self.viewer_policy.clone().filter(|d|d.session==session.session_id()&&d.revision==session.revision());
        let c = self
            .connections
            .get_mut(&id)
            .ok_or_else(|| error("SESSION_CLOSED", "client", "Tool connection closed"))?;
        if c.cancel.load(Ordering::Acquire) {
            return Err(error("CANCELLED", "client", "Connection revoked"));
        }
        c.grant.check(session)?;
        match request {
            Request::ExternalPrompt{session:origin,adapter,action}=>{
                if origin!=session.session_id(){return Err(error("REVISION_CONFLICT","externalAssistant","Assistant project changed"));}
                c.grant.inspect(&session.document().composition().id)?;
                let current:Option<super::external_prompts::SelectionContext>=self.view.get("selectionContext").and_then(|v|serde_json::from_value(v.clone()).ok()).filter(|v:&super::external_prompts::SelectionContext|v.current_origin(session));
                let m=self.external_prompt.as_mut().filter(|m|m.client==id).ok_or_else(||error("PERMISSION_DENIED","externalAssistant","This connection cannot receive artist messages"))?;
                Ok(Response::Inspected(m.client_with_selection(session,&adapter,action,current.as_ref(),std::time::Instant::now())?))
            },
            Request::StartHdri{session:origin,revision,composition,prompt}=>{
                check_origin(session,origin,revision)?;
                if c.pending.is_some()||self.native_generation_busy||self.hdri.as_ref().is_some_and(|j|j.busy()){return Err(error("BUSY","hdriGeneration","Wait for native generation or commit/discard pending edit"));}
                let publisher=c.grant.hdri_publisher(session,&composition)?;
                let ready=crate::generation::hdri_runtime::status();
                if !ready.ready{return Err(error("HDRI_NOT_READY","hdriGeneration",&ready.message))}
                let job=hdri_jobs::Pending::start(id,origin,revision,composition,prompt,publisher,c.cancel.clone())?;
                let status=job.status();self.hdri=Some(job);Ok(Response::Inspected(status))
            }
            Request::HdriJob{session:origin,revision,id:job_id,cancel}=>{
                check_origin(session,origin,revision)?;
                let job=self.hdri.as_ref().filter(|j|j.client==id&&j.id==job_id&&j.session==origin).ok_or_else(||error("MISSING_OBJECT","hdriGeneration","No matching job for this connection"))?;
                if cancel&&job.busy(){job.cancel();}
                Ok(Response::Inspected(job.status()))
            }
            Request::RegisterGenerated{session:origin,revision,id,sha256}=>{
                check_origin(session,origin,revision)?;
                Ok(Response::Inspected(c.grant.register_generated_publication(session,&id,&sha256)?))
            }
            Request::Context => {
                let mut context = c.grant.context(session)?;
                context["pendingPreviewId"] = serde_json::json!(c.pending.as_ref().map(|p| p.id()));
                if self.external_prompt.as_ref().is_some_and(|m|m.client==id&&m.scoped(session)){context["externalAssistantPromptInbox"]=serde_json::json!(true);}
                if let Some(d)=owner_capture.as_ref(){context["authoredViewerDemand"]=serde_json::json!({"compositionId":d.composition,"frame":d.frame,"divisor":d.divisor,"mode":"parked-shaded","intent":"viewerAuthored"});}
                if self.view["sessionId"] == serde_json::json!(session.session_id())
                    &&self.view["revision"]==serde_json::json!(session.revision())
                    &&self.view["compositionId"]==serde_json::json!(session.document().composition().id)
                    &&c.grant.inspect(&session.document().composition().id).is_ok(){
                    for key in ["frame","selectionFingerprint","selectionContext"] {context[key]=self.view[key].clone();}
                    context["selectedLayerIds"]=self.view["selectionContext"]["selectedLayerIds"].clone();
                    // Active project-tree selection is not a prompt target; no
                    // unrelated asset ID leaks through a limited scope.
                    if self.view["projectItemId"].as_str().is_some_and(|id|context["assets"].as_array().is_some_and(|a|a.iter().any(|v|v==id||v["id"]==id))){
                        context["projectItemId"]=self.view["projectItemId"].clone();
                    }
                }
                Ok(Response::Inspected(context))
            }
            Request::Discard => {
                c.pending = None;
                Ok(Response::Inspected(
                    serde_json::json!({"discarded":true,"revision":session.revision()}),
                ))
            }
            Request::Validate {
                session: id,
                revision,
                preview,
            } => {
                check_origin(session, id, revision)?;
                if preview != 0 {
                    exact(c, preview)?;
                }
                Ok(Response::Inspected(serde_json::json!({"current":true})))
            }
            Request::Commit { .. }|Request::CommitQuick { .. }|Request::CommitScoped { .. }
            | Request::ImportAuthorized { .. }
            | Request::ImportGenerated { .. }
            | Request::Save { .. }
            | Request::Undo { .. }
            | Request::Activate { .. }
            | Request::SetFrame { .. } => Err(error(
                "PERMISSION_DENIED",
                "owner",
                "Mutable owner pump required",
            )),
            Request::Reviewed(evidence) => {
                let edit = c
                    .pending
                    .as_mut()
                    .ok_or_else(|| error("NO_TRANSACTION", "review", "Review proposal expired"))?;
                Ok(Response::Inspected(
                    edit.accept_review(session, &c.grant, evidence, &c.cancel)?,
                ))
            }

            Request::Discover => Ok(Response::Inspected(dispatch::discover(session, &c.grant)?)),
            Request::ReferenceAnalysis{composition,brief} => Ok(match dispatch::reference_analysis_request(session,&c.grant,&composition,&brief)? {
                Some(request)=>Response::Review(request),
                None=>Response::Inspected(serde_json::json!({"referenceAnalysisSkipped":true})),
            }),
            Request::Invoke(request) => {
                // A failed new invocation must not leave an older edit approvable.
                if !matches!(
                    request.capability.as_str(),
                    "composition.inspect"
                        | "layer.inspect"
                        | "text.bounds"
                        | "design.diagnostics"
                        | "fonts.inspect"
                        | "project.revisionDelta"
                        | "timeline.groups"
                ) {
                    c.pending = None;
                }
                let native_started=std::time::Instant::now();
                match dispatch::invoke(session, &c.grant, &request, &c.cancel)? {
                    Outcome::Inspected(v) => Ok(Response::Inspected(v)),
                    Outcome::Review(request) => Ok(Response::Review(request)),
                    Outcome::Prepared(edit) => {
                        let mut value = edit.summary();
                        let quick=edit.quick_commit_eligible(session,&c.grant);
                        value["quickCommitEligible"]=serde_json::json!(quick);
                        value["scopedCommitEligible"]=serde_json::json!(edit.scoped_eligible_after_quick(session,&c.grant,quick));
                        value["nativePrepareWallMs"]=serde_json::json!(native_started.elapsed().as_secs_f64()*1000.);
                        c.pending = Some(edit);
                        Ok(Response::Prepared(value))
                    }
                }
            }
            Request::Extend {
                preview,
                invocation,
            } => {
                let native_started=std::time::Instant::now();
                let result = dispatch::extend(
                    session,
                    &c.grant,
                    exact(c, preview)?,
                    &invocation,
                    &c.cancel,
                )?;
                match result {
                    Outcome::Inspected(value) => Ok(Response::Inspected(value)),
                    Outcome::Review(request) => Ok(Response::Review(request)),
                    Outcome::Prepared(edit) => {
                        let mut value = edit.summary();
                        let quick=edit.quick_commit_eligible(session,&c.grant);
                        value["quickCommitEligible"]=serde_json::json!(quick);
                        value["scopedCommitEligible"]=serde_json::json!(edit.scoped_eligible_after_quick(session,&c.grant,quick));
                        value["nativePrepareWallMs"]=serde_json::json!(native_started.elapsed().as_secs_f64()*1000.);
                        c.pending = Some(edit);
                        Ok(Response::Prepared(value))
                    }
                }
            }
            Request::Inspect {
                preview,
                composition,
                layer,
            } => {
                if preview == 0 {
                    let capability = if layer.is_some() {
                        "layer.inspect"
                    } else {
                        "composition.inspect"
                    };
                    let mut arguments = serde_json::json!({"compositionId":composition});
                    if let Some(layer) = layer {
                        arguments["layerId"] = serde_json::json!(layer);
                    }
                    return match dispatch::invoke(
                        session,
                        &c.grant,
                        &Invocation {
                            version: 1,
                            session_id: session.session_id(),
                            expected_revision: session.revision(),
                            capability: capability.into(),
                            arguments,
                        },
                        &c.cancel,
                    )? {
                        Outcome::Inspected(v) => Ok(Response::Inspected(v)),
                        _ => Err(error("INVALID_VALUE", "inspect", "Expected read result")),
                    };
                }
                let edit = exact(c, preview)?;
                let value = if let Some(layer) = layer {
                    edit.inspect_layer(session, &c.grant, &composition, &layer, &c.cancel)?
                } else {
                    edit.inspect(session, &c.grant, &composition, &c.cancel)?
                };
                Ok(Response::Inspected(value))
            }
            Request::Preview {
                preview,
                composition,
                frame,
                divisor,
            } => Ok(Response::Preview(if preview == 0 {
                dispatch::preview_current(
                    session,
                    &c.grant,
                    &composition,
                    frame,
                    divisor,
                    &c.cancel,
                )?
            } else {
                exact(c, preview)?.preview(
                    session,
                    &c.grant,
                    &composition,
                    frame,
                    divisor,
                    &c.cancel,
                )?.owner_capture(owner_capture)
            })),
        }
    }
    fn execute_mut(
        &mut self,
        session: &mut Session,
        id: u64,
        request: Request,
        request_cancel: &AtomicBool,
    ) -> Result<Response> {
        let c = self
            .connections
            .get_mut(&id)
            .ok_or_else(|| error("SESSION_CLOSED", "client", "Connection closed"))?;
        if c.cancel.load(Ordering::Acquire) {
            return Err(error("CANCELLED", "client", "Connection revoked"));
        }
        c.grant.check(session)?;
        let value = match request {
            request @ (Request::Commit{..}|Request::CommitQuick{..}|Request::CommitScoped{..}) => {
                let (origin,revision,preview,label,quick,scoped_id)=match request{
                    Request::Commit{session,revision,preview,label}=> (session,revision,preview,label,false,None),
                    Request::CommitQuick{session,revision,preview,label}=> (session,revision,preview,label,true,None),
                    Request::CommitScoped{session,revision,preview,label,evidence_id}=>(session,revision,preview,label,false,Some(evidence_id)),
                    _=>unreachable!(),
                };
                check_origin(session, origin, revision)?;
                if !c.grant.task_commit {
                    return Err(error(
                        "PERMISSION_DENIED",
                        "commit",
                        "This connection requires host approval",
                    ));
                }
                let edit = exact(c, preview)?;
                let scoped=if let Some(id)=scoped_id.as_deref(){Some(edit.check_scoped_approval(session,&c.grant,id,request_cancel)?)}else{
                    if quick{edit.check_quick_approval(session,&c.grant,request_cancel)?;}else{edit.check_visual_approval(&c.grant)?;}None
                };
                let created = edit.created_compositions();
                let assets = edit.created_assets(session);
                let edit = c.pending.take().unwrap();
                let delivered=if scoped.is_none(){edit.take_delivered()}else{None};
                let native_started=std::time::Instant::now();
                let revision = if let Some(id)=scoped_id.as_deref(){dispatch::commit_scoped(session,&c.grant,edit,&label,id,request_cancel)?}else if quick{dispatch::commit_quick(session,&c.grant,edit,&label,request_cancel)?}else{dispatch::commit(session,&c.grant,edit,&label,&c.cancel)?};
                c.grant.admit_created(session, &created)?;
                c.grant.allow_asset_sources(session, &assets)?;
                self.accepted_preview=delivered.and_then(|p|p.committed(session));
                c.last_write = Some(revision);
                c.can_undo = true;
                c.can_redo = false;
                let mut result=serde_json::json!({"revision":revision,"committed":true,"nativeCommitWallMs":native_started.elapsed().as_secs_f64()*1000.,"presentation":"Committed native owner document; viewport display separately scheduled"});
                if quick{result["validation"]=serde_json::json!("native-structural-quick");result["visualApprovalUsed"]=serde_json::json!(false);}
                if let Some(evidence)=scoped{result["validation"]=serde_json::json!("native-structural-and-selected-region");result["visualApprovalUsed"]=serde_json::json!(true);result["scopedEvidence"]=serde_json::json!(evidence);result["fullFrameReviewed"]=serde_json::json!(false);result["reviewLimit"]=serde_json::json!("Only the selected native region and sampled frame were inspected; other pixels/times and global lighting effects were not reviewed.");}
                result
            }
            Request::SetFrame {
                session: origin,
                revision,
                frame,
            } => {
                check_origin(session, origin, revision)?;
                let context = c.grant.context(session)?;
                if !context["compositionIds"].as_array().is_some_and(|ids| {
                    ids.iter()
                        .any(|id| id == session.document().composition().id.as_str())
                }) {
                    return Err(error(
                        "PERMISSION_DENIED",
                        "frame",
                        "Active composition outside scope",
                    ));
                }
                crate::evaluate::frame_time(session.document().composition(), frame)?;
                self.requested_frame = Some(frame);
                self.view["sessionId"] = serde_json::json!(session.session_id());
                self.view["frame"] = serde_json::json!(frame);
                serde_json::json!({"frame":frame,"revision":revision})
            }
            Request::Activate {
                session: origin,
                revision,
                composition,
            } => {
                check_origin(session, origin, revision)?;
                let context = c.grant.context(session)?;
                if !context["compositionIds"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == &composition))
                {
                    return Err(error(
                        "PERMISSION_DENIED",
                        "compositionId",
                        "Composition outside scope",
                    ));
                }
                session.activate(&composition)?;
                if c.last_write == Some(revision) {
                    c.last_write = Some(session.revision());
                }
                serde_json::json!({"revision":session.revision(),"compositionId":composition})
            }
            Request::ImportAuthorized{session:origin,revision,ids}=>{
                check_origin(session,origin,revision)?;
                if c.pending.is_some(){return Err(error("NO_TRANSACTION","authorizedImports","Commit or discard scratch before importing images"));}
                let value=c.grant.import_host_images(session,revision,&ids,request_cancel,&c.cancel)?;
                c.last_write=Some(session.revision());c.can_undo=true;c.can_redo=false;
                value
            }
            Request::Save {
                session: origin,
                revision,
            } => {
                check_origin(session, origin, revision)?;
                if c.pending.is_some() {
                    return Err(error(
                        "NO_TRANSACTION",
                        "save",
                        "Commit or discard scratch before saving",
                    ));
                }
                c.grant.require_project_read(session)?;
                let target = c.save.as_mut().ok_or_else(|| {
                    error("PERMISSION_DENIED", "save", "No host-selected output file")
                })?;
                let snapshot = session.snapshot();
                let relocations = target.save_with_particle_bake_relocations(
                    &snapshot.document,
                    crate::storage::Fault::None,
                )?;
                session.saved_with_particle_bake_relocations(&snapshot, &relocations);
                self.saved_target = Some((
                    session.session_id(),
                    c.grant.save_path.as_ref().unwrap().clone(),
                    target.clone(),
                ));
                serde_json::json!({"saved":true,"revision":session.revision(),"dirty":session.dirty()})
            }
            Request::Undo {
                session: origin,
                revision,
                redo,
            } => {
                check_origin(session, origin, revision)?;
                if !c.grant.task_commit
                    || c.last_write != Some(revision)
                    || (redo && !c.can_redo)
                    || (!redo && !c.can_undo)
                {
                    return Err(error("PERMISSION_DENIED","undo","Only this connection's latest task history may be navigated without intervening edits"));
                }
                let revision = if redo {
                    session.redo(revision)?
                } else {
                    session.undo(revision)?
                };
                c.pending = None;
                c.last_write = Some(revision);
                c.can_undo = redo;
                c.can_redo = !redo;
                serde_json::json!({"revision":revision})
            }
            _ => {
                return Err(error(
                    "INVALID_REQUEST",
                    "owner",
                    "Expected mutation request",
                ))
            }
        };
        Ok(Response::Inspected(value))
    }
    /// Owner UI observation of the exact same external/internal scratch journal.
    pub fn pending_summary(&self, session: &Session, id: u64) -> Option<Value> {
        let c = self.connections.get(&id)?;
        if c.cancel.load(Ordering::Acquire) || c.grant.check(session).is_err() {
            return None;
        }
        c.pending
            .as_ref()
            .filter(|p| p.is_current(session))
            .map(PreparedInvocation::summary)
    }
    /// Only the owner may admit an already-prepared, bounded simple edit.
    /// This observation exposes no approval operation to the agent.
    pub fn pending_allows_simple_comp_auto_apply(&self, session: &Session, id: u64, preview: u64, comp: &str) -> bool {
        self.pending_is_current(session, id, preview)
            && self.connections.get(&id).and_then(|c| c.pending.as_ref())
                .is_some_and(|p| p.allows_simple_comp_auto_apply(session, comp))
    }
    pub fn pending_is_current(&self, session: &Session, id: u64, preview: u64) -> bool {
        self.connections.get(&id).is_some_and(|c| {
            !c.cancel.load(Ordering::Acquire)
                && c.grant.check(session).is_ok()
                && c.pending
                    .as_ref()
                    .is_some_and(|p| p.id() == preview && p.is_current(session))
        })
    }
    /// The owner UI can request an exact scoped preview without issuing a model tool call.
    pub(crate) fn owner_preview(
        &self,
        session: &Session,
        id: u64,
        preview: u64,
        composition: &str,
    ) -> Result<dispatch::PreviewRequest> {
        let connection = self
            .connections
            .get(&id)
            .ok_or_else(|| error("SESSION_CLOSED", "client", "Tool connection closed"))?;
        exact(connection, preview)?.preview(
            session,
            &connection.grant,
            composition,
            0,
            2,
            &connection.cancel,
        )
    }

    /// Called only by the UI/host approval path; absent from worker Request.
    pub fn approve(
        &mut self,
        session: &mut Session,
        id: u64,
        preview: u64,
        label: &str,
    ) -> Result<u64> {
        let c = self
            .connections
            .get_mut(&id)
            .ok_or_else(|| error("SESSION_CLOSED", "client", "Tool connection closed"))?;
        exact(c, preview)?.check_visual_approval(&c.grant)?;
        let created = exact(c, preview)?.created_compositions();
        let assets = exact(c, preview)?.created_assets(session);
        let edit = c.pending.take().unwrap();
        let delivered=edit.take_delivered();
        let revision = dispatch::commit(session, &c.grant, edit, label, &c.cancel)?;
        c.grant.admit_created(session, &created)?;
        c.grant.allow_asset_sources(session, &assets)?;
        self.accepted_preview=delivered.and_then(|p|p.committed(session));
        c.last_write = Some(revision);
        c.can_undo = true;
        c.can_redo = false;
        Ok(revision)
    }
    pub fn discard(&mut self, id: u64) {
        if let Some(c) = self.connections.get_mut(&id) {
            c.pending = None;
        }
    }
}
fn exact(c: &Connection, id: u64) -> Result<&PreparedInvocation> {
    c.pending.as_ref().filter(|p| p.id() == id).ok_or_else(|| {
        error(
            "NO_TRANSACTION",
            "previewId",
            "Exact pending preview not found",
        )
    })
}

enum Owner<'a> {
    Read(&'a Session),
    Write(&'a mut Session),
}
impl Owner<'_> {
    fn get(&self) -> &Session {
        match self {
            Self::Read(s) => s,
            Self::Write(s) => s,
        }
    }
    fn get_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Read(_) => None,
            Self::Write(s) => Some(s),
        }
    }
}
fn check_origin(session: &Session, id: u64, revision: u64) -> Result<()> {
    if id != session.session_id() {
        return Err(error("SESSION_CONFLICT", "sessionId", "Session changed"));
    }
    if revision != session.revision() {
        return Err(error(
            "REVISION_CONFLICT",
            "expectedRevision",
            "Document changed",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn ordinary_inspection_bound_unchanged_and_only_accepted_image_poll_qualifies(){
    let image=serde_json::json!({"status":"accepted","imageAttachments":[{"mimeType":"image/png","dataBase64":"AAAA"}]});
    assert_eq!(inspected_response_limit(false,&image),1024*1024);
    assert_eq!(inspected_response_limit(true,&serde_json::json!({"status":"waiting"})),1024*1024);
    assert_eq!(inspected_response_limit(true,&serde_json::json!({"status":"accepted","imageAttachments":[{"mimeType":"image/jpeg","dataBase64":"AAAA"}]})),1024*1024);
    assert_eq!(inspected_response_limit(true,&image),MAILBOX_IMAGE_RESPONSE_BYTES);
    assert!(MAILBOX_IMAGE_RESPONSE_BYTES<12*1024*1024);
}


#[cfg(test)]
#[test]
fn selection_context_is_not_published_outside_composition_grant(){
    let mut d=crate::editor::blank();let active=d.composition().id.clone();let selected=d.composition().layers[0].id.clone();
    let mut second=d.composition().clone();second.id="selection-ungranted-comp".into();second.layers.clear();second.layer_order.clear();d.compositions.push(second);
    let mut session=crate::session::Session::new(d).unwrap();let mut host=Host::default();
    let restricted=dispatch::Grant::read_only(&session,&["selection-ungranted-comp".into()]).unwrap();
    let client=host.connect(&session,restricted).unwrap();
    host.set_view(&session,0,vec![selected],None);
    assert!(host.attach_external_prompt(client.id(),&session).is_err());
    let req=client.context().unwrap();host.poll_mut(&mut session);
    let Response::Inspected(value)=req.try_recv().unwrap().unwrap()else{panic!("context")};
    assert!(value.get("selectionContext").is_none());assert!(value.get("selectedLayerIds").is_none());
    assert_eq!(session.document().composition().id,active);
}
