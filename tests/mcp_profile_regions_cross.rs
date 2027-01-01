use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},session::{Session,Command},face_materials::{self,ProfileRegion as R},workflows as wf};
use serde_json::json;
fn e(v:serde_json::Value)->Edit{serde_json::from_value(v).unwrap()}
#[test]fn native_mcp_profile_region_scope_and_cube_range_stay_distinct(){
 let (d,shape,_)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[0.,0.],[180.,110.]).unwrap();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let cat=workflow::catalog();let n=cat.as_array().unwrap().iter().find(|n|n["kind"]=="select_profile_regions").unwrap();assert_eq!(n["profileRegionLabels"],json!(["Front cap","Back cap","Sides / bevel / chips"]));assert_eq!(n["outputs"],json!(["Face Selection"]));
 let edit=e(json!({"workflowId":"profile-material","createName":"Native profile regions","actions":[
 {"action":"addNode","nodeKind":"project_source","nodeId":"profile","position":[0,0]},
 {"action":"bindItem","nodeId":"profile","assetId":shape},
 {"action":"addNode","nodeKind":"profile_extrude","nodeId":"extrude","position":[200,0]},
 {"action":"connect","fromNode":"profile","fromPort":"Profile","toNode":"extrude","toInput":"Profile"},
 {"action":"addNode","nodeKind":"select_profile_regions","nodeId":"regions","position":[300,150]},
 {"action":"configure","nodeId":"regions","profileRegionRange":[0,1]},
 {"action":"connect","fromNode":"extrude","fromPort":"Geometry","toNode":"regions","toInput":"Geometry"},
 {"action":"addNode","nodeKind":"material","nodeId":"front","position":[300,280]},
 {"action":"configure","nodeId":"front","material":{"color":[0.9,0.1,0.1],"metallic":0,"roughness":0.7}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[450,0]},
 {"action":"configure","nodeId":"set","selectedFaces":true},
 {"action":"connect","fromNode":"extrude","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"front","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"connect","fromNode":"regions","fromPort":"Face Selection","toNode":"set","toInput":"Face Selection"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[650,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
 ]}));
 assert!(workflow::check_scope(&d,&comp,&edit,&|_|false).is_err());workflow::check_scope(&d,&comp,&edit,&|id|id==shape).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(edit)}]).unwrap();let created=s.document().clone();let owner=af::live_geometry_output::owner(&created,"profile-material","out").unwrap();
 assert_eq!(created.compositions.len(),d.compositions.len());assert_eq!(face_materials::profile_slots(&created,&owner.layer).iter().map(|x|x.region).collect::<Vec<_>>(),vec![R::Front,R::Back]);assert!(face_materials::slots(&created,&owner.layer).is_empty());assert_eq!(created.assets.iter().find(|a|a.id==shape),d.assets.iter().find(|a|a.id==shape));
 let ins=workflow::inspect(&created,&comp,&|id|id==shape).unwrap();let n=ins[0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="regions").unwrap();assert_eq!(n["profileRegionRange"],json!([0,1]));assert_eq!(n["faceCount"],3);
 for extra in [json!({"faceRange":[0,1]}),json!({"profileRegionRange":[0,3]}),json!({"profileRegionRange":[2,1]}),json!({"modeling":{"kind":"profileRegions","regions":["front","side"]}})]{let mut a=json!({"action":"configure","nodeId":"regions"});a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());let ed=e(json!({"workflowId":"profile-material","actions":[a]}));let r=s.revision();assert!(s.apply(r,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(ed)}]).is_err());assert_eq!(s.revision(),r);assert_eq!(s.document(),&created);}
 let moved=e(json!({"workflowId":"profile-material","actions":[{"action":"configure","nodeId":"regions","profileRegionRange":[2,2]}]}));assert!(workflow::check_scope(&created,&comp,&moved,&|_|false).is_err());workflow::check_scope(&created,&comp,&moved,&|id|id==shape).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(moved)}]).unwrap();let changed=s.document().clone();assert_eq!(face_materials::profile_slots(&changed,&owner.layer).iter().map(|x|x.region).collect::<Vec<_>>(),vec![R::Side]);assert_eq!(af::live_geometry_output::owner(&changed,"profile-material","out"),Some(owner.clone()));assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 let book=wf::read(&changed).unwrap();let w=book.workflows.iter().find(|w|w.id=="profile-material").unwrap();assert_eq!(af::geometry_material::face_selection_count(&changed,w,"regions").unwrap(),3);
 let before=af::render::at_time(&created,Time::new(0,1).unwrap()).unwrap();let after=af::render::at_time(&changed,Time::new(0,1).unwrap()).unwrap();assert_ne!(before.pixels,after.pixels);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&created);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);
 let cube=e(json!({"workflowId":"cube-range","createName":"Cube ranges unchanged","actions":[{"action":"addNode","nodeKind":"select_faces","nodeId":"faces","position":[0,0]},{"action":"configure","nodeId":"faces","faceRange":[0,5]}]}));let c=workflow::apply(&d,&comp,&cube).unwrap();let bad=e(json!({"workflowId":"cube-range","actions":[{"action":"configure","nodeId":"faces","profileRegionRange":[0,2]}]}));assert!(workflow::apply(&c,&comp,&bad).is_err());
}
#[test]fn native_mcp_profile_collection_regions_share_actual_material_semantics(){
 let(d,a,_)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[0.,0.],[100.,70.]).unwrap();let(d,b,_)=af::shape_contents::create_item_layer_at(&d,false,[0.,0.],[90.,60.]).unwrap();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let edit=e(json!({"workflowId":"collection-material","createName":"Native Collection regions","actions":[
 {"action":"addNode","nodeKind":"project_source","nodeId":"a","position":[0,0]},{"action":"bindItem","nodeId":"a","assetId":a},
 {"action":"addNode","nodeKind":"project_source","nodeId":"b","position":[0,150]},{"action":"bindItem","nodeId":"b","assetId":b},
 {"action":"addNode","nodeKind":"profile_collection","nodeId":"collection","position":[200,0]},{"action":"configure","nodeId":"collection","modeling":{"kind":"profileCollection","offsets":[[-100,0],[100,0],[0,100],[0,-100]]}},
 {"action":"connect","fromNode":"a","fromPort":"Profile","toNode":"collection","toInput":"Profile A"},{"action":"connect","fromNode":"b","fromPort":"Profile","toNode":"collection","toInput":"Profile B"},
 {"action":"addNode","nodeKind":"profile_extrude","nodeId":"extrude","position":[400,0]},{"action":"connect","fromNode":"collection","fromPort":"Profile Collection","toNode":"extrude","toInput":"Profile"},
 {"action":"addNode","nodeKind":"select_profile_regions","nodeId":"regions","position":[400,150]},{"action":"configure","nodeId":"regions","profileRegionRange":[0,2]},{"action":"connect","fromNode":"extrude","fromPort":"Geometry","toNode":"regions","toInput":"Geometry"},
 {"action":"addNode","nodeKind":"material","nodeId":"mat","position":[400,300]},{"action":"configure","nodeId":"mat","material":{"color":[0.2,0.5,0.8],"metallic":0,"roughness":0.7}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[600,0]},{"action":"configure","nodeId":"set","selectedFaces":true},{"action":"connect","fromNode":"extrude","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},{"action":"connect","fromNode":"regions","fromPort":"Face Selection","toNode":"set","toInput":"Face Selection"},{"action":"connect","fromNode":"mat","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[800,0]},{"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}
 ]}));
 assert!(workflow::check_scope(&d,&comp,&edit,&|id|id==a).is_err());workflow::check_scope(&d,&comp,&edit,&|id|id==a||id==b).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(edit)}]).unwrap();
 let created=s.document().clone();let owner=af::live_geometry_output::owner(&created,"collection-material","out").unwrap();assert_eq!(created.compositions.len(),d.compositions.len());assert_eq!(face_materials::profile_slots(&created,&owner.layer).iter().map(|x|x.region).collect::<Vec<_>>(),vec![R::Front,R::Back,R::Side]);let item=created.assets.iter().find(|x|x.id==owner.asset).unwrap();let recipe=af::geometry::recipe(item).unwrap();let af::geometry::Geometry::ProfileCollection(r)=recipe else{panic!()};assert_eq!(r.members.len(),2);
 let bad=e(json!({"workflowId":"collection-material","actions":[{"action":"addNode","nodeKind":"fill_profile","nodeId":"fill","position":[350,400]},{"action":"connect","fromNode":"collection","fromPort":"Profile Collection","toNode":"fill","toInput":"Profile"},{"action":"connect","fromNode":"fill","fromPort":"Geometry","toNode":"regions","toInput":"Geometry"},{"action":"connect","fromNode":"fill","fromPort":"Geometry","toNode":"set","toInput":"Geometry"}]}));assert!(workflow::apply(&created,&comp,&bad).is_err(),"open Fill must not receive closed Profile region semantics");
 assert_eq!(Document::parse(&created.serialize().unwrap()).unwrap(),created);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&created);
}
