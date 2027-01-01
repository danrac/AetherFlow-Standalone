use aetherflow_headless as af;
use af::{document::{Document,Time},modeling_nodes as mn,geometry_material as gm,workflows as wf,session::{Command,Session},quad_model::Face};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str)->Result<(),String>{wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()}))}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
struct F{d:Document,w:wf::Workflow,source:String,mat:String,set:String,out:String,inst:String,model:String}
fn fixture(face:bool,model:bool)->F{
 let(mut d,source)=af::starter::default_cube().unwrap();d.composition_mut().width=160;d.composition_mut().height=120;
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();l.visible=false;let p=l.object_transform.as_mut().unwrap();p.position=[80.,60.,0.];p.scale=[0.32;3];p.rotation=[15.,25.,0.];
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[80.,60.,0.],yaw:30.,pitch:20.,distance:420.,focal:Some(240.),..Default::default()}).unwrap();
 let mut w=wf::new_workflow("shared-material","Shared native Material + Instance");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&source)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let model=if model{let n=add(&mut w,"extrude_face");node(&mut w,&n).modeling=Some(mn::Settings::ExtrudeFace{amount:20.,faces:Some(vec![Face::Top])});edge(&d,&mut w,&n,0,&src,"Geometry").unwrap();n}else{src};
 let mat=add(&mut w,"material");node(&mut w,&mat).material.as_mut().unwrap().color=[0.9,0.1,0.05];
 let set=add(&mut w,"set_material");let out=add(&mut w,"geometry_output");let inst=add(&mut w,"instance_source");
 edge(&d,&mut w,&set,0,&model,"Geometry").unwrap();edge(&d,&mut w,&set,1,&mat,"Material").unwrap();
 if face{let select=add(&mut w,"select_faces");node(&mut w,&select).modeling=Some(mn::Settings::FaceSelection{faces:gm::range_faces(3,3).unwrap()});edge(&d,&mut w,&select,0,&model,"Geometry").unwrap();let n=node(&mut w,&set);n.material_face_selection=true;n.inputs.resize(3,None);edge(&d,&mut w,&set,2,&select,"Face Selection").unwrap();}
 edge(&d,&mut w,&out,0,&set,"Geometry").unwrap();
 store(&mut d,&w).unwrap();let w=read(&d);F{d,w,source,mat,set,out,inst,model}
}
fn apply(f:&mut F,model:bool){f.d=if model{mn::apply_object_layer_geometry(&f.d,&f.w.id,&f.out).unwrap()}else{gm::apply_direct(&f.d,&f.w.id,&f.out).unwrap()};f.w=read(&f.d);}
fn connect(f:&mut F)->Result<String,String>{edge(&f.d,&mut f.w,&f.inst,0,&f.set,"Geometry")?;store(&mut f.d,&f.w)?;f.w=read(&f.d);Ok(node(&mut f.w,&f.inst).object_layer.clone().unwrap())}
#[test]
fn shared_whole_material_and_geometry_owner_exact_wire_update_detach_guard(){
 let mut f=fixture(false,true);let prior=f.d.clone();
 let owner=connect(&mut f).unwrap();assert_eq!(layer(&f.d,&f.source),layer(&prior,&f.source));
 let independent=af::mograph_geometry::override_item(&f.d,&owner).unwrap().to_owned();
 assert!(gm::instance_material_ids(&f.d,&owner).unwrap().0.is_some());
 let before=f.d.clone();apply(&mut f,true);
 assert!(f.d.required_features.iter().any(|x|x==gm::SHARED_INSTANCE_FEATURE));let derived=layer(&f.d,&f.source).source.clone().unwrap();
 let material=layer(&f.d,&f.source).material.clone().unwrap();let plan=af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.source_item,derived);assert_eq!(plan.source_layer.material,Some(material.clone()));assert!(af::mograph_geometry::override_item(&f.d,&owner).is_none());
 assert_eq!(f.d.assets.iter().filter(|a|a.kind=="mesh").count(),before.assets.iter().filter(|a|a.kind=="mesh").count()+1);assert_eq!(f.d.composition().layers.len(),before.composition().layers.len());
 assert_eq!(layer(&f.d,&owner),layer(&before,&owner));
 let mut w=read(&f.d);node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.1,0.8,0.3];store(&mut f.d,&w).unwrap();assert_eq!(layer(&f.d,&f.source).material,Some(material));assert_eq!(af::lighting::surface(&f.d,&f.source).unwrap().color,[0.1,0.8,0.3]);
 let snapshot=f.d.clone();let detached_independent=mn::detach_object_layer_geometry(&f.d,&w.id,&f.out).unwrap();
 assert_eq!(layer(&detached_independent,&f.source),layer(&prior,&f.source));
 assert_eq!(af::mograph_geometry::override_item(&detached_independent,&owner),Some(independent.as_str()));
 assert_eq!(gm::instance_material_ids(&detached_independent,&owner).unwrap().0,layer(&f.d,&f.source).material.clone());
 assert_eq!(layer(&detached_independent,&owner),layer(&f.d,&owner));
 let mut bad=w.clone();edge(&f.d,&mut bad,&f.out,0,&f.model,"Geometry").unwrap();assert!(store(&mut f.d,&bad).is_err());assert_eq!(snapshot,f.d);
 wf::connect_in_document(&f.d,&mut w,&f.inst,0,None).unwrap();store(&mut f.d,&w).unwrap();let disconnected=f.d.clone();let detached=mn::detach_object_layer_geometry(&f.d,&w.id,&f.out).unwrap();assert!(detached.validate().is_ok());
 let mut s=Session::new(snapshot.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:disconnected.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&snapshot);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&disconnected);
 assert_eq!(Document::parse(&snapshot.serialize().unwrap()).unwrap(),snapshot);
}
#[test]
fn shared_native_cube_face_slots_and_exact_source_material(){
 let mut f=fixture(true,true);apply(&mut f,true);let slots=af::face_materials::slots(&f.d,&f.source);assert_eq!(slots.len(),1);
 let owner=connect(&mut f).unwrap();let plan=af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.source_layer.id,f.source);assert_eq!(af::face_materials::slots(&f.d,&plan.source_layer.id),slots);
 let mut w=read(&f.d);node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.05,0.2,0.9];store(&mut f.d,&w).unwrap();assert_eq!(af::face_materials::slots(&f.d,&f.source),slots);assert_eq!(Document::parse(&f.d.serialize().unwrap()).unwrap(),f.d);
}
#[test]
#[ignore="actual Metal exclusive lease"]
fn shared_native_whole_and_region_material_changes_real_instance_pixels(){
 let mut whole_changed=0;for face in [false,true]{let mut f=fixture(face,true);apply(&mut f,true);let owner=connect(&mut f).unwrap();
 let l=f.d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),30.);
 f.d.validate().unwrap();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let a=gpu(&f.d);let mut w=read(&f.d);node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.05,0.2,0.9];store(&mut f.d,&w).unwrap();let b=gpu(&f.d);
 let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();assert!(changed>20,"real inherited material edit, face={face}, changed={changed}");if face{assert!(changed<whole_changed,"selected regions must retain some sibling faces raw exact");}else{whole_changed=changed;}node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.9,0.1,0.05];store(&mut f.d,&w).unwrap();assert_eq!(gpu(&f.d).pixels,a.pixels);println!("Shared face={face}: {changed} actual native pixels and exact restoration");
 }
}
fn profile_fixture()->(Document,wf::Workflow,String,String){

 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[0.,0.],[32.,24.]).unwrap();
 let mut w=wf::new_workflow("profile-source","Profile native source");
 let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,&shape).unwrap();let src=n.id.clone();w.nodes.push(n);
 let ext=add(&mut w,"profile_extrude");let out=add(&mut w,"geometry_output");edge(&d,&mut w,&ext,0,&src,"Profile").unwrap();edge(&d,&mut w,&out,0,&ext,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let(mut d,b)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();d=af::live_geometry_output::detach(&d,&w.id,&out).unwrap();
 let source=b.layer;d.composition_mut().width=160;d.composition_mut().height=120;
 for l in &mut d.composition_mut().layers{if l.camera.is_none()&&l.light.is_none(){l.visible=false;}if l.id==source{let p=l.object_transform.as_mut().unwrap();p.position=[80.,60.,0.];p.rotation=[15.,25.,0.];}}
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[80.,60.,0.],yaw:30.,pitch:20.,distance:230.,focal:Some(240.),..Default::default()}).unwrap();
 let mut w=wf::new_workflow("profile-region-instance","Shared Profile Regions");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&source)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let mat=add(&mut w,"material");node(&mut w,&mat).material.as_mut().unwrap().color=[0.1,0.8,0.3];
 let sel=add(&mut w,"select_profile_regions");node(&mut w,&sel).modeling=Some(mn::Settings::ProfileRegions{regions:gm::range_profile_regions(0,1).unwrap()});edge(&d,&mut w,&sel,0,&src,"Geometry").unwrap();
 let set=add(&mut w,"set_material");let n=node(&mut w,&set);n.material_face_selection=true;n.inputs.resize(3,None);edge(&d,&mut w,&set,0,&src,"Geometry").unwrap();edge(&d,&mut w,&set,1,&mat,"Material").unwrap();edge(&d,&mut w,&set,2,&sel,"Face Selection").unwrap();
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&set,"Geometry").unwrap();let inst=add(&mut w,"instance_source");store(&mut d,&w).unwrap();
 d=gm::apply_direct(&d,&w.id,&out).unwrap();let slots=af::face_materials::profile_slots(&d,&source);assert_eq!(slots.len(),2);let mut w=read(&d);
 edge(&d,&mut w,&inst,0,&set,"Geometry").unwrap();store(&mut d,&w).unwrap();let mut w=read(&d);let owner=node(&mut w,&inst).object_layer.clone().unwrap();
 let p=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap();assert_eq!(p.source_item,b.asset);assert_eq!(p.source_layer.id,source);assert_eq!(af::face_materials::profile_slots(&d,&p.source_layer.id),slots);
 assert!(gm::detach_direct(&d,&w.id,&out).is_err());assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 (d,w,owner,mat)
}
#[test]
fn shared_semantic_profile_regions_existing_native_layer_and_instance(){let _=profile_fixture();}
#[test]
#[ignore="actual Metal exclusive lease"]
fn shared_native_profile_regions_actual_instance_render_restore(){
 let(mut d,mut w,owner,mat)=profile_fixture();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=2;l.modifiers[1].values.insert("x".into(),30.);
 d.validate().unwrap();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let a=gpu(&d);node(&mut w,&mat).material.as_mut().unwrap().color=[0.9,0.15,0.25];store(&mut d,&w).unwrap();let b=gpu(&d);let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();assert!(changed>20,"actual semantic profile regions on instances, {changed}");assert!(a.pixels.iter().zip(&b.pixels).any(|(a,b)|a==b&&a[3]>0.9),"nonassigned side pixels remain raw exact");
 node(&mut w,&mat).material.as_mut().unwrap().color=[0.1,0.8,0.3];store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,a.pixels);println!("Shared Profile regions changed {changed} actual native pixels and exact restoration");
}

fn independent_fixture(face:bool)->F{
 let mut f=fixture(face,true);
 wf::connect_in_document(&f.d,&mut f.w,&f.out,0,None).unwrap();f.w.nodes.retain(|n|n.id!=f.out);store(&mut f.d,&f.w).unwrap();f.w=read(&f.d);f
}
#[test]
fn actual_direct_set_material_without_3d_output_native_instance_and_source_untouched(){
 for face in [false,true]{let mut f=independent_fixture(face);let before=f.d.clone();let original=layer(&f.d,&f.source).clone();let owner=connect(&mut f).unwrap();
  assert!(!f.w.nodes.iter().any(|n|n.kind=="geometry_output"));assert_eq!(layer(&f.d,&f.source),&original);
  assert_eq!(f.d.compositions.len(),before.compositions.len());assert_eq!(f.d.composition().layers.len(),before.composition().layers.len()+1);
  let b=gm::instance_material_ids(&f.d,&owner).unwrap();assert_eq!(b.0.is_some(),!face);assert_eq!(b.1.len(),usize::from(face));
  let p=af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap();let source_item=p.source_item.to_owned();assert_ne!(source_item,original.source.clone().unwrap());assert_eq!(p.source_layer,&original);
  let mid=b.0.clone().or_else(||b.1.first().map(|s|s.material.clone())).unwrap();let mut w=read(&f.d);
  node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.1,0.75,0.3];store(&mut f.d,&w).unwrap();assert_eq!(gm::instance_material_ids(&f.d,&owner),Some(b.clone()));
  assert_eq!(af::text3d::materials::get(&f.d,&mid).unwrap().resolved(&f.d).unwrap().color,[0.1,0.75,0.3]);
  assert_eq!(layer(&f.d,&f.source),&original);assert_eq!(af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,source_item);
  let saved=f.d.clone();let mut invalid=w.clone();node(&mut invalid,&f.mat).material.as_mut().unwrap().transmission=0.4;assert!(store(&mut f.d,&invalid).unwrap_err().contains("opaque scalar"));assert_eq!(f.d,saved);
  wf::connect_in_document(&f.d,&mut w,&f.inst,0,None).unwrap();store(&mut f.d,&w).unwrap();assert!(gm::instance_material_ids(&f.d,&owner).is_none());assert_eq!(layer(&f.d,&f.source),&original);
  assert_eq!(af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,original.source.as_deref().unwrap());
  let mut s=Session::new(saved.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:f.d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&saved);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&f.d);assert_eq!(Document::parse(&saved.serialize().unwrap()).unwrap(),saved);
 }
}
#[test]
fn material_annotation_middle_smooth_and_bevel_preserves_actual_native_owner_and_root_slots(){
 for face in [false,true]{let mut f=fixture(face,true);let original=layer(&f.d,&f.source).clone();
  let bevel=add(&mut f.w,"edge_bevel");node(&mut f.w,&bevel).modeling=Some(mn::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bevel.clone(),width:2.,segments:3,profile:None,bypass:false}});
  let smooth=add(&mut f.w,"smooth_subdivision");node(&mut f.w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});
  edge(&f.d,&mut f.w,&bevel,0,&f.set,"Geometry").unwrap();edge(&f.d,&mut f.w,&smooth,0,&bevel,"Geometry").unwrap();edge(&f.d,&mut f.w,&f.out,0,&smooth,"Geometry").unwrap();
  store(&mut f.d,&f.w).unwrap();apply(&mut f,true);
  let asset=layer(&f.d,&f.source).source.clone().unwrap();let p=f.d.assets.iter().find(|a|a.id==asset).unwrap();let g=af::geometry::evaluate(&f.d,af::geometry::recipe(p).unwrap(),t()).unwrap();
  assert!(g.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id==&bevel)));for root in af::quad_model::FACES{assert!(g.lineage.iter().any(|l|l.root==root&&!l.generated.as_ref().is_some_and(|(id,_)|id==&bevel)));}
  let slots=af::face_materials::slots(&f.d,&f.source);assert_eq!(slots.len(),usize::from(face));assert_eq!(layer(&f.d,&f.source).object_transform,original.object_transform);
  edge(&f.d,&mut f.w,&f.inst,0,&smooth,"Geometry").unwrap();store(&mut f.d,&f.w).unwrap();f.w=read(&f.d);
  let owner=node(&mut f.w,&f.inst).object_layer.clone().unwrap();let plan=af::mograph3d::plan(&f.d,&owner,t(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.source_item,asset);assert!(af::mograph_geometry::override_item(&f.d,&owner).is_none());assert!(gm::instance_material_ids(&f.d,&owner).is_none());
  assert_eq!(Document::parse(&f.d.serialize().unwrap()).unwrap(),f.d);
 }
}
#[test]
fn actual_recovered_existing_controller_set_material_direct_without_output(){
 let p=std::path::PathBuf::from(std::env::var_os("MATERIAL_RECOVERY").expect("Exact copied recovery required"));let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let before=d.clone();let mut w=read(&d);
 let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();let owner=node(&mut w,&instance).object_layer.clone().unwrap();let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 edge(&d,&mut w,&instance,0,&set,"Geometry").unwrap();store(&mut d,&w).unwrap();assert_eq!(d.composition().layers.len(),before.composition().layers.len());assert_eq!(layer(&d,&source),layer(&before,&source));assert_eq!(layer(&d,&owner),layer(&before,&owner));assert!(gm::instance_material_ids(&d,&owner).unwrap().0.is_some());assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
#[ignore="exclusive Metal lease"]
fn independent_controller_whole_and_selected_root_pixels_actual_native_restore(){
 let mut all_changed=0;for face in [false,true]{let mut f=independent_fixture(face);let owner=connect(&mut f).unwrap();
 let l=f.d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),30.);
 let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let a=gpu(&f.d);let mut w=read(&f.d);node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.05,0.2,0.9];store(&mut f.d,&w).unwrap();let b=gpu(&f.d);let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();
 assert!(changed>20);if face{assert!(changed<all_changed)}else{all_changed=changed};
 node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.9,0.1,0.05];store(&mut f.d,&w).unwrap();assert_eq!(gpu(&f.d).pixels,a.pixels);
 println!("Independent direct Instance face={face} actual {changed} changed pixels, exact restoration");
 }
}
#[test]
fn independent_controller_scalar_and_region_cpu_reference_actual_pixels_source_unaffected(){
 let mut all_changed=0;for face in [false,true]{let mut f=independent_fixture(face);let owner=connect(&mut f).unwrap();
 let l=f.d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),30.);
 let draw=|d:&Document|af::render::at_time(d,t()).unwrap();
 let source_only=|d:&Document|{let mut d=d.clone();d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().visible=false;d.composition_mut().layers.iter_mut().find(|l|l.id==f.source).unwrap().visible=true;draw(&d).pixels};
 let a=draw(&f.d);let source_a=source_only(&f.d);let mut w=read(&f.d);node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.05,0.2,0.9];store(&mut f.d,&w).unwrap();let b=draw(&f.d);let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();
 assert!(changed>20,"CPU actual direct Instance face={face} delta {changed}");if face{assert!(changed<all_changed)}else{all_changed=changed};
 assert_eq!(source_only(&f.d),source_a,"independent Instance material never affects original source");
 node(&mut w,&f.mat).material.as_mut().unwrap().color=[0.9,0.1,0.05];store(&mut f.d,&w).unwrap();assert_eq!(draw(&f.d).pixels,a.pixels);
 println!("Independent direct Instance face={face} actual CPU {changed} changed pixels, exact restore and isolated source pixels");
 }
}
#[test]
fn material_before_inset_extrude_smooth_and_ordered_whole_override(){
 let mut f=fixture(true,true);let src=node(&mut f.w,&f.model).inputs[0].as_ref().unwrap().node.clone();
 let sel=f.w.nodes.iter().find(|n|n.kind=="face_selection").unwrap().id.clone();
 edge(&f.d,&mut f.w,&sel,0,&src,"Geometry").unwrap();edge(&f.d,&mut f.w,&f.set,0,&src,"Geometry").unwrap();
 let inset=add(&mut f.w,"inset_face");node(&mut f.w,&inset).modeling=Some(mn::Settings::InsetFace{amount:0.2,faces:Some(vec![Face::Top])});
 edge(&f.d,&mut f.w,&inset,0,&f.set,"Geometry").unwrap();edge(&f.d,&mut f.w,&f.model,0,&inset,"Geometry").unwrap();
 let smooth=add(&mut f.w,"smooth_subdivision");node(&mut f.w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});edge(&f.d,&mut f.w,&smooth,0,&f.model,"Geometry").unwrap();edge(&f.d,&mut f.w,&f.out,0,&smooth,"Geometry").unwrap();
 store(&mut f.d,&f.w).unwrap();apply(&mut f,true);let asset=layer(&f.d,&f.source).source.clone().unwrap();let slots=af::face_materials::slots(&f.d,&f.source);assert_eq!(slots.len(),1);
 let whole=add(&mut f.w,"set_material");let blue=add(&mut f.w,"material");node(&mut f.w,&blue).material.as_mut().unwrap().color=[0.1,0.2,0.9];edge(&f.d,&mut f.w,&whole,0,&smooth,"Geometry").unwrap();edge(&f.d,&mut f.w,&whole,1,&blue,"Material").unwrap();edge(&f.d,&mut f.w,&f.out,0,&whole,"Geometry").unwrap();store(&mut f.d,&f.w).unwrap();assert!(af::face_materials::slots(&f.d,&f.source).is_empty());assert_eq!(layer(&f.d,&f.source).source.as_deref(),Some(asset.as_str()));
 node(&mut f.w,&whole).muted=true;store(&mut f.d,&f.w).unwrap();assert_eq!(af::face_materials::slots(&f.d,&f.source),slots);assert_eq!(Document::parse(&f.d.serialize().unwrap()).unwrap(),f.d);
}
#[test]
fn all_root_faces_selected_ordered_bevel_new_strips_keep_base_cpu_pixels(){
 let mut f=fixture(true,true);let sel=f.w.nodes.iter().find(|n|n.kind=="face_selection").unwrap().id.clone();
 node(&mut f.w,&sel).modeling=Some(mn::Settings::FaceSelection{faces:gm::range_faces(0,5).unwrap()});
 let bevel=add(&mut f.w,"edge_bevel");node(&mut f.w,&bevel).modeling=Some(mn::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bevel.clone(),width:6.,segments:3,profile:None,bypass:false}});
 edge(&f.d,&mut f.w,&bevel,0,&f.set,"Geometry").unwrap();edge(&f.d,&mut f.w,&f.out,0,&bevel,"Geometry").unwrap();
 store(&mut f.d,&f.w).unwrap();apply(&mut f,true);f.d.composition_mut().layers.iter_mut().find(|l|l.id==f.source).unwrap().visible=true;
 assert_eq!(af::face_materials::slots(&f.d,&f.source).len(),6);
 let draw=|d:&Document|af::render::at_time(d,t()).unwrap();let a=draw(&f.d);
 node(&mut f.w,&f.mat).material.as_mut().unwrap().color=[0.05,0.2,0.9];store(&mut f.d,&f.w).unwrap();let b=draw(&f.d);
 let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();let same_opaque=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a==b&&a[3]>0.99).count();
 assert!(changed>20&&same_opaque>20,"actual all root faces changed {changed}; new bevel strips base pixels retained {same_opaque}");
 node(&mut f.w,&f.mat).material.as_mut().unwrap().color=[0.9,0.1,0.05];store(&mut f.d,&f.w).unwrap();assert_eq!(draw(&f.d).pixels,a.pixels);
 println!("All six root regions changed {changed}, native generated strips/base opaque unchanged {same_opaque}");
}
