//! Actual public Host/session IPC-facing selection context, independent of
//! private mailbox internals and with no GPU or live artist session.
use aetherflow_headless as af;
use af::{capabilities::{live::{Host,Response,Client},dispatch::Grant,external_prompts::ClientAction},session::{Session,Command}};
use serde_json::{json,Value};
fn context(h:&mut Host,s:&mut Session,c:&Client)->Value{let q=c.context().unwrap();h.poll_mut(s);let Response::Inspected(v)=q.try_recv().unwrap().unwrap()else{panic!("native context")};v}
fn prompt(h:&mut Host,s:&mut Session,c:&Client,adapter:&str,action:ClientAction)->Value{let q=c.external_prompt(s.session_id(),adapter.to_owned(),action).unwrap();h.poll_mut(s);let Response::Inspected(v)=q.try_recv().unwrap().unwrap()else{panic!("native prompt result")};v}
#[test]
fn actual_scoped_selection_prompt_context_freezes_target_and_refuses_other_comp(){
 let(d,a)=af::primitives::add(&af::editor::blank(),"cube").unwrap();let(mut d,b)=af::primitives::add(&d,"cube").unwrap();
 let active=d.composition().id.clone();let mut second=d.composition().clone();second.id="not-granted-other-comp".into();second.layers.clear();second.layer_order.clear();d.compositions.push(second);af::editor::feature(&mut d,"composition-instances.v1");
 let mut s=Session::new(d).unwrap();let mut h=Host::default();let restricted=h.connect(&s,Grant::read_only(&s,&["not-granted-other-comp".into()]).unwrap()).unwrap();h.set_view(&s,0,vec![a.clone()],None);assert!(h.attach_external_prompt(restricted.id(),&s).is_err());let ctx=context(&mut h,&mut s,&restricted);assert!(ctx.get("selectionContext").is_none());assert!(ctx.get("selectedLayerIds").is_none());
 let client=h.connect(&s,Grant::read_only(&s,&[active.clone()]).unwrap()).unwrap();h.attach_external_prompt(client.id(),&s).unwrap();let adapter=uuid::Uuid::new_v4().to_string();let _=prompt(&mut h,&mut s,&client,&adapter,ClientAction::Register);let _=prompt(&mut h,&mut s,&client,&adapter,ClientAction::Poll);
 h.set_view(&s,0,vec![a.clone()],None);let ctx=context(&mut h,&mut s,&client);assert_eq!(ctx["selectionContext"]["selectedLayerIds"],json!([a]));assert_eq!(ctx["selectionContext"]["originRevision"],0);let fingerprint=ctx["selectionFingerprint"].clone();h.set_view(&s,0,vec![a.clone()],Some("ungranted-private-asset".into()));let ctx=context(&mut h,&mut s,&client);assert!(ctx.get("projectItemId").is_none());assert_eq!(ctx["selectionFingerprint"],fingerprint);h.send_external_prompt(&s,"Move this object left.".into()).unwrap();
 h.set_view(&s,0,vec![b.clone()],None);let msg=prompt(&mut h,&mut s,&client,&adapter,ClientAction::Poll);assert_eq!(msg["selectionContext"]["selectedLayerIds"],json!([a]));assert_eq!(msg["selectionChangedSinceSubmission"],true);assert_eq!(msg["selectionContext"]["compositionId"],active);
 let mut changed=s.document().clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==b).unwrap().name="New revision".into();s.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();let ctx=context(&mut h,&mut s,&client);assert!(ctx.get("selectionContext").is_none());assert!(ctx.get("selectedLayerIds").is_none());
}
