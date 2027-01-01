use aetherflow_headless as af;
use af::{workflows as wf,document::{Document,Time},geometry::{self,Geometry},curve_profile_workflow as cp,session::{Session,Command}};
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a wf::Workflow,id:&str)->&'a wf::Node{w.nodes.iter().find(|n|n.id==id).unwrap()}
fn link(d:&Document,w:&mut wf::Workflow,src:&str,port:&str,dst:&str){wf::connect_in_document(d,w,dst,0,Some(wf::Link{node:src.into(),port:port.into()})).unwrap();}
#[test]fn actual_graph_owned_profile_live_fill_extrude_and_bezier_edit(){
 let mut d=af::editor::blank();let initial=d.composition().layers.len();let assets=d.assets.len();let comp=d.composition().id.clone();
 let mut w=wf::new_workflow("profile-node","Node-owned profile");
 let src=add(&mut w,"curve_profile_2d");let source=node(&w,&src).item.clone().unwrap();assert_eq!(wf::outputs(node(&w,&src)),["Profile"]);assert!(wf::inputs(node(&w,&src)).is_empty());
 let fill=add(&mut w,"fill_profile");let extrude=add(&mut w,"profile_extrude");let bevel=add(&mut w,"bevel_profile");
 let fo=add(&mut w,"geometry_output");let eo=add(&mut w,"geometry_output");let bo=add(&mut w,"geometry_output");
 for id in [&fill,&extrude,&bevel]{link(&d,&mut w,&src,"Profile",id);}for(a,b)in[(&fill,&fo),(&extrude,&eo),(&bevel,&bo)]{link(&d,&mut w,a,"Geometry",b);}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();assert_eq!(d.composition().layers.len(),initial);assert_eq!(d.assets.len(),assets+1);
 for out in [&fo,&eo,&bo]{let (next,_)=af::live_geometry_output::create(&d,&w.id,out).unwrap();d=next;}
 d.validate().unwrap();assert_eq!(d.compositions.len(),1);assert_eq!(d.composition().layers.len(),initial+3);
 let owners=[&fo,&eo,&bo].map(|o|af::live_geometry_output::owner(&d,&w.id,o).unwrap());for o in &owners{assert_eq!(o.composition,comp);}
 let mesh=|doc:&Document,oid:&str|{let a=doc.assets.iter().find(|a|a.id==oid).unwrap();geometry::evaluate(doc,geometry::recipe(a).unwrap(),Time::new(0,1).unwrap()).unwrap()};
 let before=d.clone();let old=owners.iter().map(|o|mesh(&d,&o.asset)).collect::<Vec<_>>();
 let mut book=wf::read(&d).unwrap();let row=book.workflows[0].nodes.iter_mut().find(|n|n.id==src).unwrap();let s=row.curve_profile.as_mut().unwrap();s.knots[0].anchor[0]+=25.;s.knots[0].outgoing[1]*=1.2;assert!(s.split(1,0.5));let path=s.path();
 let mut changed=d.clone();wf::store(&mut changed,&book).unwrap();changed.validate().unwrap();
 assert_eq!(changed.assets.len(),d.assets.len());assert_eq!(changed.composition().layers,d.composition().layers);
 assert_eq!(changed.assets.iter().find(|a|a.id==source).unwrap().path_geometry,Some(path));
 for(i,o)in owners.iter().enumerate(){assert_eq!(af::live_geometry_output::owner(&changed,&w.id,[&fo,&eo,&bo][i]).unwrap(),*o);let m=mesh(&changed,&o.asset);assert_ne!(m.mesh.0,old[i].mesh.0);let recipe=geometry::recipe(changed.assets.iter().find(|a|a.id==o.asset).unwrap()).unwrap();match recipe{Geometry::Shape(r)=>assert_eq!(r.shape,source),Geometry::Solid(r)=>assert_eq!(r.shape,source),_=>panic!("not native profile")}}
 let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&changed);
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 let mut bad=book.clone();bad.workflows[0].nodes.iter_mut().find(|n|n.id==src).unwrap().curve_profile.as_mut().unwrap().closed=false;let mut unchanged=changed.clone();assert!(wf::store(&mut unchanged,&bad).is_err());assert_eq!(unchanged,changed);
 let mut bad=cp::Spec::default();bad.knots.swap(1,2);assert!(bad.check().is_err());
}
#[test]fn open_disconnected_profile_and_exact_split(){
 let mut d=af::editor::blank();let initial=d.composition().layers.len();let mut w=wf::new_workflow("open-profile","Open profile");let id=add(&mut w,"curve_profile_2d");let n=w.nodes.iter_mut().find(|n|n.id==id).unwrap();let s=n.curve_profile.as_mut().unwrap();s.closed=false;assert!(s.split(1,0.5));s.check().unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();let dst=add(&mut w,"fill_profile");assert!(wf::connect_in_document(&d,&mut w,&dst,0,Some(wf::Link{node:id,port:"Profile".into()})).is_err());assert_eq!(d.composition().layers.len(),initial);
}
