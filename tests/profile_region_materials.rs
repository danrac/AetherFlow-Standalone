use aetherflow_headless as af;
use af::{document::{Document,Time},editor,face_materials::{self,ProfileRegion as R,PROFILE_REGIONS},geometry,geometry_material as gm,live_geometry_output as live,modeling_nodes::Settings,workflows as wf,session::{Session,Command},text3d::materials};
fn t()->Time{Time::new(0,1).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn mat(w:&mut wf::Workflow,color:[f64;3])->String{let id=add(w,"material");let m=node(w,&id).material.as_mut().unwrap();m.color=color;m.roughness=0.75;id}
fn set(d:&Document,w:&mut wf::Workflow,geometry:&str,material:&str,selection:Option<&str>)->String{
 let id=add(w,"set_material");if selection.is_some(){let n=node(w,&id);n.material_face_selection=true;n.inputs.resize(wf::inputs(n).len(),None);}
 edge(d,w,&id,0,geometry,"Geometry");edge(d,w,&id,1,material,"Material");if let Some(selection)=selection{edge(d,w,&id,2,selection,"Face Selection");}id
}
fn select(d:&Document,w:&mut wf::Workflow,src:&str,start:usize,end:usize)->String{
 let id=add(w,"select_profile_regions");let n=node(w,&id);
 assert_eq!(n.kind,"face_selection");assert_eq!(n.mode,"profileRegionRange");assert_eq!(n.name,"Select Profile Regions");
 n.modeling=Some(Settings::ProfileRegions{regions:gm::range_profile_regions(start,end).unwrap()});
 edge(d,w,&id,0,src,"Geometry");id
}
fn provider(d:&Document,w:&str,n:&str)->String{materials::graph_bindings(d,w,n).first().unwrap().clone()}
fn graph(kind:&str)->(Document,wf::Workflow,String,String,String){
 let curved=kind=="stone";
 let (mut d,shape,construction)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],if curved{[300.,145.]}else{[180.,110.]}).unwrap();
 if curved{let p=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();p.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();p.points[1]=[0.,15.];p.points[2]=[10.,1.];}
 d.composition_mut().layers.iter_mut().find(|l|l.id==construction).unwrap().visible=false;
 d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap().color_linear=[0.035,0.035,0.035,1.];
 let mut w=wf::new_workflow("profile-regions","Closed native Profile Material Regions");
 let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,&shape).unwrap();let src=n.id.clone();w.nodes.push(n);
 let base=add(&mut w,if kind=="stone"{"profile_extrude"}else{kind});
 if kind=="stone"{node(&mut w,&base).modeling=Some(Settings::ProfileExtrude{depth:45.,animation:None,side_tint:[1.;3]});}
 edge(&d,&mut w,&base,0,&src,"Profile");
 let geom=if curved{
  let chip=add(&mut w,"fracture_chip");node(&mut w,&chip).modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});edge(&d,&mut w,&chip,0,&base,"Geometry");
  let bevel=add(&mut w,"edge_bevel");node(&mut w,&bevel).modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}});edge(&d,&mut w,&bevel,0,&chip,"Geometry");bevel
 }else{base.clone()};
 let main=mat(&mut w,[0.20,0.23,0.28]);let all=set(&d,&mut w,&geom,&main,None);
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&all,"Geometry");
 (d,w,out,geom,shape)
}
#[test]
fn native_profile_region_graph_live_assignment_actual_pixels_and_topology_changes(){
 for kind in ["profile_extrude","bevel_profile","rounded_bevel_profile","stone"]{
  let(mut d,mut w,out,geom,shape)=graph(kind);store(&mut d,&w);let(mut d,owner)=live::create(&d,&w.id,&out).unwrap();
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[320.,180.,0.];tr.rotation=[14.,32.,-6.];tr.scale=[1.2;3];
  let before=d.clone();let base_src=layer(&d,&owner.layer).source.clone();let before_mesh=geometry::evaluate(&d,geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap(),t()).unwrap();
  let all=w.nodes.iter().find(|n|n.id==out).unwrap().inputs[0].as_ref().unwrap().node.clone();
  let front=mat(&mut w,[0.82,0.04,0.03]);let f=select(&d,&mut w,&geom,0,0);let fset=set(&d,&mut w,&all,&front,Some(&f));
  let side=mat(&mut w,[0.03,0.78,0.05]);let s=select(&d,&mut w,&geom,2,2);let sset=set(&d,&mut w,&fset,&side,Some(&s));
  let back=mat(&mut w,[0.04,0.09,0.82]);let b=select(&d,&mut w,&geom,1,1);let bset=set(&d,&mut w,&sset,&back,Some(&b));
  edge(&d,&mut w,&out,0,&bset,"Geometry");assert_eq!(gm::face_selection_count(&d,&w,&f).unwrap(),3);store(&mut d,&w);
  let slots=face_materials::profile_slots(&d,&owner.layer);assert_eq!(slots.iter().map(|s|s.region).collect::<Vec<_>>(),PROFILE_REGIONS);assert!(face_materials::slots(&d,&owner.layer).is_empty());
  assert_eq!(slots.iter().map(|s|s.material.clone()).collect::<Vec<_>>(),vec![provider(&d,&w.id,&front),provider(&d,&w.id,&back),provider(&d,&w.id,&side)]);
  assert_eq!(layer(&d,&owner.layer).source,base_src);assert!(d.required_features.iter().any(|x|x==face_materials::PROFILE_FEATURE));
  // Real CPU reference lighting uses the actual native material for every
  // semantic face, front, side and reverse-facing back.
  let image=af::render::at_time(&d,t()).unwrap();let baseline=af::render::at_time(&before,t()).unwrap();
  let changed=image.pixels.iter().zip(&baseline.pixels).filter(|(a,b)|(0..3).any(|k|(a[k]-b[k]).abs()>0.04)).count();
  let green=image.pixels.iter().filter(|p|p[1]>p[0]*1.6&&p[1]>p[2]*1.6&&p[1]>0.03).count();
  let red=image.pixels.iter().filter(|p|p[0]>p[1]*1.6&&p[0]>p[2]*1.6&&p[0]>0.03).count();
  let mut reverse=d.clone();reverse.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap().object_transform.as_mut().unwrap().rotation=[14.,180.,-6.];
  let reverse=af::render::at_time(&reverse,t()).unwrap();let blue=reverse.pixels.iter().filter(|p|p[2]>p[0]*1.6&&p[2]>p[1]*1.6&&p[2]>0.03).count();
  println!("{kind} actual reference face shading changed {changed}, front red {red}, side green {green}, reverse blue {blue}");
  assert!(changed>100&&red>20&&green>20&&blue>20);
  node(&mut w,&sset).muted=true;store(&mut d,&w);assert_eq!(face_materials::profile_slots(&d,&owner.layer).len(),2);node(&mut w,&sset).muted=false;store(&mut d,&w);assert_eq!(face_materials::profile_slots(&d,&owner.layer),slots);
  // Edit actual geometry without retargeting material. Closed native source
  // identity remains; topology can change but semantic groups persist.
  let mut changed=d.clone();
  if kind=="stone"{
   changed.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap().points[2]=[16.,-2.];
  }else if kind=="rounded_bevel_profile"{
   let Some(Settings::Surface{form:af::profile_solid::Form::RoundedBevel{segments,..}})=&mut node(&mut w,&geom).modeling else{panic!()};*segments=5;
   store(&mut changed,&w);
  }else if kind=="profile_extrude"{
   let Some(Settings::ProfileExtrude{depth,..})=&mut node(&mut w,&geom).modeling else{panic!()};*depth=85.;store(&mut changed,&w);
  }else{
   let Some(Settings::Surface{form:af::profile_solid::Form::Bevel{width,..}})=&mut node(&mut w,&geom).modeling else{panic!()};*width=7.;store(&mut changed,&w);
  }
  let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();
  let current=session.document();let after=geometry::evaluate(current,geometry::recipe(current.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap(),t()).unwrap();
  assert_ne!(after.mesh,before_mesh.mesh);assert_eq!(face_materials::profile_slots(current,&owner.layer),slots);assert_eq!(live::owner(current,&w.id,&out),Some(owner.clone()));
  if kind=="rounded_bevel_profile"{assert_ne!(after.mesh.1.len(),before_mesh.mesh.1.len());}
  let reopened=Document::parse(&current.serialize().unwrap()).unwrap();assert_eq!(reopened,*current);
  assert_eq!(af::render::at_time(&reopened,t()).unwrap().pixels,af::render::at_time(current,t()).unwrap().pixels);
  session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
  // No silent new face selection on unsupported geometry or wrong branch.
  let mut bad=w.clone();let a=add(&mut bad,"primitive_source");edge(&d,&mut bad,&f,0,&a,"Geometry");
  let saved=d.clone();assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![bad]}).is_err());assert_eq!(d,saved);
  let detached=live::detach(&d,&w.id,&out).unwrap();assert_eq!(face_materials::profile_slots(&detached,&owner.layer),slots);
 }
}
#[test]
fn native_profile_region_unsupported_mesh_and_invalid_material_refuse(){
 let(mut d,mut w,out,geom,_)=graph("fill_profile");let all=w.nodes.iter().find(|n|n.id==out).unwrap().inputs[0].as_ref().unwrap().node.clone();let a=mat(&mut w,[0.8,0.2,0.1]);let s=select(&d,&mut w,&geom,0,0);let assignment=set(&d,&mut w,&all,&a,Some(&s));edge(&d,&mut w,&out,0,&assignment,"Geometry");assert!(gm::face_selection_count(&d,&w,&s).is_err());store(&mut d,&w);assert!(live::create(&d,&w.id,&out).is_err());
 assert_eq!(gm::profile_range(&gm::range_profile_regions(0,2).unwrap()),Some((0,2)));assert!(gm::range_profile_regions(1,3).is_err());
 let(mut d,mut w,out,geom,_)=graph("profile_extrude");let all=w.nodes.iter().find(|n|n.id==out).unwrap().inputs[0].as_ref().unwrap().node.clone();let a=mat(&mut w,[0.8,0.2,0.1]);let s=select(&d,&mut w,&geom,0,0);let selected=set(&d,&mut w,&all,&a,Some(&s));edge(&d,&mut w,&out,0,&selected,"Geometry");store(&mut d,&w);let(mut d,owner)=live::create(&d,&w.id,&out).unwrap();
 let saved=d.clone();node(&mut w,&a).material.as_mut().unwrap().transmission=0.5;assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).is_err());assert_eq!(d,saved);
 let mut absent=d.clone();absent.required_features.retain(|f|f!=face_materials::PROFILE_FEATURE);assert!(absent.validate().is_err());
 assert_eq!(face_materials::profile_slots(&d,&owner.layer)[0].region,R::Front);
}

#[test]
#[ignore="strict native GPU primary and secondary Profile semantic material test; exclusive lease required"]
fn native_profile_regions_gpu_primary_and_off_camera_reflection(){
 let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 let (d,shape,construction)=af::shape_contents::create_item_layer_at(&d,false,[0.,0.],[204.,204.]).unwrap();
 let (d,mirror)=af::primitives::add(&d,"cube").unwrap();let(mut d,target)=geometry::add(&d,&shape,64.).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==construction).unwrap().visible=false;
 for(id,pos,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{
  let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=pos;tr.rotation=[0.;3];tr.scale=scale;
 }
 let light=af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
 af::lighting::set(&mut d,&mirror,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
 af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.22;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},light).unwrap();
 editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.diffuse_bounce=false;}
 let mut w=wf::new_workflow("profile-regions-secondary","Native Profile region secondary proof");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&target)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let back=select(&d,&mut w,&src,1,1);let material=mat(&mut w,[0.82,0.08,0.04]);node(&mut w,&material).material.as_mut().unwrap().emission=0.4;
 let assignment=set(&d,&mut w,&src,&material,Some(&back));let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&assignment,"Geometry");store(&mut d,&w);
 let mut d=gm::apply_direct(&d,&w.id,&out).unwrap();let slot=face_materials::profile_slots(&d,&target);assert_eq!(slot[0].region,R::Back);
 let draw=|doc:&Document|{doc.validate().unwrap();af::gpu_scene::take_used();let image=af::render::at_time_gpu_cancelable(doc,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());image};
 let mut primary=d.clone();primary.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().visible=false;
 primary.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position=[128.,72.,0.];
 primary.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().rotation=[0.,180.,0.];
 let primary_red=draw(&primary);let off_red=draw(&d);
 d.composition_mut().render_engine.final_render.scene_reflections=true;let on_red=draw(&d);
 node(&mut w,&material).material.as_mut().unwrap().color=[0.04,0.25,0.82];store(&mut d,&w);assert_eq!(face_materials::profile_slots(&d,&target),slot);
 let on_blue=draw(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
 let off_blue=draw(&off);assert_eq!(off_red.pixels,off_blue.pixels,"off-camera native Profile material only visible in reflected image");
 let delta=on_red.pixels.iter().zip(&on_blue.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
 store(&mut primary,&w);let primary_blue=draw(&primary);let primary_delta=primary_red.pixels.iter().zip(&primary_blue.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
 println!("Actual native GPU Profile Back region primary change {primary_delta} pixels; off-camera secondary change {delta} pixels");
 if let Some(root)=std::env::var_os("AF_PROFILE_REGION_PROOFS"){
  let root=std::path::PathBuf::from(root);
  for(name,im)in[("profile-primary-red",primary_red),("profile-primary-blue",primary_blue),("profile-reflection-red",on_red),("profile-reflection-blue",on_blue)]{std::fs::write(root.join(format!("{name}.png")),af::render::png_bytes(&im).unwrap()).unwrap();}
 }
 assert!(primary_delta>20&&delta>20);
}

#[test]
fn profile_region_direct_instance_and_nonprofile_modes_refuse(){
 let(d,shape,construction)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[80.,50.]).unwrap();
 let(mut d,target)=geometry::add(&d,&shape,25.).unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==construction).unwrap().visible=false;
 let raw=layer(&d,&target).source.clone().unwrap();let (sibling,Command::ReplaceDocument{document})=editor::instance(&d,&raw).unwrap()else{panic!()};d=af::scene3d::toggle(&document,&[sibling.clone()],true).unwrap();
 af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.3;3],roughness:0.8,..Default::default()},Default::default()).unwrap();
 let original=layer(&d,&target).clone();let other=layer(&d,&sibling).clone();
 let mut w=wf::new_workflow("profile-direct-regions","Profile region direct instance");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&target)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let sel=select(&d,&mut w,&src,1,2);let m=mat(&mut w,[0.75,0.1,0.25]);let assignment=set(&d,&mut w,&src,&m,Some(&sel));let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&assignment,"Geometry");
 // A Cube route is never misread as three profile slots; ordinary cube
 // Select Faces remains its own existing six-root semantic domain.
 let cube=add(&mut w,"primitive_source");let cube_selection=select(&d,&mut w,&cube,0,0);assert!(gm::face_selection_count(&d,&w,&cube_selection).is_err());
 let remesh=add(&mut w,"remesh");edge(&d,&mut w,&remesh,0,&src,"Geometry");let remesh_selection=select(&d,&mut w,&remesh,0,0);assert!(gm::face_selection_count(&d,&w,&remesh_selection).is_err());
 // Keep only direct actual profile graph published.
 w.nodes.retain(|n|![&cube,&cube_selection,&remesh,&remesh_selection].contains(&&n.id));
 store(&mut d,&w);let mut applied=gm::apply_direct(&d,&w.id,&out).unwrap();
 assert_eq!(layer(&applied,&target),&original);assert_eq!(layer(&applied,&sibling),&other);
 let slots=face_materials::profile_slots(&applied,&target);assert_eq!(slots.iter().map(|s|s.region).collect::<Vec<_>>(),vec![R::Back,R::Side]);assert!(face_materials::profile_slots(&applied,&sibling).is_empty());
 node(&mut w,&assignment).muted=true;store(&mut applied,&w);assert!(face_materials::profile_slots(&applied,&target).is_empty());
 node(&mut w,&assignment).muted=false;store(&mut applied,&w);assert_eq!(face_materials::profile_slots(&applied,&target),slots);
 let restored=gm::detach_direct(&applied,&w.id,&out).unwrap();assert!(face_materials::profile_slots(&restored,&target).is_empty());assert_eq!(layer(&restored,&target),&original);assert_eq!(layer(&restored,&sibling),&other);
}
