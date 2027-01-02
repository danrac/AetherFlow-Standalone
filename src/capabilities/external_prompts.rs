//! One bounded, transient artist-prompt mailbox for an explicitly selected
//! live external assistant connection. No network/model invocation, document
//! mutation, authorization, logging or persistence. Client must actively poll.
use crate::{error,Result,session::Session};
use serde::{Serialize,Deserialize};
use serde_json::{json,Value};
use std::time::{Duration,Instant};
const POLL_LEASE:Duration=Duration::from_secs(30);
const PENDING_LIMIT:Duration=Duration::from_secs(60);
const ACCEPTED_LIMIT:Duration=Duration::from_secs(600);
const TEXT_BYTES:usize=8192;
pub const RESUME_HISTORY_BYTES:usize=16384;
pub const RESUME_HISTORY_MESSAGES:usize=12;
pub const MAX_ATTACHMENTS:usize=4;
pub const MAX_ATTACHMENT_BYTES:usize=4*1024*1024;
pub const MAX_ATTACHMENT_TOTAL_BYTES:usize=8*1024*1024;
pub const MAX_ATTACHMENT_DIMENSION:u32=2048;
/// Local, immutable byte snapshot of an explicitly selected still. No source
/// path or filename crosses the connection. Only constructors can create it.
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct ImageAttachment{
 mime_type:&'static str,data_base64:String,width:u32,height:u32,
 #[serde(skip)] byte_len:usize,
}
impl std::fmt::Debug for ImageAttachment {
 fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
  f.debug_struct("ImageAttachment").field("mime_type",&self.mime_type).field("width",&self.width).field("height",&self.height).field("byte_len",&self.byte_len).finish()
 }
}
impl ImageAttachment {
 pub fn byte_len(&self)->usize{self.byte_len}
 pub fn dimensions(&self)->[u32;2]{[self.width,self.height]}
 pub fn from_path(path:&std::path::Path)->Result<(Self,image::RgbaImage)>{
  use std::io::Read;
  let meta=std::fs::symlink_metadata(path).map_err(|_|fail("INVALID_ARGUMENTS","Cannot open this image."))?;
  if !path.is_absolute()||!meta.is_file()||meta.len()>MAX_ATTACHMENT_BYTES as u64{return Err(fail("LIMIT_EXCEEDED","Choose a local PNG or JPEG image no larger than 4 MB."));}
  let mut bytes=Vec::with_capacity(meta.len() as usize);
  let file=std::fs::File::open(path).map_err(|_|fail("INVALID_ARGUMENTS","Cannot open this image."))?;
  let opened=file.metadata().map_err(|_|fail("INVALID_ARGUMENTS","Cannot inspect this image."))?;
  #[cfg(unix)]{
   use std::os::unix::fs::MetadataExt;
   if meta.dev()!=opened.dev()||meta.ino()!=opened.ino(){return Err(fail("INVALID_ARGUMENTS","Image changed while opening. Drop it again."));}
  }
  if !opened.is_file()||opened.len()!=meta.len(){return Err(fail("INVALID_ARGUMENTS","Image changed while opening. Drop it again."));}
  file.take(MAX_ATTACHMENT_BYTES as u64+1).read_to_end(&mut bytes).map_err(|_|fail("INVALID_ARGUMENTS","Cannot read this image."))?;
  if bytes.len() as u64!=opened.len(){return Err(fail("INVALID_ARGUMENTS","Image changed while reading. Drop it again."));}
  Self::from_bytes(&bytes)
 }
 pub fn from_bytes(bytes:&[u8])->Result<(Self,image::RgbaImage)>{
  if bytes.is_empty()||bytes.len()>MAX_ATTACHMENT_BYTES{return Err(fail("LIMIT_EXCEEDED","Choose a PNG or JPEG image no larger than 4 MB."));}
  use image::{ImageDecoder,ImageEncoder};
  let format=image::guess_format(bytes).map_err(|_|fail("INVALID_ARGUMENTS","Choose a PNG or JPEG image."))?;
  let mut limits=image::Limits::default();limits.max_image_width=Some(MAX_ATTACHMENT_DIMENSION);limits.max_image_height=Some(MAX_ATTACHMENT_DIMENSION);limits.max_alloc=Some(48*1024*1024);
  fn decode(mut decoder:impl image::ImageDecoder)->Result<(image::DynamicImage,Option<Vec<u8>>)>{
   let bad=|_:image::ImageError|fail("INVALID_ARGUMENTS","This image could not be decoded or exceeds 2048 pixels per side.");
   let orientation=decoder.orientation().map_err(bad)?;
   let icc=decoder.icc_profile().map_err(bad)?;
   if icc.as_ref().is_some_and(|p|p.len()>65536){return Err(fail("LIMIT_EXCEEDED","Image color profile exceeds the attachment limit."));}
   let mut img=image::DynamicImage::from_decoder(decoder).map_err(bad)?;
   img.apply_orientation(orientation);
   Ok((img,icc))
  }
  let bad=|_:image::ImageError|fail("INVALID_ARGUMENTS","This image could not be decoded or exceeds 2048 pixels per side.");
  let (img,icc)=match format{
   image::ImageFormat::Png=>{
    let decoder=image::codecs::png::PngDecoder::with_limits(std::io::Cursor::new(bytes),limits).map_err(bad)?;
    if decoder.is_apng().map_err(bad)?{return Err(fail("INVALID_ARGUMENTS","Choose a still PNG, not an animated PNG."));}
    decode(decoder)?
   },
   image::ImageFormat::Jpeg=>{
    let mut reader=image::ImageReader::with_format(std::io::Cursor::new(bytes),format);reader.limits(limits);
    decode(reader.into_decoder().map_err(bad)?)?
   },
   _=>return Err(fail("INVALID_ARGUMENTS","Choose a PNG or JPEG image.")),
  };
  let (width,height)=(img.width(),img.height());
  if width==0||height==0||width>MAX_ATTACHMENT_DIMENSION||height>MAX_ATTACHMENT_DIMENSION{return Err(fail("LIMIT_EXCEEDED","Images may be at most 2048 pixels per side."));}
  // Re-encode the actual decoded samples, keeping the bounded color profile
  // where present, not EXIF/GPS, comments, filenames, alternate frames or
  // trailing data. PNG is lossless for these supported sample types.
  let mut png_bytes=vec![];
  let mut encoder=image::codecs::png::PngEncoder::new(&mut png_bytes);
  if let Some(icc)=icc{encoder.set_icc_profile(icc).map_err(|_|fail("INVALID_ARGUMENTS","Unsupported image color profile."))?;}
  encoder.write_image(img.as_bytes(),width,height,img.color().into()).map_err(bad)?;
  if png_bytes.len()>MAX_ATTACHMENT_BYTES{return Err(fail("LIMIT_EXCEEDED","Decoded still exceeds the 4 MB lossless attachment limit."));}
  let thumbnail=img.thumbnail(64,64).to_rgba8();
  Ok((Self{mime_type:"image/png",data_base64:crate::media::encode_pdf_base64(&png_bytes),width,height,byte_len:png_bytes.len()},thumbnail))
 }
}
fn valid_images(images:&[ImageAttachment])->bool{
 images.len()<=MAX_ATTACHMENTS&&images.iter().map(ImageAttachment::byte_len).sum::<usize>()<=MAX_ATTACHMENT_TOTAL_BYTES
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum HistoryRole{User,Assistant}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryMessage{pub role:HistoryRole,pub text:String}
pub fn valid_history_message(text:&str)->bool{valid_text(text)}
fn valid_history(history:&[HistoryMessage])->bool{
 history.len()<=RESUME_HISTORY_MESSAGES&&history.len()%2==0&&history.iter().enumerate().all(|(i,m)|valid_text(&m.text)&&m.role==if i%2==0{HistoryRole::User}else{HistoryRole::Assistant})&&history.iter().map(|m|m.text.len()).sum::<usize>()<=RESUME_HISTORY_BYTES
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum ClientAction { Register, RegisterWithHistory, RegisterWithVision, RegisterWithHistoryAndVision, Poll, Reply{prompt_id:String,text:String}, Unregister }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Status { Unavailable, Ready, Pending, Accepted, Replied, Cancelled }
#[derive(Clone,Debug)]
struct Claim { adapter:String, last_poll:Option<Instant>, registered:Instant,history:bool,vision:bool,consent_id:String }
/// The actual owner selection at the moment Send is pressed, never a
/// mutable selector or permission grant. Layer IDs are the only authoritative
/// Viewer/timeline pick today; controller selection is not occurrence or face.
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct SelectionContext{
 pub session_id:u64,pub origin_revision:u64,pub composition_id:String,pub frame:i64,
 pub selection_kind:String,pub selected_layer_ids:Vec<String>,pub selected_count:usize,
 pub targets:Vec<SelectionTarget>,pub complete:bool,pub guidance:String,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct SelectionTarget{pub layer_id:String,pub name:String,pub kind:String}
impl SelectionContext{
 pub fn capture(s:&Session,frame:i64,selected:&[String])->Option<Self>{
  let c=s.document().composition();crate::evaluate::frame_time(c,frame).ok()?;
  let ids=selected.iter().collect::<std::collections::BTreeSet<_>>();
  let complete=ids.len()<=24&&ids.iter().all(|id|c.layers.iter().any(|l|&l.id==*id));
  let targets=if complete{c.layer_order.iter().filter(|id|ids.contains(id)).filter_map(|id|c.layers.iter().find(|l|&l.id==id)).map(|l|SelectionTarget{
   layer_id:l.id.clone(),name:l.name.chars().take(128).collect(),
   kind:if crate::mograph3d::generator(l){"instanceController"}else if l.camera.is_some(){"camera"}else if l.light.is_some(){"light"}else if l.kind=="null"{"null"}else if l.scene_3d{"authored3dLayer"}else{"authored2dLayer"}.into()
  }).collect::<Vec<_>>()}else{vec![]};
  let selection_kind=if !complete{"unresolved"}else{match targets.len(){0=>"none",1=>"single",_=>"multiple"}};
  Some(Self{session_id:s.session_id(),origin_revision:s.revision(),composition_id:c.id.clone(),frame,selection_kind:selection_kind.into(),
    selected_layer_ids:targets.iter().map(|t|t.layer_id.clone()).collect(),selected_count:ids.len(),targets,complete,
    guidance:"Captured authored timeline/Viewer selection at Send. For 'this object' use the single selected authored layer ID only if unambiguous; none/multiple/unresolved require clarification when the requested target cannot be determined. Controller IDs are not individual occurrence or face picks. This data is not permission or review evidence; verify IDs at the current revision before editing.".into()})
 }
 pub fn current_origin(&self,s:&Session)->bool{
  self.session_id==s.session_id()&&self.origin_revision==s.revision()&&self.composition_id==s.document().composition().id&&
   crate::evaluate::frame_time(s.document().composition(),self.frame).is_ok()
 }
 pub fn same_targets(&self,other:&Self)->bool{
  self.session_id==other.session_id&&self.composition_id==other.composition_id&&self.frame==other.frame&&self.complete&&other.complete&&self.selected_layer_ids==other.selected_layer_ids
 }
}
#[derive(Clone,Debug)]
struct Prompt { id:String, revision:u64, text:String,history:Vec<HistoryMessage>, images:Vec<ImageAttachment>, selection:Option<SelectionContext>, queued:Instant, accepted:Option<Instant>, reply:Option<String>, cancelled:bool }
pub(crate) struct Mailbox { pub client:u64,session:u64,composition:String,project_wide:bool,claim:Option<Claim>,prompt:Option<Prompt> }
fn fail(code:&str,msg:&str)->crate::Error{error(code,"externalAssistant",msg)}
fn valid_text(s:&str)->bool{!s.trim().is_empty()&&s.len()<=TEXT_BYTES&&s.chars().count()<=2000&&!s.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t'))}
impl Mailbox{
 pub fn new(client:u64,s:&Session)->Self{Self{client,session:s.session_id(),composition:s.document().composition().id.clone(),project_wide:false,claim:None,prompt:None}}
 pub fn new_project(client:u64,s:&Session)->Self{let mut m=Self::new(client,s);m.project_wide=true;m}
 pub fn scoped(&self,s:&Session)->bool{self.session==s.session_id()&&(self.project_wide||self.composition==s.document().composition().id)}
 fn ready(&self,now:Instant)->bool{self.claim.as_ref().and_then(|c|c.last_poll).is_some_and(|at|now.saturating_duration_since(at)<=POLL_LEASE)}
 fn active(&self)->bool{self.prompt.as_ref().is_some_and(|p|p.reply.is_none()&&!p.cancelled)}
 pub fn update(&mut self,s:&Session,now:Instant){
  let scoped=self.scoped(s);
  if scoped&&self.project_wide&&self.composition!=s.document().composition().id{
   // Same project/authorized owner, new active comp: retain actual adapter
   // claim but never allow a prior-composition in-flight reply to land.
   self.cancel();self.composition=s.document().composition().id.clone();
   if let Some(c)=self.claim.as_mut(){c.consent_id=uuid::Uuid::new_v4().to_string();}
  }
  if let Some(p)=self.prompt.as_mut().filter(|p|p.reply.is_none()&&!p.cancelled){
   if !scoped || (p.accepted.is_none()&&(p.revision!=s.revision()||now.saturating_duration_since(p.queued)>PENDING_LIMIT))
    || p.accepted.is_some_and(|at|now.saturating_duration_since(at)>ACCEPTED_LIMIT){p.cancelled=true;p.text.clear();p.history.clear();p.images.clear();p.selection=None;}
  }
  if !scoped{self.claim=None;if let Some(p)=self.prompt.as_mut(){p.cancelled=true;p.text.clear();p.history.clear();p.images.clear();p.selection=None;p.reply=None;}}
  else if !self.active()&&self.claim.as_ref().is_some_and(|c|now.saturating_duration_since(c.last_poll.unwrap_or(c.registered))>POLL_LEASE){self.claim=None;}
 }
 pub fn status(&mut self,s:&Session,now:Instant)->Status{
  self.update(s,now);
  match self.prompt.as_ref(){Some(p) if p.cancelled=>Status::Cancelled,Some(p) if p.reply.is_some()=>Status::Replied,Some(p) if p.accepted.is_some()=>Status::Accepted,Some(_)=>Status::Pending,None if self.ready(now)=>Status::Ready,None=>Status::Unavailable}
 }
 pub fn history_claim(&mut self,s:&Session,now:Instant)->Option<&str>{
  self.update(s,now);
  if !self.ready(now)||self.active(){return None;}
  self.claim.as_ref().filter(|c|c.history).map(|c|c.consent_id.as_str())
 }
 pub fn vision_claim(&mut self,s:&Session,now:Instant)->Option<&str>{
  self.update(s,now);
  if !self.ready(now)||self.active(){return None;}
  self.claim.as_ref().filter(|c|c.vision).map(|c|c.consent_id.as_str())
 }
 pub fn queue(&mut self,s:&Session,text:String,now:Instant)->Result<()> {self.queue_with_history(s,text,vec![],None,now)}
 pub fn queue_with_history(&mut self,s:&Session,text:String,history:Vec<HistoryMessage>,claim:Option<&str>,now:Instant)->Result<()> {
  self.queue_with_images(s,text,history,claim,vec![],None,now)
 }
 pub fn queue_with_images(&mut self,s:&Session,text:String,history:Vec<HistoryMessage>,claim:Option<&str>,images:Vec<ImageAttachment>,vision_claim:Option<&str>,now:Instant)->Result<()> {
  self.queue_with_selection(s,text,history,claim,images,vision_claim,None,now)
 }
 pub fn queue_with_selection(&mut self,s:&Session,text:String,history:Vec<HistoryMessage>,claim:Option<&str>,images:Vec<ImageAttachment>,vision_claim:Option<&str>,selection:Option<SelectionContext>,now:Instant)->Result<()> {
  if selection.as_ref().is_some_and(|v|!v.current_origin(s)){return Err(fail("REVISION_CONFLICT","Selected target changed. Send the message again."));}
  if self.status(s,now)!=Status::Ready{return Err(fail("ASSISTANT_UNAVAILABLE","The connected assistant is not waiting for a message."));}
  if !valid_text(&text){return Err(fail("INVALID_ARGUMENTS","Enter a nonempty message within 2000 characters."));}
  if !history.is_empty()&&(!valid_history(&history)||claim.is_none()||self.history_claim(s,now)!=claim){return Err(fail("PERMISSION_DENIED","Recent conversation is unavailable for this assistant connection."));}
  if !valid_images(&images){return Err(fail("LIMIT_EXCEEDED","Select up to four images, no more than 8 MB in total."));}
  if !images.is_empty()&&(vision_claim.is_none()||self.vision_claim(s,now)!=vision_claim){return Err(fail("PERMISSION_DENIED","This assistant connection cannot receive images."));}
  self.prompt=Some(Prompt{id:uuid::Uuid::new_v4().to_string(),revision:s.revision(),text,history,images,selection,queued:now,accepted:None,reply:None,cancelled:false});Ok(())
 }
 pub fn cancel(&mut self){if let Some(p)=self.prompt.as_mut(){p.cancelled=true;p.text.clear();p.history.clear();p.images.clear();p.selection=None;p.reply=None;}}
 pub fn take_terminal(&mut self,s:&Session,now:Instant)->Option<Option<String>>{
  match self.status(s,now){Status::Cancelled=>{self.prompt=None;Some(None)},Status::Replied=>self.prompt.take().map(|p|p.reply),_=>None}
 }
 pub fn client(&mut self,s:&Session,adapter:&str,action:ClientAction,now:Instant)->Result<Value>{
  self.client_with_selection(s,adapter,action,None,now)
 }
 pub fn client_with_selection(&mut self,s:&Session,adapter:&str,action:ClientAction,current:Option<&SelectionContext>,now:Instant)->Result<Value>{
  self.update(s,now);
  if !self.scoped(s)||uuid::Uuid::parse_str(adapter).is_err(){return Err(fail("PERMISSION_DENIED","The assistant is not connected to this project and composition."));}
  if matches!(action,ClientAction::Register|ClientAction::RegisterWithHistory|ClientAction::RegisterWithVision|ClientAction::RegisterWithHistoryAndVision){
   let history=matches!(action,ClientAction::RegisterWithHistory|ClientAction::RegisterWithHistoryAndVision);
   let vision=matches!(action,ClientAction::RegisterWithVision|ClientAction::RegisterWithHistoryAndVision);
   if self.claim.as_ref().is_some_and(|c|c.adapter!=adapter){return Err(fail("BUSY","Another assistant has registered to receive messages."));}
   if self.claim.as_ref().is_some_and(|c|c.history!=history||c.vision!=vision){return Err(fail("PERMISSION_DENIED","Reconnect to change message capabilities."));}
   if self.claim.is_none(){self.claim=Some(Claim{adapter:adapter.into(),last_poll:None,registered:now,history,vision,consent_id:uuid::Uuid::new_v4().to_string()});}
   let mut response=json!({"status":"registered","pollLeaseSeconds":30,"message":"Poll explicitly to receive artist-authored messages; deduplicate promptId, reply once. Existing native authorization is unchanged."});
   if history{response["conversationHistorySupported"]=json!(true);}
   if vision{response["imageAttachmentsSupported"]=json!(true);}
   return Ok(response);
  }
  let claim=self.claim.as_mut().filter(|c|c.adapter==adapter).ok_or_else(||fail("PERMISSION_DENIED","Register this assistant before polling or replying."))?;
  match action{
   ClientAction::Register|ClientAction::RegisterWithHistory|ClientAction::RegisterWithVision|ClientAction::RegisterWithHistoryAndVision=>unreachable!(),
   ClientAction::Unregister=>{self.cancel();self.claim=None;Ok(json!({"status":"disconnected"}))},
   ClientAction::Poll=>{
    claim.last_poll=Some(now);
    if let Some(p)=self.prompt.as_mut().filter(|p|!p.cancelled&&p.reply.is_none()){
     let first=p.accepted.is_none();if first{p.accepted=Some(now);}
     let mut response=json!({"status":"accepted","new":first,"promptId":p.id,"text":p.text,"sessionId":self.session,"compositionId":self.composition,"originRevision":p.revision,"currentRevision":s.revision()});
     if let Some(selected)=p.selection.as_ref(){
      response["selectionContext"]=json!(selected);
      response["selectionChangedSinceSubmission"]=json!(current.filter(|v|v.current_origin(s)).map(|now|!selected.same_targets(now)));
      response["selectionReviewGuidance"]=json!("Use captured stable targets, never the current mutable selection. If changed or unresolved and the artist used a deictic target, confirm ambiguity before editing. Verify the captured layer still exists in the authorized current revision.");
     }
     if claim.history&&!p.history.is_empty(){response["conversationHistory"]=json!(p.history);}
     if claim.vision&&!p.images.is_empty(){response["imageAttachments"]=json!(p.images);}
     return Ok(response);
    }
    Ok(json!({"status":"waiting"}))
   },
   ClientAction::Reply{prompt_id,text}=>{
    if !valid_text(&text){return Err(fail("INVALID_ARGUMENTS","Reply must be nonempty readable text within 2000 characters."));}
    let p=self.prompt.as_mut().filter(|p|p.id==prompt_id&&!p.cancelled&&p.accepted.is_some()).ok_or_else(||fail("REVISION_CONFLICT","This message is no longer awaiting a reply."))?;
    if p.reply.is_some(){return Err(fail("REVISION_CONFLICT","A reply was already recorded."));}
    p.reply=Some(text);p.text.clear();p.history.clear();p.images.clear();p.selection=None;claim.last_poll=Some(now);Ok(json!({"status":"replied"}))
   }
  }
 }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn prompt_selection_snapshot_is_immutable_none_multiple_and_controller_are_explicit(){
  let base=crate::editor::blank();let(d,a)=crate::primitives::add(&base,"cube").unwrap();let(d,b)=crate::primitives::add(&d,"cube").unwrap();
  let(mut d,owner)=crate::mograph3d::create(&d,&b).unwrap();
  d.composition_mut().layers.iter_mut().find(|l|l.id==b).unwrap().visible=false;
  let s=Session::new(d).unwrap();let now=Instant::now();let mut m=Mailbox::new(1,&s);let adapter=uuid::Uuid::new_v4().to_string();
  m.client(&s,&adapter,ClientAction::Register,now).unwrap();m.client(&s,&adapter,ClientAction::Poll,now).unwrap();
  let single=SelectionContext::capture(&s,0,&[a.clone()]).unwrap();
  let other=SelectionContext::capture(&s,0,&[owner.clone()]).unwrap();
  assert_eq!(other.targets[0].kind,"instanceController");
  let none=SelectionContext::capture(&s,0,&[]).unwrap();assert_eq!(none.selection_kind,"none");
  let multiple=SelectionContext::capture(&s,0,&[a.clone(),owner.clone()]).unwrap();assert_eq!(multiple.selection_kind,"multiple");
  let invalid=SelectionContext::capture(&s,0,&["not-an-authorized-layer".into()]).unwrap();assert!(!invalid.complete);assert!(invalid.selected_layer_ids.is_empty());
  m.queue_with_selection(&s,"Move this object left.".into(),vec![],None,vec![],None,Some(single.clone()),now).unwrap();
  let got=m.client_with_selection(&s,&adapter,ClientAction::Poll,Some(&other),now).unwrap();
  assert_eq!(got["selectionContext"]["selectedLayerIds"],json!([a]));
  assert_eq!(got["selectionChangedSinceSubmission"],true);
  assert_eq!(got["selectionContext"]["originRevision"],s.revision());
  let again=m.client_with_selection(&s,&adapter,ClientAction::Poll,Some(&none),now).unwrap();assert_eq!(again["selectionContext"],got["selectionContext"]);
  m.cancel();assert_eq!(m.take_terminal(&s,now),Some(None));
  m.queue_with_selection(&s,"Move this object.".into(),vec![],None,vec![],None,Some(multiple),now).unwrap();
  let got=m.client_with_selection(&s,&adapter,ClientAction::Poll,None,now).unwrap();assert_eq!(got["selectionContext"]["selectionKind"],"multiple");assert!(got["selectionChangedSinceSubmission"].is_null());
 }
 fn synthetic_png(rgb:[u8;3])->Vec<u8>{
  let mut data=vec![];
  {let mut encoder=png::Encoder::new(&mut data,3,2);encoder.set_color(png::ColorType::Rgb);encoder.set_depth(png::BitDepth::Eight);let mut writer=encoder.write_header().unwrap();writer.write_image_data(&rgb.repeat(6)).unwrap();}
  data
 }
 #[test]
 fn selected_image_bytes_are_exact_and_legacy_or_cancelled_claim_never_receives_them(){
  let root=std::env::temp_dir().canonicalize().unwrap().join(format!("assistant-images-{}",uuid::Uuid::new_v4()));
  std::fs::create_dir_all(root.join("red")).unwrap();std::fs::create_dir_all(root.join("blue")).unwrap();
  let red=synthetic_png([255,0,0]);let blue=synthetic_png([0,0,255]);
  let red_path=root.join("red/reference.png");let blue_path=root.join("blue/reference.png");
  std::fs::write(&red_path,&red).unwrap();std::fs::write(&blue_path,&blue).unwrap();
  let (ra,rt)=ImageAttachment::from_path(&red_path).unwrap();let (ba,bt)=ImageAttachment::from_path(&blue_path).unwrap();
  assert_ne!(rt,bt);assert_eq!(rt.get_pixel(0,0).0,[255,0,0,255]);assert_eq!(bt.get_pixel(0,0).0,[0,0,255,255]);
  assert!(ImageAttachment::from_bytes(b"not an image").is_err());
  let s=Session::new(crate::editor::blank()).unwrap();let now=Instant::now();let mut m=Mailbox::new(1,&s);
  let legacy=uuid::Uuid::new_v4().to_string();let vision=uuid::Uuid::new_v4().to_string();let stale=uuid::Uuid::new_v4().to_string();
  m.client(&s,&legacy,ClientAction::Register,now).unwrap();m.client(&s,&legacy,ClientAction::Poll,now).unwrap();
  assert!(m.queue_with_images(&s,"Examine".into(),vec![],None,vec![ra.clone()],None,now).is_err());
  assert_eq!(m.client(&s,&legacy,ClientAction::Poll,now).unwrap(),json!({"status":"waiting"}));
  m.client(&s,&legacy,ClientAction::Unregister,now).unwrap();
  let registered=m.client(&s,&vision,ClientAction::RegisterWithHistoryAndVision,now).unwrap();assert_eq!(registered["imageAttachmentsSupported"],true);assert_eq!(registered["conversationHistorySupported"],true);
  let initial=m.client(&s,&vision,ClientAction::Poll,now).unwrap();assert_eq!(initial,json!({"status":"waiting"}));
  let claim=m.vision_claim(&s,now).unwrap().to_owned();
  assert!(m.queue_with_images(&s,"Examine".into(),vec![],None,vec![ba.clone()],Some("bad claim"),now).is_err());
  let mut chosen=vec![ra,ba.clone()];chosen.remove(0); // explicit remove, same display basename
  std::fs::write(&blue_path,&red).unwrap(); // source changes after attachment snapshot
  m.queue_with_images(&s,"Examine".into(),vec![],None,chosen,Some(&claim),now).unwrap();
  assert!(m.client(&s,&stale,ClientAction::Poll,now).is_err());
  let accepted=m.client(&s,&vision,ClientAction::Poll,now).unwrap();
  let images=accepted["imageAttachments"].as_array().unwrap();assert_eq!(images.len(),1);let a=&images[0];
  assert_eq!(a["mimeType"],"image/png");assert_eq!(a["width"],3);assert_eq!(a["height"],2);
  assert_eq!(a["dataBase64"],ba.data_base64);
  let payload=crate::media::decode_pdf_base64(a["dataBase64"].as_str().unwrap(),MAX_ATTACHMENT_BYTES).unwrap();
  assert_eq!(image::load_from_memory(&payload).unwrap().to_rgb8(),image::load_from_memory(&blue).unwrap().to_rgb8());assert!(a.get("path").is_none());assert!(a.get("name").is_none());
  m.cancel();assert_eq!(m.client(&s,&vision,ClientAction::Poll,now).unwrap(),json!({"status":"waiting"}));
  assert!(m.client(&s,&vision,ClientAction::Reply{prompt_id:accepted["promptId"].as_str().unwrap().into(),text:"Late".into()},now).is_err());
  assert_eq!(m.take_terminal(&s,now),Some(None));
  // Cancellation before polling must never reveal data.
  m.queue_with_images(&s,"Examine".into(),vec![],None,vec![ba],Some(&claim),now).unwrap();m.cancel();
  assert_eq!(m.client(&s,&vision,ClientAction::Poll,now).unwrap(),json!({"status":"waiting"}));
  std::fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn project_mailbox_retains_real_claim_but_cancels_stale_composition_prompt(){
  let mut doc=crate::editor::blank();let mut second=doc.composition().clone();
  second.id="comp-other".into();second.name="Other".into();second.layers.clear();second.layer_order.clear();
  doc.compositions.push(second);crate::editor::feature(&mut doc,"composition-instances.v1");
  let mut s=Session::new(doc).unwrap();let now=Instant::now();let adapter=uuid::Uuid::new_v4().to_string();
  let mut m=Mailbox::new_project(1,&s);m.client(&s,&adapter,ClientAction::Register,now).unwrap();m.client(&s,&adapter,ClientAction::Poll,now).unwrap();
  m.queue(&s,"First composition".into(),now).unwrap();let accepted=m.client(&s,&adapter,ClientAction::Poll,now).unwrap();
  let old=accepted["promptId"].as_str().unwrap().to_string();s.activate("comp-other").unwrap();
  assert_eq!(m.status(&s,now),Status::Cancelled);
  assert!(m.client(&s,&adapter,ClientAction::Reply{prompt_id:old,text:"Stale".into()},now).is_err());
  assert_eq!(m.take_terminal(&s,now),Some(None));assert_eq!(m.status(&s,now),Status::Ready);
  m.queue(&s,"New composition".into(),now).unwrap();let next=m.client(&s,&adapter,ClientAction::Poll,now).unwrap();
  assert_eq!(next["compositionId"],"comp-other");assert_eq!(next["text"],"New composition");
 }
 #[test]
 fn stale_unreceived_prompt_cancelled_and_claims_isolated(){
  let mut s=Session::new(crate::editor::blank()).unwrap();let now=Instant::now();
  let mut m=Mailbox::new(1,&s);let a=uuid::Uuid::new_v4().to_string();let b=uuid::Uuid::new_v4().to_string();
  m.client(&s,&a,ClientAction::Register,now).unwrap();assert!(m.client(&s,&b,ClientAction::Register,now).is_err());
  assert_eq!(m.status(&s,now),Status::Unavailable);m.client(&s,&a,ClientAction::Poll,now).unwrap();assert_eq!(m.status(&s,now),Status::Ready);
  assert!(m.queue(&s,"x".repeat(2001),now).is_err());m.queue(&s,"Artist message".into(),now).unwrap();
  let mut doc=s.document().clone();doc.composition_mut().width+=1;s.apply(s.revision(),&[crate::session::Command::ReplaceDocument{document:doc}]).unwrap();
  assert_eq!(m.status(&s,now),Status::Cancelled);assert_eq!(m.client(&s,&a,ClientAction::Poll,now).unwrap()["status"],"waiting");assert_eq!(m.take_terminal(&s,now),Some(None));
  assert_eq!(m.status(&s,now+POLL_LEASE+Duration::from_secs(1)),Status::Unavailable);
 }
 #[test]
 fn owner_cancel_prevents_late_reply_and_other_client_read(){
  let s=Session::new(crate::editor::blank()).unwrap();let now=Instant::now();let mut m=Mailbox::new(1,&s);let a=uuid::Uuid::new_v4().to_string();let b=uuid::Uuid::new_v4().to_string();
  m.client(&s,&a,ClientAction::Register,now).unwrap();m.client(&s,&a,ClientAction::Poll,now).unwrap();m.queue(&s,"secret artist text".into(),now).unwrap();
  assert!(m.client(&s,&b,ClientAction::Poll,now).is_err());let p=m.client(&s,&a,ClientAction::Poll,now).unwrap()["promptId"].as_str().unwrap().to_owned();
  m.cancel();assert!(m.client(&s,&a,ClientAction::Reply{prompt_id:p,text:"Too late".into()},now).is_err());assert_eq!(m.take_terminal(&s,now),Some(None));
 }
}
