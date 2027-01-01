use aetherflow_headless as af;
use af::{editor,document::Time,creative::workflow::{self,Edit},workflows as wf,session::{Session,Command}};
use serde_json::json;
fn edit(value:serde_json::Value)->Edit{serde_json::from_value(value).unwrap()}
fn model_edit()->Edit{edit(json!({"workflowId":"graph-sample","createName":"Editable cube workflow","actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[80,80,80],"segments":32,"color":[0.2,0.2,0.2]}},
 {"action":"addNode","nodeKind":"material","nodeId":"red","position":[100,100]},
 {"action":"configure","nodeId":"red","material":{"color":[0.8,0.1,0.1],"metallic":0,"roughness":0.5}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[200,100]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"red","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,100]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
]}))}
#[test]fn typed_native_graph_is_editable_atomic_and_actual_pixels_change(){
 let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let initial=model_edit();workflow::check_scope(&d,&comp,&initial,&|_|false).unwrap();
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(initial)}]).unwrap();
 let created=s.document().clone();let owner=af::live_geometry_output::owner(&created,"graph-sample","out").unwrap();assert_eq!(owner.composition,comp);assert_eq!(created.assets.len(),d.assets.len()+2);
 let native=wf::read(&created).unwrap();let graph=native.workflows.iter().find(|w|w.id=="graph-sample").unwrap();assert_eq!(graph.nodes.len(),4);assert_eq!(graph.nodes[0].item.as_deref(),Some("primitive-source-graph-sample-cube"));let old=af::render::at_time(&created,Time::new(0,1).unwrap()).unwrap().pixels;
 let patch=edit(json!({"workflowId":"graph-sample","actions":[{"action":"configure","nodeId":"red","material":{"color":[0.1,0.2,0.8],"metallic":0,"roughness":0.5}}]}));workflow::check_scope(&created,&comp,&patch,&|_|false).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(patch)}]).unwrap();
 let updated=s.document().clone();assert_eq!(af::live_geometry_output::owner(&updated,"graph-sample","out"),Some(owner));let new=af::render::at_time(&updated,Time::new(0,1).unwrap()).unwrap().pixels;assert!(old!=new,"native reference image must respond to actual material edit");
 let bad=edit(json!({"workflowId":"graph-sample","actions":[{"action":"connect","fromNode":"red","fromPort":"Material","toNode":"out","toInput":"Geometry"}]}));let rev=s.revision();assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(bad)}]).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&updated);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&created);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&updated);
 let output=workflow::inspect(&updated,&comp,&|_|false).unwrap();assert_eq!(output[0]["nodes"].as_array().unwrap().len(),4);
}
#[test]fn refuses_out_of_scope_binding_and_unowned_graph(){
 let mut d=editor::blank();let comp=d.composition().id.clone();let mut w=wf::new_workflow("artist-graph","Unowned native graph");w.nodes.push(wf::new_node(&w,"primitive_source"));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();
 let edit_existing=edit(json!({"workflowId":"artist-graph","actions":[{"action":"addNode","nodeKind":"material","nodeId":"bad","position":[0,0]}]}));assert!(workflow::check_scope(&d,&comp,&edit_existing,&|_|true).is_err());assert!(workflow::apply(&d,&comp,&edit_existing).is_err());
 let bind=edit(json!({"workflowId":"new-graph","createName":"Scoped","actions":[{"action":"addNode","nodeKind":"project_source","nodeId":"a","position":[0,0]},{"action":"bindItem","nodeId":"a","assetId":"other-asset"}]}));assert!(workflow::check_scope(&d,&comp,&bind,&|_|false).is_err());
}
#[test]fn native_profile_and_existing_object_layer_paths(){
 let(d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[50.,30.]).unwrap();let comp=d.composition().id.clone();let e=edit(json!({"workflowId":"profile-example","createName":"Editable Shape Extrude","actions":[
 {"action":"addNode","nodeKind":"project_source","nodeId":"shape","position":[0,0]},
 {"action":"bindItem","nodeId":"shape","assetId":shape},
 {"action":"addNode","nodeKind":"profile_extrude","nodeId":"extrude","position":[200,0]},
 {"action":"configure","nodeId":"extrude","modeling":{"kind":"profileExtrude","depth":24,"animation":null,"side_tint":[1,1,1]}},
 {"action":"connect","fromNode":"shape","fromPort":"Profile","toNode":"extrude","toInput":"Profile"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"extrude","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
 ]}));workflow::check_scope(&d,&comp,&e,&|id|id==shape).unwrap();let next=workflow::apply(&d,&comp,&e).unwrap();let b=af::live_geometry_output::owner(&next,"profile-example","out").unwrap();assert!(af::geometry::recipe(next.assets.iter().find(|a|a.id==b.asset).unwrap()).is_some());assert!(workflow::inspect(&next,&comp,&|_|false).unwrap().as_array().unwrap().is_empty(),"ungranted asset should redact whole graph from inspection");
 let(d,cube)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();let layer=d.composition().layers.iter().find(|l|l.id==cube).unwrap().clone();let source=layer.source.clone().unwrap();
 let e=edit(json!({"workflowId":"existing-cube","createName":"Native Object Layer Material","actions":[
 {"action":"addNode","nodeKind":"object_layer","nodeId":"object","position":[0,0]},
 {"action":"bindLayer","nodeId":"object","layerId":cube},
 {"action":"addNode","nodeKind":"material","nodeId":"blue","position":[100,100]},
 {"action":"configure","nodeId":"blue","material":{"color":[0.1,0.3,0.9],"metallic":0,"roughness":0.7}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"assign","position":[200,0]},
 {"action":"connect","fromNode":"object","fromPort":"Geometry","toNode":"assign","toInput":"Geometry"},
 {"action":"connect","fromNode":"blue","fromPort":"Material","toNode":"assign","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"assign","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"applyToObjectLayer","nodeId":"out"}
 ]}));workflow::check_scope(&d,&comp,&e,&|id|id==source).unwrap();let n=workflow::apply(&d,&comp,&e).unwrap();assert_eq!(n.composition().layers.len(),d.composition().layers.len());assert_eq!(af::lighting::surface(&n,&cube).unwrap().color,[0.1,0.3,0.9]);let detach=edit(json!({"workflowId":"existing-cube","actions":[{"action":"detachObjectLayer","nodeId":"out"}]}));let restored=workflow::apply(&n,&comp,&detach).unwrap();assert_eq!(restored.composition().layers.iter().find(|l|l.id==cube).unwrap(),&layer);
}
