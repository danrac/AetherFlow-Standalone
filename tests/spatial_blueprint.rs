use aetherflow_headless as af;
use af::{document::{Document,Time},capabilities::{control::{Headless,Request},dispatch::{Grant,Invocation}},session::Session};
use serde_json::{json,Value};
use std::sync::atomic::AtomicBool;
fn fixture()->(Document,String,String){
    let mut d=af::editor::blank();
    for l in &mut d.composition_mut().layers{l.visible=false;}
    let (d,a)=af::primitives::add(&d,"cube").unwrap();let(mut d,b)=af::primitives::add(&d,"cube").unwrap();
    for (id,x) in [(&a,100.),(&b,300.)] {
        let p=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
        p.position=[x,100.,-10.];p.scale=[0.1;3];p.rotation=[0.;3];
    }
    d.validate().unwrap();(d,a,b)
}
fn intent(session:u64,revision:u64,composition:&str,blueprint:Value,preview:Option<u64>)->Request{
    Request::Invoke{invocation:Invocation{version:1,session_id:session,expected_revision:revision,capability:"composition.inspect".into(),arguments:json!({"compositionId":composition,"stateOnly":true,"spatialBlueprint":blueprint})},preview}
}
fn report(h:&mut Headless,q:Request)->Value{
    h.call(&q,&AtomicBool::new(false)).unwrap().value["spatialBlueprint"].clone()
}
#[test]
fn native_scoped_blueprint_geometry_hypothetical_overlap_page_and_exact_revision(){
    let(d,a,b)=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let cid=s.document().composition().id.clone();
    let g=Grant::read_only(&s,&[cid.clone()]).unwrap();let mut h=Headless::new(s,g).unwrap();
    let bu=report(&mut h,intent(sid,0,&cid,json!({"frame":0,"plane":"xz","limit":1}),None));
    assert_eq!(bu["revision"],0);assert_eq!(bu["previewId"],Value::Null);assert_eq!(bu["returnedCount"],1);assert_eq!(bu["totalRows"],2);assert_eq!(bu["nextOffset"],1);
    let pg=report(&mut h,intent(sid,0,&cid,json!({"frame":0,"plane":"xz","limit":1,"offset":1}),None));
    assert_ne!(bu["rows"][0]["layerId"],pg["rows"][0]["layerId"]);
    for row in [bu["rows"][0].clone(),pg["rows"][0].clone()]{
        assert_eq!(row["conservativeGeometryCage"],true);
        assert_eq!(row["footprint"].as_array().unwrap().len(),4);
        assert!(row["obb"].is_object());assert!(row["projectedBounds"].is_array());
    }
    let q=|delta|intent(sid,0,&cid,json!({"frame":0,"proposedMove":{"layerIds":[a],"obstacleLayerIds":[b],"worldDelta":[delta,0,0],"clearance":0}}),None);
    let clear=report(&mut h,q(0.));assert_eq!(clear["collision"]["status"],"noOverlapAmongSurveyedConservativeCages");
    let hit=report(&mut h,q(200.));assert_eq!(hit["collision"]["pairCount"],1);let pair=&hit["collision"]["returnedPairs"][0];
    assert_eq!(pair["beforeOverlap"],false);assert_eq!(pair["afterOverlap"],true);assert_eq!(pair["movingLayerId"],a);assert_eq!(pair["obstacleLayerId"],b);
    assert_eq!(h.call(&intent(sid,1,&cid,json!({"frame":0}),None),&AtomicBool::new(false)).err().unwrap().code,"REVISION_CONFLICT");
    assert!(h.call(&intent(sid,0,"ungranted",json!({"frame":0}),None),&AtomicBool::new(false)).is_err());
    assert!(h.call(&intent(sid,0,&cid,json!({"frame":0,"layerIds":["unknown"]}),None),&AtomicBool::new(false)).is_err());
    assert!(h.call(&intent(sid,0,&cid,json!({"frame":0,"include2d":true,"limit":33}),None),&AtomicBool::new(false)).is_err());
}
#[test]
fn native_instance_rows_have_actual_identity_and_sampled_ordinal_without_gpu(){
    let(mut d,a,_)=fixture();d.composition_mut().layers.iter_mut().find(|l|l.id==a).unwrap().visible=false;
    let(mut d,owner)=af::mograph3d::create(&d,&a).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let mut m=af::modifiers::Modifier::new("array","bp-array".into());m.copies=6;m.values.insert("x".into(),40.);l.modifiers[1]=m;d.validate().unwrap();
    let plan=af::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();
    let witness=plan.placements.iter().map(|p|(p.identity.clone(),p.ordinal,p.world)).collect::<Vec<_>>();
    let s=Session::new(d).unwrap();let sid=s.session_id();let cid=s.document().composition().id.clone();let g=Grant::read_only(&s,&[cid.clone()]).unwrap();let mut h=Headless::new(s,g).unwrap();
    let v=report(&mut h,intent(sid,0,&cid,json!({"frame":0,"layerIds":[owner]}),None));
    let rows=v["rows"].as_array().unwrap();assert_eq!(rows.len(),6);
    for (r,(id,ordinal,affine)) in rows.iter().zip(witness) {
        assert_eq!(r["occurrenceId"],id);assert_eq!(r["ordinal"],ordinal);assert_eq!(r["occurrenceWorldAffine"],json!(affine));assert_eq!(r["editableLayer"],false);assert_eq!(r["sourceLayerId"],a);
    }
}
#[test]
fn spatial_scratch_then_quick_commit_requires_existing_native_grant_and_fresh_revision(){
    let(d,a,b)=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let cid=s.document().composition().id.clone();
    let cancel=AtomicBool::new(false);let mut g=Grant::read_only(&s,&[cid.clone()]).unwrap();
    g.allow_creative(&s,&[cid.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();
    let mut h=Headless::new(s,g).unwrap();let q=|rev,p|intent(sid,rev,&cid,json!({"frame":0,"layerIds":[a,b],"proposedMove":{"layerIds":[a],"obstacleLayerIds":[b],"worldDelta":[0,0,0]}}),p);
    let first=report(&mut h,q(0,None));assert_eq!(first["collision"]["pairCount"],0);
    let edit=Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:"creative.edit".into(),
        arguments:json!({"compositionId":cid,"operation":{"kind":"transform3d","layer":a,"position":[300,100,-10],"rotation":[0,0,0],"scale":[0.1,0.1,0.1]}})},preview:None};
    let draft=h.call(&edit,&cancel).unwrap().value;
    let pid=draft["previewId"].as_u64().unwrap();assert_eq!(draft["quickCommitEligible"],true);
    let scratch=report(&mut h,q(0,Some(pid)));assert_eq!(scratch["previewId"],pid);assert_eq!(scratch["collision"]["pairCount"],1);
    let ordinary=Request::Commit{session:sid,revision:0,preview:pid,label:"Blueprint is not visual evidence".into()};
    assert_eq!(h.call(&ordinary,&cancel).err().unwrap().code,"CREATIVE_VALIDATION_REQUIRED");
    let quick=Request::CommitQuick{session:sid,revision:0,preview:pid,label:"Explicit native quick pose test".into()};
    let applied=h.call(&quick,&cancel).unwrap().value;assert_eq!(applied["revision"],1);
    let post=report(&mut h,q(1,None));assert_eq!(post["collision"]["pairCount"],1);assert_eq!(post["revision"],1);assert_eq!(post["previewId"],Value::Null);
    assert_eq!(h.call(&q(0,None),&cancel).err().unwrap().code,"REVISION_CONFLICT");
}
