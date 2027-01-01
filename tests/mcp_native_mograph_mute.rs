use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},session::{Session,Command},workflows as wf,mograph3d,mograph_geometry as mg};
use serde_json::json;
fn edit(v:serde_json::Value)->Edit{serde_json::from_value(v).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn save_reopen(d:&Document,label:&str){
 let root=std::env::temp_dir().join(format!("mcp-native-mograph-{}-{label}",std::process::id()));std::fs::create_dir_all(&root).unwrap();let path=root.join("project.afp");let bytes=af::storage::project_bytes(d,&path).unwrap();af::storage::atomic_write_new(&path,&bytes).unwrap();assert_eq!(&af::storage::open(&path).unwrap(),d);std::fs::remove_dir_all(root).unwrap();
}
fn apply(s:&mut Session,comp:&str,e:Edit,read:&dyn Fn(&str)->bool){workflow::check_scope(s.document(),comp,&e,read).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.into(),edit:Box::new(e)}]).unwrap();}
#[test]fn actual_existing_native_mograph_geometry_muting_and_viewer_scope(){
 let(mut d,cube)=af::starter::default_cube().unwrap();d.composition_mut().width=160;d.composition_mut().height=120;
 let base=layer(&d,&cube).source.clone().unwrap();let (d,owner)=mograph3d::create(&d,&cube).unwrap();let(d,sibling)=mograph3d::create(&d,&cube).unwrap();
 let owner_source=layer(&d,&owner).source.clone().unwrap();let comp=d.composition().id.clone();let original=d.clone();let mut s=Session::new(d).unwrap();
 let e=edit(json!({"workflowId":"api-mograph","createName":"Native controller Graph","actions":[
  {"action":"addNode","nodeKind":"object_layer","nodeId":"raw","position":[0,0]},
  {"action":"bindLayer","nodeId":"raw","layerId":cube},
  {"action":"addNode","nodeKind":"smooth_subdivision","nodeId":"smooth","position":[200,0]},
  {"action":"connect","fromNode":"raw","fromPort":"Geometry","toNode":"smooth","toInput":"Geometry"},
  {"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[400,0]},
  {"action":"bindLayer","nodeId":"owner","layerId":owner},
  {"action":"connect","fromNode":"smooth","fromPort":"Geometry","toNode":"owner","toInput":"Geometry"},
  {"action":"addNode","nodeKind":"mograph_layer","nodeId":"instances","position":[600,0]},
  {"action":"connect","fromNode":"owner","fromPort":"Instances","toNode":"instances","toInput":"Instances"},
  {"action":"addNode","nodeKind":"layer_stack","nodeId":"stack","position":[800,0]},
  {"action":"connect","fromNode":"instances","fromPort":"Layer","toNode":"stack","toInput":"Layer","toInputIndex":0},
  {"action":"addNode","nodeKind":"image_output","nodeId":"viewer","position":[1000,0]},
  {"action":"connect","fromNode":"stack","fromPort":"Layer","toNode":"viewer","toInput":"Image"}
 ]}));
 assert!(workflow::check_scope(&original,&comp,&e,&|id|id==owner_source).is_err(),"controller original source must be approved even when controller null is readable");
 apply(&mut s,&comp,e,&|id|id==base||id==owner_source);
 let created=s.document().clone();let derived=mg::override_item(&created,&owner).unwrap().to_owned();
 assert_ne!(derived,base);assert_eq!(created.compositions.len(),original.compositions.len());assert_eq!(created.composition().layers,original.composition().layers);
 assert_eq!(mograph3d::plan(&created,&sibling,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().source_item,base);
 let book=wf::read(&created).unwrap();let w=book.workflows.iter().find(|w|w.id=="api-mograph").unwrap();let ctrl=w.nodes.iter().find(|n|n.id=="owner").unwrap();assert!(ctrl.object_mesh_instances);assert!(wf::outputs(ctrl).contains(&"Instances"));
 let (preview,cid)=wf::build_preview(&created,w,"viewer").unwrap();assert_eq!(cid,comp);assert_eq!(preview.compositions.len(),created.compositions.len());
 assert!(workflow::inspect(&created,&comp,&|_|false).unwrap().as_array().unwrap().is_empty());assert_eq!(workflow::inspect(&created,&comp,&|id|id==base||id==owner_source).unwrap()[0]["nodes"].as_array().unwrap().len(),6);
 let mute=edit(json!({"workflowId":"api-mograph","actions":[{"action":"setMuted","nodeId":"smooth","muted":true}]}));
 assert!(workflow::check_scope(&created,&comp,&mute,&|_|false).is_err());
 let mut shared=created.clone();let mut other=shared.assets.iter().find(|a|a.id==derived).unwrap().clone();other.id="independent-native-derived".into();other.name="Independent authored mesh".into();shared.assets.push(other);assert!(workflow::check_scope(&shared,&comp,&mute,&|id|id==base||id==owner_source).is_err(),"unrelated native derived consumer remains denied");
 apply(&mut s,&comp,mute,&|id|id==base||id==owner_source);
 let muted=s.document().clone();assert!(mg::override_item(&muted,&owner).is_none());assert_eq!(layer(&muted,&cube),layer(&original,&cube));
 let mut tampered=muted.clone();tampered.assets.iter_mut().find(|a|a.id==derived).unwrap().name="Not private derived asset".into();
 let unmute=edit(json!({"workflowId":"api-mograph","actions":[{"action":"setMuted","nodeId":"smooth","muted":false}]}));assert!(workflow::check_scope(&tampered,&comp,&unmute,&|id|id==base||id==owner_source).is_err(),"inactive stale private identity cannot widen scope");
 let inspected=workflow::inspect(&muted,&comp,&|id|id==base||id==owner_source).unwrap();let row=inspected[0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="smooth").unwrap();assert_eq!(row["muted"],true);assert_eq!(row["manualAvailability"],"bypass");
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&created);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&muted);
 apply(&mut s,&comp,edit(json!({"workflowId":"api-mograph","actions":[{"action":"setMuted","nodeId":"smooth","muted":false}]})),&|id|id==base||id==owner_source);
 let restored=s.document().clone();assert_eq!(mg::override_item(&restored,&owner),Some(derived.as_str()));assert_eq!(Document::parse(&restored.serialize().unwrap()).unwrap(),restored);save_reopen(&restored,"existing");
}
#[test]fn actual_2d_layer_viewer_and_controller_binding_needs_real_source(){
 let(mut d,asset,source)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[15.,20.],[40.,28.]).unwrap();
 d.composition_mut().width=160;d.composition_mut().height=120;
 let owner=af::mograph::create(&mut d,af::mograph::Source::Layer(source.clone())).unwrap();let comp=d.composition().id.clone();
 let bind=edit(json!({"workflowId":"two","createName":"2D Native instances","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[0,0]},{"action":"bindLayer","nodeId":"owner","layerId":owner},{"action":"addNode","nodeKind":"mograph_layer","nodeId":"instances","position":[200,0]},{"action":"connect","fromNode":"owner","fromPort":"Instances","toNode":"instances","toInput":"Instances"},{"action":"addNode","nodeKind":"image_output","nodeId":"viewer","position":[400,0]},{"action":"connect","fromNode":"instances","fromPort":"Layer","toNode":"viewer","toInput":"Image"}]}));
 assert!(workflow::check_scope(&d,&comp,&bind,&|_|false).is_err());let mut s=Session::new(d.clone()).unwrap();apply(&mut s,&comp,bind,&|id|id==asset);
 let b=wf::read(s.document()).unwrap();let w=b.workflows.iter().find(|w|w.id=="two").unwrap();assert!(w.nodes[0].object_instances);assert!(!w.nodes[0].object_mesh_instances);
 let (preview,cid)=wf::build_preview(s.document(),w,"viewer").unwrap();assert!(preview.compositions.iter().any(|c|c.id==cid));assert_eq!(s.document().composition().layers,d.composition().layers);
 let plain=edit(json!({"workflowId":"plain","createName":"Native 2D Layer","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"shape","position":[0,0]},{"action":"bindLayer","nodeId":"shape","layerId":source},{"action":"addNode","nodeKind":"image_output","nodeId":"view","position":[200,0]},{"action":"connect","fromNode":"shape","fromPort":"Layer","toNode":"view","toInput":"Image"}]}));
 // The same source is already consumed by graph two. Existing shared-scope
 // guard intentionally denies cross-graph edits; a fresh authorized graph
 // on the original document can still bind the plain 2D layer.
 workflow::check_scope(&d,&comp,&plain,&|id|id==asset).unwrap();let a=workflow::apply(&d,&comp,&plain).unwrap();let b=wf::read(&a).unwrap();let w=b.workflows.iter().find(|w|w.id=="plain").unwrap();assert_eq!(wf::outputs(&w.nodes[0]),vec!["Layer"]);assert!(wf::build_preview(&a,w,"view").is_ok());assert_eq!(a.compositions,d.compositions);
}
#[test]fn create_actual_controller_on_existing_source_and_undo_once(){
 let(mut d,cube)=af::starter::default_cube().unwrap();d.composition_mut().width=160;d.composition_mut().height=120;let base=layer(&d,&cube).source.clone().unwrap();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let e=edit(json!({"workflowId":"new-owner","createName":"New MoGraph from cube","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[0,0]},{"action":"createMoGraph","nodeId":"owner","layerId":cube},{"action":"addNode","nodeKind":"mograph_layer","nodeId":"inst","position":[200,0]},{"action":"connect","fromNode":"owner","fromPort":"Instances","toNode":"inst","toInput":"Instances"},{"action":"addNode","nodeKind":"image_output","nodeId":"view","position":[400,0]},{"action":"connect","fromNode":"inst","fromPort":"Layer","toNode":"view","toInput":"Image"}]}));
 assert!(workflow::check_scope(&d,&comp,&e,&|_|false).is_err());apply(&mut s,&comp,e,&|id|id==base);let created=s.document().clone();
 assert_eq!(created.compositions.len(),d.compositions.len());assert_eq!(created.composition().layers.len(),d.composition().layers.len()+1);assert_eq!(layer(&created,&cube),layer(&d,&cube));let b=wf::read(&created).unwrap();let w=b.workflows.iter().find(|w|w.id=="new-owner").unwrap();let owner=w.nodes[0].object_layer.as_deref().unwrap();assert!(mograph3d::generator(layer(&created,owner)));assert!(wf::build_preview(&created,w,"view").is_ok());assert_eq!(Document::parse(&created.serialize().unwrap()).unwrap(),created);save_reopen(&created,"new");
 assert!(workflow::apply(&created,&comp,&edit(json!({"workflowId":"new-owner","actions":[{"action":"createMoGraph","nodeId":"owner","layerId":cube}]}))).is_err());
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&created);
}
