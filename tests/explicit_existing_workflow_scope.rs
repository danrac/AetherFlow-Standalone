use aetherflow_headless as af;
use af::{capabilities::dispatch::{self,Grant,Invocation,Outcome},creative::{self,workflow},session::Session};
use serde_json::json;
use std::sync::atomic::AtomicBool;
#[test]
fn exact_owner_selected_artist_graph_prepare_without_persisting_scope(){
 let d=af::editor::blank();let comp=d.composition().id.clone();
 let edit=serde_json::from_value(json!({"workflowId":"artist","createName":"Artist model","actions":[{"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},{"action":"addNode","nodeKind":"material","nodeId":"mat","position":[0,100]},{"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[200,0]},{"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},{"action":"connect","fromNode":"mat","fromPort":"Material","toNode":"set","toInput":"Material"},{"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[300,0]},{"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}]})).unwrap();
 let mut artist=workflow::apply(&d,&comp,&edit).unwrap();artist.extensions.remove("org.aetherflow.creative-workflow-scope");artist.validate().unwrap();
 let session=Session::new(artist.clone()).unwrap();let ids=artist.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>();let root=std::env::temp_dir().canonicalize().unwrap();
 let grant=|authorized:bool|{let mut g=Grant::read_only(&session,&[comp.clone()]).unwrap();g.allow_asset_sources(&session,&ids).unwrap();let r=creative::Resources::new(&root,Default::default()).unwrap();let r=if authorized{r.with_existing_workflows(&artist,&comp,&["artist".into()],&|id|ids.iter().any(|a|a==id)).unwrap()}else{r};g.allow_creative(&session,&[comp.clone()],r,false).unwrap();g};
 let inv=Invocation{version:1,session_id:session.session_id(),expected_revision:session.revision(),capability:"creative.edit".into(),arguments:json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"artist","actions":[{"action":"configure","nodeId":"mat","material":{"color":[0.1,0.6,0.8],"roughness":0.5,"metallic":0}}]}}})};
 let cancel=AtomicBool::new(false);assert!(dispatch::invoke(&session,&grant(false),&inv,&cancel).is_err());
 assert!(matches!(dispatch::invoke(&session,&grant(true),&inv,&cancel).unwrap(),Outcome::Prepared(_)));assert_eq!(session.document(),&artist);
 assert!(creative::Resources::new(&root,Default::default()).unwrap().with_existing_workflows(&artist,&comp,&["artist".into()],&|_|false).is_err());
 assert!(creative::Resources::new(&root,Default::default()).unwrap().with_existing_workflows(&artist,&comp,&["missing".into()],&|_|true).is_err());
 let r=creative::Resources::new(&root,Default::default()).unwrap().with_existing_workflows(&artist,&comp,&["artist".into()],&|_|true).unwrap();
 let op=serde_json::from_value(inv.arguments["operation"].clone()).unwrap();let cmds=creative::commands(&artist,&comp,op,&r).unwrap();let mut scratch=Session::new(artist.clone()).unwrap();scratch.apply(scratch.revision(),&cmds).unwrap();assert_ne!(scratch.document(),&artist);assert!(!scratch.document().extensions.contains_key("org.aetherflow.creative-workflow-scope"));scratch.undo(scratch.revision()).unwrap();assert_eq!(scratch.document(),&artist);
}
