use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::Geometry,workflows as wf};
fn fixture(source:f64, threshold:f64)->(Document,wf::Workflow,String,String,String){
 let mut d=af::editor::blank();let mut w=wf::new_workflow("volume-to-mesh","Analytic fog to mesh");
 w.width=d.composition().width;w.height=d.composition().height;
 let mut f=wf::new_node(&w,"volume_field");let e=f.effect.as_mut().unwrap();e.params.insert("source_shape".into(),3.);e.params.insert("source".into(),source);e.params.insert("center_x".into(),65.);e.params.insert("center_y".into(),30.);e.params.insert("center_z".into(),100.);e.params.insert("aspect_x".into(),0.5);e.params.insert("aspect_z".into(),0.75);e.params.insert("yaw".into(),90.);
 let fid=f.id.clone();w.nodes.push(f);
 let mut m=wf::new_node(&w,"volume_to_mesh");assert_eq!(wf::inputs(&m),vec!["Volume"]);assert_eq!(wf::outputs(&m),vec!["Geometry"]);
 if let Some(af::modeling_nodes::Settings::VolumeToMesh{settings})=&mut m.modeling{settings.threshold=threshold;settings.resolution=12;}else{panic!("missing typed controls")}
 let mid=m.id.clone();w.nodes.push(m);
 let o=wf::new_node(&w,"geometry_output");let oid=o.id.clone();w.nodes.push(o);
 wf::connect_in_document(&d,&mut w,&mid,0,Some(wf::Link{node:fid.clone(),port:"Volume".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&oid,0,Some(wf::Link{node:mid.clone(),port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();(d,w,fid,mid,oid)
}
fn mesh(d:&Document,id:&str,t:Time)->std::sync::Arc<af::media::MeshGeometry>{af::primitives::source_geometry_at(d,d.assets.iter().find(|a|a.id==id).unwrap(),t).unwrap()}
#[test]fn native_typed_volume_recipe_live_geometry_source_undo_reopen(){
 let(d,mut w,f,m,o)=fixture(0.65,0.42);
 let(d,owner)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
 let t=Time::new(0,1).unwrap();let before=mesh(&d,&owner.asset,t);
 assert!(before.1.len()>100);assert!(matches!(af::geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()),Some(Geometry::VolumeToMesh(_))));
 assert!(d.required_features.iter().any(|f|f==af::volume_to_mesh::FEATURE));
 let field=w.nodes.iter().find(|n|n.id==f).unwrap().clone();let mut changed=d.clone();
 if let Some(af::modeling_nodes::Settings::VolumeToMesh{settings})=&mut w.nodes.iter_mut().find(|n|n.id==m).unwrap().modeling{settings.threshold=0.52;}
 wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let after=mesh(&changed,&owner.asset,t);assert_ne!(before,after);
 assert_eq!(wf::read(&changed).unwrap().workflows[0].nodes.iter().find(|n|n.id==f).unwrap(),&field);
 assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 let mut session=af::session::Session::new(d.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(mesh(session.document(),&owner.asset,t),before);session.redo(session.revision()).unwrap();assert_eq!(mesh(session.document(),&owner.asset,t),after);
 // Actual source domain center/corners: output default layer is composition center, native local mesh Y-up.
 let c=changed.composition();let l=c.layers.iter().find(|l|l.id==owner.layer).unwrap();let p=l.object_transform.as_ref().unwrap().position;
 let corners=af::volume::domain_corners(&changed,field.effect.as_ref().unwrap());let lo=std::array::from_fn::<_,3,_>(|i|corners.iter().map(|v|v[i]).fold(f64::INFINITY,f64::min));let hi=std::array::from_fn::<_,3,_>(|i|corners.iter().map(|v|v[i]).fold(f64::NEG_INFINITY,f64::max));
 assert!(after.0.iter().all(|v|{let world=[p[0]+v[0]as f64,p[1]-v[1]as f64,p[2]+v[2]as f64];(0..3).all(|i|world[i]>=lo[i]-1e-3&&world[i]<=hi[i]+1e-3)}));
}
#[test]fn native_empty_and_advection_refuse_publication_without_source_changes(){
 let(d,w,_,_,o)=fixture(0.,0.42);assert!(af::live_geometry_output::create(&d,&w.id,&o).unwrap_err().contains("empty"));
 let(mut d,mut w,f,_,o)=fixture(0.65,0.42);w.nodes.iter_mut().find(|n|n.id==f).unwrap().effect.as_mut().unwrap().params.insert("source_shape".into(),0.);
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 assert!(af::live_geometry_output::create(&d,&w.id,&o).unwrap_err().contains("analytic procedural fog"));
}

#[test]fn actual_scoped_mcp_volume_geometry_material_prepare_and_refuse_wrong_port(){
 use serde_json::{json,Value};use af::{capabilities::dispatch::Grant,creative,mcp::Server,session::Session};
 let scratch=std::env::temp_dir().canonicalize().unwrap().join(format!("native-volume-mesh-test-{}",std::process::id()));std::fs::create_dir(&scratch).unwrap();
 #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&scratch,std::fs::Permissions::from_mode(0o700)).unwrap();}
 struct Cleanup(std::path::PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}let _cleanup=Cleanup(scratch.clone());
 let mut d=af::editor::blank();let c=d.composition_mut();c.width=320;c.height=180;
 let comp=d.composition().id.clone();let sess=Session::new(d).unwrap();let mut g=Grant::read_only(&sess,&[comp.clone()]).unwrap();g.allow_persistent_previews(&sess).unwrap();g.allow_creative(&sess,&[comp.clone()],creative::Resources::new(&scratch,Default::default()).unwrap(),false).unwrap();let mut s=Server::with_grant(sess,g,"nativeVolumeMeshTest").unwrap();
 let rpc=|s:&mut Server,method:&str,params:Value|{let v=s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();assert!(v.get("error").is_none(),"{v}");v["result"].clone()};
 rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native volume mesh","version":"1"},"capabilities":{}}));assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
 let call=|s:&mut Server,name:&str,args:Value|rpc(s,"tools/call",json!({"name":name,"arguments":args}));
 let sid=call(&mut s,"aetherflow.session",json!({}))["structuredContent"]["sessionId"].as_u64().unwrap();
 let op=json!({"kind":"workflowEdit","edit":{"workflowId":"mesh-native","createName":"Editable iso surface","resolution":[320,180],"actions":[
 {"action":"addNode","nodeId":"field","nodeKind":"volume_field","position":[0,0]},
 {"action":"configure","nodeId":"field","effectParameters":{"source_shape":3,"source":0.65}},
 {"action":"addNode","nodeId":"mesh","nodeKind":"volume_to_mesh","position":[200,0]},
 {"action":"configure","nodeId":"mesh","modeling":{"kind":"volumeToMesh","settings":{"threshold":0.42,"resolution":12,"smoothing":0}}},
 {"action":"connect","fromNode":"field","fromPort":"Volume","toNode":"mesh","toInput":"Volume"},
 {"action":"addNode","nodeId":"material","nodeKind":"material","position":[200,100]},
 {"action":"addNode","nodeId":"set","nodeKind":"set_material","position":[400,0]},
 {"action":"connect","fromNode":"mesh","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"material","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeId":"out","nodeKind":"geometry_output","position":[600,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
 ]}});
 let edit=|s:&mut Server,op:Value|call(s,"creative.edit",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":op}}));
 let p=edit(&mut s,op.clone());assert_eq!(p["isError"],false,"{p}");let id=p["structuredContent"]["previewId"].as_u64().unwrap();
 assert_eq!(call(&mut s,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":0,"action":"discard","previewId":id}))["isError"],false);
 let mut bad=op;bad["edit"]["actions"][4]["fromPort"]=json!("Image");assert_eq!(edit(&mut s,bad)["isError"],true);
 assert_eq!(call(&mut s,"aetherflow.session",json!({}))["structuredContent"]["revision"],0);
}
