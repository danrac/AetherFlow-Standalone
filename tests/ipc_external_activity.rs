#![cfg(unix)]
use aetherflow_headless::{capabilities::{control::{Endpoint,Request},dispatch::{Grant,Invocation},ipc::{self,ActivityStatus,ActivityEvent},live::Host},document::ProjectItem,editor,session::Session};
use std::{io::{Read,Write},net::{TcpStream,Shutdown},os::fd::AsRawFd,path::{Path,PathBuf},sync::{atomic::AtomicBool,mpsc},time::{Duration,Instant}};
struct Scratch(PathBuf);
impl Scratch{
 fn new()->Self{let p=std::env::temp_dir().join(format!("afs-external-activity-{}",std::process::id())).join(format!("{:?}-{}",std::thread::current().id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir_all(&p).unwrap();Self(p.canonicalize().unwrap())}
}
impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn fixture(large:bool)->(Session,Host,ipc::Server,Scratch){
 let scratch=Scratch::new();let mut d=editor::blank();
 if large{
  editor::feature(&mut d,"project-items.v1");for i in 0..128{
   d.assets.push(ProjectItem{id:format!("authorized-{i}"),name:format!("PRIVATE-NOT-ACTIVITY-{i}-{}","A".repeat(7000)),kind:"solid".into(),size:[1.,1.],color_linear:[1.;4],path:None,primitive:None,path_geometry:None,shape:None,duration:None});
  }
 }
 let session=Session::new(d).unwrap();let mut host=Host::default();let mut grant=Grant::read_only(&session,&[session.document().composition().id.clone()]).unwrap();
 if large{let ids=(0..128).map(|i|format!("authorized-{i}")).collect::<Vec<_>>();grant.allow_asset_sources(&session,&ids).unwrap();}
 let client=host.connect(&session,grant).unwrap();let server=ipc::Server::start(client,&scratch.0.join("endpoint.json"),session.session_id()).unwrap();
 (session,host,server,scratch)
}
fn send(path:&Path,request:serde_json::Value,authenticated:bool,slow:bool)->TcpStream{
 let config:serde_json::Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
 let mut stream=TcpStream::connect(config["address"].as_str().unwrap()).unwrap();
 stream.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
 if slow{let size:libc::c_int=32768;assert_eq!(unsafe{libc::setsockopt(stream.as_raw_fd(),libc::SOL_SOCKET,libc::SO_RCVBUF,(&size as *const libc::c_int).cast(),std::mem::size_of_val(&size)as libc::socklen_t)},0);}
 let token=if authenticated{config["token"].clone()}else{serde_json::json!("x".repeat(72))};
 let bytes=serde_json::to_vec(&serde_json::json!({"version":1,"token":token,"request":request})).unwrap();
 stream.write_all(&(bytes.len()as u32).to_be_bytes()).unwrap();stream.write_all(&bytes).unwrap();stream
}
fn read(stream:&mut TcpStream)->serde_json::Value{
 let mut header=[0;4];stream.read_exact(&mut header).unwrap();let mut bytes=vec![0;u32::from_be_bytes(header)as usize];stream.read_exact(&mut bytes).unwrap();
 serde_json::from_slice(&bytes).unwrap()
}
fn await_row(server:&ipc::Server,sid:u64,pred:impl Fn(&ActivityEvent)->bool)->ActivityEvent{
 let end=Instant::now()+Duration::from_secs(4);
 loop{
  if let Some(row)=server.activity_snapshot(sid).into_iter().find(&pred){return row}
  assert!(Instant::now()<end,"actual external activity event missing: {:?}",server.activity_snapshot(sid));std::thread::sleep(Duration::from_millis(2));
 }
}
fn drive<T:Send+'static>(host:&mut Host,session:&mut Session,f:impl FnOnce()->T+Send+'static)->T{
 let(tx,rx)=mpsc::channel();std::thread::spawn(move||tx.send(f()).unwrap());let deadline=Instant::now()+Duration::from_secs(8);
 loop{host.poll_mut(session);match rx.try_recv(){Ok(v)=>return v,Err(mpsc::TryRecvError::Empty)=>{assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(2));},Err(e)=>panic!("{e}")}}
}
#[test]
fn actual_authenticated_owner_queue_and_working_response_lifecycle_redacts_every_payload(){
 let(mut session,mut host,server,_scratch)=fixture(true);let sid=session.session_id();
 // Unauthenticated wire traffic never appears in the artist's panel.
 let mut rejected=send(server.path(),serde_json::json!({"action":"context"}),false,false);
 let mut h=[0;4];assert!(rejected.read_exact(&mut h).is_err());assert!(server.activity_snapshot(sid).is_empty());
 // Actual authenticated request enters a real native owner queue; no owner
 // pump yet. Deliberately slow reader holds the large response in delivery.
 let mut stream=send(server.path(),serde_json::json!({"action":"context"}),true,true);
 let queued=await_row(&server,sid,|e|e.status==ActivityStatus::Queued);assert_eq!(queued.label,"Reading project context");assert!(queued.outcome.is_none());
 std::thread::sleep(Duration::from_millis(20));
 let deadline=Instant::now()+Duration::from_secs(2);while host.poll_mut(&mut session)==0{assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(2));}
 let working=await_row(&server,sid,|e|e.id==queued.id&&e.status==ActivityStatus::Working);assert!(working.elapsed>=queued.elapsed);
 let response=read(&mut stream);assert_eq!(response["result"]["value"]["assets"].as_array().unwrap().len(),128);
 let done=await_row(&server,sid,|e|e.id==queued.id&&e.status==ActivityStatus::Completed);assert_eq!(done.outcome,Some("Done"));assert!(done.elapsed>=working.elapsed);
 std::thread::sleep(Duration::from_millis(12));let again=server.activity_snapshot(sid)[0].clone();assert_eq!(again.elapsed,done.elapsed);assert!(again.age>=done.age);
 assert!(!format!("{again:?}").contains("PRIVATE-NOT-ACTIVITY"));
 // The actual native owner rejects an unknown tool; neither its untrusted
 // name nor arguments or the raw error message enters the visible history.
 let p=server.path().to_owned();let secret="private-do-not-show-artist-identity";
 let result=drive(&mut host,&mut session,move||{let mut remote=ipc::Remote::load(&p).unwrap();remote.execute(&Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:secret.into(),arguments:serde_json::json!({"secretArgument":secret})},preview:None},&AtomicBool::new(false))});
 assert!(result.is_err());
 let failed=await_row(&server,sid,|e|e.id!=queued.id&&e.status==ActivityStatus::Failed);assert_eq!(failed.label,"Working on request");assert!(failed.outcome.is_some());assert!(!format!("{failed:?}").contains(secret));
 assert_eq!(session.revision(),0);
}
#[test]
fn actual_cancelled_wire_and_bounded_history_never_survive_external_revoke(){
 let(mut session,mut host,server,_scratch)=fixture(false);let sid=session.session_id();
 let stream=send(server.path(),serde_json::json!({"action":"context"}),true,false);
 let queued=await_row(&server,sid,|e|e.status==ActivityStatus::Queued);stream.shutdown(Shutdown::Both).unwrap();drop(stream);
 let cancelled=await_row(&server,sid,|e|e.id==queued.id&&e.status==ActivityStatus::Cancelled);assert_eq!(cancelled.outcome,Some("Cancelled"));
 host.poll_mut(&mut session);assert_eq!(server.activity_snapshot(sid)[0].status,ActivityStatus::Cancelled);
 for _ in 0..40{
  let p=server.path().to_owned();drive(&mut host,&mut session,move||{let mut r=ipc::Remote::load(&p).unwrap();r.execute(&Request::Context,&AtomicBool::new(false)).unwrap();});
 }
 let last=await_row(&server,sid,|e|e.id>=41&&e.status==ActivityStatus::Completed);assert_eq!(last.label,"Reading project context");
 let rows=server.activity_snapshot(sid);assert_eq!(rows.len(),32);assert!(rows.windows(2).all(|w|w[0].id>w[1].id));assert!(rows.iter().all(|r|!r.status.active()));
 host.disconnect(server.client_id());assert!(server.activity_snapshot(sid).is_empty());
 assert!(server.activity_snapshot(sid).is_empty(),"revoked grant cannot resurrect history");
}
#[test]
fn actual_project_session_replacement_discards_local_activity(){
 let(mut session,mut host,server,_scratch)=fixture(false);let sid=session.session_id();
 let p=server.path().to_owned();drive(&mut host,&mut session,move||{let mut r=ipc::Remote::load(&p).unwrap();r.execute(&Request::Context,&AtomicBool::new(false)).unwrap();});
 await_row(&server,sid,|e|e.status==ActivityStatus::Completed);
 let other=Session::new(editor::blank()).unwrap();assert_ne!(sid,other.session_id());
 assert!(server.activity_snapshot(other.session_id()).is_empty());
 assert!(server.activity_snapshot(sid).is_empty(),"old project history cannot return after session replacement");
}

#[test]
fn actual_external_prompt_heartbeat_is_not_artist_work_and_reply_is_friendly(){
 use aetherflow_headless::capabilities::external_prompts::ClientAction;
 let(mut session,mut host,server,_scratch)=fixture(false);let sid=session.session_id();
 host.attach_external_prompt(server.client_id(),&session).unwrap();
 let adapter=uuid::Uuid::new_v4().to_string();
 let call=|host:&mut Host,session:&mut Session,operation:ClientAction|{
  let p=server.path().to_owned();let adapter=adapter.clone();
  drive(host,session,move||{let mut remote=ipc::Remote::load(&p).unwrap();remote.execute(&Request::ExternalPrompt{session:sid,adapter,operation},&AtomicBool::new(false)).unwrap()})
 };
 call(&mut host,&mut session,ClientAction::Register);
 call(&mut host,&mut session,ClientAction::Poll);
 assert!(server.activity_snapshot(sid).is_empty());
 host.send_external_prompt(&session,"PRIVATE artist message".into()).unwrap();
 let accepted=call(&mut host,&mut session,ClientAction::Poll);
 assert!(server.activity_snapshot(sid).is_empty());
 let prompt=accepted.value["promptId"].as_str().expect("native prompt ID").to_owned();
 call(&mut host,&mut session,ClientAction::Reply{prompt_id:prompt,text:"PRIVATE plain reply".into()});
 let done=await_row(&server,sid,|e|e.status==ActivityStatus::Completed);assert_eq!(done.label,"Replying to message");assert!(!format!("{done:?}").contains("PRIVATE"));
 call(&mut host,&mut session,ClientAction::Unregister);
 assert_eq!(server.activity_snapshot(sid).len(),1);
}
