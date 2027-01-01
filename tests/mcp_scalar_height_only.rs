use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},session::{Command,Session},document::{Document,Time,ProjectItem}};
use serde_json::json;
fn fixture(gpu:bool){
 let mut d=af::editor::blank();af::editor::feature(&mut d,"project-items.v1");af::editor::feature(&mut d,"media-sources.v1");
 let file=std::env::temp_dir().join(format!("scalar-height-mcp-{}.png",std::process::id()));
 let mut bytes=Vec::new();for y in 0..32{for x in 0..32{let v=(x*7+y/5)as u8;bytes.extend_from_slice(&[v,v,v,255]);}}
 image::save_buffer(&file,&bytes,32,32,image::ColorType::Rgba8).unwrap();
 d.assets.push(ProjectItem{id:"height-source".into(),name:"Raw direct Height".into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(file.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});let c=d.composition().id.clone();
 let e:Edit=serde_json::from_value(json!({"workflowId":"scalar-mcp-height","createName":"Native Height only","resolution":[64,64],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"addNode","nodeKind":"project_source","nodeId":"height","position":[0,120]},{"action":"bindItem","nodeId":"height","assetId":"height-source"},
 {"action":"addNode","nodeKind":"material","nodeId":"material","position":[220,100]},
 {"action":"configure","nodeId":"material","material":{"color":[0.27,0.46,0.32],"roughness":0.6,"metallic":0,"projection":"triplanar","displacement":0.003}},
 {"action":"connect","fromNode":"height","fromPort":"Layer","toNode":"material","toInput":"Displacement Map"},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[440,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"material","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[660,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
 ]})).unwrap();
 assert!(workflow::check_scope(&d,&c,&e,&|_|false).is_err());workflow::check_scope(&d,&c,&e,&|id|id=="height-source").unwrap();
 let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let next=session.document().clone();let owner=af::live_geometry_output::owner(&next,"scalar-mcp-height","out").unwrap();let surface=af::lighting::surface(&next,&owner.layer).unwrap();assert!(surface.texture.is_none());assert_eq!(surface.maps.height.as_deref(),Some("height-source"));assert!(surface.maps.has_height_displacement());assert_eq!(surface.color,[0.27,0.46,0.32]);assert_eq!(Document::parse(&next.serialize().unwrap()).unwrap(),next);
 let bad:Edit=serde_json::from_value(json!({"workflowId":"scalar-mcp-height","actions":[{"action":"connect","fromNode":"height","fromPort":"Layer","toNode":"material","toInput":"Roughness"}]})).unwrap();assert!(workflow::apply(&next,&c,&bad).is_err());
 if gpu{
   let draw=|doc:&Document|{
      af::gpu_scene::take_used();let cap=af::profile_capture::begin();
      let image=af::render::at_time_gpu_preview_cancelable(doc,Time::new(0,1).unwrap(),4,&||false).unwrap().readback_image().unwrap();
      assert!(af::gpu_scene::take_used());(image,cap.finish_report())
   };
   let (im,report)=draw(&next);assert!(report.counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));assert!(im.pixels.iter().any(|p|p[3]>0.1));
   let mut neutral=next.clone();let mut book=af::workflows::read(&neutral).unwrap();let mat=book.workflows.iter_mut().find(|w|w.id=="scalar-mcp-height").unwrap().nodes.iter_mut().find(|n|n.id=="material").unwrap();mat.material.as_mut().unwrap().maps.displacement=0.;af::workflows::store(&mut neutral,&book).unwrap();
   let (flat,_)=draw(&neutral);assert!(im.pixels!=flat.pixels,"real scoped imported Height must alter physical owner pixels");assert!(draw(&next).0.pixels==im.pixels);
 }
 session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);let _=std::fs::remove_file(file);
}

#[test]
fn actual_mcp_scalar_base_imported_only_height_owned_native_undo_reopen(){fixture(false)}
#[test]
#[ignore="exclusive native Metal"]
fn actual_mcp_scalar_base_imported_only_height_native_render(){fixture(true)}
