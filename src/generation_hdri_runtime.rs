//! Profile-scoped automatic discovery of exact enrolled local HDRI research assets.
use super::{location, operation_available, R};
use serde::Deserialize;
use std::{collections::{BTreeMap,BTreeSet},fs::{self,Metadata},io::Read,path::{Path,PathBuf},sync::{Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
const MODEL_DIR:&str="models/aetherflow__hdri-prompt-generation";
const VERSION:&str="hdr-prompt-panorama-v0.3.0-candidate";
const CANDIDATE:&str="hdr-prompt-panorama-v0.4.2-l";
const ACTIVE_MANIFEST:&str="1405a2d6c07de3502eaa7eb9d7f6ff39c1ba3b8264ebc13afff1940397a05078";
const RUNTIME_DIR:&str="runtime/hdri-research-20261207";
const IDENTITY:&str=include_str!("../native/generation/hdri_research_runtime_inventory.json");
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Status {pub installed:bool,pub ready:bool,pub message:String,pub package:Option<PathBuf>}
impl Status {
 fn state(installed:bool,message:impl Into<String>)->Self{Self{installed,ready:false,message:message.into(),package:None}}
 fn ready(package:PathBuf,message:impl Into<String>)->Self{Self{installed:true,ready:true,message:message.into(),package:Some(package)}}
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Inventory {format:String,runtime_package_sha256:String,model_files_manifest_sha256:String,model_files:BTreeMap<String,String>,worker_tree:BTreeMap<String,Entry>}
#[derive(Deserialize)]
#[serde(untagged,deny_unknown_fields)]
enum Entry {File{size:u64,sha256:String},Directory{directory:bool},Link{link:String}}
fn identity()->R<Inventory>{
 let i:Inventory=serde_json::from_str(IDENTITY).map_err(|e|e.to_string())?;
 if i.format!="aetherflow.hdri-research-runtime-identity.v1"||i.model_files.len()!=9||i.worker_tree.len()!=3488{return Err("Invalid built-in HDRI runtime identity".into())} Ok(i)
}
fn same(a:&Metadata,b:&Metadata)->bool{
 let same=a.len()==b.len()&&a.modified().ok()==b.modified().ok()&&a.file_type()==b.file_type();
 #[cfg(unix)] {use std::os::unix::fs::MetadataExt; return same&&a.dev()==b.dev()&&a.ino()==b.ino()&&a.ctime()==b.ctime()&&a.ctime_nsec()==b.ctime_nsec()}
 #[cfg(not(unix))] same
}
fn regular(path:&Path)->R<Metadata>{
 let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
 if !m.is_file()||m.file_type().is_symlink(){return Err("HDRI runtime file is not a regular file".into())} Ok(m)
}
fn check_file(path:&Path,expected:&str,size:Option<u64>,cancel:&AtomicBool)->R<()>{
 let before=regular(path)?;
 if size.is_some_and(|n|n!=before.len())||before.len()>512*1024*1024{return Err("HDRI runtime file size differs from enrolled identity".into())}
 let mut o=fs::OpenOptions::new();o.read(true);
 #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;o.custom_flags(libc::O_NOFOLLOW|libc::O_CLOEXEC);}
 let mut f=o.open(path).map_err(|e|e.to_string())?;
 if !same(&before,&f.metadata().map_err(|e|e.to_string())?){return Err("HDRI runtime file changed during opening".into())}
 let mut h=crate::media::FileSha256::new();let mut b=vec![0u8;1024*1024];let mut n=0u64;
 loop{if cancel.load(Ordering::Acquire){return Err("Cancelled".into())} let read=f.read(&mut b).map_err(|e|e.to_string())?;if read==0{break} n+=read as u64;if n>before.len(){return Err("HDRI runtime file grew during verification".into())} h.update(&b[..read]);}
 if n!=before.len()||crate::particle_bake::hex(&h.finish())!=expected||!same(&before,&regular(path)?)||!same(&before,&f.metadata().map_err(|e|e.to_string())?){return Err("HDRI runtime contents differ from enrolled identity".into())} Ok(())
}
fn real_directory(path:&Path)->R<PathBuf>{
 let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;let real=path.canonicalize().map_err(|e|e.to_string())?;
 if !m.is_dir()||m.file_type().is_symlink()||real!=path{return Err("HDRI runtime directories must be canonical, not symlinked".into())} Ok(real)
}
fn active_version(model:&Path)->R<String>{
 let marker=model.join("active.json");if regular(&marker)?.len()>8192{return Err("HDRI active marker too large".into())}
 let v:serde_json::Value=serde_json::from_slice(&fs::read(marker).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
 if v["schemaId"]!="aetherflow.hdri-prompt-runtime-active"||v["componentId"]!="aetherflow-hdri-prompt-generation"||v["productionAccepted"]!=false{return Err("Unsupported HDRI active model marker".into())}
 let version=v["experimentId"].as_str().ok_or("HDRI active model version missing")?;
 if version==VERSION&&v["bundleManifestSha256"]!=ACTIVE_MANIFEST{return Err("HDRI active bundle differs from the qualified research version".into())} Ok(version.into())
}
fn verify_model(model:&Path,inventory:&Inventory,cancel:&AtomicBool)->R<()>{
 real_directory(model)?;
 for (name,digest) in &inventory.model_files{
  if !name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'.'||b==b'-'){return Err("Invalid HDRI model manifest entry".into())}
  check_file(&model.join(name),digest,None,cancel)?;
 } Ok(())
}
fn walk(root:&Path,dir:&Path,inventory:&BTreeMap<String,Entry>,seen:&mut BTreeSet<String>,cancel:&AtomicBool)->R<()>{
 if cancel.load(Ordering::Acquire){return Err("Cancelled".into())}
 for item in fs::read_dir(dir).map_err(|e|e.to_string())?{
  let item=item.map_err(|e|e.to_string())?;let path=item.path();
  let rel=path.strip_prefix(root).map_err(|_|"HDRI runtime path outside root")?.to_str().ok_or("Invalid HDRI runtime path")?.to_owned();
  let entry=inventory.get(&rel).ok_or("Unexpected file in HDRI executable runtime")?;
  if !seen.insert(rel){return Err("Duplicate HDRI runtime path".into())}
  match entry {
   Entry::File{size,sha256}=>check_file(&path,sha256,Some(*size),cancel)?,
   Entry::Directory{directory}=>{if !*directory{return Err("Invalid HDRI directory identity".into())}real_directory(&path)?;walk(root,&path,inventory,seen,cancel)?;},
   Entry::Link{link}=>{
    if !fs::symlink_metadata(&path).map_err(|e|e.to_string())?.file_type().is_symlink()||fs::read_link(&path).map_err(|e|e.to_string())?!=Path::new(link)||!path.canonicalize().map_err(|e|e.to_string())?.starts_with(root){return Err("HDRI runtime symlink differs from enrolled internal target".into())}
   }
  }
 } Ok(())
}
/// Check all enrolled executable/runtime bytes, both model copies and the active marker.
pub(super) fn verify_library(library:&Path,cancel:&AtomicBool)->R<PathBuf>{
 if !cfg!(target_os="macos"){return Err("Enrolled HDRI research runtime requires macOS MPS".into())}
 let library=real_directory(library)?;let model=library.join(MODEL_DIR);real_directory(&model)?;
 if active_version(&model)?!=VERSION{return Err("Active HDRI candidate has no enrolled application runtime".into())}
 let i=identity()?;let runtime=library.join(RUNTIME_DIR);real_directory(&runtime)?;
 verify_model(&model.join("versions").join(VERSION),&i,cancel)?;
 check_file(&runtime.join("package.json"),&i.runtime_package_sha256,None,cancel)?;
 let m=runtime.join("models/hdri");verify_model(&m,&i,cancel)?;
 check_file(&m.join("files.json"),&i.model_files_manifest_sha256,None,cancel)?;
 if !operation_available(&runtime,"hdri_generate"){return Err("HDRI research operation not accepted".into())}
 let worker=runtime.join("afs-generation");real_directory(&worker)?;
 let mut seen=BTreeSet::new();walk(&worker,&worker,&i.worker_tree,&mut seen,cancel)?;
 if seen.len()!=i.worker_tree.len(){return Err("HDRI executable runtime is incomplete".into())}
 if active_version(&model)?!=VERSION{return Err("HDRI active model changed during verification".into())} Ok(runtime)
}
fn discovered(library:&Path)->Status{
 let m=library.join(MODEL_DIR);
 let installed=m.join("versions").join(VERSION).join("model.pt").is_file()||m.join("versions").join(CANDIDATE).join("model.pt").is_file();
 if !installed{return Status::state(false,"HDRI research model missing · install the verified local model and runtime in the selected model library")}
 match active_version(&m){
  Ok(v) if v!=VERSION=>return Status::state(true,"HDRI candidate installed · no qualified application runtime for this active version"),
  Err(e)=>return Status::state(true,format!("HDRI model installed · {e}")),
  _=>{}
 }
 if !library.join(RUNTIME_DIR).join("package.json").is_file(){return Status::state(true,"HDRI model installed · matching MPS runtime missing; install the verified research package")}
 match verify_library(library,&AtomicBool::new(false)){
  Ok(path)=>Status::ready(path,"Verified installed HDRI research · 256×128 linear EXR · MPS, verified again on Generate"),
  Err(e)=>Status::state(true,format!("HDRI installed · verification refused: {e}")),
 }
}
// Advisory discovery cache only. The actual Generate path still calls
// verify_library and verifies every enrolled byte before launching anything.
// Refresh captures a bounded exact path/identity/permission witness on the
// existing background worker; if any path changes (including restored mtime
// writes detected by ctime), re-run the full existing cryptographic check.
#[derive(Clone)]
struct DiscoveryWitness(BTreeMap<PathBuf,(Metadata,Option<PathBuf>)>);
fn same_witness(a:&DiscoveryWitness,b:&DiscoveryWitness)->bool{
 a.0.len()==b.0.len()&&a.0.iter().all(|(p,(m,link))|b.0.get(p).is_some_and(|(n,other)|{
  let exact=same(m,n)&&link==other&&m.permissions().readonly()==n.permissions().readonly();
  #[cfg(unix)] {use std::os::unix::fs::MetadataExt;return exact&&m.mode()==n.mode()&&m.uid()==n.uid()&&m.gid()==n.gid();}
  #[cfg(not(unix))] exact
 }))
}
fn witness_path(out:&mut DiscoveryWitness,path:&Path,kind:u8)->R<()>{
 let before=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
 let link=match kind{
  0=>{ // file: prove current open/read permission without hashing payload
   if !before.is_file()||before.file_type().is_symlink(){return Err("HDRI runtime witness file changed".into())}
   let mut options=fs::OpenOptions::new();options.read(true);
   #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.custom_flags(libc::O_NOFOLLOW|libc::O_CLOEXEC);}
   let f=options.open(path).map_err(|e|e.to_string())?;
   if !same(&before,&f.metadata().map_err(|e|e.to_string())?){return Err("HDRI runtime file changed during witness".into())}None
  },
  1=>{real_directory(path)?;let _readable=fs::read_dir(path).map_err(|e|e.to_string())?;None},
  2=>{if !before.file_type().is_symlink(){return Err("HDRI runtime link changed".into())}Some(fs::read_link(path).map_err(|e|e.to_string())?)},
  _=>return Err("Invalid HDRI runtime witness path kind".into())
 };
 if !same(&before,&fs::symlink_metadata(path).map_err(|e|e.to_string())?){return Err("HDRI runtime path changed during witness".into())}
 out.0.insert(path.to_path_buf(),(before,link));Ok(())
}
fn discovery_witness(library:&Path)->R<DiscoveryWitness>{
 if !cfg!(target_os="macos"){return Err("HDRI metadata reuse requires native macOS file identity".into())}
 let library=real_directory(library)?;let model=library.join(MODEL_DIR);
 if active_version(&model)?!=VERSION{return Err("HDRI active model changed".into())}
 let runtime=library.join(RUNTIME_DIR);let worker=runtime.join("afs-generation");
 let version=model.join("versions").join(VERSION);let runtime_model=runtime.join("models/hdri");
 let i=identity()?;let mut out=DiscoveryWitness(BTreeMap::new());
 for path in [&library,&library.join("models"),&model,&model.join("versions"),&version,
    &library.join("runtime"),&runtime,&runtime.join("models"),&runtime_model,&worker]{witness_path(&mut out,path,1)?;}
 for path in [model.join("active.json"),runtime.join("package.json"),runtime_model.join("files.json")]{witness_path(&mut out,&path,0)?;}
 for name in i.model_files.keys(){witness_path(&mut out,&version.join(name),0)?;witness_path(&mut out,&runtime_model.join(name),0)?;}
 for (relative,entry) in &i.worker_tree{
    let path=worker.join(relative);
    match entry{
      Entry::File{..}=>witness_path(&mut out,&path,0)?,
      Entry::Directory{..}=>witness_path(&mut out,&path,1)?,
      Entry::Link{link}=>{witness_path(&mut out,&path,2)?;if out.0.get(&path).and_then(|(_,target)|target.as_deref())!=Some(Path::new(link)){return Err("HDRI runtime link differs from enrolled target".into())}}
    }
 }
 Ok(out)
}
fn refresh_discovery(library:&Path,prior:Option<(Status,DiscoveryWitness)>)->(Status,Option<DiscoveryWitness>){
 let before=discovery_witness(library).ok();
 if let (Some((status,witness)),Some(current))=(&prior,&before){
  if status.ready&&same_witness(witness,current){return (status.clone(),Some(current.clone()));}
 }
 let status=discovered(library);
 // Never retain a witness on failure or if the identity changed during the
 // full check. The advisory UI status keeps its existing refusal semantics.
 let after=if status.ready{discovery_witness(library).ok()}else{None};
 let stable=before.zip(after).filter(|(a,b)|same_witness(a,b)).map(|(_,b)|b);
 (status,stable)
}
fn selected()->Option<PathBuf>{
 let (worker,_)=location().ok()?;let root=worker.parent()?.parent()?.to_path_buf();operation_available(&root,"hdri_generate").then_some(root)
}
struct Cache{library:PathBuf,status:Status,done:Option<Instant>,serial:u64,witness:Option<DiscoveryWitness>}
static CACHE:OnceLock<Mutex<Option<Cache>>>=OnceLock::new();
fn cache()->&'static Mutex<Option<Cache>>{CACHE.get_or_init(||Mutex::new(None))}
/// UI poll; model/runtime verification occurs on background thread, not UI.
pub fn status()->Status{
 if let Some(root)=selected(){return Status::ready(root,"Explicit HDRI research package selected · worker/model verification on Generate")}
 let library=match crate::runtime_locations::library_root(){Ok(Some(p))=>p,_=>return Status::state(false,"Choose a local model library in Runtime Manager")};
 let mut c=match cache().lock(){Ok(c)=>c,Err(_)=>return Status::state(false,"HDRI discovery unavailable")};
 let stale=c.as_ref().is_none_or(|v|v.library!=library||v.done.is_some_and(|t|t.elapsed()>=Duration::from_secs(if v.status.ready{120}else{10})));
 if stale{
  let serial=c.as_ref().map_or(1,|v|v.serial.wrapping_add(1));let installed=library.join(MODEL_DIR).join("active.json").is_file();
  let prior=c.as_mut().filter(|v|v.library==library&&v.status.ready).and_then(|v|v.witness.take().map(|w|(v.status.clone(),w)));
  *c=Some(Cache{library:library.clone(),status:Status::state(installed,"Checking local HDRI research model and runtime…"),done:None,serial,witness:None});
  std::thread::spawn(move||{let (result,witness)=refresh_discovery(&library,prior);if let Ok(mut c)=cache().lock(){if let Some(v)=c.as_mut(){if v.serial==serial&&v.library==library{v.status=result;v.witness=witness;v.done=Some(Instant::now());}}}});
 } c.as_ref().unwrap().status.clone()
}
pub(super) fn resolve()->R<(PathBuf,Option<PathBuf>)>{
 if let Some(root)=selected(){return Ok((root,None))}
 let s=status();let root=s.package.ok_or(s.message)?;
 let library=crate::runtime_locations::library_root()?.ok_or("Local model library unavailable")?;
 if root!=library.join(RUNTIME_DIR){return Err("HDRI runtime selection changed; try again".into())} Ok((root,Some(library)))
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn enrolled_inventory_has_exact_worker_and_model(){
  let i=identity().unwrap();assert_eq!(i.model_files["model.pt"],"ec432dab1831f14d9a34becdcb1ed0806ad181ac54a5c26cb7e0087b8bd9bb76");
  assert!(matches!(&i.worker_tree["afs-generation"],Entry::File{sha256,..} if sha256=="23e4dbdf2e306d8f9c196b4241a8ac0f66ab6dbbb8b2ae4f2c841dabdac9e22a"));
 }
 #[test] fn missing_and_candidate_are_not_ready(){
  let d=std::env::temp_dir().join(format!("afs-hdri-discovery-{}",std::process::id()));let m=d.join(MODEL_DIR);fs::create_dir_all(m.join("versions").join(CANDIDATE)).unwrap();
  assert!(!discovered(&d).installed);fs::write(m.join("versions").join(CANDIDATE).join("model.pt"),b"candidate").unwrap();
  fs::write(m.join("active.json"),serde_json::json!({"schemaId":"aetherflow.hdri-prompt-runtime-active","componentId":"aetherflow-hdri-prompt-generation","experimentId":CANDIDATE,"productionAccepted":false}).to_string()).unwrap();
  let s=discovered(&d);assert!(s.installed&&!s.ready&&s.message.contains("candidate"));fs::remove_dir_all(d).unwrap();
 }
 #[cfg(unix)]
 #[test] fn advisory_witness_refuses_same_size_restored_mtime_changed_permissions_and_directory(){
  use std::os::unix::fs::PermissionsExt;
  let d=std::env::temp_dir().join(format!("afs-hdri-witness-{}",std::process::id()));fs::create_dir_all(&d).unwrap();let d=d.canonicalize().unwrap();
  let p=d.join("file");fs::write(&p,b"data").unwrap();
  let capture=||{let mut v=DiscoveryWitness(BTreeMap::new());witness_path(&mut v,&d,1).unwrap();witness_path(&mut v,&p,0).unwrap();v};
  let a=capture();assert!(same_witness(&a,&capture()));
  let modified=fs::metadata(&p).unwrap().modified().unwrap();std::thread::sleep(Duration::from_millis(2));
  fs::write(&p,b"date").unwrap();fs::File::open(&p).unwrap().set_times(fs::FileTimes::new().set_modified(modified)).unwrap();
  assert!(!same_witness(&a,&capture()),"restored mtime and equal size cannot reuse discovery witness");
  let b=capture();let mut permissions=fs::metadata(&p).unwrap().permissions();permissions.set_mode(0o400);fs::set_permissions(&p,permissions).unwrap();
  assert!(!same_witness(&b,&capture()),"permission change requires full validation");
  let c=capture();std::os::unix::fs::symlink(&p,d.join("extra")).unwrap();
  assert!(!same_witness(&c,&capture()),"directory identity catches unlisted added paths");
  fs::remove_dir_all(d).unwrap();
 }
 #[test] fn modified_file_never_matches_identity(){
  let d=std::env::temp_dir().join(format!("afs-hdri-check-{}",std::process::id()));fs::create_dir_all(&d).unwrap();let p=d.join("file");fs::write(&p,b"data").unwrap();
  let h=crate::particle_bake::hex(&crate::particle_bake::sha256(b"data"));assert!(check_file(&p,&h,Some(4),&AtomicBool::new(false)).is_ok());
  fs::write(&p,b"date").unwrap();assert!(check_file(&p,&h,Some(4),&AtomicBool::new(false)).is_err());assert!(check_file(&p,&h,Some(4),&AtomicBool::new(true)).is_err());fs::remove_dir_all(d).unwrap();
 }
}
