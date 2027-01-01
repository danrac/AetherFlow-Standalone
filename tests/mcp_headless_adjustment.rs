use aetherflow_headless as af;
use af::{capabilities::dispatch::Grant,creative,document::{Document,Time},editor,mcp::Server,session::Session};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},time::{Duration,Instant}};
struct Scratch(PathBuf);
impl Scratch {fn new()->Self{let p=std::env::temp_dir().canonicalize().unwrap().join(format!("r78-headless-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&p).unwrap();Self(p)}}
impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn rpc(s:&mut Server,method:&str,params:Value)->Value{let v=s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();assert!(v.get("error").is_none(),"{v}");v["result"].clone()}
fn call(s:&mut Server,name:&str,args:Value)->Value{rpc(s,"tools/call",json!({"name":name,"arguments":args}))}
fn ok(s:&mut Server,name:&str,args:Value)->Value{let v=call(s,name,args);assert_eq!(v["isError"],false,"{v}");v["structuredContent"].clone()}
fn stock(){let p=PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").expect("exact stock effect fixture"));af::plugin_api::configure_external_effects(p,[af::plugin_api::BUILTIN_SATURATION_ID,af::plugin_api::BUILTIN_EXPOSURE_ID].into_iter().map(str::to_owned).collect()).unwrap();assert!(af::creative::headless_stock_image_effect("saturation"));assert!(af::creative::headless_stock_image_effect("exposure"));}
fn fixture()->Document{
 stock(); let mut d=editor::blank();let c=d.composition_mut();c.width=160;c.height=96;c.layers.clear();c.layer_order.clear();
 let mut art=creative::solid("retained-timer".into(),"Existing animated timer".into(),[130.,40.],[15.,30.],[0.8,0.5,0.2,1.],None);
 art.tracks=vec![serde_json::from_value(json!({"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":1.},{"time":{"num":1,"den":1},"value":0.8}]})).unwrap()];
 let mut guide=creative::solid("reference-guide".into(),"Unmodified guide".into(),[16.,16.],[0.,0.],[0.,1.,0.,1.],None);guide.guide_layer=true;
 c.layer_order=vec![art.id.clone(),guide.id.clone()];c.layers=vec![art,guide];
 editor::feature(&mut d,"transform-2d.v1");editor::feature(&mut d,af::guide_layer::FEATURE);d.validate().unwrap();d
}
fn operation()->Value{json!({"kind":"batch","operations":[
 {"kind":"adjustmentLayer","id":"reference-grade","name":"Reference Grade"},
 {"kind":"layerEffect","layer":"reference-grade","effectId":"grade-saturation","effectKind":"saturation","amount":0.78},
 {"kind":"layerEffect","layer":"reference-grade","effectId":"grade-exposure","effectKind":"exposure","amount":-0.15}
]})}
fn ready(d:Document,root:&Path)->(Server,String,u64){let comp=d.composition().id.clone();let session=Session::new(d).unwrap();let mut g=Grant::read_only(&session,&[comp.clone()]).unwrap();g.allow_creative(&session,&[comp.clone()],creative::Resources::new(root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&session).unwrap();g.allow_save_new(&session,root.join("project.afp")).unwrap();let mut s=Server::with_grant(session,g,"r78Headless").unwrap();rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native headless","version":"1"},"capabilities":{}}));assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());let sid=ok(&mut s,"aetherflow.session",json!({}))["sessionId"].as_u64().unwrap();(s,comp,sid)}
fn prepare(s:&mut Server,comp:&str,sid:u64,op:Value)->Value{call(s,"creative.edit",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":op}}))}
fn verify(d:&Document,initial:&Document){let c=d.composition();assert_eq!(c.layer_order,vec!["retained-timer","reference-grade","reference-guide"]);let l=|id:&str|c.layers.iter().find(|l|l.id==id).unwrap();let expected=initial.composition().layers[0].clone();assert_eq!(l("retained-timer"),&expected);assert_eq!(l("reference-guide"),&initial.composition().layers[1]);assert_eq!(l("reference-grade").kind,"adjustment");assert_eq!(l("reference-grade").effects.len(),2);assert_eq!(l("reference-grade").effects[0].id.as_deref(),Some("grade-saturation"));assert_eq!(c.render_engine,initial.composition().render_engine);assert_eq!(d.assets,initial.assets)}
#[test]
fn native_discovery_and_atomic_prepare_preserves_existing_tracks(){
 let scratch=Scratch::new();let d=fixture();let(mut s,comp,sid)=ready(d.clone(),&scratch.0);let v=ok(&mut s,"creative.operations",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"kinds":["adjustmentLayer","layerEffect","shape","order","batch"]}}));assert!(v["workflowGuidance"]["routes"].as_array().unwrap().len()>=3);
 let t=Instant::now();let r=prepare(&mut s,&comp,sid,operation());assert_eq!(r["isError"],false,"{r}");let preview=r["structuredContent"]["previewId"].as_u64().unwrap();eprintln!("native prepare_ms={:.3}",t.elapsed().as_secs_f64()*1000.);
 ok(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":0,"action":"discard","previewId":preview}));
 assert_eq!(ok(&mut s,"aetherflow.session",json!({}))["revision"],0);
 let resources=creative::Resources::new(&scratch.0,Default::default()).unwrap();let commands=creative::commands(&d,&comp,serde_json::from_value(operation()).unwrap(),&resources).unwrap();let mut owner=Session::new(d.clone()).unwrap();owner.apply(0,&commands).unwrap();verify(owner.document(),&d);let after=owner.document().clone();
 let patch=creative::commands(&after,&comp,serde_json::from_value(json!({"kind":"layerEffect","layer":"reference-grade","effectId":"grade-exposure","amount":-0.25})).unwrap(),&resources).unwrap();owner.apply(1,&patch).unwrap();let before=after.composition().layers.iter().find(|l|l.id=="reference-grade").unwrap();let actual=owner.document().composition().layers.iter().find(|l|l.id=="reference-grade").unwrap();assert_eq!(actual.effects[0],before.effects[0]);assert_eq!(actual.effects[1].amount,-0.25);
 owner.undo(2).unwrap();assert_eq!(owner.document(),&after);owner.undo(3).unwrap();assert_eq!(owner.document(),&d);assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
 for invalid in [json!({"kind":"layerEffect","layer":"reference-guide","effectId":"no","effectKind":"saturation","amount":0.9}),json!({"kind":"layerEffect","layer":"retained-timer","effectId":"no","effectKind":"file-effect"})]{assert_eq!(prepare(&mut s,&comp,sid,invalid)["isError"],true);}
}
#[test]
#[ignore="exclusive actual native render and MCP scratch evidence"]
fn native_grade_actual_preview_commit_undo_exact(){
 let scratch=Scratch::new();let initial=fixture();let(mut s,comp,sid)=ready(initial.clone(),&scratch.0);let t=Instant::now();let p=prepare(&mut s,&comp,sid,operation());assert_eq!(p["isError"],false,"{p}");let preview=p["structuredContent"]["previewId"].as_u64().unwrap();eprintln!("prepare_ms={:.3}",t.elapsed().as_secs_f64()*1000.);
 let t=Instant::now();let job=ok(&mut s,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"compositionId":comp,"frames":[0],"divisor":1}))["jobId"].as_u64().unwrap();loop{let r=ok(&mut s,"aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));if r["status"]=="complete"{break;}assert_eq!(r["status"],"running");assert!(t.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(15));}eprintln!("render_ms={:.3}",t.elapsed().as_secs_f64()*1000.);
 ok(&mut s,"design.diagnostics",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"arguments":{"compositionId":comp,"frames":[0]}}));let t=Instant::now();ok(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":0,"action":"commit","previewId":preview,"label":"Native grade and matte"}));eprintln!("commit_ms={:.3}",t.elapsed().as_secs_f64()*1000.);
 ok(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":1,"action":"save"}));let d=af::storage::open(&scratch.0.join("project.afp")).unwrap();verify(&d,&initial);
 let t=Time::new(0,1).unwrap();let render=|d:&Document|af::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;let before=render(&initial);let after=render(&d);assert_ne!(before,after);assert_eq!(after,render(&d));
 ok(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":1,"action":"undo"}));ok(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":2,"action":"save"}));let restored=af::storage::open(&scratch.0.join("project.afp")).unwrap();assert_eq!(restored,initial);assert_eq!(before,render(&restored));
}
#[test]
#[ignore="exclusive native Metal authenticated TCP command-to-commit witness"]
fn native_headless_tcp_baseline_prepare_artifact_commit_wall_timing(){
 use af::capabilities::{control::{Endpoint,Request},dispatch::{Invocation,Grant},ipc::{Remote,Server as IpcServer},live::Host};
 use std::sync::atomic::AtomicBool;
 let scratch=Scratch::new();let initial=fixture();let mut owner=Session::new(initial.clone()).unwrap();let sid=owner.session_id();let comp=owner.document().composition().id.clone();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&scratch.0,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let mut grant=Grant::read_only(&owner,&[comp.clone()]).unwrap();grant.allow_persistent_previews(&owner).unwrap();grant.allow_creative(&owner,&[comp.clone()],creative::Resources::new(&scratch.0,Default::default()).unwrap(),false).unwrap();grant.allow_task_commit(&owner).unwrap();
 let mut host=Host::default();let client=host.connect(&owner,grant).unwrap();let ep=scratch.0.join("connection.json");let server=IpcServer::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();let (tx,rx)=std::sync::mpsc::channel();
 let thread=std::thread::spawn(move||{
  let cancel=AtomicBool::new(false);
  let req=|cap:&str,args:Value,p|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:cap.into(),arguments:args},preview:p};
  let t=Instant::now();let baseline=remote.execute(&Request::RenderArtifact{session:sid,revision:0,preview:0,composition:comp.clone(),frame:0,divisor:1},&cancel).unwrap();let baseline_bytes=af::capabilities::preview_artifact::decode(baseline.value["artifact"].clone(),&cancel).unwrap();let baseline_ms=t.elapsed().as_secs_f64()*1000.;
  let t=Instant::now();let p=remote.execute(&req("creative.edit",json!({"compositionId":comp,"operation":operation()}),None),&cancel).unwrap();let command_ms=t.elapsed().as_secs_f64()*1000.;let preview=p.value["previewId"].as_u64().unwrap();let prep_ms=p.value["nativePrepareWallMs"].as_f64().expect("owner prepare metric");
  let t=Instant::now();let draft=remote.execute(&Request::RenderArtifact{session:sid,revision:0,preview,composition:comp.clone(),frame:0,divisor:1},&cancel).unwrap();let draft_bytes=af::capabilities::preview_artifact::decode(draft.value["artifact"].clone(),&cancel).unwrap();let artifact_ms=t.elapsed().as_secs_f64()*1000.;assert_ne!(draft_bytes,baseline_bytes);
  remote.execute(&req("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(preview)),&cancel).unwrap();let t=Instant::now();let commit=remote.execute(&Request::Commit{session:sid,revision:0,preview,label:"Native reference grade".into()},&cancel).unwrap();let commit_ms=t.elapsed().as_secs_f64()*1000.;let owner_commit=commit.value["nativeCommitWallMs"].as_f64().expect("owner commit metric");
  eprintln!("native_tcp baseline={baseline_ms:.3}ms command_roundtrip={command_ms:.3}ms native_prepare={prep_ms:.3}ms artifact_roundtrip={artifact_ms:.3}ms native_render={}ms encode={}ms commit_roundtrip={commit_ms:.3}ms native_commit={owner_commit:.3}ms",draft.value["renderWallMs"],draft.value["encodeWallMs"]);
  tx.send((baseline_bytes,draft_bytes)).unwrap();
 });
 let t=Instant::now();let (baseline,draft)=loop{host.poll_mut(&mut owner);match rx.try_recv(){Ok(v)=>break v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(t.elapsed()<Duration::from_secs(60));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};thread.join().unwrap();verify(owner.document(),&initial);let cancel=AtomicBool::new(false);
 let png=|d:&Document|{let gpu=af::render::at_time_gpu_preview_cancelable(d,Time::new(0,1).unwrap(),1,&||false).unwrap();af::export::gpu_image_bytes_profile_tone(&gpu,af::export::ImageFormat::Png8,af::color_finishing::OutputProfile::Legacy,d.composition().render_engine.tone_mapping,None,&cancel).unwrap()};
 assert_eq!(png(owner.document()),draft);let t=Instant::now();owner.undo(owner.revision()).unwrap();eprintln!("native_undo_ms={:.3}",t.elapsed().as_secs_f64()*1000.);assert_eq!(owner.document(),&initial);assert_eq!(png(owner.document()),baseline);drop(server);
}
#[test]
fn disabled_stock_effect_refused_before_native_prepare(){
 let scratch=Scratch::new();let initial=fixture();
 af::plugin_api::configure_external_effects(PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap()),Default::default()).unwrap();
 assert!(!af::creative::headless_stock_image_effect("saturation"));
 let(mut s,comp,sid)=ready(initial,&scratch.0);
 let r=prepare(&mut s,&comp,sid,operation());assert_eq!(r["isError"],true,"{r}");assert_eq!(ok(&mut s,"aetherflow.session",json!({}))["revision"],0);
}
