//! One native local HDRI background job. No remotely chosen paths/model IDs,
//! no implicit project edit. Worker reuses native generation and the private
//! generated-image publication guard; owner registers result only if current.
use super::dispatch::generated_import::HdriPublisher;
use crate::{error,Result};
use serde_json::{json,Value};
use std::{fs,path::PathBuf,sync::{Arc,Mutex,mpsc,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
fn fail(message:&str)->crate::Error{error("HDRI_GENERATION","hdriGeneration",message)}
pub(super) struct Finished{pub id:String,pub sha256:String,pub provider:String}
pub(super) struct Pending{
 pub client:u64,pub session:u64,pub revision:u64,pub composition:String,pub id:String,
 cancel:Arc<AtomicBool>,progress:Arc<Mutex<String>>,receiver:mpsc::Receiver<Result<Finished>>,
 pub terminal:Option<Value>,
}
impl Drop for Pending{fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
struct Scratch(PathBuf);
impl Drop for Scratch{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn run(publisher:HdriPublisher,id:String,prompt:String,cancel:Arc<AtomicBool>,connection:Arc<AtomicBool>,progress:Arc<Mutex<String>>)->Result<Finished>{
 let is_cancelled=||cancel.load(Ordering::Acquire)||connection.load(Ordering::Acquire);
 if is_cancelled(){return Err(fail("Cancelled"))}
 let root=crate::runtime_locations::generation_scratch_root().map_err(|e|fail(&e))?;
 let root=root.canonicalize().map_err(|e|fail(&e.to_string()))?;
 let scratch=Scratch(root.join(format!("afs-hdri-mcp-{id}")));
 if scratch.0.exists(){return Err(fail("HDRI scratch ID already exists"))}
 let settings=crate::generation::Settings{prompt,width:256,height:128,seed:42,..Default::default()};
 let mut job=crate::generation::start_hdri_background(&settings,&scratch.0).map_err(|e|fail(&e))?;
 let started=Instant::now();
 loop{
  if is_cancelled()||started.elapsed()>Duration::from_secs(1800){return Err(fail("Cancelled or generation time limit reached"))}
  if let Some(event)=job.poll(){
   if let Some(p)=event["progress"].as_str(){if let Ok(mut s)=progress.lock(){*s=p.chars().take(500).collect();}}
   if let Some(e)=event["error"].as_str(){return Err(fail(e))}
   if let Some(result)=event.get("result"){
    if result["file"]!="result.exr"{return Err(fail("Native HDRI worker returned unexpected output"))}
    let provider=result["provider"].as_str().filter(|p|p.starts_with("hdr-prompt-v0.3-research:")&&p.ends_with(":device=mps")&&p.len()<=256).ok_or_else(||fail("Native HDRI worker provider not enrolled MPS research"))?.to_owned();
    drop(job);
    if is_cancelled(){return Err(fail("Cancelled"))}
    let path=scratch.0.join("result.exr");let meta=fs::symlink_metadata(&path).map_err(|e|fail(&e.to_string()))?;
    if !meta.is_file()||meta.file_type().is_symlink()||meta.len()==0||meta.len()>16*1024*1024||path.canonicalize().ok().as_deref()!=Some(path.as_path()){return Err(fail("Native HDRI output is not a bounded regular result"))}
    let bytes=fs::read(&path).map_err(|e|fail(&e.to_string()))?;
    if is_cancelled(){return Err(fail("Cancelled"))}
    let sha256=publisher.publish_exr(&id,&bytes)?;
    return Ok(Finished{id,sha256,provider})
   }
  }
  std::thread::sleep(Duration::from_millis(30));
 }
}
impl Pending{
 pub fn start(client:u64,session:u64,revision:u64,composition:String,prompt:String,publisher:HdriPublisher,connection:Arc<AtomicBool>)->Result<Self>{
  if prompt.trim().is_empty()||prompt.len()>4096||prompt.chars().any(|c|c=='\0'){return Err(fail("Enter a non-empty HDRI lighting prompt up to 4096 bytes"))}
  let id=uuid::Uuid::new_v4().to_string();let worker_id=id.clone();let (tx,receiver)=mpsc::sync_channel(1);
  let cancel=Arc::new(AtomicBool::new(false));let flag=cancel.clone();let progress=Arc::new(Mutex::new("Preparing verified local HDRI research worker".into()));let message=progress.clone();
  std::thread::Builder::new().name("native-hdri-generation".into()).spawn(move||{let _=tx.send(run(publisher,worker_id,prompt,flag,connection,message));}).map_err(|e|fail(&e.to_string()))?;
  Ok(Self{client,session,revision,composition,id,cancel,progress,receiver,terminal:None})
 }
 pub fn cancel(&self){self.cancel.store(true,Ordering::Release);}
 pub fn cancelled(&self)->bool{self.cancel.load(Ordering::Acquire)}
 pub fn busy(&self)->bool{self.terminal.is_none()}
 pub fn poll(&self)->Option<Result<Finished>>{match self.receiver.try_recv(){Ok(r)=>Some(r),Err(mpsc::TryRecvError::Empty)=>None,Err(_)=>Some(Err(fail("HDRI worker stopped")))}}
 pub fn status(&self)->Value{if let Some(v)=&self.terminal{return v.clone()}json!({"jobId":self.id,"status":if self.cancelled(){"cancelling"}else{"running"},"progress":self.progress.lock().map(|s|s.clone()).unwrap_or_default(),"revision":self.revision})}
 pub fn finish_error(&mut self,e:String){self.terminal=Some(json!({"jobId":self.id,"status":if self.cancelled(){"cancelled"}else{"failed"},"message":e,"revision":self.revision}));}
 pub fn finish_success(&mut self,done:Finished){self.terminal=Some(json!({"jobId":self.id,"status":"ready","generatedImageId":done.id,"sha256":done.sha256,"provider":done.provider,"format":"scene-linear RGB EXR","width":256,"height":128,"revision":self.revision,"next":"Explicitly importGeneratedImages with generatedImageId; assign imported native asset as environment light if desired."}));}
}
