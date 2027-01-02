//! Explicit session-owned generated-image inbox. No remote path arguments.
//! Producer writes UUID.ext into the private inbox, then publishes an immutable
//! manifest. Host reads only exact named files using a pinned directory handle.
use crate::{error,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::{collections::{BTreeSet,BTreeMap},fs::{self,File},io::{Read,Write},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}}};
use super::host_import::{self,Enrollment,PublishedSnapshot};
const MAX_BYTES:u64=64*1024*1024;const MAX_ONE:u64=16*1024*1024;const MAX_IMAGES:usize=16;
const MARKER:&str=".aetherflow-generated-inbox-v1";
const MARKER_BYTES:&[u8]=b"aetherflow-generated-inbox-v1\n";
fn deny(s:&str)->crate::Error{error("PERMISSION_DENIED","generatedImages",s)}
fn io(e:impl std::fmt::Display)->crate::Error{error("ASSET_IO","generatedImages",&e.to_string())}
fn cancelled()->crate::Error{error("CANCELLED","generatedImages","Import revoked or cancelled")}
fn check_id(id:&str)->Result<()>{if uuid::Uuid::parse_str(id).ok().is_none_or(|x|x.to_string()!=id){Err(deny("Use a canonical opaque generated UUID"))}else{Ok(())}}
fn check_name(name:&str,extension:&str)->Result<()>{
    if name.is_empty()||name.len()>160||name.contains(['/', '\\'])||name.chars().any(char::is_control)||Path::new(name).file_name().and_then(|n|n.to_str())!=Some(name)||Path::new(name).extension().and_then(|n|n.to_str()).map(str::to_ascii_lowercase).as_deref()!=Some(extension)||!matches!(extension,"png"|"jpg"|"jpeg"|"exr"){return Err(deny("Use a simple PNG/JPEG/EXR display filename matching the generated format"));}
    Ok(())
}
#[derive(Clone)]
struct Inbox{path:PathBuf,fd:Arc<File>}
impl Inbox{
    #[cfg(unix)]
    fn open(path:&Path)->Result<Self>{
        use std::os::unix::fs::{OpenOptionsExt,MetadataExt,PermissionsExt};
        let m=fs::symlink_metadata(path).map_err(io)?;
        if !m.is_dir()||m.permissions().mode()&0o077!=0||path.canonicalize().ok().as_deref()!=Some(path)||path.file_name().and_then(|v|v.to_str())!=Some("GeneratedAssets"){return Err(deny("Expected the private host-owned canonical GeneratedAssets inbox"));}
        let fd=fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC).open(path).map_err(io)?;
        let fm=fd.metadata().map_err(io)?;
        if m.dev()!=fm.dev()||m.ino()!=fm.ino(){return Err(deny("Inbox identity changed"));}
        Ok(Self{path:path.into(),fd:Arc::new(fd)})
    }
    #[cfg(not(unix))]
    fn open(_path:&Path)->Result<Self>{Err(deny("Private generated inbox is not qualified on this platform"))}
    #[cfg(unix)]
    fn check(&self)->Result<()>{
        use std::os::unix::fs::{MetadataExt,PermissionsExt};
        let m=fs::symlink_metadata(&self.path).map_err(io)?;let f=self.fd.metadata().map_err(io)?;
        if !m.is_dir()||m.permissions().mode()&0o077!=0||self.path.canonicalize().ok().as_deref()!=Some(self.path.as_path())||m.dev()!=f.dev()||m.ino()!=f.ino(){return Err(deny("Authorized inbox was moved or replaced"));}
        Ok(())
    }
    #[cfg(not(unix))]
    fn check(&self)->Result<()>{Err(deny("Private inbox unavailable"))}
    #[cfg(unix)]
    fn read(&self,name:&str,limit:u64)->Result<Vec<u8>>{
        use std::os::fd::{AsRawFd,FromRawFd};
        use std::os::unix::fs::MetadataExt;
        self.check()?;
        let name=std::ffi::CString::new(name).map_err(io)?;
        let raw=unsafe{libc::openat(self.fd.as_raw_fd(),name.as_ptr(),libc::O_RDONLY|libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_CLOEXEC)};
        if raw<0{return Err(deny("Expected a regular no-follow published file in the authorized inbox"));}
        let mut file=unsafe{File::from_raw_fd(raw)};
        let before=file.metadata().map_err(io)?;
        if !before.is_file()||before.len()==0||before.len()>limit||before.nlink()!=1||before.uid()!=self.fd.metadata().map_err(io)?.uid(){return Err(deny("Published file exceeds size, is not regular/private-owner, or is hard-linked"));}
        let mut bytes=Vec::with_capacity(before.len() as usize);(&mut file).take(limit+1).read_to_end(&mut bytes).map_err(io)?;
        let after=file.metadata().map_err(io)?;
        if before.len()!=bytes.len() as u64||after.len()!=before.len()||after.nlink()!=1||after.uid()!=before.uid()||before.modified().map_err(io)?!=after.modified().map_err(io)?{return Err(deny("Published file changed during read"));}
        self.check()?;Ok(bytes)
    }
    #[cfg(not(unix))]
    fn read(&self,_name:&str,_limit:u64)->Result<Vec<u8>>{Err(deny("Private inbox unavailable"))}
    #[cfg(unix)]
    fn create_exclusive(&self,name:&str,bytes:&[u8])->Result<()>{
        use std::os::fd::{AsRawFd,FromRawFd};
        self.check()?;
        let temp=format!(".publish-{}",uuid::Uuid::new_v4());
        let temp=std::ffi::CString::new(temp).map_err(io)?;let name=std::ffi::CString::new(name).map_err(io)?;
        let fd=self.fd.as_raw_fd();
        let raw=unsafe{libc::openat(fd,temp.as_ptr(),libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC,0o600)};
        if raw<0{return Err(io(std::io::Error::last_os_error()));}
        let mut f=unsafe{File::from_raw_fd(raw)};
        let written=f.write_all(bytes).and_then(|_|f.sync_all());drop(f);
        let result=written.map_err(io).and_then(|_|self.check()).and_then(|_|{
            if unsafe{libc::linkat(fd,temp.as_ptr(),fd,name.as_ptr(),0)}==0{Ok(())}else{Err(deny("Published identity already exists or cannot be enrolled"))}
        });
        unsafe{libc::unlinkat(fd,temp.as_ptr(),0);}
        result
    }
    #[cfg(not(unix))]
    fn create_exclusive(&self,_name:&str,_bytes:&[u8])->Result<()>{Err(deny("Private inbox unavailable"))}
    fn active(&self)->Result<()>{if self.read(MARKER,128)?!=MARKER_BYTES{return Err(deny("Generated inbox authorization revoked"));}Ok(())}
    #[cfg(unix)]
    fn revoke(&self){use std::os::fd::AsRawFd;let marker=std::ffi::CString::new(MARKER).unwrap();unsafe{libc::unlinkat(self.fd.as_raw_fd(),marker.as_ptr(),0);}}
    #[cfg(not(unix))]
    fn revoke(&self){}
}
#[derive(Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Manifest{version:u32,id:String,name:String,extension:String,sha256:String,bytes:u64}
impl Manifest{
    fn from_bytes(id:&str,bytes:&[u8])->Result<Self>{
        let m:Self=serde_json::from_slice(bytes).map_err(io)?;
        if m.version!=1||m.id!=id||m.bytes==0||m.bytes>MAX_ONE||m.sha256.len()!=64||!m.sha256.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()){return Err(deny("Invalid opaque generated manifest"));}
        check_id(&m.id)?;check_name(&m.name,&m.extension)?;Ok(m)
    }
    fn filename(&self)->String{format!("{}.{}",self.id,self.extension)}
}
/// Trusted local generator publisher. The caller obtains the inbox from a
/// live authorized endpoint; only UUID.ext inside that inbox is read.
pub fn publish(path:&Path,id:&str,name:&str,extension:&str)->Result<Value>{
    check_id(id)?;check_name(name,extension)?;
    let inbox=Inbox::open(path)?;inbox.active()?;
    let bytes=inbox.read(&format!("{id}.{extension}"),MAX_ONE)?;
    host_import::validate_image_bytes(extension,&bytes)?;
    let manifest=Manifest{version:1,id:id.into(),name:name.into(),extension:extension.into(),sha256:crate::creative_knowledge::content_sha256(&bytes),bytes:bytes.len() as u64};
    inbox.active()?;
    let encoded=serde_json::to_vec(&manifest).map_err(io)?;
    let filename=format!("{id}.json");
    if let Err(e)=inbox.create_exclusive(&filename,&encoded){
        // Retry of the very same immutable publication is allowed, overwrite is not.
        if inbox.read(&filename,4096).ok().as_deref()!=Some(encoded.as_slice()){return Err(e);}
    }
    Ok(json!({"id":manifest.id,"name":manifest.name,"sha256":manifest.sha256,"bytes":manifest.bytes}))
}
/// Capability for a host-owned job, not a caller-selected filesystem path.
pub(in crate::capabilities) struct HdriPublisher{inbox:Inbox}
impl HdriPublisher{
 pub(in crate::capabilities) fn publish_exr(&self,id:&str,bytes:&[u8])->Result<String>{
  check_id(id)?;self.inbox.active()?;
  host_import::validate_image_bytes("exr",bytes)?;
  let dimensions=image::ImageReader::with_format(std::io::Cursor::new(bytes),image::ImageFormat::OpenExr).into_dimensions().map_err(io)?;
  if dimensions!=(256,128){return Err(deny("Native HDRI research result must be 256×128"));}
  self.inbox.create_exclusive(&format!("{id}.exr"),bytes)?;
  let m=Manifest{version:1,id:id.into(),name:format!("HDRI-{id}.exr"),extension:"exr".into(),sha256:crate::creative_knowledge::content_sha256(bytes),bytes:bytes.len() as u64};
  self.inbox.active()?;
  self.inbox.create_exclusive(&format!("{id}.json"),&serde_json::to_vec(&m).map_err(io)?)?;
  Ok(m.sha256)
 }
}
pub(super) struct Scope{inbox:Inbox,snapshots:PathBuf,destination:PathBuf,used:BTreeSet<String>,bytes:u64,published:BTreeMap<String,Manifest>,published_bytes:u64}
impl Drop for Scope{fn drop(&mut self){self.inbox.revoke();let _=fs::remove_dir(&self.snapshots);}}
fn private_dir(path:&Path)->Result<()>{
    if path.exists()||path.parent().and_then(|p|p.canonicalize().ok()).as_deref()!=path.parent(){return Err(deny("Use a new private canonical session directory"));}
    fs::create_dir(path).map_err(io)?;
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(path,fs::Permissions::from_mode(0o700)).map_err(io)?;}
    Ok(())
}
impl Scope{
    pub(super) fn new(root:&Path,directory:&Path)->Result<Self>{
        if !directory.is_dir()||directory.canonicalize().ok().as_deref()!=Some(directory){return Err(deny("Expected the host's canonical native project Media directory"));}
        let path=root.join("GeneratedAssets");let snapshots=root.join("GeneratedImageSnapshots");
        private_dir(&path)?;let inbox=Inbox::open(&path)?;
        private_dir(&snapshots)?;
        inbox.create_exclusive(MARKER,MARKER_BYTES)?;
        Ok(Self{inbox,snapshots,destination:directory.into(),used:BTreeSet::new(),bytes:0,published:BTreeMap::new(),published_bytes:0})
    }
    pub(super) fn hdri_publisher(&self)->Result<HdriPublisher>{
        self.inbox.active()?;
        if self.published.len()>=MAX_IMAGES||self.published_bytes+16*1024*1024>MAX_BYTES{return Err(deny("Generated publication quota insufficient for HDRI job"));}
        Ok(HdriPublisher{inbox:self.inbox.clone()})
    }
    pub(super) fn descriptor(&self)->Value{json!({"directory":self.inbox.path,"filePattern":"<uuid>.png, <uuid>.jpg or <uuid>.exr","publisher":"afs-mcp --publish-generated-image <live-endpoint> <uuid> <displayFilename> <png|jpg|jpeg|exr>","remainingImages":MAX_IMAGES-self.used.len(),"remainingBytes":MAX_BYTES-self.bytes,"remainingPublications":MAX_IMAGES-self.published.len(),"remainingPublicationBytes":MAX_BYTES-self.published_bytes,"published":self.published.values().map(|m|json!({"id":m.id,"name":m.name,"sha256":m.sha256,"bytes":m.bytes,"imported":self.used.contains(&m.id)})).collect::<Vec<_>>(),"maxFileBytes":MAX_ONE,"maxImagesPerImport":4})}
    pub(super) fn register(&mut self,id:&str,expected_sha256:&str)->Result<Value>{
        self.inbox.active()?;check_id(id)?;
        let m=Manifest::from_bytes(id,&self.inbox.read(&format!("{id}.json"),4096)?)?;
        if m.sha256!=expected_sha256{return Err(deny("Publication witness does not match native publisher"));}
        if let Some(previous)=self.published.get(id){
            if previous!=&m{return Err(deny("Registered publication identity is immutable"));}
        }else{
            if self.published.len()>=MAX_IMAGES||self.published_bytes+m.bytes>MAX_BYTES{return Err(deny("Generated publication quota exceeded"));}
            self.published_bytes+=m.bytes;self.published.insert(id.into(),m.clone());
        }
        Ok(json!({"id":m.id,"name":m.name,"sha256":m.sha256,"bytes":m.bytes,"registered":true}))
    }
    pub(super) fn job(&self,ids:&[String],assumption_active:bool)->Result<Job>{
        self.inbox.active()?;
        if ids.is_empty()||ids.len()>4||self.used.len()+ids.len()>MAX_IMAGES||ids.iter().collect::<BTreeSet<_>>().len()!=ids.len(){return Err(deny("Generated-image import quota or unique batch limit exceeded"));}
        for id in ids{check_id(id)?;if self.used.contains(id){return Err(deny("Generated image ID already imported"));}}
        let manifests=ids.iter().map(|id|self.published.get(id).cloned().ok_or_else(||deny("Generated ID not registered by the authorized local publisher"))).collect::<Result<Vec<_>>>()?;
        Ok(Job{inbox:self.inbox.clone(),snapshot_root:self.snapshots.join(format!("batch-{}",uuid::Uuid::new_v4())),destination:self.destination.clone(),remaining_bytes:MAX_BYTES-self.bytes,ids:ids.to_vec(),manifests,assumption_active})
    }
    pub(super) fn accept(&mut self,batch:&Batch)->Result<()>{
        self.inbox.active()?;
        if self.used.len()+batch.ids.len()>MAX_IMAGES||self.bytes+batch.bytes>MAX_BYTES||batch.ids.iter().any(|id|self.used.contains(id)){return Err(deny("Generated import quota or identity changed"));}
        Ok(())
    }
    pub(super) fn committed(&mut self,batch:&Batch){self.bytes+=batch.bytes;self.used.extend(batch.ids.iter().cloned());}
}
pub(in crate::capabilities) struct Job{inbox:Inbox,snapshot_root:PathBuf,destination:PathBuf,remaining_bytes:u64,ids:Vec<String>,manifests:Vec<Manifest>,assumption_active:bool}
pub(in crate::capabilities) struct Batch{pub(super) enrollment:Enrollment,pub(super) ids:Vec<String>,bytes:u64}
impl Job{
    pub(in crate::capabilities) fn prepare(self,request_cancel:&AtomicBool,connection_cancel:&AtomicBool)->Result<Batch>{
        let mut total=0;let mut snapshots=Vec::new();
        for (id,registered) in self.ids.iter().zip(&self.manifests){
            if request_cancel.load(Ordering::Acquire)||connection_cancel.load(Ordering::Acquire){return Err(cancelled());}
            self.inbox.active()?;
            let m=Manifest::from_bytes(id,&self.inbox.read(&format!("{id}.json"),4096)?)?;
            if &m!=registered{return Err(deny("Published manifest changed after native registration"));}
            total+=m.bytes;if total>self.remaining_bytes{return Err(deny("Generated inbox byte quota exceeded"));}
            let bytes=self.inbox.read(&m.filename(),MAX_ONE)?;
            if bytes.len() as u64!=m.bytes||crate::creative_knowledge::content_sha256(&bytes)!=m.sha256{return Err(deny("Published generated image content changed"));}
            host_import::validate_image_bytes(&m.extension,&bytes)?;
            snapshots.push(PublishedSnapshot{id:id.clone(),name:m.name,bytes});
        }
        if request_cancel.load(Ordering::Acquire)||connection_cancel.load(Ordering::Acquire){return Err(cancelled());}
        let enrollment=Enrollment::new_published_batch(snapshots,&self.snapshot_root,&self.destination,self.assumption_active,request_cancel,connection_cancel)?;
        Ok(Batch{enrollment,ids:self.ids,bytes:total})
    }
}
