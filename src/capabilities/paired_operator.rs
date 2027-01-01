//! Opt-in owner pairing. Only native Settings enrolls this policy; it stores
//! scope and exact saved document identity, never a bearer or external file path.
use serde::{Deserialize,Serialize,de::DeserializeOwned};
use std::{path::{Path,PathBuf},fs::File,io::{Read,Write}};
type R<T>=std::result::Result<T,String>;
const LIMIT:u64=16*1024;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Scope{pub edit:bool,pub commit:bool,pub text:bool,pub generated:bool}
impl Scope{
 fn check(&self)->R<()>{
  if (self.commit||self.text)&&!self.edit{return Err("Remembered editing privileges require active-composition edit".into());}
  if self.generated&&(!self.edit||!self.commit){return Err("Generated inbox requires active edit and bounded commits".into());}Ok(())
 }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Policy{
 version:u32,pub project:PathBuf,pub document_id:String,pub composition:String,
 pub reopen_on_launch:bool,pub scope:Scope,connection_parent:PathBuf,
 #[serde(default,skip_serializing_if="std::ops::Not::not")] pub project_wide:bool,
 #[serde(default,skip_serializing_if="Option::is_none")] pub assistant_model:Option<String>,
}
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Locator{version:u32,document_id:String,composition:String,endpoint:PathBuf}
#[derive(Clone,Debug)]
pub struct Store{root:PathBuf}
pub struct Lease{store:Store,_lock:File,pub root:PathBuf,locator:Option<Vec<u8>>}
fn io(e:std::io::Error)->String{e.to_string()}
fn canonical_file(p:&Path)->R<()>{
 if !p.is_absolute()||!p.is_file()||p.canonicalize().ok().as_deref()!=Some(p){return Err("Choose the exact canonical saved project".into());}Ok(())
}
#[cfg(unix)]
fn private_dir(p:&Path)->R<()>{
 use std::os::unix::fs::MetadataExt;
 let m=std::fs::symlink_metadata(p).map_err(io)?;
 if !m.is_dir()||m.mode()&0o077!=0||m.uid()!=unsafe{libc::geteuid()}||p.canonicalize().ok().as_deref()!=Some(p){return Err("Local pairing directory is not private/canonical".into());}Ok(())
}
#[cfg(not(unix))]
fn private_dir(_: &Path)->R<()>{Err("Private local pairing is unavailable on this platform".into())}
fn create_private_dir(p:&Path)->R<()>{
 #[cfg(unix)]{
  use std::os::unix::fs::DirBuilderExt;
  match std::fs::DirBuilder::new().mode(0o700).create(p){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(io(e))}
  private_dir(p)
 }
 #[cfg(not(unix))]{let _=p;Err("Private local pairing unavailable".into())}
}
#[cfg(unix)]
fn read_private(p:&Path)->R<Option<Vec<u8>>>{
 use std::os::unix::fs::{MetadataExt,OpenOptionsExt};
 let f=match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(p){Ok(f)=>f,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(io(e))};
 let m=f.metadata().map_err(io)?;
 if !m.is_file()||m.len()>LIMIT||m.uid()!=unsafe{libc::geteuid()}||m.mode()&0o077!=0{return Err("Pairing record must be a bounded private owner file".into());}
 let mut b=Vec::new();f.take(LIMIT+1).read_to_end(&mut b).map_err(io)?;
 if b.len() as u64>LIMIT{return Err("Pairing record too large".into());}Ok(Some(b))
}
#[cfg(not(unix))]
fn read_private(_: &Path)->R<Option<Vec<u8>>>{Err("Private local pairing unavailable".into())}
fn parse<T:DeserializeOwned>(p:&Path)->R<Option<T>>{read_private(p)?.map(|b|serde_json::from_slice(&b).map_err(|_|"Invalid pairing record; reset and authorize again".into())).transpose()}
#[cfg(unix)]
fn replace_private(p:&Path,bytes:&[u8])->R<()>{
 use std::os::unix::fs::OpenOptionsExt;
 if bytes.len() as u64>LIMIT{return Err("Pairing record too large".into());}
 let parent=p.parent().ok_or("Missing private pairing root")?;private_dir(parent)?;
 let _=read_private(p)?; // refuse symlink or non-private existing file
 let temp=parent.join(format!(".pairing-{}",uuid::Uuid::new_v4()));
 let result=(||{let mut f=std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).map_err(io)?;f.write_all(bytes).map_err(io)?;f.sync_all().map_err(io)?;std::fs::rename(&temp,p).map_err(io)?;Ok(())})();
 if result.is_err(){let _=std::fs::remove_file(&temp);}result
}
#[cfg(not(unix))]
fn replace_private(_: &Path,_:&[u8])->R<()>{Err("Private local pairing unavailable".into())}
fn remove_if_exists(p:&Path)->R<()>{match std::fs::remove_file(p){Ok(())=>Ok(()),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(e)=>Err(io(e))}}
impl Store{
 pub fn profile()->R<Self>{
  crate::app_profile::validate_startup()?;
  let base=if std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some(){crate::app_profile::local_test_path("ExternalAssistantPairing")}
    else if cfg!(target_os="macos"){std::env::var_os("HOME").map(PathBuf::from).map(|p|p.join("Library/Application Support/AetherFlow/ExternalAssistantPairing"))}
    else{std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(||std::env::var_os("HOME").map(PathBuf::from).map(|p|p.join(".config"))).map(|p|p.join("AetherFlow/ExternalAssistantPairing"))};
  Ok(Self{root:base.ok_or("Local application profile unavailable")?})
 }
 /// Explicit test/host path only. Model tools do not construct a Store.
 pub fn at_private_root(root:PathBuf)->Self{Self{root}}
 fn ensure(&self)->R<()>{
  let parent=self.root.parent().ok_or("Missing application profile")?;
  std::fs::create_dir_all(parent).map_err(io)?;
  if parent.canonicalize().ok().as_deref()!=Some(parent){return Err("Application profile path was redirected".into());}
  create_private_dir(&self.root)?;create_private_dir(&self.root.join("Connections"))
 }
 fn check_policy(&self,p:&Policy)->R<()>{
  p.scope.check()?;
  if p.assistant_model.as_ref().is_some_and(|m|!p.project_wide||m.is_empty()||m.len()>256||m.chars().any(char::is_control)){return Err("Invalid remembered local model".into());}
  if p.version!=1||p.document_id.is_empty()||p.document_id.len()>256||p.composition.is_empty()||p.composition.len()>128||p.connection_parent!=self.root.join("Connections"){return Err("Invalid remembered project scope".into());}
  private_dir(&self.root)?;private_dir(&p.connection_parent)?;Ok(())
 }
 pub fn load(&self)->R<Option<Policy>>{
  if !self.root.exists(){return Ok(None)}private_dir(&self.root)?;
  let p:Option<Policy>=parse(&self.root.join("policy.json"))?;
  if let Some(v)=&p{self.check_policy(v)?;}Ok(p)
 }
 pub fn enroll_policy(&self,project:PathBuf,document_id:String,composition:String,reopen_on_launch:bool,scope:Scope)->R<Policy>{
  canonical_file(&project)?;scope.check()?;self.ensure()?;
  let p=Policy{version:1,project,document_id,composition,reopen_on_launch,scope,connection_parent:self.root.join("Connections"),project_wide:false,assistant_model:None};self.check_policy(&p)?;
  if self.load()?.is_some(){return Err("Reset the previous remembered pairing before authorizing a new one".into());}Ok(p)
 }
 /// Explicit fresh consent for this complete saved project. An older
 /// composition-only policy cannot silently acquire project-wide authority.
 pub fn enroll_project_policy(&self,project:PathBuf,document_id:String,composition:String,reopen_on_launch:bool,scope:Scope,assistant_model:Option<String>)->R<Policy>{
  let mut p=self.enroll_policy(project,document_id,composition,reopen_on_launch,scope)?;
  p.project_wide=true;p.assistant_model=assistant_model;self.check_policy(&p)?;Ok(p)
 }
 /// Explicit owner configuration change while no remembered connection is
 /// held. The exact prior project/path identity never changes.
 pub fn replace_project_configuration(&self,previous:&Policy,scope:Scope,assistant_model:Option<String>)->R<Policy>{
  self.check_policy(previous)?;
  let _lock=self.lock()?;if self.load()?.as_ref()!=Some(previous){return Err("Remembered project authorization changed".into());}
  let mut p=previous.clone();p.project_wide=true;p.scope=scope;p.assistant_model=assistant_model;self.check_policy(&p)?;
  let data=serde_json::to_vec(&p).map_err(|_|"Cannot encode remembered project configuration")?;
  replace_private(&self.root.join("policy.json"),&data)?;remove_if_exists(&self.root.join("active.json"))?;Ok(p)
 }
 #[cfg(unix)]
 fn lock(&self)->R<File>{
  use std::os::{unix::fs::{MetadataExt,OpenOptionsExt},fd::AsRawFd};
  let f=std::fs::OpenOptions::new().read(true).write(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(self.root.join("active.lock")).map_err(io)?;
  let m=f.metadata().map_err(io)?;
  if !m.is_file()||m.uid()!=unsafe{libc::geteuid()}||m.mode()&0o077!=0{return Err("Pairing lock is not private".into());}
  if unsafe{libc::flock(f.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0{return Err("Another Studio owns this remembered connection".into());}Ok(f)
 }
 #[cfg(not(unix))]
 fn lock(&self)->R<File>{Err("Private local pairing unavailable".into())}
 pub fn begin(&self,p:&Policy,enrolling:bool)->R<Lease>{
  self.check_policy(p)?;let lock=self.lock()?;
  let current=self.load()?;
  if (enrolling&&current.is_some())||(!enrolling&&current.as_ref()!=Some(p)){return Err("Remembered authorization changed; reconnect explicitly".into());}
  let root=p.connection_parent.join(format!("aetherflow-mcp-{}",uuid::Uuid::new_v4()));
  Ok(Lease{store:self.clone(),_lock:lock,root,locator:None})
 }
 pub fn forget(&self)->R<()>{
  if !self.root.exists(){return Ok(());}private_dir(&self.root)?;let _lock=self.lock()?;
  remove_if_exists(&self.root.join("policy.json"))?;remove_if_exists(&self.root.join("active.json"))?;Ok(())
 }
 /// Local client discovery only. Never creates a grant or opens a project.
 pub fn paired_endpoint(&self)->R<PathBuf>{
  let p=self.load()?.ok_or("No remembered local pairing")?;
  let loc:Locator=parse(&self.root.join("active.json"))?.ok_or("Remembered project is not connected")?;
  if loc.version!=1||loc.document_id!=p.document_id||loc.composition!=p.composition||loc.endpoint.file_name().and_then(|s|s.to_str())!=Some("connection.json")
      ||loc.endpoint.parent().and_then(Path::parent)!=Some(p.connection_parent.as_path())
      ||loc.endpoint.canonicalize().ok().as_deref()!=Some(loc.endpoint.as_path()) {return Err("Remembered project is not connected".into());}
  private_dir(loc.endpoint.parent().ok_or("Missing connection root")?)?;
  super::ipc::Remote::load(&loc.endpoint).map_err(|e|e.to_string())?;
  Ok(loc.endpoint)
 }
}
impl Policy{
 pub fn verify_open(&self,path:&Path,document_id:&str,composition:&str,saved:bool)->R<()>{
  canonical_file(path)?;
  if !saved||path!=self.project||document_id!=self.document_id||(!self.project_wide&&composition!=self.composition){return Err("Saved project or active composition does not match remembered authorization".into());}Ok(())
 }
}
impl Lease{
 pub fn publish(&mut self,p:&Policy,enrolling:bool)->R<()>{
  self.store.check_policy(p)?;
  let endpoint=self.root.join("connection.json");private_dir(&self.root)?;
  super::ipc::Remote::load(&endpoint).map_err(|e|e.to_string())?;
  let loc=Locator{version:1,document_id:p.document_id.clone(),composition:p.composition.clone(),endpoint};
  let bytes=serde_json::to_vec(&loc).map_err(|_|"Cannot encode local pairing locator")?;
  if enrolling{replace_private(&self.store.root.join("policy.json"),&serde_json::to_vec(p).map_err(|_|"Cannot encode local pairing policy")?)?;}
  if let Err(e)=replace_private(&self.store.root.join("active.json"),&bytes){if enrolling{let _=remove_if_exists(&self.store.root.join("policy.json"));}return Err(e);}
  self.locator=Some(bytes);Ok(())
 }
}
impl Drop for Lease{
 fn drop(&mut self){
  let path=self.store.root.join("active.json");
  if self.locator.as_ref().is_some_and(|b|read_private(&path).ok().flatten().as_ref()==Some(b)){let _=remove_if_exists(&path);}
 }
}

/// Stable MCP stdio adapter. An owner restart rotates the endpoint; only a
/// successful Context refresh may bind mutating/render requests to the new
/// session. A revoked or changed policy cannot be inherited by this client.
pub struct PairedEndpoint{store:Store,policy:Policy,endpoint:PathBuf,needs_context:bool}
impl PairedEndpoint{
 pub fn connect(store:Store)->crate::Result<Self>{
  let policy=store.load().map_err(|e|crate::error("CONNECTION_ERROR","pairing",&e))?.ok_or_else(||crate::error("SESSION_CLOSED","pairing","No remembered local authorization"))?;
  let endpoint=store.paired_endpoint().map_err(|e|crate::error("SESSION_CLOSED","pairing",&e))?;
  Ok(Self{store,policy,endpoint,needs_context:true})
 }
}
impl super::control::Endpoint for PairedEndpoint{
 fn execute(&mut self,request:&super::control::Request,cancel:&std::sync::atomic::AtomicBool)->crate::Result<super::control::Output>{
  use super::control::{Endpoint,Request};
  let policy=self.store.load().map_err(|e|crate::error("SESSION_CLOSED","pairing",&e))?;
  if policy.as_ref()!=Some(&self.policy){return Err(crate::error("PERMISSION_DENIED","pairing","Remembered authorization was revoked or changed; reconnect explicitly"));}
  let endpoint=self.store.paired_endpoint().map_err(|e|crate::error("SESSION_CLOSED","pairing",&e))?;
  if endpoint!=self.endpoint{self.endpoint=endpoint;self.needs_context=true;}
  if self.needs_context&&!matches!(request,Request::Context|Request::Discover){return Err(crate::error("REVISION_CONFLICT","pairing","Owner session changed; refresh aetherflow.session before continuing"));}
  let mut remote=super::ipc::Remote::load(&self.endpoint)?;
  let output=remote.execute(request,cancel)?;
  if matches!(request,Request::Context){
   if output.value["documentId"].as_str()!=Some(&self.policy.document_id){return Err(crate::error("PERMISSION_DENIED","pairing","Remembered document identity changed"));}
   self.needs_context=false;
  }
  Ok(output)
 }
}
