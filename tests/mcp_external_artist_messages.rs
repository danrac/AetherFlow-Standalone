use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::Status,ipc::{Remote,Server as Ipc},live::Host};
use serde_json::{json,Value};
use std::{sync::mpsc,time::{Duration,Instant}};
fn rpc(m:&mut af::mcp::Server,method:&str,params:Value)->Value{
 let v=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();
 assert!(v.get("error").is_none(),"{v}");v["result"].clone()
}
fn tool(m:&mut af::mcp::Server,name:&str,args:Value)->Value{
 let v=rpc(m,"tools/call",json!({"name":name,"arguments":args}));
 assert_eq!(v["isError"],false,"{v}");v["structuredContent"].clone()
}
fn initialize(m:&mut af::mcp::Server){
 rpc(m,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"explicit assistant mailbox fixture","version":"1"},"capabilities":{}}));
 assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
}
#[test]
fn headless_never_offers_or_accepts_artist_message_mailbox(){
 let mut m=af::mcp::Server::new(af::session::Session::new(af::editor::blank()).unwrap()).unwrap();initialize(&mut m);
 let list=rpc(&mut m,"tools/list",json!({}));assert!(!list["tools"].as_array().unwrap().iter().any(|t|t["name"]=="aetherflow.assistantMessages"));
 let denied=m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"aetherflow.assistantMessages","arguments":{"action":"register"}}})).unwrap()).unwrap();
 assert_eq!(denied["error"]["code"],-32602);assert_eq!(denied["error"]["message"],"Unknown or unauthorized tool");
}
#[test]
fn actual_authenticated_mcp_artist_prompt_poll_reply_without_document_mutation(){
 let mut owner=af::session::Session::new(af::editor::blank()).unwrap();let original=owner.document().clone();let sid=owner.session_id();let revision=owner.revision();let comp=owner.document().composition().id.clone();
 let mut host=Host::default();let grant=Grant::read_only(&owner,&[comp.clone()]).unwrap();let client=host.connect(&owner,grant).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("assistant-mailbox-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();let remote=Remote::load(&ep).unwrap();
 let (progress,events)=mpsc::channel();let (go,wait)=mpsc::channel();
 let t=std::thread::spawn(move||{
  let mut m=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();initialize(&mut m);
  assert!(rpc(&mut m,"tools/list",json!({}))["tools"].as_array().unwrap().iter().any(|t|t["name"]=="aetherflow.assistantMessages"));
  assert_eq!(tool(&mut m,"aetherflow.assistantMessages",json!({"action":"register"}))["status"],"registered");progress.send(0).unwrap();wait.recv().unwrap();
  assert_eq!(tool(&mut m,"aetherflow.assistantMessages",json!({"action":"poll"}))["status"],"waiting");progress.send(1).unwrap();wait.recv().unwrap();
  let v=tool(&mut m,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(v["status"],"accepted");assert_eq!(v["new"],true);assert_eq!(v["text"],"Please brighten just the doorway.");assert_eq!(v["originRevision"],revision);assert_eq!(v["compositionId"],comp);
  let again=tool(&mut m,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(again["promptId"],v["promptId"]);assert_eq!(again["new"],false);
  progress.send(2).unwrap();wait.recv().unwrap();
  assert_eq!(tool(&mut m,"aetherflow.assistantMessages",json!({"action":"reply","promptId":v["promptId"],"text":"I can inspect that light first."}))["status"],"replied");progress.send(3).unwrap();
 });
 let mut step=|want:u8,host:&mut Host,owner:&mut af::session::Session|{
  let start=Instant::now();loop{host.poll_mut(owner);match events.try_recv(){Ok(x)=>{assert_eq!(x,want);break;},Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(5));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}
 };
 step(0,&mut host,&mut owner);assert_eq!(host.external_prompt_status(&owner),Status::Unavailable,"registration alone does not enable Send");assert!(host.send_external_prompt(&owner,"Not waiting".into()).is_err());go.send(()).unwrap();
 step(1,&mut host,&mut owner);assert_eq!(host.external_prompt_status(&owner),Status::Ready);host.send_external_prompt(&owner,"Please brighten just the doorway.".into()).unwrap();assert_eq!(host.external_prompt_status(&owner),Status::Pending);assert!(host.send_external_prompt(&owner,"Must not overwrite".into()).is_err());go.send(()).unwrap();
 step(2,&mut host,&mut owner);assert_eq!(host.external_prompt_status(&owner),Status::Accepted);go.send(()).unwrap();
 step(3,&mut host,&mut owner);t.join().unwrap();assert_eq!(host.external_prompt_status(&owner),Status::Replied);assert_eq!(host.take_external_prompt_terminal(&owner),Some(Some("I can inspect that light first.".into())));assert_eq!(host.take_external_prompt_terminal(&owner),None);
 assert_eq!(owner.revision(),revision);assert_eq!(owner.document(),&original);host.disconnect(id);assert_eq!(host.external_prompt_status(&owner),Status::Unavailable);
 drop(server);std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn native_owner_rejects_other_clients_stale_drafts_and_cancelled_replies(){
 use af::capabilities::{external_prompts::ClientAction,live::Response};
 let mut owner=af::session::Session::new(af::editor::blank()).unwrap();let sid=owner.session_id();let comp=owner.document().composition().id.clone();let mut host=Host::default();
 let one=host.connect(&owner,Grant::read_only(&owner,&[comp.clone()]).unwrap()).unwrap();
 let two=host.connect(&owner,Grant::read_only(&owner,&[comp]).unwrap()).unwrap();host.attach_external_prompt(one.id(),&owner).unwrap();
 let a=uuid::Uuid::new_v4().to_string();let b=uuid::Uuid::new_v4().to_string();
 let invoke=|h:&mut Host,s:&mut af::session::Session,c:&af::capabilities::live::Client,adapter:&str,action|{
  let r=c.external_prompt(sid,adapter.into(),action).unwrap();h.poll_mut(s);r.try_recv().unwrap()
 };
 assert!(invoke(&mut host,&mut owner,&two,&b,ClientAction::Register).is_err());
 assert!(invoke(&mut host,&mut owner,&one,&a,ClientAction::Register).is_ok());
 assert!(invoke(&mut host,&mut owner,&one,&b,ClientAction::Register).is_err());
 assert!(invoke(&mut host,&mut owner,&one,&a,ClientAction::Poll).is_ok());
 host.send_external_prompt(&owner,"Only this exact original revision.".into()).unwrap();
 let mut doc=owner.document().clone();doc.composition_mut().width+=1;owner.apply(owner.revision(),&[af::session::Command::ReplaceDocument{document:doc}]).unwrap();
 assert_eq!(host.external_prompt_status(&owner),Status::Cancelled);
 let Response::Inspected(v)=invoke(&mut host,&mut owner,&one,&a,ClientAction::Poll).unwrap()else{panic!("prompt state")};assert_eq!(v["status"],"waiting");assert!(v.get("text").is_none());assert_eq!(host.take_external_prompt_terminal(&owner),Some(None));
 host.send_external_prompt(&owner,"Next message.".into()).unwrap();
 let Response::Inspected(v)=invoke(&mut host,&mut owner,&one,&a,ClientAction::Poll).unwrap()else{panic!("prompt state")};
 host.cancel_external_prompt();let id=v["promptId"].as_str().unwrap().to_owned();
 assert!(invoke(&mut host,&mut owner,&one,&a,ClientAction::Reply{prompt_id:id,text:"Too late".into()}).is_err());
 assert_eq!(host.take_external_prompt_terminal(&owner),Some(None));host.disconnect(one.id());assert_eq!(host.external_prompt_status(&owner),Status::Unavailable);
}

#[test]
fn actual_mcp_fresh_assistant_receives_only_explicit_bounded_resume_context(){
 use af::capabilities::external_prompts::{HistoryMessage,HistoryRole};
 let mut owner=af::session::Session::new(af::editor::blank()).unwrap();let original=owner.document().clone();let sid=owner.session_id();let comp=owner.document().composition().id.clone();
 let mut host=Host::default();let client=host.connect(&owner,Grant::read_only(&owner,&[comp]).unwrap()).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("resume-mailbox-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();
 let (tx,rx)=mpsc::channel();let(go,wait)=mpsc::channel();let remote=Remote::load(&ep).unwrap();let fresh=Remote::load(&ep).unwrap();
 let t=std::thread::spawn(move||{
  let mut a=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();initialize(&mut a);
  tool(&mut a,"aetherflow.assistantMessages",json!({"action":"register"}));tool(&mut a,"aetherflow.assistantMessages",json!({"action":"poll"}));tx.send(0).unwrap();wait.recv().unwrap();
  let old=tool(&mut a,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(old["text"],"Pending old request");assert!(old.get("conversationHistory").is_none());
  tool(&mut a,"aetherflow.assistantMessages",json!({"action":"unregister"}));tx.send(1).unwrap();wait.recv().unwrap();
  let mut b=af::mcp::Server::from_endpoint(Box::new(fresh),"liveEditor").unwrap();initialize(&mut b);
  let catalog=rpc(&mut b,"tools/list",json!({}));let row=catalog["tools"].as_array().unwrap().iter().find(|v|v["name"]=="aetherflow.assistantMessages").unwrap();
  assert!(row["inputSchema"]["properties"]["action"]["enum"].as_array().unwrap().contains(&json!("registerWithHistory")));
  assert_eq!(tool(&mut b,"aetherflow.assistantMessages",json!({"action":"registerWithHistory"}))["conversationHistorySupported"],true);
  let empty=tool(&mut b,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(empty["status"],"waiting");assert!(empty.get("conversationHistory").is_none());tx.send(2).unwrap();wait.recv().unwrap();
  let new=tool(&mut b,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(new["text"],"New explicit request");assert_ne!(new["promptId"],old["promptId"]);
  assert_eq!(new["conversationHistory"],json!([{"role":"user","text":"Earlier question"},{"role":"assistant","text":"Earlier answer"}]));
  let stale=rpc(&mut a,"tools/call",json!({"name":"aetherflow.assistantMessages","arguments":{"action":"reply","promptId":old["promptId"],"text":"Stale reply"}}));assert_eq!(stale["isError"],true);
  tool(&mut b,"aetherflow.assistantMessages",json!({"action":"reply","promptId":new["promptId"],"text":"New actual reply"}));tx.send(3).unwrap();
 });
 let step=|want,host:&mut Host,owner:&mut af::session::Session|{let deadline=Instant::now()+Duration::from_secs(8);loop{host.poll_mut(owner);match rx.try_recv(){Ok(n)=>{assert_eq!(n,want);return;},Err(mpsc::TryRecvError::Empty)=>{assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(2));},Err(e)=>panic!("{e}")}}};
 step(0,&mut host,&mut owner);assert!(host.external_prompt_history_claim(&owner).is_none());host.send_external_prompt(&owner,"Pending old request".into()).unwrap();go.send(()).unwrap();
 step(1,&mut host,&mut owner);assert_eq!(host.take_external_prompt_terminal(&owner),Some(None));go.send(()).unwrap();
 step(2,&mut host,&mut owner);let claim=host.external_prompt_history_claim(&owner).unwrap();
 let history=vec![HistoryMessage{role:HistoryRole::User,text:"Earlier question".into()},HistoryMessage{role:HistoryRole::Assistant,text:"Earlier answer".into()}];
 assert!(host.send_external_prompt_with_history(&owner,"Wrong claim".into(),history.clone(),"stale").is_err());
 assert!(host.send_external_prompt_with_history(&owner,"Improper pair".into(),vec![history[0].clone()],&claim).is_err());
 host.send_external_prompt_with_history(&owner,"New explicit request".into(),history,&claim).unwrap();go.send(()).unwrap();
 step(3,&mut host,&mut owner);t.join().unwrap();assert_eq!(host.take_external_prompt_terminal(&owner),Some(Some("New actual reply".into())));
 assert_eq!(owner.document(),&original);assert_eq!(owner.revision(),0);host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();
}
