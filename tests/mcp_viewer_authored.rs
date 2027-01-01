use aetherflow_headless as af;
use af::{capabilities::{control::{Headless,Request},dispatch::{Grant,Invocation}},session::Session};
use serde_json::json;
use std::sync::atomic::AtomicBool;
fn operation()->serde_json::Value{
 json!({"kind":"shape","id":"accepted","name":"Accepted shape","size":[20.,15.],"position":[32.,26.],"color":[0.2,0.7,0.3,1.]})
}
#[test]
fn explicit_viewer_authored_rejects_headless_without_actual_owner_policy_before_gpu(){
 let d=af::editor::blank();let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let sid=s.session_id();let rev=s.revision();
 let root=std::env::temp_dir().canonicalize().unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();
 g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();let mut local=Headless::new(s,g).unwrap();
 let cancel=AtomicBool::new(false);let p=local.call(&Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:"creative.edit".into(),arguments:json!({"compositionId":comp,"operation":operation()})},preview:None},&cancel).unwrap().value["previewId"].as_u64().unwrap();
 let result=local.call(&Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp,frame:0,divisor:2},&cancel);
 assert_eq!(result.err().unwrap().code,"VIEWER_DEMAND_MISMATCH");
}
#[test]
#[ignore="exclusive native GPU actual authenticated MCP model-facing viewerAuthored intent"]
fn native_mcp_viewer_authored_half_commit_and_exact_owner_witness(){
 use af::capabilities::{ipc::{Remote,Server as Ipc},live::Host};
 use std::time::{Duration,Instant};
 let mut d=af::editor::blank();d.composition_mut().width=96;d.composition_mut().height=64;
 let comp=d.composition().id.clone();let mut owner=Session::new(d).unwrap();let sid=owner.session_id();let rev=owner.revision();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("native-mcp-viewer-authored-{}",uuid::Uuid::new_v4()));
 std::fs::create_dir(&root).unwrap();#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let mut g=Grant::read_only(&owner,&[comp.clone()]).unwrap();g.allow_persistent_previews(&owner).unwrap();g.allow_creative(&owner,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&owner).unwrap();
 let mut host=Host::default();host.set_view(&owner,0,vec![],None);host.set_authored_viewer(&owner,0,2,true);
 let client=host.connect(&owner,g).unwrap();let ep=root.join("connection.json");let ipc=Ipc::start(client,&ep,sid).unwrap();let remote=Remote::load(&ep).unwrap();let(tx,rx)=std::sync::mpsc::channel();
 let worker=std::thread::spawn(move||{
  let mut m=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
  let mut rpc=|method:&str,params:serde_json::Value|{let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();assert!(v.get("error").is_none(),"{v}");v["result"].clone()};
  rpc("initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"authored viewer fixture","version":"1"},"capabilities":{}}));drop(rpc);assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
  let mut tool=|name:&str,args:serde_json::Value|{let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap()).unwrap();assert_eq!(v["result"]["isError"],false,"{v}");v["result"].clone()};
  let context=tool("aetherflow.session",json!({}));assert_eq!(context["structuredContent"]["authoredViewerDemand"]["divisor"],2);
  let p=tool("creative.edit",json!({"sessionId":sid,"expectedRevision":rev,"arguments":{"compositionId":comp,"operation":operation()}}))["structuredContent"]["previewId"].as_u64().unwrap();
  tool("design.diagnostics",json!({"sessionId":sid,"expectedRevision":rev,"previewId":p,"arguments":{"compositionId":comp,"frames":[0]}}));
  let job=tool("aetherflow.render",json!({"sessionId":sid,"expectedRevision":rev,"previewId":p,"compositionId":comp,"frames":[0],"divisor":2,"intent":"viewerAuthored"}))["structuredContent"]["jobId"].as_u64().unwrap();
  let t=Instant::now();loop{let result=tool("aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));let sc=&result["structuredContent"];if sc["status"]=="complete"{assert_eq!(sc["frames"][0]["previewQuality"],"viewer-authored");assert_eq!(sc["frames"][0]["commitEvidence"],true);assert_eq!(sc["frames"][0]["width"],48);assert!(result["content"].as_array().unwrap().iter().any(|c|c["type"]=="image"));break;}assert_eq!(sc["status"],"running");assert!(t.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(10));}
  tool("aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":rev,"previewId":p,"action":"commit","label":"MCP accepted Viewer authored"}));tx.send(()).unwrap();
 });
 let start=Instant::now();loop{host.poll_mut(&mut owner);match rx.try_recv(){Ok(())=>break,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(45));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}
 worker.join().unwrap();let witness=host.take_accepted_preview().expect("actual native owner received exact authored frame");assert!(witness.matches_owner(&owner,0,2));assert!(!witness.matches_owner(&owner,0,4));
 drop(ipc);std::fs::remove_dir_all(root).unwrap();
}
