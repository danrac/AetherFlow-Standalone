use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::Status,ipc::Server as Ipc,live::Host};
use std::{process::{Command,Stdio},io::{BufRead,BufReader},sync::mpsc,time::{Duration,Instant}};
use serde_json::Value;
#[test]
fn actual_automatic_local_model_mailbox_inspection_cancel_and_followup(){
 let app=std::env::var("AF_TEST_SIGNED_APP").expect("signed app");
 let script=std::env::var("AF_TEST_AUTOMATIC_ASSISTANT").expect("local host");
 let model=std::env::var("AF_TEST_LOCAL_MODEL").unwrap_or("qwen3.5:9b".into());
 let mut doc=af::editor::blank();doc.composition_mut().width=1377;let mut owner=af::session::Session::new(doc).unwrap();
 let original=owner.document().clone();let sid=owner.session_id();let comp=owner.document().composition().id.clone();let width=owner.document().composition().width;
 let mut host=Host::default();let client=host.connect(&owner,Grant::read_only(&owner,&[comp]).unwrap()).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-auto-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();
 let mut child=Command::new("/usr/bin/python3").args([&script,"--app",&app,"--connection",ep.to_str().unwrap(),"--model",&model]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
 let (tx,rx)=mpsc::channel();let reader=std::thread::spawn({let out=child.stdout.take().unwrap();move||for line in BufReader::new(out).lines(){let Ok(l)=line else{break};let Ok(value)=serde_json::from_str::<Value>(&l) else{continue};if tx.send(value).is_err(){break}}});
 let drive=|host:&mut Host,owner:&mut af::session::Session,rx:&mpsc::Receiver<Value>,want:&str,secs|{let start=Instant::now();loop{host.poll_mut(owner);while let Ok(v)=rx.try_recv(){eprintln!("event {}",v);if v["event"]==want{return v}assert_ne!(v["event"],"modelFailed");assert_ne!(v["event"],"closed");}assert!(start.elapsed()<Duration::from_secs(secs),"timeout {want}");std::thread::sleep(Duration::from_millis(10));}};
 let outcome=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
  drive(&mut host,&mut owner,&rx,"ready",110);assert_eq!(host.external_prompt_status(&owner),Status::Ready);
  host.send_external_prompt(&owner,"What is the exact width in pixels of my active composition? Use native composition inspection. Reply only the numeric width.".into()).unwrap();
  let first=drive(&mut host,&mut owner,&rx,"modelStarted",10);let first_native=drive(&mut host,&mut owner,&rx,"nativeTool",90);assert_eq!(first_native["promptId"],first["promptId"]);if first_native["name"]!="composition.inspect"{let native=drive(&mut host,&mut owner,&rx,"nativeTool",90);assert_eq!(native["promptId"],first["promptId"]);assert_eq!(native["name"],"composition.inspect");}
  let reply=drive(&mut host,&mut owner,&rx,"replied",90);assert_eq!(reply["promptId"],first["promptId"]);let result=host.take_external_prompt_terminal(&owner).unwrap().unwrap();eprintln!("actual first reply {result:?} width {width}");assert!(result.contains(&width.to_string()));
  host.send_external_prompt(&owner,"For a synthetic test, what is 82 + 17? Reply only the number.".into()).unwrap();
  let second=drive(&mut host,&mut owner,&rx,"modelStarted",10);assert_ne!(second["promptId"],first["promptId"]);let reply=drive(&mut host,&mut owner,&rx,"replied",90);assert_eq!(reply["promptId"],second["promptId"]);let result=host.take_external_prompt_terminal(&owner).unwrap().unwrap();eprintln!("actual second reply {result:?}");assert!(result.contains("99"));
  host.send_external_prompt(&owner,"Write a long synthetic explanation of the history of arithmetic.".into()).unwrap();
  let cancel=drive(&mut host,&mut owner,&rx,"modelStarted",10);host.cancel_external_prompt();assert_eq!(host.take_external_prompt_terminal(&owner),Some(None));let cancelled=drive(&mut host,&mut owner,&rx,"cancelled",10);assert_eq!(cancelled["promptId"],cancel["promptId"]);
  host.send_external_prompt(&owner,"What is 3 + 4? Reply only the number.".into()).unwrap();
  let next=drive(&mut host,&mut owner,&rx,"modelStarted",10);assert_ne!(next["promptId"],cancel["promptId"]);let reply=drive(&mut host,&mut owner,&rx,"replied",90);assert_eq!(reply["promptId"],next["promptId"]);assert!(host.take_external_prompt_terminal(&owner).unwrap().unwrap().contains('7'));
  assert_eq!(owner.document(),&original);assert_eq!(owner.revision(),0);
 }));
 // Native ownership is retained; request graceful program stop, allow mailbox
 // unregister and exact child cancellation, then force only this test child.
 let _=Command::new("/bin/kill").args(["-TERM",&child.id().to_string()]).status();
 let until=Instant::now()+Duration::from_secs(10);while child.try_wait().unwrap().is_none()&&Instant::now()<until{host.poll_mut(&mut owner);std::thread::sleep(Duration::from_millis(10));}
 if child.try_wait().unwrap().is_none(){child.kill().unwrap();}child.wait().unwrap();reader.join().unwrap();host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();
 outcome.unwrap();
}
