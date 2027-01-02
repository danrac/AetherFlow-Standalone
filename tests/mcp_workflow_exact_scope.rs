use aetherflow_headless as af;
use af::{editor,creative::workflow::{self,Edit},workflows as wf,session::{Session,Command}};
use serde_json::json;
fn edit(v:serde_json::Value)->Edit{serde_json::from_value(v).unwrap()}
const A:&str="hero-facade-left-mid-roof";
const B:&str="hero-facade-left-mid-roof-service";
fn create(id:&str)->Edit{edit(json!({"workflowId":id,"createName":id,"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[80,80,80],"segments":32,"color":[0.2,0.2,0.2]}},
 {"action":"addNode","nodeKind":"material","nodeId":"mat","position":[100,100]},
 {"action":"configure","nodeId":"mat","material":{"color":[0.8,0.1,0.1],"metallic":0,"roughness":0.5}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[200,100]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"mat","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,100]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}]}))}
fn change(id:&str)->Edit{edit(json!({"workflowId":id,"actions":[{"action":"configure","nodeId":"mat","material":{"color":[0.1,0.4,0.8],"metallic":0,"roughness":0.5}}]}))}
#[test]
fn native_workflow_prefix_ids_edit_independently_real_shared_owner_still_refused(){
 let mut d=editor::blank();let comp=d.composition().id.clone();d.composition_mut().width=160;d.composition_mut().height=120;
 let mut s=Session::new(d).unwrap();for id in [A,B]{let e=create(id);workflow::check_scope(s.document(),&comp,&e,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();}
 let baseline=s.document().clone();let owner_a=af::live_geometry_output::owner(&baseline,A,"out").unwrap();let owner_b=af::live_geometry_output::owner(&baseline,B,"out").unwrap();assert_ne!(owner_a.asset,owner_b.asset);
 let a0=af::lighting::surface(&baseline,&owner_a.layer).unwrap();let b0=af::lighting::surface(&baseline,&owner_b.layer).unwrap();
 let e=change(A);workflow::check_scope(&baseline,&comp,&e,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 assert_ne!(af::lighting::surface(s.document(),&owner_a.layer).unwrap(),a0);assert_eq!(af::lighting::surface(s.document(),&owner_b.layer).unwrap(),b0);
 let e=change(B);workflow::check_scope(s.document(),&comp,&e,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 assert_eq!(af::lighting::surface(s.document(),&owner_a.layer).unwrap().color,[0.1,0.4,0.8]);assert_eq!(af::lighting::surface(s.document(),&owner_b.layer).unwrap().color,[0.1,0.4,0.8]);
 // Actual additional workflow binds the exact same native Object Layer source.
 let mut shared=baseline.clone();let mut book=wf::read(&shared).unwrap();let mut third=wf::new_workflow("actual-shared-owner","Shared actual Object Layer");let mut object=wf::new_node(&third,"object_layer");wf::bind(&shared,&mut object,&comp).unwrap();wf::bind_object_layer(&shared,&mut object,Some(&owner_a.layer)).unwrap();third.nodes.push(object);book.workflows.push(third);wf::store(&mut shared,&book).unwrap();
 assert!(workflow::check_scope(&shared,&comp,&change(A),&|_|true).is_err(),"true shared native owner must remain protected");
 assert!(workflow::check_scope(&shared,&comp,&change(B),&|_|true).is_ok(),"prefix-only independent graph still editable");
}
