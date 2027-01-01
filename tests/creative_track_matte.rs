use aetherflow_headless as af;
use af::{creative::{self,Operation},document::{Document,Time},session::Session};
use serde_json::{json,Value};
fn apply(s:&mut Session,res:&creative::Resources,op:Value)->af::Result<u64>{
 let comp=s.document().composition().id.clone(); let cmd=creative::commands(s.document(),&comp,serde_json::from_value::<Operation>(op).unwrap(),res)?;
 s.apply(s.revision(),&cmd)
}
fn fixture()->(Session,creative::Resources,std::path::PathBuf){
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-native-matte-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 let r=creative::Resources::new(&root,Default::default()).unwrap();
 let mut d=af::editor::blank();let c=d.composition_mut();c.width=64;c.height=32;c.layers.clear();c.layer_order.clear();
 let mut s=Session::new(d).unwrap();
 apply(&mut s,&r,json!({"kind":"batch","operations":[
 {"kind":"shape","id":"consumer","name":"Editable target","size":[64,32],"position":[0,0],"color":[1,0,0,1]},
 {"kind":"shape","id":"source","name":"Independent matte","size":[32,32],"position":[0,0],"color":[0.5,0.5,0.5,1]}
 ]})).unwrap();(s,r,root)
}
fn layer<'a>(s:&'a Session,id:&str)->&'a af::document::Layer{s.document().composition().layers.iter().find(|l|l.id==id).unwrap()}
fn matte(layer:&str,source:&str,mode:&str)->Value{json!({"kind":"trackMatte","layer":layer,"value":{"layer":source,"mode":mode}})}
#[test]
fn native_typed_matte_modes_same_composition_cycle_clear_undo(){
 let(mut s,r,root)=fixture();let before=s.document().clone();
 apply(&mut s,&r,matte("consumer","source","alpha")).unwrap();
 assert!(!layer(&s,"source").visible);assert_eq!(layer(&s,"consumer").matte.as_ref().unwrap().layer,"source");
 let first=s.document().clone();assert_eq!(Document::parse(&first.serialize().unwrap()).unwrap(),first);
 for bad in [matte("consumer","consumer","alpha"),matte("consumer","outside-composition","alpha"),matte("source","consumer","alpha"),matte("consumer","source","unsupported")]{
  let rev=s.revision();assert!(apply(&mut s,&r,bad).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&first);
 }
 for mode in ["luma","luma-inverted","alpha-inverted","alpha"]{
  apply(&mut s,&r,matte("consumer","source",mode)).unwrap();assert_eq!(layer(&s,"consumer").matte.as_ref().unwrap().mode,mode);assert!(!layer(&s,"source").visible);
 }
 apply(&mut s,&r,json!({"kind":"trackMatte","layer":"consumer","value":null})).unwrap();
 assert!(layer(&s,"consumer").matte.is_none());assert!(!layer(&s,"source").visible,"clearing never changes an independently authored source visibility");
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&first);
 for _ in 0..4{s.undo(s.revision()).unwrap();}assert_eq!(s.document(),&first);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);
 s.redo(s.revision()).unwrap();assert_eq!(s.document(),&first);
 std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore="exclusive native GPU"]
fn native_matte_all_four_modes_real_hidden_source_pixels(){
 let(mut s,r,root)=fixture();let t=Time::new(0,1).unwrap();
 for(mode,left,right) in [("alpha",1.,0.),("alpha-inverted",0.,1.),("luma",0.5,0.),("luma-inverted",0.5,1.)]{
  apply(&mut s,&r,matte("consumer","source",mode)).unwrap();
  let img=af::render::at_time_gpu_cancelable(s.document(),t,&||false).unwrap().readback_image().unwrap();
  for (x,a) in [(8,left),(56,right)] {let p=img.pixels[16*64+x];assert!((p[3]-a).abs()<0.02,"{mode} alpha {p:?}");assert!(p[1]<0.02&&p[2]<0.02,"hidden source RGB leaked");}
 }
 std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn scoped_native_dispatch_discovery_and_cross_composition_denial(){
 use af::capabilities::{control::{Headless,Request},dispatch::{Grant,Invocation}};
 use std::sync::atomic::AtomicBool;
 let(s,r,root)=fixture();let comp=s.document().composition().id.clone();let sid=s.session_id();let rev=s.revision();
 let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],r,false).unwrap();
 let mut h=Headless::new(s,g).unwrap();let c=AtomicBool::new(false);
 let req=|cap:&str,arguments:Value|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments},preview:None};
 let schema=h.call(&req("creative.operations",json!({"kinds":["trackMatte"]})),&c).unwrap();assert!(schema.value.to_string().contains("alpha-inverted"));
 let prepared=h.call(&req("creative.edit",json!({"compositionId":comp,"operation":matte("consumer","source","alpha")})),&c).unwrap();assert!(prepared.value["previewId"].is_u64());
 assert!(h.call(&req("creative.edit",json!({"compositionId":"ungranted","operation":matte("consumer","source","alpha")})),&c).is_err());
 std::fs::remove_dir_all(root).unwrap();
}
