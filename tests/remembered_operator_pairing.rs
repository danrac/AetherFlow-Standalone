use aetherflow_headless::{capabilities::{paired_operator::{Store,Scope},dispatch::Grant,ipc::Server,live::Host},editor,session::Session,storage};
#[test]
fn private_exact_pairing_fresh_credentials_exclusive_lock_and_revocation(){
 if cfg!(windows){return;}
 let temp=std::env::temp_dir().canonicalize().unwrap();let base=temp.join(format!("afs-remembered-pairing-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&base).unwrap();
 let project=base.join("project.afp");let d=editor::blank();let id=d.document_id.clone();let comp=d.composition().id.clone();
 storage::SaveTarget::new(project.clone()).unwrap().save(&d,storage::Fault::None).unwrap();
 let store=Store::at_private_root(base.join("pairing"));assert!(store.load().unwrap().is_none());assert!(!base.join("pairing").exists());
 let scope=Scope{edit:true,commit:true,text:false,generated:true};
 let p=store.enroll_policy(project.clone(),id.clone(),comp.clone(),true,scope.clone()).unwrap();
 assert!(p.verify_open(&project,&id,&comp,true).is_ok());assert!(p.verify_open(&project,"replacement",&comp,true).is_err());assert!(p.verify_open(&project,&id,"not-active",true).is_err());assert!(p.verify_open(&project,&id,&comp,false).is_err());
 let s=Session::new(d.clone()).unwrap();let mut h=Host::default();let c=h.connect(&s,Grant::read_only(&s,&[comp.clone()]).unwrap()).unwrap();
 let mut lease=store.begin(&p,true).unwrap();assert!(store.begin(&p,true).is_err());assert!(store.forget().is_err());
 std::fs::create_dir(&lease.root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&lease.root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let endpoint=lease.root.join("connection.json");let server=Server::start(c,&endpoint,s.session_id()).unwrap();lease.publish(&p,true).unwrap();
 assert_eq!(store.paired_endpoint().unwrap(),endpoint);assert_eq!(store.load().unwrap().unwrap(),p);
 let policy_path=base.join("pairing/policy.json");
 let policy=std::fs::read_to_string(&policy_path).unwrap();assert!(!policy.contains("token")&&!policy.contains("address"));
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&policy_path,std::fs::Permissions::from_mode(0o644)).unwrap();assert!(store.load().is_err());assert!(store.paired_endpoint().is_err());
    std::fs::set_permissions(&policy_path,std::fs::Permissions::from_mode(0o600)).unwrap();}
 let locator=std::fs::read_to_string(base.join("pairing/active.json")).unwrap();assert!(!locator.contains("token"));
 use aetherflow_headless::capabilities::{paired_operator::PairedEndpoint,control::{Endpoint,Request}};
 let mut paired=PairedEndpoint::connect(store.clone()).unwrap();
 assert_eq!(paired.execute(&Request::Discard,&std::sync::atomic::AtomicBool::new(false)).unwrap_err().code,"REVISION_CONFLICT");
 let first=std::fs::read(&endpoint).unwrap();drop(server);drop(lease);assert!(!endpoint.exists());assert!(store.paired_endpoint().is_err());assert_eq!(store.load().unwrap().unwrap(),p);
 let mut lease=store.begin(&p,false).unwrap();std::fs::create_dir(&lease.root).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&lease.root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let mut s=Session::new(d).unwrap();let mut h=Host::default();let c=h.connect(&s,Grant::read_only(&s,&[comp]).unwrap()).unwrap();
 let next=lease.root.join("connection.json");let server=Server::start(c,&next,s.session_id()).unwrap();lease.publish(&p,false).unwrap();
 assert_ne!(next,endpoint);assert_ne!(std::fs::read(&next).unwrap(),first);assert_eq!(store.paired_endpoint().unwrap(),next);
 assert_eq!(paired.execute(&Request::Discard,&std::sync::atomic::AtomicBool::new(false)).unwrap_err().code,"REVISION_CONFLICT");
 let sid=s.session_id();let (tx,rx)=std::sync::mpsc::channel();let worker=std::thread::spawn(move||{
   let r=paired.execute(&Request::Context,&std::sync::atomic::AtomicBool::new(false)).unwrap();assert_eq!(r.value["sessionId"],sid);tx.send(paired).unwrap();
 });
 let start=std::time::Instant::now();let mut paired=loop{h.poll_mut(&mut s);match rx.try_recv(){Ok(v)=>break v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<std::time::Duration::from_secs(5));std::thread::sleep(std::time::Duration::from_millis(5));},Err(e)=>panic!("{e}")}};
 worker.join().unwrap();
 drop(server);drop(lease);store.forget().unwrap();assert!(store.load().unwrap().is_none());assert!(store.paired_endpoint().is_err());assert!(store.begin(&p,false).is_err());
 assert_eq!(paired.execute(&Request::Context,&std::sync::atomic::AtomicBool::new(false)).unwrap_err().code,"PERMISSION_DENIED");
 std::fs::remove_dir_all(base).unwrap();
}
