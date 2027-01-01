use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},curve3d::{self as cv,CurvePreset,Curve,Knot},document::{Document,Time},session::{Session,Command},geometry::{self,Geometry}};
use serde_json::{json,Value};
fn edit(v:Value)->Edit{serde_json::from_value(v).unwrap()}
fn apply(s:&mut Session,comp:&str,e:Edit){workflow::check_scope(s.document(),comp,&e,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.into(),edit:Box::new(e)}]).unwrap();}
fn find<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
#[test]fn actual_native_two_panel_target_scope_is_transitive(){
 let(mut d,source)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();let src=find(&d,&source).source.clone().unwrap();
 let mut ids=vec![];
 for width in [90.,30.] {
   let (mut n,l)=cv::create_preset(&d,CurvePreset::Circle).unwrap();
   let asset=find(&n,&l).source.clone().unwrap();let pts=[[-width/2.,-40.,0.],[width/2.,-40.,0.],[width/2.,40.,0.],[-width/2.,40.,0.]];
   let c=Curve{closed:true,up:[0.,0.,1.],knots:pts.into_iter().enumerate().map(|(i,anchor)|Knot{id:i as u32+1,anchor,incoming:[0.;3],outgoing:[0.;3],tracks:vec![]}).collect()};
   cv::store(&mut n,&asset,c).unwrap();n.validate().unwrap();d=n;ids.push(asset);
 }
 let mut s=Session::new(d).unwrap();
 let target_edit=edit(json!({"workflowId":"panel-target","createName":"Two actual unequal native panels","actions":[
 {"action":"addNode","nodeId":"guide0","nodeKind":"curve_guide","position":[0,0]},{"action":"bindItem","nodeId":"guide0","assetId":ids[0]},
 {"action":"addNode","nodeId":"guide1","nodeKind":"curve_guide","position":[0,100]},{"action":"bindItem","nodeId":"guide1","assetId":ids[1]},
 {"action":"addNode","nodeId":"collection","nodeKind":"profile_collection","position":[200,0]},
 {"action":"configure","nodeId":"collection","modeling":{"kind":"profileCollection","offsets":[[-65,0],[65,0],[0,0],[0,0]]}},
 {"action":"connect","fromNode":"guide0","fromPort":"Profile","toNode":"collection","toInput":"Profile A"},
 {"action":"connect","fromNode":"guide1","fromPort":"Profile","toNode":"collection","toInput":"Profile B"},
 {"action":"addNode","nodeId":"fill","nodeKind":"fill_profile","position":[400,0]},
 {"action":"connect","fromNode":"collection","fromPort":"Profile Collection","toNode":"fill","toInput":"Profile"},
 {"action":"addNode","nodeId":"out","nodeKind":"geometry_output","position":[600,0]},
 {"action":"connect","fromNode":"fill","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}]}));
 apply(&mut s,&comp,target_edit);let t=af::live_geometry_output::owner(s.document(),"panel-target","out").unwrap();
 let target_id=t.layer.clone();let target_asset=t.asset.clone();let recipe=geometry::recipe(s.document().assets.iter().find(|a|a.id==target_asset).unwrap()).unwrap();
 let Geometry::ProfileCollection(recipe)=recipe else{panic!("native target not collection");};assert_eq!(recipe.members.iter().map(|m|m.source.clone()).collect::<Vec<_>>(),ids);
 let (created,owner)=af::mograph3d::create(s.document(),&source).unwrap();let own=find(&created,&owner).source.clone().unwrap();let stage=find(&created,&owner).modifiers[1].id.clone();
 let e=edit(json!({"workflowId":"placement-owner","createName":"Separate native controller","actions":[{"action":"addNode","nodeId":"controller","nodeKind":"object_layer","position":[0,0]},{"action":"bindLayer","nodeId":"controller","layerId":owner},{"action":"configureInstances","nodeId":"controller","distributionId":stage,"distribution":{"kind":"surface","targetLayerId":target_id},"copies":48}]}));
 let full=|id:&str|id==src||id==own||id==target_asset||ids.iter().any(|x|x==id);
 assert!(workflow::check_scope(&created,&comp,&e,&|id|id==src||id==own).is_err(),"must deny actual target asset without read grant");
 let partial=|id:&str|id==src||id==own||id==target_asset||id==ids[0];
 let missing=workflow::check_scope(&created,&comp,&e,&partial);
 let expect_hardened=true;
 assert_eq!(missing.is_err(),expect_hardened,"partial target source policy mismatch: {missing:?}");
 workflow::check_scope(&created,&comp,&e,&full).unwrap();
 let after=workflow::apply(&created,&comp,&e).unwrap();let plan=af::mograph3d::plan(&after,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();
 assert_eq!(plan.placements.len(),48);let m=&find(&after,&owner).modifiers[1];let samples=af::mograph3d::surface_samples(Some(&after),m,Time::new(0,1).unwrap()).unwrap();
 let left=samples.iter().filter(|p|p.triangle.unwrap()<2).count();assert_eq!(left,36,"3:1 actual world-area: 36 samples of larger 90×80 panel, 12 of smaller 30×80");
 assert_eq!(find(&after,&owner).modifiers[1].id,stage);assert_eq!(find(&after,&target_id),find(&created,&target_id));assert_eq!(find(&after,&source),find(&created,&source));assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
 let visible=workflow::inspect(&after,&comp,&partial).unwrap();let found=visible.as_array().unwrap().iter().any(|w|w["id"]=="placement-owner");assert_eq!(!found,expect_hardened);
 println!("Actual target recipe source grant: direct target denied, all actual source grants accepted; partial source grant {} (expected hardened={expect_hardened}), 48 native placements, same owner/target/source",if missing.is_err(){"denied"}else{"accepted"});
}
