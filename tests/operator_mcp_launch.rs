use aetherflow_headless::{capabilities::{operator_launch::Plan,control::{Request,read_live_command,MAX_LIVE_COMMAND_BYTES}},editor,storage};
use std::{ffi::OsString,path::{Path,PathBuf}};
fn paths()->(PathBuf,PathBuf,PathBuf,String){
 let temp=std::env::temp_dir().canonicalize().unwrap();
 let dir=temp.join(format!("afs-owner-launch-fixture-{}",uuid::Uuid::new_v4()));
 std::fs::create_dir(&dir).unwrap();let project=dir.join("project.afp");
 let d=editor::blank();let comp=d.composition().id.clone();
 storage::SaveTarget::new(project.clone()).unwrap().save(&d,storage::Fault::None).unwrap();
 let root=temp.join(format!("aetherflow-mcp-{}",uuid::Uuid::new_v4()));
 (temp,project,root,comp)
}
fn args(p:&Path,r:&Path,c:&str,flags:&[&str])->Vec<OsString>{
 let mut v=vec![p.as_os_str().to_owned(),"--authorize-local-mcp".into(),"--composition".into(),c.into(),"--connection-root".into(),r.as_os_str().to_owned()];
 v.extend(flags.iter().map(OsString::from));v
}
#[test]
fn explicit_launch_scope_is_exact_and_defaults_read_only(){
 let(t,p,r,c)=paths();
 assert!(Plan::parse(&[p.as_os_str().into()],&t).unwrap().is_none());
 let read=Plan::parse(&args(&p,&r,&c,&[]),&t).unwrap().unwrap();
 assert_eq!(read.project,p);assert_eq!(read.composition,c);assert!(!read.edit&&!read.create&&!read.commit&&!read.text&&!read.generated);
 let full=Plan::parse(&args(&p,&r,&c,&["--allow-edit-active","--allow-task-commit","--allow-text-fonts","--allow-generated-inbox"]),&t).unwrap().unwrap();
 assert!(full.edit&&full.commit&&full.text&&full.generated&&!full.create);
 assert!(full.verify_open(&p,&c,true,true).is_ok());assert!(full.verify_open(&p,&c,false,true).is_err());assert!(full.verify_open(&p,&c,true,false).is_err());assert!(full.verify_open(&p,"different",true,true).is_err());
 for flags in [&["--allow-generated-inbox"][..],&["--allow-task-commit"],&["--allow-create-compositions","--allow-task-commit","--allow-generated-inbox"],&["--allow-edit-active","--allow-edit-active"],&["--allow-folder-access"],&["--allow-text-fonts"]]{
   assert!(Plan::parse(&args(&p,&r,&c,flags),&t).is_err());
 }
 assert!(Plan::parse(&[p.as_os_str().into(),"--allow-edit-active".into()],&t).is_err());
 let nested=p.parent().unwrap().join("aetherflow-mcp-forbidden");assert!(Plan::parse(&args(&p,&nested,&c,&[]),&t).is_err());
 std::fs::create_dir(&r).unwrap();assert!(Plan::parse(&args(&p,&r,&c,&[]),&t).is_err());std::fs::remove_dir(&r).unwrap();
 #[cfg(unix)]{
   let alias=p.with_file_name("alias.afp");std::os::unix::fs::symlink(&p,&alias).unwrap();
   assert!(Plan::parse(&args(&alias,&r,&c,&[]),&t).is_err());
   std::os::unix::fs::symlink(p.parent().unwrap(),&r).unwrap();assert!(Plan::parse(&args(&p,&r,&c,&[]),&t).is_err());std::fs::remove_file(&r).unwrap();
 }
 assert!(!r.exists());std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}
#[test]
fn typed_one_shot_request_guard_rejects_unknown_and_oversize(){
 assert!(matches!(read_live_command(&b"{\"action\":\"context\"}"[..]).unwrap(),Request::Context));
 assert!(matches!(read_live_command(&b"{\"action\":\"importGenerated\",\"session\":3,\"revision\":1,\"ids\":[\"id\"]}"[..]).unwrap(),Request::ImportGenerated{session:3,revision:1,..}));
 for input in [b"{\"action\":\"context\",\"token\":\"extra\"}".as_slice(),b"{\"action\":\"grantEverything\"}",b"{\"action\":\"context\"} {\"action\":\"context\"}",b"{\"action\":\"context\",\"action\":\"context\"}"]{assert_eq!(read_live_command(input).unwrap_err().code,"INVALID_REQUEST");}
 assert_eq!(read_live_command(vec![b' ';MAX_LIVE_COMMAND_BYTES+1].as_slice()).unwrap_err().code,"LIMIT_EXCEEDED");
}

#[test]
fn actual_one_shot_cli_authenticates_owner_and_reports_typed_error(){
 if cfg!(windows){return;}
 use aetherflow_headless::{capabilities::{dispatch::Grant,live::Host,ipc::Server},session::Session};
 use std::{process::{Command,Stdio},io::Write,time::{Instant,Duration}};
 let Some(binary)=std::env::var_os("AF_MCP_TEST_BIN") else{panic!("Exact native CLI binary path required")};
 let(t,p,root,c)=paths();std::fs::create_dir(&root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let mut s=Session::new(storage::open(&p).unwrap()).unwrap();let mut host=Host::default();
 let client=host.connect(&s,Grant::read_only(&s,&[c.clone()]).unwrap()).unwrap();
 let endpoint=root.join("connection.json");let server=Server::start(client,&endpoint,s.session_id()).unwrap();
 let sid=s.session_id();
 let run=|host:&mut Host,s:&mut Session,flag:&str,input:Option<&[u8]>|{
  let mut child=Command::new(&binary).arg(flag).arg(&endpoint).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
  if let Some(bytes)=input{child.stdin.take().unwrap().write_all(bytes).unwrap();}
  else{drop(child.stdin.take());}
  let start=Instant::now();loop{host.poll_mut(s);if child.try_wait().unwrap().is_some(){break}assert!(start.elapsed()<Duration::from_secs(8));std::thread::sleep(Duration::from_millis(5));}
  child.wait_with_output().unwrap()
 };
 let status=run(&mut host,&mut s,"--live-status",None);assert!(status.status.success());
 let v:serde_json::Value=serde_json::from_slice(&status.stdout).unwrap();assert_eq!(v["result"]["value"]["sessionId"],sid);assert_eq!(v["result"]["value"]["activeCompositionId"],c);
 let raw=run(&mut host,&mut s,"--live-request",Some(br#"{"action":"context"}"#));assert!(raw.status.success());assert_eq!(serde_json::from_slice::<serde_json::Value>(&raw.stdout).unwrap()["result"]["value"]["sessionId"],sid);
 let bad=run(&mut host,&mut s,"--live-request",Some(br#"{"action":"grantEverything"}"#));assert!(!bad.status.success());assert_eq!(serde_json::from_slice::<serde_json::Value>(&bad.stdout).unwrap()["error"]["code"],"INVALID_REQUEST");
 let binary_fail=run(&mut host,&mut s,"--live-render-png",Some(br#"{"action":"context"}"#));assert!(!binary_fail.status.success()&&binary_fail.stdout.is_empty());assert_eq!(serde_json::from_slice::<serde_json::Value>(&binary_fail.stderr).unwrap()["error"]["code"],"INVALID_REQUEST");
 drop(server);assert!(!endpoint.exists());std::fs::remove_dir_all(root).unwrap();std::fs::remove_dir_all(p.parent().unwrap()).unwrap();let _=t;
}
