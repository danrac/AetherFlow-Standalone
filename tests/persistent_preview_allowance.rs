use aetherflow_headless::{capabilities::{dispatch::{self,Grant},live::{Host,Response}},editor,session::Session};
use std::{sync::atomic::AtomicBool,time::{Duration,Instant}};
fn fixture()->Session {let mut d=editor::blank();d.composition_mut().width=32;d.composition_mut().height=16;Session::new(d).unwrap()}
fn request(s:&Session,g:&Grant,comp:&str)->aetherflow_headless::Result<dispatch::PreviewRequest>{dispatch::preview_current(s,g,comp,0,4,&AtomicBool::new(false))}
#[test]
fn explicit_external_enrollment_refills_but_never_changes_scope_or_fixed_agent_budget(){
 let s=fixture();let id=s.document().composition().id.clone();
 let mut fixed=Grant::read_only(&s,std::slice::from_ref(&id)).unwrap();
 let start=Instant::now();
 for _ in 0..64 {assert!(request(&s,&fixed,&id).is_ok())}
 assert_eq!(request(&s,&fixed,&id).err().unwrap().code,"LIMIT_EXCEEDED");
 assert!(fixed.allow_persistent_previews(&s).is_err(),"no reset of consumed task budget");
 let mut ext=Grant::read_only(&s,std::slice::from_ref(&id)).unwrap();
 ext.allow_persistent_previews(&s).unwrap();
 assert!(ext.allow_persistent_previews(&s).is_err(),"no repeated enrollment/refill");
 assert_eq!(ext.context(&s).unwrap()["renderRequestsRefillSeconds"],1);
 assert_eq!(ext.context(&s).unwrap()["renderRequestsBurstLimit"],64);
 assert!(request(&s,&ext,"not-authorized").is_err());
 assert_eq!(ext.context(&s).unwrap()["renderRequestsRemaining"],64);
 for _ in 0..64 {assert!(request(&s,&ext,&id).is_ok())}
 assert!(start.elapsed()<Duration::from_secs(1),"test burst must fit first interval");
 assert_eq!(request(&s,&ext,&id).err().unwrap().code,"LIMIT_EXCEEDED");
 std::thread::sleep(Duration::from_millis(1100));
 assert_eq!(ext.context(&s).unwrap()["renderRequestsRemaining"],1);
 let p=request(&s,&ext,&id).unwrap();
 assert_eq!(ext.context(&s).unwrap()["renderRequestsRemaining"],0);
 assert_eq!(ext.context(&s).unwrap()["sequenceFramesRemaining"],600);
 assert_eq!(request(&s,&fixed,&id).err().unwrap().code,"LIMIT_EXCEEDED");
 assert!(fixed.context(&s).unwrap().get("renderRequestsRefillSeconds").is_none());
 ext.revoke();
 assert!(request(&s,&ext,&id).is_err());
 assert_eq!(p.render(&AtomicBool::new(false)).err().unwrap().code,"CANCELLED");
}
#[test]
fn concurrent_clients_share_one_burst_and_disconnect_invalidates_issued_request(){
 let s=fixture();let id=s.document().composition().id.clone();
 let mut grant=Grant::read_only(&s,std::slice::from_ref(&id)).unwrap();grant.allow_persistent_previews(&s).unwrap();
 let start=Instant::now();
 // Eight parallel callers, same exact host grant. No independent counters.
 let accepted=std::thread::scope(|scope|{
   let mut jobs=vec![];for _ in 0..8{jobs.push(scope.spawn(||(0..10).filter(|_|request(&s,&grant,&id).is_ok()).count()));}
   jobs.into_iter().map(|j|j.join().unwrap()).sum::<usize>()
 });
 assert_eq!(accepted,64);assert!(start.elapsed()<Duration::from_secs(1));
 assert_eq!(grant.context(&s).unwrap()["renderRequestsRemaining"],0);
 let mut new=Grant::read_only(&s,std::slice::from_ref(&id)).unwrap();new.allow_persistent_previews(&s).unwrap();
 let mut host=Host::default();let client=host.connect(&s,new).unwrap();
 let mut held=None;
 for _ in 0..64{
   let rx=client.preview(0,id.clone(),0,4).unwrap();host.poll(&s);
   match rx.recv().unwrap().unwrap(){Response::Preview(p)=>held=Some(p),_=>panic!("not a real native preview request")}
 }
 let rx=client.preview(0,id.clone(),0,4).unwrap();host.poll(&s);assert_eq!(rx.recv().unwrap().err().unwrap().code,"LIMIT_EXCEEDED");
 std::thread::sleep(Duration::from_millis(1100));
 let rx=client.preview(0,id.clone(),0,4).unwrap();host.poll(&s);assert!(matches!(rx.recv().unwrap().unwrap(),Response::Preview(_)));
 host.disconnect(client.id());
 let rx=client.preview(0,id.clone(),0,4);if let Ok(rx)=rx{host.poll(&s);assert!(rx.recv().unwrap().is_err())}
 assert_eq!(held.unwrap().render(&AtomicBool::new(false)).err().unwrap().code,"CANCELLED");
}
#[test]
fn additional_contact_sheet_samples_share_preview_tokens_and_revocation(){
 let s=fixture();let id=s.document().composition().id.clone();
 let mut grant=Grant::read_only(&s,std::slice::from_ref(&id)).unwrap();grant.allow_persistent_previews(&s).unwrap();
 let request=request(&s,&grant,&id).unwrap();
 assert_eq!(grant.context(&s).unwrap()["renderRequestsRemaining"],63);
 // Native contact-sheet entrypoint reserves seven additional samples before
 // reaching the explicitly cancelled render; no GPU work is dispatched.
 let cancel=AtomicBool::new(true);
 assert_eq!(request.contact_sheet(&[0;8],4,&cancel).err().unwrap().code,"CANCELLED");
 assert_eq!(grant.context(&s).unwrap()["renderRequestsRemaining"],56);
 grant.revoke();
 assert_eq!(request.contact_sheet(&[0;8],4,&cancel).err().unwrap().code,"CANCELLED");
}
