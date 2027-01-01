use aetherflow_headless as af;
use af::{creative::{self,Operation},document::{Document,Time},session::Session};
use std::{collections::BTreeMap,path::PathBuf};
use serde_json::json;
fn fixture()->(Session,creative::Resources,PathBuf){
 let path=PathBuf::from(std::env::var_os("AFS_R78_WAYOBIKAL_TIMER").expect("exact native WAYOBIKAL timer project"));
 let old=af::storage::open(&path).unwrap();let l=old.composition().layers.iter().find(|l|l.id=="clock").unwrap();
 let id=l.source.as_ref().unwrap();let src=af::text::source(&old,id).unwrap();assert!(src.font.ends_with("DIN Alternate Bold.ttf"));assert_eq!(src.size,178.);
 let t=l.tracks.iter().find(|t|t.property==af::text_animation::PROPERTY).unwrap();assert_eq!(t.keys.len(),301);
 let mut d=af::editor::blank();let c=d.composition_mut();c.width=1000;c.height=960;c.duration=Time::new(301,1).unwrap();c.fps=Time::new(24,1).unwrap();
 let l=l.clone();c.layers=vec![l];c.layer_order=vec!["clock".into()];d.assets=vec![old.assets.iter().find(|a|a.id==*id).unwrap().clone()];d.extensions.insert(af::text::EXT.into(),json!({id.clone():src}));
 for f in ["live-text.v1","project-items.v1","media-sources.v1","transform-2d.v1","eased-tracks.v1",af::text_animation::FEATURE]{af::editor::feature(&mut d,f);}
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-character-baseline-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 let font=PathBuf::from("/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf").canonicalize().unwrap();
 let r=creative::Resources::new(&root,BTreeMap::from([("din".into(),font)])).unwrap();
 (Session::new(d).unwrap(),r,root)
}
fn layer(s:&Session)->&af::document::Layer{&s.document().composition().layers[0]}
fn style(d:&Document)->af::text::TextSource{af::text::source(d,d.composition().layers[0].source.as_ref().unwrap()).unwrap()}
fn set(s:&mut Session,r:&creative::Resources,map:BTreeMap<usize,f64>)->af::Result<u64>{
 let c=s.document().composition().id.clone();let cmd=creative::commands(s.document(),&c,Operation::TextBaselines{layer:"clock".into(),offsets:map},r)?;s.apply(s.revision(),&cmd)
}
#[test]
fn text_baseline_wire_canonical_json_object_roundtrips(){
 let raw=json!({"kind":"textBaselines","layer":"clock","offsets":{"2":12.0}});
 let op:Operation=serde_json::from_value(raw.clone()).unwrap();
 assert!(matches!(&op,Operation::TextBaselines{layer,offsets} if layer=="clock"&&offsets==&BTreeMap::from([(2,12.)])));
 assert_eq!(serde_json::to_value(op).unwrap(),raw);
 assert!(serde_json::from_value::<Operation>(json!({"kind":"textBaselines","layer":"clock","offsets":{}})).is_ok());
 for key in ["02","-1","+2"," 2","2.0","NaN","184467440737095516160"]{
  let offsets=json!({(key):12.});assert!(serde_json::from_value::<Operation>(json!({"kind":"textBaselines","layer":"clock","offsets":offsets})).is_err(),"{key}");
 }
 for offsets in [json!({"2":513}),json!({"2":"12"}),json!({"2":null})]{
  assert!(serde_json::from_value::<Operation>(json!({"kind":"textBaselines","layer":"clock","offsets":offsets})).is_err());
 }
}
/// Actual model-facing MCP JSON-RPC tool over authenticated local TCP and
/// native owner prepare/commit. The GPU is needed only for exact evidence.
fn tcp_set(s:&mut Session,r:creative::Resources,root:&std::path::Path,commit:bool){
 use af::capabilities::{dispatch::Grant,ipc::{Remote,Server as Ipc},live::Host};
 use std::time::{Duration,Instant};
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let comp=s.document().composition().id.clone();let sid=s.session_id();let rev=s.revision();
 let mut grant=Grant::read_only(s,&[comp.clone()]).unwrap();grant.allow_persistent_previews(s).unwrap();
 grant.allow_creative(s,&[comp.clone()],r,false).unwrap();grant.allow_task_commit(s).unwrap();
 let mut host=Host::default();let client=host.connect(s,grant).unwrap();let ep=root.join("connection.json");
 let ipc=Ipc::start(client,&ep,sid).unwrap();let remote=Remote::load(&ep).unwrap();let(tx,rx)=std::sync::mpsc::channel();
 let task=std::thread::spawn(move||{
  let mut m=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
  let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"native countdown wire fixture","version":"1"},"capabilities":{}}})).unwrap()).unwrap();
  assert!(v.get("error").is_none(),"{v}");assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
  let mut tool=|name:&str,args:serde_json::Value|{let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap()).unwrap();assert_eq!(v["result"]["isError"],false,"{v}");v["result"]["structuredContent"].clone()};
  let catalog=tool("creative.operations",json!({"sessionId":sid,"expectedRevision":rev,"arguments":{"kinds":["textBaselines"]}}));
  assert_eq!(catalog["selectedKinds"],json!(["textBaselines"]));
  assert!(catalog["operationSchema"]["oneOf"][0]["properties"]["offsets"]["description"].as_str().unwrap().contains("{\"2\":12}"));
  assert!(catalog["workflowGuidance"]["routes"].as_array().unwrap().iter().any(|r|r["operations"]==json!(["textBaselines"])&&r["constraints"].as_str().unwrap().contains("Do not reconstruct text")));
  let t=Instant::now();
  let p=tool("creative.edit",json!({"sessionId":sid,"expectedRevision":rev,"arguments":{"compositionId":comp,"operation":{"kind":"textBaselines","layer":"clock","offsets":{"2":12.0}}}}));
  let preview=p["previewId"].as_u64().expect("actual native prepared baseline edit");eprintln!("auth TCP native textBaselines prepare {:.3}ms",t.elapsed().as_secs_f64()*1000.);
  if commit{
   tool("design.diagnostics",json!({"sessionId":sid,"expectedRevision":rev,"previewId":preview,"arguments":{"compositionId":comp,"frames":[0]}}));
   let job=tool("aetherflow.render",json!({"sessionId":sid,"expectedRevision":rev,"previewId":preview,"compositionId":comp,"frames":[0],"divisor":1}))["jobId"].as_u64().unwrap();
   let start=Instant::now();loop{let sc=tool("aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));if sc["status"]=="complete"{assert_eq!(sc["frames"][0]["previewId"],preview);assert_eq!(sc["frames"][0]["width"],1000);assert_eq!(sc["frames"][0]["height"],960);assert_ne!(sc["frames"][0]["previewQuality"],"interactive-native-reduced");break;}assert_eq!(sc["status"],"running","{sc}");assert!(start.elapsed()<Duration::from_secs(45));std::thread::sleep(Duration::from_millis(10));}
   tool("aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":rev,"previewId":preview,"action":"commit","label":"Raise only countdown colon"}));
  }else{tool("aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":rev,"previewId":preview,"action":"discard"}));}
  tx.send(()).unwrap();
 });
 let t=Instant::now();loop{host.poll_mut(s);match rx.try_recv(){Ok(())=>break,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(t.elapsed()<Duration::from_secs(60));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}
 task.join().unwrap();drop(ipc);
 assert_eq!(s.revision(),rev+u64::from(commit));
}
#[test]
#[ignore="CPU actual local 301-key timer authenticated TCP model-facing prepare and discard"]
fn actual_timer_text_baseline_mcp_wire_prepares_without_gpu(){
 let(mut s,r,root)=fixture();let before=s.document().clone();tcp_set(&mut s,r,&root,false);assert_eq!(s.document(),&before);std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn exact_native_character_slot_style_remap_not_whole_text(){
 let mut t=af::text::TextSource{content:"05:00".into(),baseline_offsets:BTreeMap::from([(2,12.)]),..Default::default()};
 assert!(t.valid_baselines());t.set_content("04:59".into());assert_eq!(t.baseline_offsets,BTreeMap::from([(2,12.)]));t.set_content("04-59".into());assert!(t.baseline_offsets.is_empty());
 let mut t=af::text::TextSource{content:"A\u{301}B".into(),baseline_offsets:BTreeMap::from([(1,10.)]),..Default::default()};assert!(!t.valid_baselines());t.baseline_offsets=BTreeMap::from([(2,10.)]);assert!(t.valid_baselines());
}
#[test]
#[ignore="CPU actual local authored 301-key DIN timer"]
fn native_baseline_authoring_preserves_all_301_keys_and_text_source_frame(){
 let (mut s,r,root)=fixture();let before=s.document().clone();let old=layer(&s).clone();let base=style(&before);
 set(&mut s,&r,BTreeMap::from([(2,12.)])).unwrap();let shifted=s.document().clone();assert_eq!(layer(&s).tracks,old.tracks);assert_eq!(layer(&s).name,old.name);assert_eq!(layer(&s).size,old.size);assert_eq!(layer(&s).position,old.position);assert_eq!(layer(&s).transform,old.transform);
 assert_eq!(style(&shifted).baseline_offsets,BTreeMap::from([(2,12.)]));assert!(shifted.required_features.iter().any(|f|f==af::text::BASELINE_FEATURE));
 for n in 0..=300{let word=format!("{:02}:{:02}",(300-n)/60,(300-n)%60);let t=Time::new(n,1).unwrap();assert_eq!(af::text_animation::authored_at(&shifted,layer(&s),t).unwrap(),word);
  let mut a=base.clone();a.set_content(word.clone());let mut b=style(&shifted);b.set_content(word);assert_eq!(b.baseline_offsets,BTreeMap::from([(2,12.)]));
  let (aa,sz)=af::text::outlined_text_with_size(&a,1000,960).unwrap();let(bb,s2)=af::text::outlined_text_with_size(&b,1000,960).unwrap();assert_eq!(sz,s2);assert_ne!(aa,bb);
 }
 let rev=s.revision();assert!(set(&mut s,&r,BTreeMap::from([(2,512.)])).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&shifted);
 assert_eq!(Document::parse(&shifted.serialize().unwrap()).unwrap(),shifted);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&shifted);
 set(&mut s,&r,BTreeMap::new()).unwrap();assert!(style(s.document()).baseline_offsets.is_empty());assert_eq!(layer(&s).tracks,old.tracks);
 std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore="exclusive actual native GPU; compare digits and selected colon pixel location"]
fn actual_timer_baseline_only_moves_colon_native_pixels(){
 let(mut s,r,root)=fixture();let original=s.document().clone();tcp_set(&mut s,r,&root,true);let shifted=s.document().clone();
 assert_eq!(layer(&s).tracks,original.composition().layers[0].tracks);assert_eq!(style(&shifted).baseline_offsets,BTreeMap::from([(2,12.)]));assert_eq!(layer(&s).tracks.iter().find(|t|t.property==af::text_animation::PROPERTY).unwrap().keys.len(),301);
 assert_eq!(Document::parse(&shifted.serialize().unwrap()).unwrap(),shifted);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&shifted);
 let draw=|d:&Document,t:Time|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
 for n in [0,1,59,60,61,119,120,180,239,299,300]{
  let t=Time::new(n,1).unwrap();let a=draw(&original,t);let b=draw(&shifted,t);let l=&original.composition().layers[0];
  let mut draft=style(&original);draft.set_content(af::text_animation::authored_at(&original,l,t).unwrap());
  let carets=af::text::edit_carets(&draft,1000,960).unwrap();let (offset,_)=af::text_animation::layout_at(&original,l,t).unwrap();
  // Actual isolated rendered glyph silhouettes separated by original 20px
  // tracking. Locate five independent native column runs; third is colon.
  let mut runs=vec![];let mut start=None;
  for x in 0..=1000usize{
   let ink=x<1000&&(0..960usize).any(|y|a.pixels[y*1000+x][3]>0.01);
   if ink&&start.is_none(){start=Some(x);}else if !ink{if let Some(v)=start.take(){runs.push((v,x));}}
  }
  let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();
  eprintln!("timer {n}: carets {:?}, origin {:?}, runs {:?}, changed {changed}",carets.iter().map(|c|c.x).collect::<Vec<_>>(),offset,runs);
  assert_eq!(runs.len(),5,"actual separate DIN glyphs");assert!(changed>0);
  let lo=runs[2].0.saturating_sub(1);let hi=(runs[2].1+1).min(1000);
  let(mut ba,mut bb,mut wa,mut wb)=(0f64,0f64,0f64,0f64);
  for y in 0..960usize{for x in 0..1000usize{
   let i=y*1000+x;let pa=a.pixels[i];let pb=b.pixels[i];
   if x<lo||x>=hi{assert_eq!(pa,pb,"neighbor digit changed n={n} {x},{y}");}
   else{let aa=f64::from(pa[3]);let ab=f64::from(pb[3]);ba+=aa*y as f64;bb+=ab*y as f64;wa+=aa;wb+=ab;}
  }}
  assert!(wa>0.&&wb>0.);let scale=af::parenting::world(&original,l,t).unwrap()[3];assert!((ba/wa-bb/wb-12.*scale).abs()<0.8,"colon shift wrong {n}");
 }
 std::fs::remove_dir_all(root).unwrap();
}
