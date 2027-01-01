use aetherflow_headless as af;
use af::{capabilities::{control::{Headless,Request},dispatch::{Grant,Invocation}},session::Session};
use serde_json::json;
use std::sync::atomic::AtomicBool;
#[test]
fn explicit_interactive_refuses_ineligible_before_gpu(){
 let doc=af::editor::blank();let c=AtomicBool::new(false);let t=af::document::Time::new(0,1).unwrap();
 assert_eq!(af::render::at_time_gpu_interactive_preview_cancelable(&doc,t,4,&||false).err().unwrap().code,"UNSUPPORTED_INTERACTIVE_PREVIEW");
 assert_eq!(af::render::at_time_gpu_interactive_preview_cancelable(&doc,t,1,&||false).err().unwrap().code,"INVALID_ARGUMENTS");
 let req=af::capabilities::control::read_live_command(&b"{\"action\":\"renderInteractiveArtifact\",\"session\":1,\"revision\":0,\"preview\":0,\"composition\":\"comp-001\",\"frame\":0,\"divisor\":4}"[..]).unwrap();assert!(matches!(req,Request::RenderInteractiveArtifact{divisor:4,..}));c.store(true,std::sync::atomic::Ordering::Release);
 assert_eq!(af::render::at_time_gpu_interactive_preview_cancelable(&doc,t,4,&||c.load(std::sync::atomic::Ordering::Acquire)).err().unwrap().code,"RENDER_SUPERSEDED");
}
#[test]
#[ignore="exclusive actual native Metal"]
fn interactive_artifact_native_reduced_does_not_satisfy_exact_commit(){
 let(mut d,id)=af::primitives::add(&af::editor::blank(),"cube").unwrap();d.composition_mut().width=320;d.composition_mut().height=240;d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position=[160.,120.,0.];
 let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let sid=s.session_id();let rev=s.revision();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();let root=std::env::temp_dir().canonicalize().unwrap();g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();let mut local=Headless::new(s,g).unwrap();let cancel=AtomicBool::new(false);
 let req=|cap:&str,args:serde_json::Value,p|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args},preview:p};
 let prep=local.call(&req("creative.edit",json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"native","createName":"Native cube","actions":[{"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},{"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[100,0]},{"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}]}}}),None),&cancel).unwrap();let p=prep.value["previewId"].as_u64().unwrap();
 let out=local.call(&Request::RenderInteractiveArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:4},&cancel).unwrap();assert_eq!(out.value["width"],80);assert_eq!(out.value["height"],60);assert_eq!(out.value["previewQuality"],"interactive-native-reduced");assert_eq!(out.value["commitEvidence"],false);let png=af::capabilities::preview_artifact::decode(out.value["artifact"].clone(),&cancel).unwrap();assert!(png.len()>100);
 local.call(&req("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&cancel).unwrap();let commit=Request::Commit{session:sid,revision:rev,preview:p,label:"Qualified draft".into()};assert_eq!(local.call(&commit,&cancel).err().unwrap().code,"CREATIVE_VALIDATION_REQUIRED");
 let ordinary=local.call(&Request::RenderArtifact{session:sid,revision:rev,preview:p,composition:comp,frame:0,divisor:1},&cancel).unwrap();assert_eq!(ordinary.value["width"],320);assert_eq!(local.call(&commit,&cancel).unwrap().value["revision"],rev+1);
}

#[test]
#[ignore="exclusive actual native Metal and recovered authorized AFP via AF_INTERACTIVE_PROJECT"]
fn actual_recovered_tcp_interactive_quarter_half_and_exact_baseline(){
 use af::capabilities::{control::Endpoint,ipc::{Remote,Server as Ipc},live::Host};use std::{path::PathBuf,time::{Duration,Instant}};
 let project=PathBuf::from(std::env::var_os("AF_INTERACTIVE_PROJECT").unwrap());let original=std::fs::read(&project).unwrap();let doc=af::storage::open(&project).unwrap();af::plugin_api::configure_external_effects_from_user_preferences().unwrap();let mut session=Session::new(doc.clone()).unwrap();let comp=doc.composition().id.clone();let sid=session.session_id();let rev=session.revision();
 let mut g=Grant::read_only(&session,&[comp.clone()]).unwrap();g.allow_persistent_previews(&session).unwrap();let mut host=Host::default();let client=host.connect(&session,g).unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-interactive-native-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let ep=root.join("connection.json");let ipc=Ipc::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();let (tx,rx)=std::sync::mpsc::channel();
 let worker=std::thread::spawn(move||{
  let cancel=AtomicBool::new(false);let mut prior=std::collections::BTreeMap::new();
  for divisor in [4u32,2,4,2]{let t=Instant::now();let x=remote.execute(&Request::RenderInteractiveArtifact{session:sid,revision:rev,preview:0,composition:comp.clone(),frame:0,divisor},&cancel).unwrap();let artifact=af::capabilities::preview_artifact::decode(x.value["artifact"].clone(),&cancel).unwrap();assert_eq!(x.value["width"],1920/divisor);assert_eq!(x.value["height"],1080/divisor);assert_eq!(x.value["previewQuality"],"interactive-native-reduced");assert_eq!(x.value["commitEvidence"],false);if let Some(old)=prior.insert(divisor,artifact.clone()){assert_eq!(old,artifact);}
   eprintln!("interactive TCP divisor{divisor}: command {:.2}ms, native {:.2}ms, PNG {} bytes",t.elapsed().as_secs_f64()*1e3,x.value["renderWallMs"].as_f64().unwrap(),artifact.len());}
  for divisor in [4u32,2]{let t=Instant::now();let x=remote.execute(&Request::RenderArtifact{session:sid,revision:rev,preview:0,composition:comp.clone(),frame:0,divisor},&cancel).unwrap();let exact=af::capabilities::preview_artifact::decode(x.value["artifact"].clone(),&cancel).unwrap();assert_eq!(x.value["width"],1920/divisor);assert!(x.value.get("previewQuality").is_none());assert_ne!(exact,prior[&divisor]);eprintln!("ordinary exact TCP divisor{divisor}: command {:.2}ms, native {:.2}ms",t.elapsed().as_secs_f64()*1e3,x.value["renderWallMs"].as_f64().unwrap());}
  assert!(remote.execute(&Request::RenderInteractiveArtifact{session:sid,revision:rev+1,preview:0,composition:comp.clone(),frame:0,divisor:4},&cancel).is_err());assert!(remote.execute(&Request::RenderInteractiveArtifact{session:sid,revision:rev,preview:0,composition:"denied".into(),frame:0,divisor:4},&cancel).is_err());
  // Actual standard model-tool adapter over the same authenticated owner.
  let mut m=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
  let mut rpc=|method:&str,params:serde_json::Value|{let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();assert!(v.get("error").is_none(),"{v}");v["result"].clone()};
  rpc("initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"interactive actual fixture","version":"1"},"capabilities":{}}));drop(rpc);assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
  let mut tool=|name:&str,args:serde_json::Value|{let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap()).unwrap();assert_eq!(v["result"]["isError"],false,"{v}");v["result"].clone()};
  let begin=Instant::now();let job=tool("aetherflow.render",json!({"sessionId":sid,"expectedRevision":rev,"compositionId":comp,"frames":[0],"divisor":4,"intent":"interactive"}))["structuredContent"]["jobId"].as_u64().unwrap();loop{let out=tool("aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));let sc=&out["structuredContent"];if sc["status"]=="complete"{assert_eq!(sc["frames"][0]["previewQuality"],"interactive-native-reduced");assert_eq!(sc["frames"][0]["commitEvidence"],false);assert!(out["content"].as_array().unwrap().iter().any(|c|c["type"]=="image"));eprintln!("actual MCP tool interactive Quarter {:.2}ms",begin.elapsed().as_secs_f64()*1e3);break;}assert_eq!(sc["status"],"running");assert!(begin.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(15));}
  tx.send(()).unwrap();
 });
 let start=Instant::now();loop{host.poll_mut(&mut session);match rx.try_recv(){Ok(())=>break,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(120));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}
 worker.join().unwrap();drop(ipc);assert_eq!(session.revision(),rev);assert_eq!(std::fs::read(&project).unwrap(),original);assert_eq!(session.document(),&doc);std::fs::remove_dir_all(root).unwrap();
}
