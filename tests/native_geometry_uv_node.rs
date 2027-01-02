use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},geometry_uv as uv,mesh_modifiers::{Stack,Operation},quad_model::Face,workflows as wf,session::{Session,Command}};
use std::sync::Arc;
fn at()->Time{Time::new(0,1).unwrap()}
fn source(d:&Document)->String{d.composition().layers.iter().find(|l|l.scene_3d&&l.source.is_some()&&l.light.is_none()).unwrap().source.clone().unwrap()}
#[test]
fn exact_native_chart_selection_projection_and_stale_refusal(){
 let(d,_)=af::starter::default_cube().unwrap();let raw=source(&d);let item=d.assets.iter().find(|a|a.id==raw).unwrap();
 let recipe=Geometry::Cube{source:raw,steps:vec![]};let base=uv::source_geometry(&d,&recipe,true,at()).unwrap();
 assert_eq!(base.uvs,af::primitives::texture_coordinates(item.primitive.as_ref().unwrap()).unwrap());
 assert_eq!(uv::islands(&base).unwrap().len(),6);
 let settings=uv::Settings{selection:uv::Selection::Island{topology:uv::topology(&base).unwrap(),chart:uv::chart(&base).unwrap(),seed_face:2},scale:[-1.,1.],..Default::default()};
 let changed=uv::apply(&base,&settings).unwrap();assert!(Arc::ptr_eq(&base.mesh,&changed.mesh));assert_eq!(base.normals,changed.normals);assert_eq!(base.lineage,changed.lineage);assert_eq!(base.regions,changed.regions);
 for i in 0..12{if i==2||i==3{assert_ne!(base.uvs[i],changed.uvs[i]);}else{assert_eq!(base.uvs[i],changed.uvs[i]);}}
 assert!(uv::apply(&changed,&settings).is_err(),"stale island witness");
 assert!(uv::apply(&base,&uv::Settings{projection:uv::Projection::PlanarXy,..Default::default()}).is_err(),"all Cube sides include edge-on triangles");
 let selected=uv::Settings{selection:uv::Selection::CubeRoots{faces:vec![Face::Front]},projection:uv::Projection::PlanarXy,..Default::default()};
 assert!(uv::apply(&base,&selected).is_ok());
 let stacked=Stack::append(recipe,Operation::UvPlacement{settings,raw_cube:true}).unwrap();
 assert_eq!(geometry::evaluate(&d,&stacked,at()).unwrap().uvs,changed.uvs);
}
#[test]
fn native_uv_object_graph_same_owner_roundtrip_and_history(){
 let(mut d,layer)=af::starter::default_cube().unwrap();let raw=source(&d);let c=d.composition().id.clone();
 let mut w=wf::new_workflow("uv-placement","UV Placement");let mut base=wf::new_node(&w,"object_layer");wf::bind(&d,&mut base,&c).unwrap();wf::bind_object_layer(&d,&mut base,Some(&layer)).unwrap();let oid=base.id.clone();w.nodes.push(base);
 let mut n=wf::new_node(&w,"uv_placement");let id=n.id.clone();assert_eq!(wf::inputs(&n),vec!["Geometry"]);assert_eq!(wf::outputs(&n),vec!["Geometry"]);
 n.modeling=Some(af::modeling_nodes::Settings::UvPlacement{settings:uv::Settings{selection:uv::Selection::CubeRoots{faces:vec![Face::Front]},scale:[-1.,1.],..Default::default()}});w.nodes.push(n);let out=wf::new_node(&w,"geometry_output");let sid=out.id.clone();w.nodes.push(out);
 for(to,from)in [(&id,&oid),(&sid,&id)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let applied=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&sid).unwrap();let owner=source(&applied);assert_ne!(owner,raw);assert!(applied.required_features.contains(&uv::FEATURE.to_string()));
 let eval=|d:&Document|geometry::evaluate(d,geometry::recipe(d.assets.iter().find(|a|a.id==owner).unwrap()).unwrap(),at()).unwrap();
 let a=eval(&applied);let mut changed=applied.clone();let mut book=wf::read(&changed).unwrap();let n=book.workflows[0].nodes.iter_mut().find(|n|n.id==id).unwrap();let Some(af::modeling_nodes::Settings::UvPlacement{settings})=&mut n.modeling else{panic!()};settings.offset=[0.25,0.];
 wf::store(&mut changed,&book).unwrap();assert_eq!(source(&changed),owner);let b=eval(&changed);assert_eq!(a.mesh.0,b.mesh.0);assert_eq!(a.mesh.1,b.mesh.1);assert_ne!(a.uvs,b.uvs);
 let reopened=Document::parse(&changed.serialize().unwrap()).unwrap();assert_eq!(eval(&reopened).uvs,b.uvs);
 let mut s=Session::new(applied.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(1).unwrap();assert_eq!(s.document(),&applied);s.redo(2).unwrap();assert_eq!(s.document(),&changed);
}
