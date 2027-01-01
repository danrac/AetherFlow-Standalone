//! Explicit source SDR color interpretation pilot for native RAW FFmpeg
//! video samples. Separate from project working/output. Not yet a document
//! owner, import UI or general footage route; converted AVF frames refused.
use crate::{error,media::{DecodedVideoFrame,DecodedVideoPixels},gpu_media,Result};
use std::sync::Arc;
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]#[serde(rename_all="kebab-case")]pub enum SdrProfile{Srgb,Rec709,Linear709}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum Origin{Embedded,Assumed,Override}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub struct SourceChoice{pub profile:SdrProfile,pub origin:Origin}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum SourceMetadata{Absent,Recognized(SdrProfile),Unresolved{transfer:u8,primaries:u8}}
/// Metadata classification from actual raw decoder stream tags, never pixel
/// guess. Unknown/partial explicit tags are not silently treated as absent.
pub fn metadata(frame:&DecodedVideoFrame)->SourceMetadata{
 let (transfer,primaries)=match &frame.pixels{DecodedVideoPixels::Packed(p)=>(p.source_transfer,p.source_primaries),DecodedVideoPixels::Planar(p)=>(p.source_transfer,p.source_primaries)};
 match (transfer,primaries){(0,0)=>SourceMetadata::Absent,(1,1)=>SourceMetadata::Recognized(SdrProfile::Rec709),(3,1)=>SourceMetadata::Recognized(SdrProfile::Srgb),(6,1)=>SourceMetadata::Recognized(SdrProfile::Linear709),_=>SourceMetadata::Unresolved{transfer,primaries}}
}
pub fn choose(meta:SourceMetadata,assumed:SdrProfile,override_profile:Option<SdrProfile>)->Result<SourceChoice>{
 if let Some(profile)=override_profile{return Ok(SourceChoice{profile,origin:Origin::Override});}
 match meta{SourceMetadata::Recognized(profile)=>Ok(SourceChoice{profile,origin:Origin::Embedded}),SourceMetadata::Absent=>Ok(SourceChoice{profile:assumed,origin:Origin::Assumed}),SourceMetadata::Unresolved{..}=>Err(error("UNSUPPORTED_SOURCE_COLOR","video source color","Partial or unqualified explicit video color metadata; assign an explicit supported SDR profile"))}
}
/// Apply a resolved profile to the original raw sample Arc with distinct
/// typed native upload metadata, retain YUV matrix/range and geometry. Cache
/// identity includes interpretation, so an override cannot return old pixels.
pub fn interpreted_raw_frame(frame:&DecodedVideoFrame,key:&str,choice:SourceChoice)->Result<(DecodedVideoFrame,String)>{
 if frame.decoder!="ffmpeg-explicit-raw-color"{return Err(error("UNSUPPORTED_SOURCE_COLOR","video source color","Only actual raw FFmpeg video frames are qualified; converted frames refused"));}
 let (transfer,srgb)=match choice.profile{SdrProfile::Srgb=>(3,true),SdrProfile::Rec709=>(gpu_media::EXPLICIT_REC709_TRANSFER,true),SdrProfile::Linear709=>(6,false)};
 let mut interpreted=frame.clone();interpreted.pixels=match &frame.pixels{
  DecodedVideoPixels::Packed(r)=>{let mut p=r.as_ref().clone();p.source_color=None;p.source_transfer=transfer;p.source_primaries=1;p.transfer_srgb=srgb;DecodedVideoPixels::Packed(Arc::new(p))},
  DecodedVideoPixels::Planar(r)=>{let mut p=r.as_ref().clone();p.source_transfer=transfer;p.source_primaries=1;if transfer==6&&!p.planar_rgb&&p.matrix!=1{return Err(error("UNSUPPORTED_SOURCE_COLOR","video source color","Linear YUV requires native Rec709 matrix or raw RGB"));}DecodedVideoPixels::Planar(Arc::new(p))}
 };Ok((interpreted,format!("{key}|sdr-source-color:{:?}",choice.profile)))
}

/// Persist interpretation on the source identity, not dynamically on project
/// default. Legacy is absent for archived documents. Embedded is resolved
/// against current exact source metadata; a lost/conflicting tag fails closed.
pub const FEATURE:&str="video-source-color.v1";
pub const EXT:&str="org.aetherflow.video-source-color";
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]#[serde(tag="mode",content="profile",rename_all="kebab-case")]
pub enum Mode{Legacy,Embedded,Assumed(SdrProfile),Explicit(SdrProfile)}
impl Mode{
 pub const CHOICES:[Self;5]=[Self::Legacy,Self::Embedded,Self::Explicit(SdrProfile::Srgb),Self::Explicit(SdrProfile::Rec709),Self::Explicit(SdrProfile::Linear709)];
 pub fn label(self)->&'static str{match self{Self::Legacy=>"Legacy decoding",Self::Embedded=>"Embedded native SDR metadata",Self::Assumed(SdrProfile::Srgb)=>"Assumed sRGB at import",Self::Assumed(SdrProfile::Rec709)=>"Assumed Rec.709 at import",Self::Assumed(SdrProfile::Linear709)=>"Assumed linear sRGB/709 at import",Self::Explicit(SdrProfile::Srgb)=>"Override sRGB",Self::Explicit(SdrProfile::Rec709)=>"Override Rec.709 camera transfer",Self::Explicit(SdrProfile::Linear709)=>"Override linear sRGB/709"}}
}
#[derive(Clone,Debug,Default,serde::Serialize,serde::Deserialize)]#[serde(deny_unknown_fields)]struct Settings{items:std::collections::BTreeMap<String,Mode>}
fn read(doc:&crate::document::Document)->Result<Settings>{match doc.extensions.get(EXT){None=>Ok(Settings::default()),Some(v)=>serde_json::from_value(v.clone()).map_err(|e|error("INVALID_SOURCE_COLOR",EXT,&e.to_string()))}}
pub fn mode(doc:&crate::document::Document,id:&str)->Mode{read(doc).ok().and_then(|s|s.items.get(id).copied()).unwrap_or(Mode::Legacy)}
pub fn explicit(doc:&crate::document::Document,id:&str)->bool{mode(doc,id)!=Mode::Legacy}
pub(crate) fn validate(doc:&crate::document::Document)->Result<()>{
 let s=read(doc)?;let enrolled=doc.required_features.iter().any(|f|f==FEATURE);
 if enrolled!=doc.extensions.contains_key(EXT)||enrolled==s.items.is_empty(){return Err(error("INVALID_SOURCE_COLOR",EXT,"Video interpretation settings and feature must agree"));}
 for(id,mode)in &s.items{
  if *mode==Mode::Legacy||!doc.assets.iter().any(|a|&a.id==id&&a.kind=="video"&&a.path.is_some()){return Err(error("INVALID_SOURCE_COLOR",id,"Video profile source is unresolved or invalid"));}
  for c in &doc.compositions{for layer in &c.layers{if layer.source.as_ref()==Some(id)&&(layer.scene_3d||crate::footage_time::frame_mix(doc,layer)){return Err(error("UNSUPPORTED_SOURCE_COLOR",&layer.id,"Explicit raw video interpretation currently admits regular native 2D source layers; direct 3D and Frame Mix require Legacy until separately qualified"));}}}
 }
 Ok(())
}
fn assign(doc:&mut crate::document::Document,id:&str,mode:Mode)->Result<()>{
 let mut s=read(doc)?;if mode==Mode::Legacy{s.items.remove(id);}else{s.items.insert(id.to_owned(),mode);}
 if s.items.is_empty(){doc.extensions.remove(EXT);doc.required_features.retain(|f|f!=FEATURE);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(s).expect("typed video profile"));crate::editor::feature(doc,FEATURE);}Ok(())
}
pub fn set(doc:&mut crate::document::Document,id:&str,mode:Mode)->Result<()>{
 if !doc.assets.iter().any(|a|a.id==id&&a.kind=="video"&&a.path.is_some()){return Err(error("INVALID_REFERENCE",id,"Video source unavailable"));}
 if matches!(mode,Mode::Assumed(_)){return Err(error("INVALID_SOURCE_COLOR",id,"Assumed interpretation is assigned only on new import"));}
 let mut next=doc.clone();assign(&mut next,id,mode)?;next.validate()?;*doc=next;Ok(())
}
pub fn remove(doc:&mut crate::document::Document,id:&str){let _=assign(doc,id,Mode::Legacy);}
pub fn detect_source(item:&crate::document::ProjectItem)->Result<SourceMetadata>{
 let path=std::path::Path::new(item.path.as_deref().ok_or_else(||error("INVALID_REFERENCE",&item.id,"Video path unavailable"))?);
 let(raw,_)=crate::media::decode_raw_video_color_frame(path,crate::document::Time::new(0,1)?,&||false)?;Ok(metadata(&raw))
}
pub fn cached_detect_source(item:&crate::document::ProjectItem)->Option<SourceMetadata>{
 let path=std::path::Path::new(item.path.as_deref()?);let raw=crate::media::cached_raw_video_color_frame(path,crate::document::Time::new(0,1).ok()?)?;Some(metadata(&raw))
}
pub(crate) fn assign_import(doc:&mut crate::document::Document,id:&str,assumed:SdrProfile,metadata:Option<SourceMetadata>)->Result<()>{
 let item=doc.assets.iter().find(|a|a.id==id).ok_or_else(||error("INVALID_REFERENCE",id,"Video source unavailable"))?;
 if item.path.is_none(){return Ok(());}let mode=match metadata{Some(SourceMetadata::Absent)=>Mode::Assumed(assumed),_=>Mode::Embedded};assign(doc,id,mode)
}
fn resolved(frame:&DecodedVideoFrame,mode:Mode)->Result<SourceChoice>{match mode{
 Mode::Embedded=>match metadata(frame){SourceMetadata::Recognized(profile)=>Ok(SourceChoice{profile,origin:Origin::Embedded}),_=>Err(error("UNSUPPORTED_SOURCE_COLOR","video source color","Embedded SDR profile unavailable or unsupported; choose a supported explicit source override"))},
 Mode::Assumed(profile)=>Ok(SourceChoice{profile,origin:Origin::Assumed}),Mode::Explicit(profile)=>Ok(SourceChoice{profile,origin:Origin::Override}),Mode::Legacy=>Err(error("INVALID_SOURCE_COLOR","video source color","Legacy bypass must use original decoder")),}}
pub fn key_for_item(doc:&crate::document::Document,item:&crate::document::ProjectItem,time:crate::document::Time)->Result<String>{
 let path=std::path::Path::new(item.path.as_deref().ok_or_else(||error("INVALID_REFERENCE",&item.id,"Video path unavailable"))?);let key=crate::media::gpu_video_source_cache_key(path,time)?;let selected=mode(doc,&item.id);
 Ok(if selected==Mode::Legacy{key}else{format!("explicit-raw-color|{key}|video-source:{selected:?}")})
}
pub fn decode_for_item(doc:&crate::document::Document,item:&crate::document::ProjectItem,time:crate::document::Time,cancelled:&dyn Fn()->bool)->Result<(DecodedVideoFrame,String)>{
 let path=std::path::Path::new(item.path.as_deref().ok_or_else(||error("INVALID_REFERENCE",&item.id,"Video path unavailable"))?);let selected=mode(doc,&item.id);
 if selected==Mode::Legacy{return crate::media::decode_gpu_video_source_with_key_cancelable(path,time,cancelled);}
 let key=key_for_item(doc,item,time)?;let(raw,raw_key)=crate::media::decode_raw_video_color_frame(path,time,cancelled)?;let choice=resolved(&raw,selected)?;let(frame,_)=interpreted_raw_frame(&raw,&raw_key,choice)?;
 if key_for_item(doc,item,time)?!=key{return Err(error("MEDIA_CHANGED_DURING_DECODE",&item.id,"Video source changed during color interpretation"));}Ok((frame,key))
}

#[cfg(afs_project_working_color_diagnostic)]
pub fn run_diagnostics(root:&std::path::Path,gpu:bool){
 use crate::document::Time;
 let t=Time::new(0,1).unwrap();let mut count=0;
 let formats=[("untagged.mp4",SourceMetadata::Absent),("bt709-tagged.mp4",SourceMetadata::Recognized(SdrProfile::Rec709)),("srgb-tagged.mp4",SourceMetadata::Recognized(SdrProfile::Srgb)),("untagged.mkv",SourceMetadata::Absent)];
 for (name,expected) in formats{
  let (raw,key)=crate::media::decode_raw_video_color_frame(&root.join(name),t,&||false).unwrap_or_else(|e|panic!("{name}: {e}"));
  assert_eq!(metadata(&raw),expected,"actual ffprobe decoder source metadata {name}");
  let assumed=choose(expected,SdrProfile::Srgb,None).unwrap();let override_choice=choose(expected,SdrProfile::Srgb,Some(SdrProfile::Rec709)).unwrap();
  assert_eq!(assumed.origin,if expected==SourceMetadata::Absent{Origin::Assumed}else{Origin::Embedded});assert_eq!(override_choice.origin,Origin::Override);assert_eq!(override_choice.profile,SdrProfile::Rec709);
  let mut outputs=vec![];
  for profile in [SdrProfile::Srgb,SdrProfile::Rec709]{
   let (interpreted,ikey)=interpreted_raw_frame(&raw,&key,SourceChoice{profile,origin:Origin::Override}).unwrap();
   assert!(ikey.ends_with(&format!("{profile:?}")));
   match (&raw.pixels,&interpreted.pixels){(DecodedVideoPixels::Packed(a),DecodedVideoPixels::Packed(b))=>assert!(Arc::ptr_eq(&a.bytes,&b.bytes)),(DecodedVideoPixels::Planar(a),DecodedVideoPixels::Planar(b))=>assert!(Arc::ptr_eq(&a.bytes,&b.bytes)),_=>panic!("decoder storage class not preserved")}
   if gpu{
    let frame=crate::gpu_media::upload_video_frame_cached(&ikey,&interpreted,raw.display_size[0],raw.display_size[1],t,32,true,&||false).unwrap().readback_image().unwrap();
    let sample=frame.pixels[0];assert_eq!(sample[3],1.);assert!(sample[..3].iter().all(|v|*v>0.05&&*v<0.5));
    let encoded=match &raw.pixels{DecodedVideoPixels::Packed(r)=>f32::from(r.bytes[0])/255.,DecodedVideoPixels::Planar(r)=>{assert_eq!(r.sample_bits,8);assert!(!r.planar_rgb);let y=f32::from(r.bytes[0]);if r.full_range{y/255.}else{(y-16.)/219.}}};
    let expected=match profile{SdrProfile::Srgb=>{let v=(encoded*255.).round()/255.;if v<0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}},SdrProfile::Rec709=>if encoded<0.081{encoded/4.5}else{((encoded+0.099)/1.099).powf(1./0.45)},_=>unreachable!()};
    assert!((sample[0]-expected).abs()<0.004,"{name}/{profile:?} {sample:?} vs physical {expected} (encoded {encoded})");
    let n0=crate::gpu_media::upload_video_frame_numeric_cached(&key,&raw,raw.display_size[0],raw.display_size[1],t,32,true,&||false).unwrap().readback_image().unwrap();
    let n1=crate::gpu_media::upload_video_frame_numeric_cached(&ikey,&interpreted,raw.display_size[0],raw.display_size[1],t,32,true,&||false).unwrap().readback_image().unwrap();assert_eq!(n0.pixels,n1.pixels,"numeric material data must not inherit color interpretation");
    outputs.push(sample);eprintln!("actual raw {name} {profile:?} canonical {sample:?} ref {expected}");
   }
  }
  if gpu{assert_ne!(outputs[0],outputs[1]);}
  eprintln!("actual raw decoder tags {name}: {expected:?}, embedded/assumed/manual override precedence, gpu={gpu}");count+=1;
 }
 assert!(choose(SourceMetadata::Unresolved{transfer:1,primaries:0},SdrProfile::Srgb,None).is_err());assert!(choose(SourceMetadata::Unresolved{transfer:7,primaries:7},SdrProfile::Srgb,Some(SdrProfile::Rec709)).is_ok());assert_eq!(count,4);
 eprintln!("4 actual raw video metadata/precedence fixtures, explicit packed/planar color upload gpu={gpu}");
}

#[cfg(afs_project_working_color_diagnostic)]
pub fn run_owner_diagnostics(root:&std::path::Path,gpu:bool){
 use crate::{document::{Document,Time},editor,session::{Command,Session},assumed_input::{self,AssumedInputSpace},media::PreparedImport};
 let t=Time::new(0,1).unwrap();let temp=std::env::temp_dir().join(format!("afs-video-owner-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&temp).unwrap();
 let mut d=editor::blank();d.assets.clear();{let c=d.composition_mut();c.width=16;c.height=16;c.layers.clear();c.layer_order.clear();}
 let import=|doc:&Document,name:&str|{let p=PreparedImport::prepare_with_input_color(&root.join(name),&temp,assumed_input::active(doc)).unwrap();let(next,id,_)=p.install(doc).unwrap();p.commit();(next,id)};
 let(old,legacy)=import(&d,"untagged.mp4");assert_eq!(mode(&old,&legacy),Mode::Legacy);
 let d=assumed_input::set(&old,AssumedInputSpace::Rec709).unwrap();let(d,plain)=import(&d,"untagged.mp4");let(d,tagged_srgb)=import(&d,"srgb-tagged.mp4");let(d,tagged_rec)=import(&d,"bt709-tagged.mp4");
 assert_eq!(mode(&d,&plain),Mode::Assumed(SdrProfile::Rec709));assert_eq!(mode(&d,&tagged_srgb),Mode::Embedded);assert_eq!(mode(&d,&tagged_rec),Mode::Embedded);
 let changed=assumed_input::set(&d,AssumedInputSpace::Srgb).unwrap();assert_eq!(mode(&changed,&plain),Mode::Assumed(SdrProfile::Rec709));assert_eq!(mode(&changed,&legacy),Mode::Legacy);
 let(mut changed,again)=import(&changed,"untagged.mp4");assert_eq!(mode(&changed,&again),Mode::Assumed(SdrProfile::Srgb));
 let item=changed.assets.iter().find(|a|a.id==tagged_rec).unwrap();let(_,key)=decode_for_item(&changed,item,t,&||false).unwrap();let mut overridden=changed.clone();set(&mut overridden,&tagged_rec,Mode::Explicit(SdrProfile::Srgb)).unwrap();let item=overridden.assets.iter().find(|a|a.id==tagged_rec).unwrap();let(_,changed_key)=decode_for_item(&overridden,item,t,&||false).unwrap();assert_ne!(key,changed_key);assert_eq!(changed_key,key_for_item(&overridden,item,t).unwrap());
 let path=temp.join("video-owner.afp");std::fs::write(&path,overridden.serialize().unwrap()).unwrap();assert_eq!(crate::storage::open(&path).unwrap(),overridden);let mut session=Session::new(changed.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:overridden.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,changed);
 if gpu{
  let (_,Command::ReplaceDocument{document})=editor::instance(&changed,&tagged_rec).unwrap()else{panic!()};let mut q=document;crate::precision::set(&mut q,32).unwrap();let first=crate::render::at_time_gpu_cancelable(&q,t,&||false).unwrap().readback_image().unwrap();
  set(&mut q,&tagged_rec,Mode::Explicit(SdrProfile::Srgb)).unwrap();let override_image=crate::render::at_time_gpu_cancelable(&q,t,&||false).unwrap().readback_image().unwrap();assert!(first.pixels[0][0]>override_image.pixels[0][0]+0.02);eprintln!("actual native composition tagged Rec709 {:?}, explicit sRGB override {:?}",first.pixels[0],override_image.pixels[0]);
  set(&mut q,&tagged_rec,Mode::Embedded).unwrap();
  for depth in[8,16,32]{crate::precision::set(&mut q,depth).unwrap();let selected=crate::project_color::set(&q,crate::project_color::WorkingSpace::SrgbEncoded).unwrap();let actual=crate::render::at_time_gpu_cancelable(&selected,t,&||false).unwrap().readback_image().unwrap();assert!(actual.pixels[0][0]>override_image.pixels[0][0]+0.02);eprintln!("actual native explicit raw video + sRGB working {depth}bpc {:?}",actual.pixels[0]);}
 }
 set(&mut changed,&tagged_srgb,Mode::Legacy).unwrap();assert_eq!(mode(&changed,&tagged_srgb),Mode::Legacy);assert!(mode(&changed,&plain)!=Mode::Legacy);std::fs::remove_dir_all(temp).unwrap();eprintln!("actual PreparedImport video default/embedded/override/freeze/cache/source save/Undo; native comp gpu={gpu}");
}
