use aetherflow_headless as af;
use af::{document::{Document,Time},editor,face_materials,geometry_material as gm,live_geometry_output as live,quad_model::{Face,FACES},workflows as wf,session::{Session,Command},text3d::materials};
fn t()->Time{Time::new(0,1).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn mat(w:&mut wf::Workflow,color:[f64;3])->String{let id=add(w,"material");node(w,&id).material.as_mut().unwrap().color=color;id}
fn set(d:&Document,w:&mut wf::Workflow,geometry:&str,material:&str,selection:Option<&str>)->String{
 let id=add(w,"set_material");
 if selection.is_some(){let n=node(w,&id);n.material_face_selection=true;n.inputs.resize(wf::inputs(n).len(),None);}
 edge(d,w,&id,0,geometry,"Geometry");edge(d,w,&id,1,material,"Material");
 if let Some(selection)=selection{edge(d,w,&id,2,selection,"Face Selection");}id
}
fn select(d:&Document,w:&mut wf::Workflow,src:&str,start:usize,end:usize)->String{
 let id=add(w,"select_faces");
 let n=node(w,&id);assert_eq!(n.name,"Select Faces");assert_eq!(n.kind,"face_selection");
 n.modeling=Some(af::modeling_nodes::Settings::FaceSelection{faces:gm::range_faces(start,end).unwrap()});
 edge(d,w,&id,0,src,"Geometry");id
}
fn provider(d:&Document,w:&str,n:&str)->String{materials::graph_bindings(d,w,n).first().unwrap().clone()}
#[test]
fn native_root_ranges_ordered_overrides_restore_and_actual_cpu_pixels(){
 let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;
 let mut w=wf::new_workflow("faces-root","Root Face Materials");
 let src=add(&mut w,"primitive_source");node(&mut w,&src).primitive_source.as_mut().unwrap().dimensions=[80.;3];
 let base=mat(&mut w,[0.17,0.2,0.8]);let all=set(&d,&mut w,&src,&base,None);
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&all,"Geometry");store(&mut d,&w);
 let(mut d,b)=live::create(&d,&w.id,&out).unwrap();let base_id=provider(&d,&w.id,&base);
 let before=d.clone();let baseline=af::render::at_time(&d,t()).unwrap().pixels;
 let a=mat(&mut w,[0.8,0.08,0.1]);let sel_a=select(&d,&mut w,&src,0,2);let first=set(&d,&mut w,&all,&a,Some(&sel_a));
 let z=mat(&mut w,[0.1,0.8,0.14]);let sel_z=select(&d,&mut w,&src,2,4);let second=set(&d,&mut w,&first,&z,Some(&sel_z));
 edge(&d,&mut w,&out,0,&second,"Geometry");store(&mut d,&w);
 assert_eq!(gm::face_selection_count(&d,&w,&sel_a).unwrap(),6);
 assert_eq!(gm::face_range(&gm::range_faces(2,4).unwrap()),Some((2,4)));assert!(gm::range_faces(4,2).is_err()&&gm::range_faces(0,6).is_err());
 let a_id=provider(&d,&w.id,&a);let z_id=provider(&d,&w.id,&z);
 let slots=face_materials::slots(&d,&b.layer);
 assert_eq!(slots.iter().map(|s|s.face).collect::<Vec<_>>(),FACES[..5]);
 assert_eq!(slots.iter().map(|s|s.material.as_str()).collect::<Vec<_>>(),vec![&a_id,&a_id,&z_id,&z_id,&z_id]);
 assert_eq!(layer(&d,&b.layer).material.as_ref(),Some(&base_id));assert_eq!(layer(&d,&b.layer).source,layer(&before,&b.layer).source);
 let modified=af::render::at_time(&d,t()).unwrap().pixels;
 let changed=baseline.chunks_exact(4).zip(modified.chunks_exact(4)).filter(|(x,y)|x!=y).count();
 assert!(changed>100,"actual face-specific CPU reference pixels must respond");
 node(&mut w,&second).muted=true;store(&mut d,&w);
 assert_eq!(face_materials::slots(&d,&b.layer).iter().map(|s|s.material.as_str()).collect::<Vec<_>>(),vec![&a_id,&a_id,&a_id]);
 node(&mut w,&second).muted=false;store(&mut d,&w);assert_eq!(face_materials::slots(&d,&b.layer),slots);
 let reopened=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(reopened,d);assert_eq!(af::render::at_time(&reopened,t()).unwrap().pixels,modified);
 let mut session=Session::new(before.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
 let mut bad=w.clone();let other=add(&mut bad,"primitive_source");edge(&d,&mut bad,&sel_a,0,&other,"Geometry");
 let saved=d.clone();assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![bad]}).is_err());assert_eq!(d,saved);
 let mut wrong=w.clone();node(&mut wrong,&src).primitive_source.as_mut().unwrap().kind=af::primitive_workflow::Kind::Sphere;
 assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![wrong]}).is_err());assert_eq!(d,saved);
 let detached=live::detach(&d,&w.id,&out).unwrap();assert_eq!(face_materials::slots(&detached,&b.layer),slots);
}
#[test]
fn certified_smooth_root_lineage_retains_material_over_topology_change_and_mograph(){
 let mut d=editor::blank();let mut w=wf::new_workflow("faces-smooth","Stable Smooth lineage");
 let src=add(&mut w,"primitive_source");let smooth=add(&mut w,"smooth_subdivision");edge(&d,&mut w,&smooth,0,&src,"Geometry");
 let selection=select(&d,&mut w,&smooth,1,1);let material=mat(&mut w,[0.8,0.2,0.1]);let s=set(&d,&mut w,&smooth,&material,Some(&selection));
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&s,"Geometry");store(&mut d,&w);
 assert_eq!(gm::face_selection_count(&d,&w,&selection).unwrap(),6);
 let (d,b)=live::create(&d,&w.id,&out).unwrap();let slots=face_materials::slots(&d,&b.layer);assert_eq!(slots[0].face,Face::Front);
 let (mut d,owner)=af::mograph3d::create(&d,&b.layer).unwrap();
 let first=af::primitives::source_geometry_at(&d,d.assets.iter().find(|a|a.id==b.asset).unwrap(),t()).unwrap().1.len();
 node(&mut w,&smooth).modeling=Some(af::modeling_nodes::Settings::SmoothSubdivision{levels:3,smoothing:0.7,crease:0.1});store(&mut d,&w);
 assert!(af::primitives::source_geometry_at(&d,d.assets.iter().find(|a|a.id==b.asset).unwrap(),t()).unwrap().1.len()>first);
 let plan=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.source_item,b.asset);assert_eq!(face_materials::slots(&d,&plan.source_layer.id),slots);
 assert_eq!(gm::face_selection_count(&d,&w,&selection).unwrap(),6);
 let mut wrong=w.clone();node(&mut wrong,&material).material.as_mut().unwrap().transmission=0.5;
 let before=d.clone();assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![wrong]}).is_err());assert_eq!(d,before);
}
#[test]
fn existing_native_cube_face_selection_siblings_and_detach_keep_materials(){
 let(mut d,cube)=af::starter::default_cube().unwrap();let raw=layer(&d,&cube).source.clone().unwrap();
 let (other,Command::ReplaceDocument{document})=editor::instance(&d,&raw).unwrap()else{panic!()};d=document;d=af::scene3d::toggle(&d,&[other.clone()],true).unwrap();
 let original=layer(&d,&cube).clone();let sibling=layer(&d,&other).clone();
 let mut w=wf::new_workflow("faces-direct","Specific native Cube layer");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let selection=select(&d,&mut w,&src,4,5);let material=mat(&mut w,[0.6,0.3,0.1]);let s=set(&d,&mut w,&src,&material,Some(&selection));let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&s,"Geometry");store(&mut d,&w);
 assert_eq!(gm::face_selection_count(&d,&w,&selection).unwrap(),6);
 let mut d=gm::apply_direct(&d,&w.id,&out).unwrap();assert_eq!(layer(&d,&cube),&original);assert_eq!(layer(&d,&other),&sibling);
 let slots=face_materials::slots(&d,&cube);assert_eq!(slots.iter().map(|s|s.face).collect::<Vec<_>>(),vec![Face::Left,Face::Right]);assert!(face_materials::slots(&d,&other).is_empty());
 node(&mut w,&s).muted=true;store(&mut d,&w);assert!(face_materials::slots(&d,&cube).is_empty());
 node(&mut w,&s).muted=false;store(&mut d,&w);assert_eq!(face_materials::slots(&d,&cube),slots);
 let restored=gm::detach_direct(&d,&w.id,&out).unwrap();assert!(face_materials::slots(&restored,&cube).is_empty());assert_eq!(layer(&restored,&cube),&original);assert_eq!(layer(&restored,&other),&sibling);
}

#[test]
#[ignore="native GPU primary and off-camera secondary face material acceptance; run only with explicit GPU lease"]
fn native_gpu_primary_and_offcamera_reflection_use_actual_root_face_material(){
 let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 let (d,mirror)=af::primitives::add(&d,"cube").unwrap();let (mut d,target)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{
  let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=pos;tr.rotation=[0.;3];tr.scale=scale;
 }
 let light=af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
 af::lighting::set(&mut d,&mirror,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
 af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.22;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},light).unwrap();
 af::editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.diffuse_bounce=false;}
 let mut w=wf::new_workflow("faces-gpu-secondary","Native root-face secondary proof");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&target)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let selection=select(&d,&mut w,&src,0,0);
 let material=mat(&mut w,[0.82,0.08,0.04]);node(&mut w,&material).material.as_mut().unwrap().emission=0.4;
 let s=set(&d,&mut w,&src,&material,Some(&selection));let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&s,"Geometry");store(&mut d,&w);
 let mut d=gm::apply_direct(&d,&w.id,&out).unwrap();let slot=face_materials::slots(&d,&target);assert_eq!(slot[0].face,Face::Back);
 let draw=|doc:&Document|{doc.validate().unwrap();af::gpu_scene::take_used();let image=af::render::at_time_gpu_cancelable(doc,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());image};
 let mut primary=d.clone();primary.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().visible=false;
 primary.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position=[128.,72.,0.];
 // Camera-facing front is not the selected back: rotate to expose it.
 primary.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().rotation=[0.,180.,0.];
 let image_primary=draw(&primary);
 let off_red=draw(&d);
 d.composition_mut().render_engine.final_render.scene_reflections=true;
 let on_red=draw(&d);
 let before=d.clone();
 node(&mut w,&material).material.as_mut().unwrap().color=[0.04,0.25,0.82];store(&mut d,&w);
 assert_eq!(face_materials::slots(&d,&target),slot);
 let on_blue=draw(&d);
 let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
 let off_blue=draw(&off);assert_eq!(off_red.pixels,off_blue.pixels,"target is off-camera; only actual reflection can change pixels");
 let delta=on_red.pixels.iter().zip(&on_blue.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
 assert!(delta>20,"actual off-camera secondary Back root shader changes reflected pixels");
 let mut primary_blue=primary;store(&mut primary_blue,&w);
 let image_blue=draw(&primary_blue);let primary_delta=image_primary.pixels.iter().zip(&image_blue.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
 assert!(primary_delta>20,"actual native primary root shader changes pixels");
 assert_eq!(layer(&before,&target),layer(&d,&target),"only shader provider changed");
 println!("actual GPU Back-face primary changed {primary_delta} pixels; off-camera mirror secondary changed {delta} pixels, disabled reflection exact");
}
