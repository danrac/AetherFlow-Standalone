use aetherflow_headless as af;
use af::{document::Time,editor,geometry,workflows as wf,water_surface};
#[test]fn actual_native_water_surface_graph_live_output_animates_same_mesh_identity(){
 let mut d=editor::blank();let mut w=wf::new_workflow("water-surface-proof","Water Surface");
 let n=wf::new_node(&w,"water_surface");assert!(wf::inputs(&n).is_empty());assert_eq!(wf::outputs(&n),vec!["Geometry"]);let source=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"geometry_output");let output=n.id.clone();w.nodes.push(n);wf::connect(&mut w,&output,0,Some(wf::Link{node:source.clone(),port:"Geometry".into()})).unwrap();
 let mut book=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(&mut d,&book).unwrap();d.validate().unwrap();assert!(d.required_features.iter().any(|f|f==water_surface::FEATURE));
 let(mut d,owner)=af::live_geometry_output::create(&d,&w.id,&output).unwrap();let asset=d.assets.iter().find(|a|a.id==owner.asset).unwrap();let g=geometry::recipe(asset).unwrap();assert!(matches!(g,geometry::Geometry::WaterSurface(_)));
 let a=geometry::evaluate(&d,g,Time::new(0,1).unwrap()).unwrap();let b=geometry::evaluate(&d,g,Time::new(1,24).unwrap()).unwrap();let aa=geometry::evaluate(&d,g,Time::new(0,1).unwrap()).unwrap();
 assert_eq!(a.mesh.1,b.mesh.1);assert_eq!(a.uvs,b.uvs);assert_ne!(a.mesh.0,b.mesh.0);assert_ne!(a.normals,b.normals);assert!(std::sync::Arc::ptr_eq(&a,&aa));
 let af::modeling_nodes::Settings::WaterSurface{recipe}=book.workflows[0].nodes[0].modeling.as_mut().unwrap()else{panic!()};recipe.primary.amplitude=1.75;
 wf::store(&mut d,&book).unwrap();d.validate().unwrap();let asset=d.assets.iter().find(|a|a.id==owner.asset).unwrap();let edited=geometry::evaluate(&d,geometry::recipe(asset).unwrap(),Time::new(0,1).unwrap()).unwrap();assert_ne!(a.mesh.0,edited.mesh.0);
 assert_eq!(af::live_geometry_output::owner(&d,&w.id,&output),Some(owner));assert_eq!(af::document::Document::parse(&d.serialize().unwrap()).unwrap(),d);
}

#[test]fn actual_scoped_mcp_water_create_and_edit_native_owner_without_assets(){
 use af::creative::workflow::{self,Edit};use af::session::{Command,Session};use serde_json::json;
 let d=editor::blank();let c=d.composition().id.clone();let recipe=water_surface::Recipe::default();
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-water-mcp","createName":"Water surface","actions":[
  {"action":"addNode","nodeKind":"water_surface","nodeId":"water","position":[0,0]},
  {"action":"configure","nodeId":"water","modeling":af::modeling_nodes::Settings::WaterSurface{recipe:recipe.clone()}},
  {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[250,0]},
  {"action":"connect","fromNode":"water","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
  {"action":"createOutput","nodeId":"out"}]})).unwrap();
 workflow::check_scope(&d,&c,&e,&|_|false).unwrap();let mut sess=Session::new(d).unwrap();
 sess.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let before=sess.document().clone();let owner=af::live_geometry_output::owner(&before,"native-water-mcp","out").unwrap();
 let source=before.assets.iter().find(|a|a.id==owner.asset).unwrap();let g=geometry::evaluate(&before,geometry::recipe(source).unwrap(),Time::new(0,1).unwrap()).unwrap();
 let mut edited=recipe;edited.primary.amplitude=1.5;
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-water-mcp","actions":[{"action":"configure","nodeId":"water","modeling":af::modeling_nodes::Settings::WaterSurface{recipe:edited}}]})).unwrap();
 workflow::check_scope(&before,&c,&e,&|_|false).unwrap();sess.apply(sess.revision(),&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(e)}]).unwrap();
 let after=sess.document();assert_eq!(af::live_geometry_output::owner(after,"native-water-mcp","out"),Some(owner.clone()));
 let source=after.assets.iter().find(|a|a.id==owner.asset).unwrap();let f=geometry::evaluate(after,geometry::recipe(source).unwrap(),Time::new(0,1).unwrap()).unwrap();
 assert_ne!(g.mesh.0,f.mesh.0);assert_eq!(g.uvs,f.uvs);assert_eq!(g.mesh.1,f.mesh.1);assert_eq!(after.assets.iter().filter(|a|a.path.is_some()).count(),0);
 sess.undo(sess.revision()).unwrap();assert_eq!(sess.document(),&before);
}

#[test]
#[ignore="exclusive GPU native animated Water Surface geometry proof"]
fn actual_native_water_surface_render_changes_with_time_and_restores(){
 let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=320;c.height=240;}
 let mut w=wf::new_workflow("native-water-render","Native live Water Surface");let n=wf::new_node(&w,"water_surface");let sid=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"geometry_output");let oid=n.id.clone();w.nodes.push(n);wf::connect(&mut w,&oid,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,owner)=af::live_geometry_output::create(&d,&w.id,&oid).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap().object_transform.as_mut().unwrap().position=[160.,120.,0.];
 af::lighting::set(&mut d,&owner.layer,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,enabled:true,smooth:true,color:[0.12,0.35,0.4],roughness:0.24,..Default::default()},af::lighting::Light{ambient:0.05,intensity:1.,direction:[0.5,0.,0.8660254038],fill:None,..Default::default()}).unwrap();
 let d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:15.,pitch:22.,distance:480.,focal:Some(500.),..Default::default()}).unwrap();
 let draw=|f|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(&d,Time::new(f,24).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let a=draw(0);let b=draw(7);assert!(a.pixels.iter().any(|p|p[3]>0.));assert_ne!(a.pixels,b.pixels);assert_eq!(a.pixels,draw(0).pixels);
 if let Some(root)=std::env::var_os("AF_WATER_SURFACE_PROOF_OUT"){let p=std::path::PathBuf::from(root);std::fs::create_dir_all(&p).unwrap();for(i,im)in [a,b].iter().enumerate(){std::fs::write(p.join(format!("native-water-{i}.png")),af::render::png_bytes(im).unwrap()).unwrap();}}
}
