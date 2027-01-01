use aetherflow_headless as af;
use af::{document::{Document,Time},editor,geometry_material as gm,live_geometry_output as live,session::{Session,Command},workflows as wf,text3d::materials};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow){let book=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(d,&book).unwrap();d.validate().unwrap();}
fn chain(d:&Document,w:&mut wf::Workflow,producer:&str)->(String,String,String){
 let material=add(w,"material");node(w,&material).material.as_mut().unwrap().color=[0.2,0.7,0.1];
 let set=add(w,"set_material");let out=add(w,"geometry_output");
 assert_eq!(wf::inputs(node(w,&set)),vec!["Geometry","Material"]);assert_eq!(wf::outputs(node(w,&set)),vec!["Geometry"]);
 edge(d,w,&set,0,producer,"Geometry");edge(d,w,&set,1,&material,"Material");edge(d,w,&out,0,&set,"Geometry");
 (set,material,out)
}
#[test]
fn actual_native_primitive_output_material_assignment_updates_identity_mute_and_mograph(){
 let(mut d,original)=af::starter::default_cube().unwrap();
 let mut w=wf::new_workflow("set-mat-primitive","Native Material");
 let src=add(&mut w,"primitive_source");
 let(set,mat,out)=chain(&d,&mut w,&src);store(&mut d,&w);
 let original_layer=layer(&d,&original).clone();
 let preview=wf::build_preview(&d,&w,&out).unwrap().0;
 assert!(preview.composition().layers.iter().any(|l|l.scene_3d&&l.material.is_some()&&af::lighting::surface(&preview,&l.id).is_some_and(|s|s.color==[0.2,0.7,0.1])));
 let (mut d,b)=live::create(&d,&w.id,&out).unwrap();assert_eq!(layer(&d,&original),&original_layer);
 let material=layer(&d,&b.layer).material.clone().unwrap();let source=layer(&d,&b.layer).source.clone();
 assert_eq!(materials::graph_bindings(&d,&w.id,&mat),vec![material.clone()]);
 assert_eq!(af::lighting::surface(&d,&b.layer).unwrap().color,[0.2,0.7,0.1]);
 let (mut d,controller)=af::mograph3d::create(&d,&b.layer).unwrap();
 let plan=af::mograph3d::plan(&d,&controller,t(),af::parenting3d::IDENTITY).unwrap();
 assert_eq!(plan.source_layer.id,b.layer);assert_eq!(plan.source_layer.material.as_deref(),Some(material.as_str()));assert_eq!(plan.source_item,b.asset);
 let snapshot=d.clone();
 node(&mut w,&mat).material.as_mut().unwrap().color=[0.7,0.1,0.2];store(&mut d,&w);
 assert_eq!(layer(&d,&b.layer).material.as_ref(),Some(&material));assert_eq!(layer(&d,&b.layer).source,source);
 assert_eq!(af::lighting::surface(&d,&b.layer).unwrap().color,[0.7,0.1,0.2]);
 assert_eq!(af::mograph3d::plan(&d,&controller,t(),af::parenting3d::IDENTITY).unwrap().source_layer.material.as_ref(),Some(&material));
 assert_eq!(layer(&d,&original),&original_layer);
 let mut s=Session::new(snapshot.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&snapshot);
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 node(&mut w,&set).muted=true;store(&mut d,&w);assert!(layer(&d,&b.layer).material.is_none());
 node(&mut w,&set).muted=false;store(&mut d,&w);assert_eq!(layer(&d,&b.layer).material.as_ref(),Some(&material));
 node(&mut w,&set).inputs[1]=None;store(&mut d,&w);assert!(layer(&d,&b.layer).material.is_none());
 edge(&d,&mut w,&set,1,&mat,"Material");store(&mut d,&w);assert_eq!(layer(&d,&b.layer).material.as_ref(),Some(&material));
 let detached=live::detach(&d,&w.id,&out).unwrap();assert_eq!(layer(&detached,&b.layer).material.as_ref(),Some(&material));
}
#[test]
fn shape_profile_extrude_material_and_existing_object_only_owner(){
 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[40.,24.]).unwrap();
 let mut w=wf::new_workflow("set-mat-profile","Native extruded shape");
 let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,&shape).unwrap();let src=n.id.clone();w.nodes.push(n);
 let ext=add(&mut w,"profile_extrude");edge(&d,&mut w,&ext,0,&src,"Profile");
 let(_,_,out)=chain(&d,&mut w,&ext);store(&mut d,&w);let (d,b)=live::create(&d,&w.id,&out).unwrap();
 assert_eq!(af::lighting::surface(&d,&b.layer).unwrap().color,[0.2,0.7,0.1]);assert!(af::geometry::recipe(d.assets.iter().find(|a|a.id==b.asset).unwrap()).is_some());

 let(mut d,cube)=af::starter::default_cube().unwrap();let raw=layer(&d,&cube).source.clone().unwrap();
 let(sibling,Command::ReplaceDocument{document})=editor::instance(&d,&raw).unwrap()else{panic!()};d=document;
 d=af::scene3d::toggle(&d,&[sibling.clone()],true).unwrap();let previous=layer(&d,&cube).clone();let other=layer(&d,&sibling).clone();
 let mut w=wf::new_workflow("set-mat-existing","Existing native 3D object");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let(set,mat,out)=chain(&d,&mut w,&src);store(&mut d,&w);
 let mut d=gm::apply_direct(&d,&w.id,&out).unwrap();let assigned=layer(&d,&cube).material.clone().unwrap();
 assert_eq!(layer(&d,&cube).source,previous.source);assert_eq!(layer(&d,&cube).object_transform,previous.object_transform);
 assert_eq!(layer(&d,&sibling),&other);assert_eq!(af::lighting::surface(&d,&cube).unwrap().color,[0.2,0.7,0.1]);
 node(&mut w,&set).muted=true;store(&mut d,&w);assert_eq!(layer(&d,&cube),&previous);assert!(gm::direct_applied(&d,&w.id,&out));
 node(&mut w,&set).muted=false;store(&mut d,&w);assert_eq!(layer(&d,&cube).material.as_ref(),Some(&assigned));
 node(&mut w,&mat).material.as_mut().unwrap().color=[0.4,0.2,0.9];store(&mut d,&w);assert_eq!(af::lighting::surface(&d,&cube).unwrap().color,[0.4,0.2,0.9]);
 let detached=gm::detach_direct(&d,&w.id,&out).unwrap();assert_eq!(layer(&detached,&cube),&previous);assert_eq!(layer(&detached,&sibling),&other);
}
#[test]
fn existing_modeling_owner_and_volume_assignment_are_independent(){
 let(mut d,cube)=af::starter::default_cube().unwrap();let previous=layer(&d,&cube).clone();
 let mut w=wf::new_workflow("set-mat-smooth","Model then Material");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let smooth=add(&mut w,"smooth_subdivision");edge(&d,&mut w,&smooth,0,&src,"Geometry");
 let(set,mat,out)=chain(&d,&mut w,&smooth);store(&mut d,&w);
 let mut d=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&out).unwrap();
 assert_ne!(layer(&d,&cube).source,previous.source);let assigned=layer(&d,&cube).material.clone().unwrap();
 assert_eq!(af::lighting::surface(&d,&cube).unwrap().color,[0.2,0.7,0.1]);
 node(&mut w,&set).muted=true;store(&mut d,&w);assert_eq!(layer(&d,&cube).material,previous.material);
 node(&mut w,&set).muted=false;store(&mut d,&w);assert_eq!(layer(&d,&cube).material.as_ref(),Some(&assigned));
 assert_eq!(materials::graph_bindings(&d,&w.id,&mat),vec![assigned]);
 let restored=af::modeling_nodes::detach_object_layer_geometry(&d,&w.id,&out).unwrap();assert_eq!(layer(&restored,&cube),&previous);
}
#[test]
fn actual_cpu_reference_pixels_respond_to_same_native_graph_material_id(){
 let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;
 let mut w=wf::new_workflow("set-mat-reference-pixels","Native material pixel proof");
 let src=add(&mut w,"primitive_source");node(&mut w,&src).primitive_source.as_mut().unwrap().dimensions=[80.;3];
 let(_,mat,out)=chain(&d,&mut w,&src);store(&mut d,&w);
 let (mut d,b)=live::create(&d,&w.id,&out).unwrap();
 let id=layer(&d,&b.layer).material.clone();
 let before=af::render::at_time(&d,t()).unwrap();
 node(&mut w,&mat).material.as_mut().unwrap().color=[0.8,0.05,0.12];store(&mut d,&w);
 let after=af::render::at_time(&d,t()).unwrap();
 assert_eq!(layer(&d,&b.layer).material,id);
 assert_ne!(before.pixels,after.pixels,"actual CPU native reference image must respond to the shared graph shader, not merely metadata");
 assert!(before.pixels.chunks_exact(4).zip(after.pixels.chunks_exact(4)).filter(|(a,b)|a!=b).count()>100);
}
