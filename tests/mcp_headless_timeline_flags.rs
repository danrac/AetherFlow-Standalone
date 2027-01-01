use aetherflow_headless as af;
use af::{capabilities::dispatch::{self,Grant,Invocation,Outcome},creative,editor,session::Session,document::Document};
use serde_json::json;
use std::sync::atomic::AtomicBool;
#[test]
fn scoped_native_timeline_flags_route_and_one_undo(){
 let mut d=editor::blank();let comp=d.composition().id.clone();let a=creative::solid("reference".into(),"Reference".into(),[32.,32.],[0.,0.],[1.,0.,0.,1.],None);let b=creative::solid("artwork".into(),"Artwork".into(),[48.,48.],[0.,0.],[0.,1.,0.,1.],None);
 d.composition_mut().layer_order=vec![b.id.clone(),a.id.clone()];d.composition_mut().layers=vec![b,a];editor::feature(&mut d,"transform-2d.v1");d.validate().unwrap();
 let initial=d.clone();let mut s=Session::new(d).unwrap();let root=std::env::temp_dir().canonicalize().unwrap();let resources=creative::Resources::new(&root,Default::default()).unwrap();let op=json!({"kind":"batch","operations":[{"kind":"guideLayer","layer":"reference","enabled":true},{"kind":"solo","layer":"artwork","enabled":true},{"kind":"scaleLink","layer":"artwork","linked":false}]});
 let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],resources.clone(),false).unwrap();let req=Invocation{version:1,session_id:s.session_id(),expected_revision:0,capability:"creative.edit".into(),arguments:json!({"compositionId":comp,"operation":op})};assert!(matches!(dispatch::invoke(&s,&g,&req,&AtomicBool::new(false)).unwrap(),Outcome::Prepared(_)));assert_eq!(s.document(),&initial);
 let commands=creative::commands(&initial,&comp,serde_json::from_value(op).unwrap(),&resources).unwrap();s.apply(0,&commands).unwrap();let after=s.document().clone();
 let art=after.composition().layers.iter().find(|l|l.id=="artwork").unwrap();let reference=after.composition().layers.iter().find(|l|l.id=="reference").unwrap();assert!(art.solo&&art.scale_unlinked&&reference.guide_layer);
 let mut expected=initial.composition().layers.iter().find(|l|l.id=="artwork").unwrap().clone();expected.solo=true;expected.scale_unlinked=true;assert_eq!(art,&expected);let mut expected=initial.composition().layers.iter().find(|l|l.id=="reference").unwrap().clone();expected.guide_layer=true;assert_eq!(reference,&expected);
 assert!(af::guide_layer::has_active(&after));assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);s.undo(1).unwrap();assert_eq!(s.document(),&initial);
 let catalog=dispatch::creative_operations(&["guideLayer".into(),"solo".into(),"scaleLink".into()]).unwrap();assert!(catalog["operationSchema"].to_string().contains("guideLayer"));assert!(catalog["capabilityCoverage"]["groups"].as_array().unwrap().iter().any(|g|g["category"]=="layers"&&g["creativeOperations"].as_array().unwrap().iter().any(|o|o=="guideLayer")));
}
