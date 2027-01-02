use aetherflow_headless as af;
use af::{capabilities::{control::{Endpoint,Request},dispatch::{Grant,Invocation},ipc::{Remote,Server},live::Host},session::Session};
use serde_json::json;
use std::{sync::atomic::AtomicBool,time::{Duration,Instant}};
#[test]
#[ignore="exclusive actual Metal; exact persistent native owner scratch artifact and accepted GPU witness"]
fn accepted_native_frame_matches_commit_and_retires_on_revision_change(){
 let mut d=af::editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;
 let comp=d.composition().id.clone();let mut s=Session::new(d).unwrap();let sid=s.session_id();let rev=s.revision();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-accepted-preview-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_persistent_previews(&s).unwrap();g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();
 let ep=root.join("connection.json");let mut h=Host::default();h.set_view(&s,0,vec![],None);h.set_authored_viewer(&s,0,1,true);let client=h.connect(&s,g).unwrap();let server=Server::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();let (tx,rx)=std::sync::mpsc::channel();
 let thread=std::thread::spawn(move||{
   let cancel=AtomicBool::new(false);let req=|cap:&str,args:serde_json::Value,p|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args},preview:p};
   let prep=remote.execute(&req("creative.edit",json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"native","createName":"Native cube","actions":[{"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},{"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[100,0]},{"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}]}}}),None),&cancel).unwrap();let p=prep.value["previewId"].as_u64().unwrap();
   let render=Request::RenderArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:1};
   let out=remote.execute(&render,&cancel).unwrap();let png=af::capabilities::preview_artifact::decode(out.value["artifact"].clone(),&cancel).unwrap();
   assert_eq!(out.value["exactNativeFrameReused"],false);
   let repeated=remote.execute(&render,&cancel).unwrap();
   assert_eq!(repeated.value["exactNativeFrameReused"],true);
   assert_eq!(repeated.value["renderWallMs"],0.0);
   assert_eq!(af::capabilities::preview_artifact::decode(repeated.value["artifact"].clone(),&cancel).unwrap(),png);
   eprintln!("exact repeated scratch: native {}ms, retrieval {}ms; actual GPU render skipped",out.value["renderWallMs"],repeated.value["exactRetrievalWallMs"]);
   remote.execute(&req("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&cancel).unwrap();remote.execute(&Request::Commit{session:sid,revision:rev,preview:p,label:"Accepted preview".into()},&cancel).unwrap();tx.send(png).unwrap();
 });
 let start=Instant::now();let png=loop{h.poll_mut(&mut s);match rx.try_recv(){Ok(p)=>break p,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};thread.join().unwrap();
 let witness=h.take_accepted_preview().expect("exact source-free persistent witness");assert!(h.take_accepted_preview().is_none());assert!(!witness.matches_owner(&s,0,2));assert!(witness.matches_owner(&s,0,1));let gpu=witness.frame_if_current(s.document(),s.session_id(),s.revision(),0,1,&||false).expect("exact accepted native revision");let cancel=AtomicBool::new(false);
 let bytes=af::export::gpu_image_bytes_profile_tone(&gpu,af::export::ImageFormat::Png8,af::color_finishing::OutputProfile::Legacy,s.document().composition().render_engine.tone_mapping,None,&cancel).unwrap();assert_eq!(bytes,png);
 let direct=af::render::at_time_gpu_preview_cancelable(s.document(),af::document::Time::new(0,1).unwrap(),1,&||false).unwrap();let a=direct.readback_image().unwrap();let b=gpu.readback_image().unwrap();assert_eq!(a.pixels,b.pixels);
 s.undo(s.revision()).unwrap();assert!(!witness.matches_owner(&s,0,1));drop(server);std::fs::remove_dir_all(root).unwrap();
}
