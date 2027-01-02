use aetherflow_headless as af;
use af::{document::Document,session::{Session,Command},timeline_groups::{self,Edit,Row},capabilities::{dispatch::{self,Grant,Invocation,Outcome},control::{Headless,Request}}};
use serde_json::{json,Value};
use std::{collections::BTreeSet,sync::atomic::AtomicBool};
fn fixture()->Document{let mut d=af::editor::blank();for _ in 0..3{d=af::primitives::add(&d,"cube").unwrap().0;}d}
fn apply(s:&mut Session,comp:&str,edit:Edit){s.apply(s.revision(),&[Command::TimelineGroup{composition:comp.into(),edit}]).unwrap();}
fn unchanged(a:&Document,b:&Document){assert_eq!(a.compositions,b.compositions);assert_eq!(a.assets,b.assets);assert_eq!(a.active_composition,b.active_composition);let mut copy=b.clone();copy.extensions.remove(timeline_groups::EXT);copy.required_features.retain(|f|f!=timeline_groups::FEATURE);assert_eq!(&copy,a);}
#[test]
fn organization_noncontiguous_move_empty_remove_and_undo_are_render_stack_neutral(){
 let before=fixture();let comp=before.composition().id.clone();let order=before.composition().layer_order.clone();let mut s=Session::new(before.clone()).unwrap();
 let id="timeline-group-first".to_owned();let second="timeline-group-empty".to_owned();
 apply(&mut s,&comp,Edit::Create{id:id.clone(),name:"Buildings".into(),layer_ids:vec![order[0].clone(),order[2].clone()]});
 let created=s.document().clone();unchanged(&before,&created);
 let groups=timeline_groups::groups(&created,&comp).unwrap();assert_eq!(groups[0].members,vec![order[0].clone(),order[2].clone()]);
 let rows=timeline_groups::display(created.composition(),&groups,true,&BTreeSet::new());
 assert!(rows.windows(3).any(|r|matches!(&r[0],Row::Group(g)if g.id==id)&&matches!(&r[1],Row::Layer{id,index,..}if *id==order[2]&&*index==order.len()-3)&&matches!(&r[2],Row::Layer{id,index,..}if *id==order[0]&&*index==order.len()-1)));
 let flat=timeline_groups::display(created.composition(),&groups,false,&BTreeSet::new());assert_eq!(flat.iter().map(|r|match r{Row::Layer{id,..}=>id.clone(),_=>panic!()}).collect::<Vec<_>>(),order.iter().rev().cloned().collect::<Vec<_>>());
 let closed=timeline_groups::display(created.composition(),&groups,true,&BTreeSet::from([id.clone()]));assert_eq!(closed.len()+2,rows.len());
 apply(&mut s,&comp,Edit::Create{id:second.clone(),name:"Empty folder".into(),layer_ids:vec![]});let has_empty=s.document().clone();unchanged(&before,&has_empty);
 apply(&mut s,&comp,Edit::Move{layer_ids:vec![order[0].clone()],group_id:Some(second.clone())});let moved=s.document().clone();unchanged(&before,&moved);
 let groups=timeline_groups::groups(&moved,&comp).unwrap();assert_eq!(groups[0].members,vec![order[2].clone()]);assert_eq!(groups[1].members,vec![order[0].clone()]);
 apply(&mut s,&comp,Edit::Move{layer_ids:vec![order[0].clone()],group_id:None});assert!(timeline_groups::groups(s.document(),&comp).unwrap()[1].members.is_empty());
 apply(&mut s,&comp,Edit::Remove{id:second.clone()});assert_eq!(timeline_groups::groups(s.document(),&comp).unwrap().len(),1);
 apply(&mut s,&comp,Edit::Rename{id:id.clone(),name:"New label".into()});let renamed=s.document().clone();unchanged(&before,&renamed);assert_eq!(Document::parse(&renamed.serialize().unwrap()).unwrap(),renamed);
 apply(&mut s,&comp,Edit::Remove{id:id.clone()});assert_eq!(s.document(),&before);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&renamed);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&before);
}
#[test]
fn scoped_mcp_group_edit_inspect_delta_and_refusal(){
 let d=fixture();let s=Session::new(d.clone()).unwrap();let comp=d.composition().id.clone();let sid=s.session_id();let order=d.composition().layer_order.clone();let cancel=AtomicBool::new(false);
 let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();
 let invoke=|rev,cap:&str,args:Value|Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args};
 let edit=json!({"compositionId":comp,"edit":{"action":"create","id":"timeline-group-created","name":"Group","layerIds":[order[0],order[2]]}});
 assert!(dispatch::invoke(&s,&grant,&invoke(0,"timeline.groupEdit",edit.clone()),&cancel).is_err());
 assert!(dispatch::invoke(&s,&grant,&invoke(0,"timeline.groups",json!({"compositionId":"not-granted"})),&cancel).is_err());
 grant.allow_composition_update(&s,&comp).unwrap();grant.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();grant.allow_task_commit(&s).unwrap();
 let mut h=Headless::new(s,grant).unwrap();
 let call=|h:&mut Headless,rev,cap:&str,args:Value,preview|h.call(&Request::Invoke{invocation:invoke(rev,cap,args),preview},&cancel).unwrap().value;
 let baseline=call(&mut h,0,"project.revisionDelta",json!({}),None);
 let draft=call(&mut h,0,"timeline.groupEdit",edit,None);let pid=draft["previewId"].as_u64().unwrap();
 assert_eq!(call(&mut h,0,"timeline.groups",json!({"compositionId":comp}),None)["timelineGroups"]["totalGroups"],0);
 assert_eq!(call(&mut h,0,"timeline.groups",json!({"compositionId":comp,"groupId":"timeline-group-created"}),Some(pid))["timelineGroups"]["group"]["members"],json!([order[0],order[2]]));
 // Group edit uses existing Composition authorization, not Author quick
 // certificate. It needs ordinary authorized Commit (no visual render is
 // required for this metadata-only route); quick commit remains refused.
 assert!(h.call(&Request::CommitQuick{session:sid,revision:0,preview:pid,label:"Not a quick certificate".into()},&cancel).is_err());
 let rev=h.call(&Request::Commit{session:sid,revision:0,preview:pid,label:"Group layers".into()},&cancel).unwrap().value["revision"].as_u64().unwrap();
 let delta=call(&mut h,rev,"project.revisionDelta",json!({"baselineId":baseline["baselineId"],"afterRevision":baseline["afterRevision"]}),None);
 assert_eq!(delta["totalChanges"],1);assert_eq!(delta["changes"][0]["kind"],"timelineGroup");
 assert_eq!(delta["changes"][0]["current"]["memberCount"],2);
 let rev=h.call(&Request::Undo{session:sid,revision:rev,redo:false},&cancel).unwrap().value["revision"].as_u64().unwrap();
 assert_eq!(call(&mut h,rev,"timeline.groups",json!({"compositionId":comp}),None)["timelineGroups"]["totalGroups"],0);
}
#[test]
fn group_membership_validation_and_delete_reconciliation(){
 let before=fixture();let comp=before.composition().id.clone();let layer=before.composition().layer_order[0].clone();let mut s=Session::new(before).unwrap();
 let id="timeline-group-a".to_owned();
 apply(&mut s,&comp,Edit::Create{id:id.clone(),name:"Folder".into(),layer_ids:vec![layer.clone()]});let old=s.document().clone();
 for edit in [Edit::Move{layer_ids:vec![layer.clone(),layer.clone()],group_id:None},Edit::Move{layer_ids:vec!["missing-layer".into()],group_id:Some(id.clone())},Edit::Create{id:id.clone(),name:"Duplicate".into(),layer_ids:vec![]}]{
  assert!(s.apply(s.revision(),&[Command::TimelineGroup{composition:comp.clone(),edit}]).is_err());assert_eq!(s.document(),&old);
 }
 s.apply(s.revision(),&[Command::RemoveLayer{layer}]).unwrap();assert!(timeline_groups::groups(s.document(),&comp).unwrap()[0].members.is_empty());
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&old);
}
