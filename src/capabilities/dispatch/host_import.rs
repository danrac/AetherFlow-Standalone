//! Explicit owner-selected image import enrollment. Tool requests contain only
//! opaque enrollment IDs; file paths and writable destinations never come from
//! tool arguments. Byte snapshots are private to one granted connection.
use crate::{error, Result, session::{Session,Command}};
use serde_json::{json,Value};
use std::{collections::BTreeSet,fs::{self,OpenOptions},io::{Read,Write,Cursor},path::{Path,PathBuf},sync::atomic::{AtomicBool,Ordering}};
const MAX_FILE:u64=16*1024*1024;
const MAX_TOTAL:u64=64*1024*1024;
const MAX_FILES:usize=16;
fn denied(message:&str)->crate::Error{error("PERMISSION_DENIED","authorizedImports",message)}
fn io_error(e:impl std::fmt::Display)->crate::Error{error("ASSET_IO","authorizedImports",&e.to_string())}
struct Entry{ id:String,name:String,path:PathBuf,hash:String,bytes:u64,used:bool,prepared:Option<crate::media::PreparedImport> }
pub(super) struct Enrollment{entries:Vec<Entry>,directory:PathBuf,snapshot_root:PathBuf}
impl Drop for Enrollment{
    fn drop(&mut self){ // Only our private snapshot subtree, never imported native Media or external originals.
        for e in &self.entries{let _=fs::remove_file(&e.path);if let Some(parent)=e.path.parent(){let _=fs::remove_dir(parent);}}
        let _=fs::remove_dir(&self.snapshot_root);
    }
}
fn exact_image_bytes(path:&Path)->Result<Vec<u8>>{
    let before=fs::symlink_metadata(path).map_err(io_error)?;
    if !before.is_file()||before.len()==0||before.len()>MAX_FILE||path.canonicalize().ok().as_deref()!=Some(path){
        return Err(denied("Canonical regular PNG/JPEG/EXR files only; up to 16 MiB each"));
    }
    #[cfg(unix)] let file={
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(path).map_err(io_error)?
    };
    #[cfg(not(unix))] let file=fs::File::open(path).map_err(io_error)?;
    let opened=file.metadata().map_err(io_error)?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if before.dev()!=opened.dev()||before.ino()!=opened.ino(){return Err(denied("File identity changed during enrollment"));}
    }
    if !opened.is_file()||opened.len()!=before.len(){return Err(denied("File identity changed during enrollment"));}
    let mut bytes=Vec::with_capacity(opened.len() as usize);
    file.take(MAX_FILE+1).read_to_end(&mut bytes).map_err(io_error)?;
    let after=fs::symlink_metadata(path).map_err(io_error)?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if before.dev()!=after.dev()||before.ino()!=after.ino(){return Err(denied("File identity changed while reading"));}
    }
    if bytes.len() as u64!=opened.len()||after.len()!=opened.len()||after.modified().map_err(io_error)?!=opened.modified().map_err(io_error)?{return Err(denied("File content changed while reading"));}
    validate_image_bytes(path.extension().and_then(|s|s.to_str()).unwrap_or(""),&bytes)?;
    Ok(bytes)
}
pub(super) fn validate_image_bytes(extension:&str,bytes:&[u8])->Result<()> {
    if bytes.is_empty()||bytes.len() as u64>MAX_FILE{return Err(denied("Image exceeds bounded input size"));}
    let format=match extension.to_ascii_lowercase().as_str(){
        "png"=>image::ImageFormat::Png,"jpg"|"jpeg"=>image::ImageFormat::Jpeg,
        "exr"=>image::ImageFormat::OpenExr,
        _=>return Err(denied("Only PNG/JPEG/EXR still images are supported by authorized import"))
    };
    let guessed=image::guess_format(&bytes).map_err(io_error)?;
    if guessed!=format{return Err(denied("Image data and extension must agree"));}
    let (w,h)=image::ImageReader::with_format(Cursor::new(&bytes),format).into_dimensions().map_err(io_error)?;
    if w==0||h==0||w>4096||h>4096{return Err(denied("Authorized images must be at most 4096×4096"));}
    if format==image::ImageFormat::OpenExr{
        // Admit only full-size native HDRI decode (the current environment CPU path thumbnails larger images).
        if w>1920||h>1080{return Err(denied("Scene-linear EXR import bounded to 1920×1080"));}
        let mut reader=image::ImageReader::with_format(Cursor::new(bytes),format);
        let mut limits=image::Limits::default();limits.max_image_width=Some(1920);limits.max_image_height=Some(1080);limits.max_alloc=Some(128*1024*1024);reader.limits(limits);
        let decoded=reader.decode().map_err(io_error)?;
        if !matches!(decoded.color(),image::ColorType::Rgb32F|image::ColorType::Rgba32F)||decoded.to_rgba32f().pixels().any(|p|p.0.iter().any(|v|!v.is_finite())){return Err(denied("EXR must decode as finite scene-linear RGB/RGBA float pixels"));}
    }
    Ok(())
}
pub(super) struct PublishedSnapshot {pub id:String,pub name:String,pub bytes:Vec<u8>}
impl Enrollment{
    pub(super) fn new(paths:&[PathBuf], snapshot_root:&Path, directory:&Path, assumption_active:bool)->Result<Self>{
        if paths.is_empty()||paths.len()>MAX_FILES||paths.iter().collect::<BTreeSet<_>>().len()!=paths.len(){return Err(denied("Authorize 1–16 distinct files"));}
        if snapshot_root.exists()||snapshot_root.parent().and_then(|p|p.canonicalize().ok()).as_deref()!=snapshot_root.parent(){return Err(denied("Use a new private snapshot directory"));}
        if !directory.is_dir()||directory.canonicalize().ok().as_deref()!=Some(directory){return Err(denied("Use the canonical native project Media directory"));}
        fs::create_dir(snapshot_root).map_err(io_error)?;
        #[cfg(unix)]{
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(snapshot_root,fs::Permissions::from_mode(0o700)).map_err(io_error)?;
        }
        let mut result=Self{entries:Vec::new(),directory:directory.into(),snapshot_root:snapshot_root.into()};
        let mut total=0;
        for path in paths{
            let bytes=exact_image_bytes(path)?;
            total+=bytes.len() as u64;
            if total>MAX_TOTAL{return Err(denied("Authorized image snapshots exceed 64 MiB"));}
            let name=path.file_name().and_then(|n|n.to_str()).ok_or_else(||denied("A regular Unicode image filename is required"))?.to_owned();
            let id=format!("import-{}",uuid::Uuid::new_v4());
            let folder=snapshot_root.join(&id);
            fs::create_dir(&folder).map_err(io_error)?;
            let target=folder.join(&name);
            result.entries.push(Entry{id,name,path:target.clone(),hash:crate::creative_knowledge::content_sha256(&bytes),bytes:bytes.len() as u64,used:false,prepared:None});
            let mut options=OpenOptions::new();options.write(true).create_new(true);
            #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
            let mut f=options.open(&target).map_err(io_error)?;
            f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(io_error)?;
            drop(f);
            // Prepare the native managed copy during explicit enrollment, not during the live owner queue.
            result.entries.last_mut().unwrap().prepared=Some(crate::media::PreparedImport::prepare_with_input_color(&target,directory,assumption_active)?);
        }
        Ok(result)
    }
    /// Trusted spool snapshots already read through pinned no-follow directory
    /// handles. The mutable client has supplied only opaque manifest IDs.
    pub(super) fn new_published_batch(snapshots:Vec<PublishedSnapshot>,snapshot_root:&Path,directory:&Path,assumption_active:bool,request_cancel:&AtomicBool,connection_cancel:&AtomicBool)->Result<Self>{
        if snapshots.is_empty()||snapshots.len()>4||snapshots.iter().map(|s|&s.id).collect::<BTreeSet<_>>().len()!=snapshots.len(){return Err(denied("Request 1–4 unique published image IDs"));}
        if snapshot_root.exists()||snapshot_root.parent().and_then(|p|p.canonicalize().ok()).as_deref()!=snapshot_root.parent(){return Err(denied("Use a new private snapshot directory"));}
        if !directory.is_dir()||directory.canonicalize().ok().as_deref()!=Some(directory){return Err(denied("Use the canonical native project Media directory"));}
        fs::create_dir(snapshot_root).map_err(io_error)?;
        #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(snapshot_root,fs::Permissions::from_mode(0o700)).map_err(io_error)?;}
        let mut result=Self{entries:Vec::new(),directory:directory.into(),snapshot_root:snapshot_root.into()};
        let mut total=0;
        for PublishedSnapshot{id,name,bytes} in snapshots{
            if request_cancel.load(Ordering::Acquire)||connection_cancel.load(Ordering::Acquire){return Err(error("CANCELLED","generatedImages","Connection revoked"));}
            if uuid::Uuid::parse_str(&id).ok().is_none_or(|v|v.to_string()!=id)||Path::new(&name).file_name().and_then(|n|n.to_str())!=Some(name.as_str())||name.len()>160||name.chars().any(char::is_control){return Err(denied("Invalid published identity or name"));}
            validate_image_bytes(Path::new(&name).extension().and_then(|s|s.to_str()).unwrap_or(""),&bytes)?;
            total+=bytes.len() as u64;if total>MAX_TOTAL{return Err(denied("Published snapshots exceed 64 MiB"));}
            let folder=snapshot_root.join(&id);fs::create_dir(&folder).map_err(io_error)?;
            let target=folder.join(&name);
            result.entries.push(Entry{id,name,path:target.clone(),hash:crate::creative_knowledge::content_sha256(&bytes),bytes:bytes.len() as u64,used:false,prepared:None});
            let mut options=OpenOptions::new();options.write(true).create_new(true);
            #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
            let mut f=options.open(&target).map_err(io_error)?;f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(io_error)?;drop(f);
            result.entries.last_mut().unwrap().prepared=Some(crate::media::PreparedImport::prepare_with_input_color(&target,directory,assumption_active)?);
        }
        Ok(result)
    }
    pub(super) fn descriptors(&self)->Value{
        json!(self.entries.iter().map(|e|json!({"id":e.id,"name":e.name,"sha256":e.hash,"bytes":e.bytes,"imported":e.used})).collect::<Vec<_>>())
    }
    pub(super) fn import(&mut self,session:&mut Session,revision:u64,ids:&[String],request_cancel:&AtomicBool,connection_cancel:&AtomicBool,check_preservation:&dyn Fn(&crate::document::Document)->Result<()>)->Result<(u64,Vec<String>,Value)>{
        if ids.is_empty()||ids.len()>4||ids.iter().collect::<BTreeSet<_>>().len()!=ids.len(){return Err(denied("Request 1–4 unique authorized import IDs"));}
        if self.directory.canonicalize().ok().as_deref()!=Some(self.directory.as_path()){return Err(denied("Authorized destination changed"));}
        let selected=ids.iter().map(|id|self.entries.iter().position(|e|e.id==*id&&!e.used).ok_or_else(||denied("No unused enrollment for requested ID"))).collect::<Result<Vec<_>>>()?;
        let mut next=session.snapshot().document;
        let mut assets=Vec::new();let mut records=Vec::new();
        for index in &selected{
            if request_cancel.load(Ordering::Acquire)||connection_cancel.load(Ordering::Acquire){return Err(error("CANCELLED","authorizedImports","Connection revoked"));}
            let e=&self.entries[*index];
            let bytes=exact_image_bytes(&e.path)?;
            if crate::creative_knowledge::content_sha256(&bytes)!=e.hash{return Err(denied("Authorized snapshot content changed"));}
            let import=e.prepared.as_ref().ok_or_else(||denied("Authorized native image preparation missing"))?;
            let (doc,asset,asset_ids)=import.install(&next)?;
            let item=doc.assets.iter().find(|a|a.id==asset).ok_or_else(||denied("Native imported item missing"))?;
            let imported=exact_image_bytes(Path::new(item.path.as_deref().ok_or_else(||denied("Native imported path missing"))?))?;
            if crate::creative_knowledge::content_sha256(&imported)!=e.hash{return Err(denied("Native imported content does not match authorization"));}
            records.push(json!({"id":e.id,"assetId":asset,"name":item.name,"sha256":e.hash}));
            assets.extend(asset_ids);next=doc;
        }
        if request_cancel.load(Ordering::Acquire)||connection_cancel.load(Ordering::Acquire){return Err(error("CANCELLED","authorizedImports","Connection revoked"));}
        if &next==session.document(){return Err(denied("Import did not create native items"));}
        check_preservation(&next)?;
        let rev=session.apply_named(revision,&[Command::ReplaceDocument{document:next}],"Import authorized images")?;
        for index in selected{let entry=&mut self.entries[index];entry.prepared.take().unwrap().commit();entry.used=true;}
        Ok((rev,assets,json!(records)))
    }
}
