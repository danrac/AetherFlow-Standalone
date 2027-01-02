use aetherflow_headless as af;
use af::{capabilities::{control::{Headless,Request,read_live_command},dispatch::{self,Grant,Invocation,Outcome}},document::{Document,Time},session::{Session,Command}};
use serde_json::{json,Value};
use std::{sync::atomic::AtomicBool,time::Instant};
fn fixture()->(Document,String,String){
    let d=af::editor::blank();let(d,a)=af::primitives::add(&d,"cube").unwrap();let(d,b)=af::primitives::add(&d,"cube").unwrap();(d,a,b)
}
fn invocation(session:u64,revision:u64,capability:&str,arguments:Value)->Invocation{
    Invocation{version:1,session_id:session,expected_revision:revision,capability:capability.into(),arguments}
}
fn inspect(s:&Session,g:&Grant,args:Value)->Value{
    let Outcome::Inspected(v)=dispatch::invoke(s,g,&invocation(s.session_id(),s.revision(),"project.revisionDelta",args),&AtomicBool::new(false)).unwrap()else{panic!("delta is read only")};v
}
fn args(b:&Value)->Value{json!({"baselineId":b["baselineId"],"afterRevision":b["afterRevision"]})}
#[test]
fn scoped_baseline_multiple_owner_edits_undo_reset_and_paging(){
    let(d,a,b)=fixture();let mut s=Session::new(d).unwrap();let cid=s.document().composition().id.clone();
    let sid=s.session_id();
    s.apply(s.revision(),&[Command::CreateComposition{id:"hidden-comp".into(),name:"UNGRANTED-COMP".into(),width:512,height:512,fps:Time::new(24,1).unwrap(),duration:Time::new(3,1).unwrap()}]).unwrap();
    s.activate(&cid).unwrap();
    let g=Grant::read_only(&s,&[cid.clone()]).unwrap();
    assert!(dispatch::discover(&s,&g).unwrap()["capabilities"].as_array().unwrap().iter().any(|x|x["id"]=="project.revisionDelta"));
    let base=inspect(&s,&g,json!({}));assert_eq!(base["status"],"baselineCaptured");assert_eq!(base["revision"],s.revision());
    let zero=inspect(&s,&g,args(&base));assert_eq!(zero["totalChanges"],0);assert_eq!(zero["status"],"delta");
    s.apply(s.revision(),&[Command::RenameLayer{composition:cid.clone(),layer:a.clone(),name:"New visible name".into()}]).unwrap();
    s.apply(s.revision(),&[Command::InComposition{composition:cid.clone(),command:Box::new(Command::Visible{layer:b.clone(),value:false})}]).unwrap();
    s.apply(s.revision(),&[Command::UpdateComposition{composition:"hidden-comp".into(),patch:af::session::scoped::CompositionPatch{ name:Some("UNGRANTED-CHANGED".into()), width:None,height:None,fps:None,duration:None}}]).unwrap();
    let result=inspect(&s,&g,args(&base));
    assert_eq!(result["totalChanges"],2);assert_eq!(result["view"],"live");assert_eq!(result["previewId"],Value::Null);
    let rows=result["changes"].as_array().unwrap();assert!(rows.iter().any(|r|r["layerId"]==a&&r["fields"]==json!(["name"])));
    assert!(rows.iter().any(|r|r["layerId"]==b&&r["fields"]==json!(["visibility"])));
    assert!(!result.to_string().contains("UNGRANTED"));
    let mut first=args(&base);first["limit"]=json!(1);let p1=inspect(&s,&g,first.clone());assert_eq!(p1["nextOffset"],1);
    first["offset"]=json!(1);let p2=inspect(&s,&g,first);assert_eq!(p2["nextOffset"],Value::Null);assert_ne!(p1["changes"],p2["changes"]);
    s.undo(s.revision()).unwrap();s.undo(s.revision()).unwrap();
    let undo=inspect(&s,&g,args(&base));assert_eq!(undo["totalChanges"],1);assert_eq!(undo["changes"][0]["layerId"],a);
    let stale=dispatch::invoke(&s,&g,&invocation(sid,s.revision()-1,"project.revisionDelta",args(&base)),&AtomicBool::new(false)).err().unwrap();assert_eq!(stale.code,"REVISION_CONFLICT");
    let nextbase=inspect(&s,&g,json!({}));assert_ne!(nextbase["baselineId"],base["baselineId"]);assert_eq!(inspect(&s,&g,args(&base))["status"],"baselineRequired");
    let other=Grant::read_only(&s,&[cid.clone()]).unwrap();assert_eq!(inspect(&s,&other,args(&nextbase))["status"],"baselineRequired");
    s.activate("hidden-comp").unwrap();let activated=inspect(&s,&g,args(&nextbase));assert!(!activated.to_string().contains("UNGRANTED"));
}
fn move_op(d:&Document,id:&str,dx:f64)->Value{
    let t=d.composition().layers.iter().find(|l|l.id==id).unwrap().object_transform.as_ref().unwrap();
    json!({"kind":"transform3d","layer":id,"position":[t.position[0]+dx,t.position[1],t.position[2]],"rotation":t.rotation,"scale":t.scale})
}
fn call(h:&mut Headless,sid:u64,rev:u64,cap:&str,args:Value,p:Option<u64>)->Value{
    h.call(&Request::Invoke{invocation:invocation(sid,rev,cap,args),preview:p},&AtomicBool::new(false)).unwrap().value
}
#[test]
fn native_scratch_delta_does_not_mutate_baseline_and_batch_one_undo(){
    let(d,a,b)=fixture();let s=Session::new(d.clone()).unwrap();let sid=s.session_id();let cid=s.document().composition().id.clone();let cancel=AtomicBool::new(false);
    let mut g=Grant::read_only(&s,&[cid.clone()]).unwrap();
    g.allow_creative(&s,&[cid.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();
    g.allow_task_commit(&s).unwrap();
    let mut h=Headless::new(s,g).unwrap();
    let base=call(&mut h,sid,0,"project.revisionDelta",json!({}),None);
    let draft=call(&mut h,sid,0,"creative.edit",json!({"compositionId":cid,"operation":{"kind":"batch","operations":[move_op(&d,&a,-10.),move_op(&d,&b,15.)]}}),None);
    let pid=draft["previewId"].as_u64().unwrap();assert_eq!(draft["commandCount"],2);
    let draft_delta=call(&mut h,sid,0,"project.revisionDelta",json!({}),Some(pid));assert_eq!(draft_delta["view"],"scratch");assert_eq!(draft_delta["previewId"],pid);assert_eq!(draft_delta["totalChanges"],2);
    let live=call(&mut h,sid,0,"project.revisionDelta",args(&base),None);assert_eq!(live["totalChanges"],0);
    let stale=Request::Invoke{invocation:invocation(sid,1,"project.revisionDelta",args(&base)),preview:None};
    assert_eq!(h.call(&stale,&cancel).err().unwrap().code,"REVISION_CONFLICT");
    let still_pending=h.call(&Request::Context,&cancel).unwrap().value;
    assert_eq!(still_pending["pendingPreviewId"],pid);
    let recheck=call(&mut h,sid,0,"project.revisionDelta",json!({}),Some(pid));
    assert_eq!(draft_delta,recheck);
    let revision=h.call(&Request::CommitQuick{session:sid,revision:0,preview:pid,label:"Two independent moves".into()},&cancel).unwrap().value["revision"].as_u64().unwrap();assert_eq!(revision,1);
    let committed=call(&mut h,sid,1,"project.revisionDelta",args(&base),None);assert_eq!(committed["totalChanges"],2);
    let undo=h.call(&Request::Undo{session:sid,revision:1,redo:false},&cancel).unwrap().value["revision"].as_u64().unwrap();assert_eq!(undo,2);
    let after_undo=call(&mut h,sid,2,"project.revisionDelta",args(&base),None);assert_eq!(after_undo["totalChanges"],0);
    let redo=h.call(&Request::Undo{session:sid,revision:2,redo:true},&cancel).unwrap().value["revision"].as_u64().unwrap();assert_eq!(redo,3);
    assert_eq!(call(&mut h,sid,3,"project.revisionDelta",args(&base),None)["totalChanges"],2);
    let bad=Request::Invoke{invocation:invocation(sid,3,"creative.edit",json!({"compositionId":cid,"operation":{"kind":"batch","operations":[move_op(&d,&a,-10.),{"kind":"transform3d","layer":b,"position":[1e30,0,0],"rotation":[0,0,0],"scale":[1,1,1]}]}})),preview:None};
    assert!(h.call(&bad,&cancel).is_err());
    assert_eq!(call(&mut h,sid,3,"project.revisionDelta",args(&base),None)["changes"],committed["changes"]);
}
/// Optional local native dispatch measurement, no GPU. Supply exact saved
/// city or use generic native fixture. Output wire bytes and repeated p50/p95;
/// no model/network inference is claimed.
#[test]
#[ignore="native CPU latency benchmark; AF_DELTA_TEST_PROJECT optional"]
fn native_delta_and_batch_roundtrip_benchmark(){
    let d=if let Some(path)=std::env::var_os("AF_DELTA_TEST_PROJECT"){
        af::storage::open(std::path::Path::new(&path)).unwrap()
    }else{
        let(mut d,_,_)=fixture();for _ in 0..60{d=af::primitives::add(&d,"cube").unwrap().0;}d
    };
    let targets=d.composition().layers.iter().filter(|l|l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.object_transform.is_some()&&l.tracks.is_empty()&&l.modifiers.is_empty()&&l.expressions.is_empty()&&l.animation_nodes.is_empty()&&l.source.as_ref().and_then(|id|d.assets.iter().find(|a|a.id==*id)).is_some_and(|a|a.kind=="mesh"&&a.primitive.is_some())).take(8).map(|l|l.id.clone()).collect::<Vec<_>>();
    assert!(targets.len()>=2);
    let ops=targets.iter().map(|id|move_op(&d,id,1.)).collect::<Vec<_>>();
    let mut s=Session::new(d.clone()).unwrap();let sid=s.session_id();let cid=s.document().composition().id.clone();
    let mut g=Grant::read_only(&s,&[cid.clone()]).unwrap();g.allow_creative(&s,&[cid.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();
    let base=inspect(&s,&g,json!({}));
    s.apply(s.revision(),&[Command::RenameLayer{composition:cid.clone(),layer:targets[0].clone(),name:"Delta benchmark edited".into()}]).unwrap();
    let rev=s.revision();
    let test=|cap:&str,args:Value|{
        let call=Request::Invoke{invocation:invocation(sid,rev,cap,args),preview:None};let bytes=serde_json::to_vec(&call).unwrap();
        let mut timings=vec![];let mut size=0;
        for _ in 0..20{
            let t=Instant::now();let q=read_live_command(bytes.as_slice()).unwrap();
            let Request::Invoke{invocation,..}=q else{unreachable!()};
            let Outcome::Inspected(v)=dispatch::invoke(&s,&g,&invocation,&AtomicBool::new(false)).unwrap()else{panic!()};
            size=serde_json::to_vec(&v).unwrap().len();timings.push(t.elapsed().as_secs_f64()*1000.);
        }
        timings.sort_by(f64::total_cmp);eprintln!("{cap}: p50 {:.3}ms p95 {:.3}ms bytes {size}",timings[10],timings[18]);
    };
    test("project.revisionDelta",args(&base));test("composition.inspect",json!({"compositionId":cid}));
    let resources=af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap();
    for name in ["batch","sequential"]{
        let mut times=Vec::new();for _ in 0..5{
            let t=Instant::now();if name=="batch"{
                let op=serde_json::from_value(json!({"kind":"batch","operations":ops})).unwrap();let cmds=af::creative::commands(&d,&cid,op,&resources).unwrap();assert_eq!(cmds.len(),ops.len());
            }else{
                let mut scratch=Session::new(d.clone()).unwrap();
                for op in &ops{let cmd=af::creative::commands(scratch.document(),&cid,serde_json::from_value(op.clone()).unwrap(),&resources).unwrap();scratch.apply(scratch.revision(),&cmd).unwrap();}
            }
            times.push(t.elapsed().as_secs_f64()*1000.);
        }times.sort_by(f64::total_cmp);eprintln!("{} prepare {} operations p50 {:.3}ms range {:.3}..{:.3}",name,ops.len(),times[2],times[0],times[4]);
    }
}
#[test]
fn independent_translation_batch_native_preparation_matches_sequential(){
    let(d,a,b)=fixture();let cid=d.composition().id.clone();let resources=af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap();
    let ops=[move_op(&d,&a,5.),move_op(&d,&b,-5.)];
    let op=serde_json::from_value(json!({"kind":"batch","operations":ops})).unwrap();
    let profile=af::profile_capture::begin();
    let cmds=af::creative::commands(&d,&cid,op,&resources).unwrap();
    let counters=profile.finish_report().counters;
    assert!(counters.iter().any(|c|c.label=="Creative independent translation batches"&&c.max>=1),"certified independent native path was not exercised");
    let mut batched=Session::new(d.clone()).unwrap();batched.apply(0,&cmds).unwrap();
    let mut sequential=Session::new(d.clone()).unwrap();
    for op in &ops{
        let commands=af::creative::commands(sequential.document(),&cid,serde_json::from_value(op.clone()).unwrap(),&resources).unwrap();
        sequential.apply(sequential.revision(),&commands).unwrap();
    }
    assert_eq!(batched.document(),sequential.document());assert_eq!(batched.revision(),1);
    batched.undo(1).unwrap();assert_eq!(batched.document(),&d);
}
