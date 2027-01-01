use aetherflow_headless as af;
use af::{document::{Document,Time},editor,geometry,live_geometry_output as live,modeling_nodes::Settings,profile_solid::Form,primitives,session::{Command,Session},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn asset<'a>(d:&'a Document,id:&str)->&'a af::document::ProjectItem{d.assets.iter().find(|a|a.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn store(d:&mut Document,w:&wf::Workflow){let mut b=wf::read(d).unwrap();*b.workflows.iter_mut().find(|x|x.id==w.id).unwrap()=w.clone();wf::store(d,&b).unwrap();d.validate().unwrap();}
fn profile_fixture()->(Document,wf::Workflow,String,String,String){
 let(d,shape,l)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[40.,24.]).unwrap();
 let mut d=d;d.composition_mut().width=160;d.composition_mut().height=120;
 let mut w=wf::new_workflow("live-profile","Live native profile");
 let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,&shape).unwrap();let src=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"profile_extrude");let ext=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 edge(&d,&mut w,&ext,0,&src,"Profile");edge(&d,&mut w,&out,0,&ext,"Geometry");
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 (d,w,out,ext,l)
}
#[test]
fn profile_native_layer_is_created_once_in_current_comp_and_updates_stably(){
 let(d,mut w,out,ext,original)=profile_fixture();
 let comp=d.composition().id.clone();let before=d.clone();let original_layer=layer(&d,&original).clone();
 let(created,b)=live::create(&d,&w.id,&out).unwrap();
 assert_eq!(b.composition,comp);assert_eq!(created.compositions.len(),d.compositions.len());
 assert_eq!(created.composition().layers.len(),d.composition().layers.len()+1);
 assert_eq!(created.assets.len(),d.assets.len()+1);assert_eq!(layer(&created,&original),&original_layer);
 let folders=af::project_folders::project_folders(&created).unwrap();let folder=folders.memberships.get(&b.asset).unwrap();let workflows=folders.folders.iter().find(|f|&f.id==folder&&f.name=="Workflows").unwrap();assert!(folders.folders.iter().any(|f|f.name=="Assets"&&f.parent.is_none()&&workflows.parent.as_deref()==Some(f.id.as_str())));
 assert!(layer(&created,&b.layer).scene_3d);assert_eq!(layer(&created,&b.layer).source.as_deref(),Some(b.asset.as_str()));
 assert_eq!(live::create(&created,&w.id,&out).unwrap().0,created);
 assert_eq!(wf::build(&created,&w,&out).unwrap(),(created.clone(),comp.clone()));
 assert_eq!(wf::build_preview(&created,&w,&out).unwrap(),(created.clone(),comp));
 let model=primitives::source_geometry_at(&created,asset(&created,&b.asset),t()).unwrap();
 let mut changed=created.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();l.object_transform.as_mut().unwrap().position=[68.,55.,0.];l.object_transform.as_mut().unwrap().rotation=[15.,25.,0.]; // explicit oblique fixture for depth visibility
 let pose=l.clone();let image=af::render::at_time(&changed,t()).unwrap().pixels;
 w.nodes.iter_mut().find(|n|n.id==ext).unwrap().modeling=Some(Settings::ProfileExtrude{depth:120.,animation:None,side_tint:[1.;3]});
 store(&mut changed,&w);
 assert_eq!(layer(&changed,&b.layer),&pose);assert_eq!(layer(&changed,&original),&original_layer);
 assert_ne!(primitives::source_geometry_at(&changed,asset(&changed,&b.asset),t()).unwrap(),model);
 assert_ne!(af::render::at_time(&changed,t()).unwrap().pixels,image);
 let reopened=Document::parse(&changed.serialize().unwrap()).unwrap();assert_eq!(reopened,changed);
 let mut s=Session::new(before.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:created.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&created);
 let detached=live::detach(&changed,&w.id,&out).unwrap();assert!(live::owner(&detached,&w.id,&out).is_none());assert_eq!(layer(&detached,&b.layer),&pose);assert_eq!(asset(&detached,&b.asset),asset(&changed,&b.asset));
}
#[test]
fn native_sweep_live_output_uses_existing_profile_and_guide_no_extra_comp(){
 let(d,guide_layer)=af::curve3d::create(&editor::blank()).unwrap();
 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&d,false,[0.,0.],[8.,4.]).unwrap();
 let guide=layer(&d,&guide_layer).source.clone().unwrap();
 let mut w=wf::new_workflow("live-sweep","Live Sweep");
 let mut p=wf::new_node(&w,"project_source");wf::bind(&d,&mut p,&shape).unwrap();let profile=p.id.clone();w.nodes.push(p);
 let mut n=wf::new_node(&w,"curve_guide");wf::bind(&d,&mut n,&guide).unwrap();let rail=n.id.clone();w.nodes.push(n);
 let mut n=wf::new_node(&w,"sweep_profile");n.modeling=Some(Settings::Surface{form:Form::Sweep{segments:24,scale:1.}});let sweep=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 edge(&d,&mut w,&sweep,0,&profile,"Profile");edge(&d,&mut w,&sweep,1,&rail,"Curve3D");edge(&d,&mut w,&out,0,&sweep,"Geometry");
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(mut live_doc,b)=live::create(&d,&w.id,&out).unwrap();
 assert_eq!(live_doc.compositions.len(),d.compositions.len());
 assert_eq!(layer(&live_doc,&guide_layer),layer(&d,&guide_layer));
 let first=primitives::source_geometry_at(&live_doc,asset(&live_doc,&b.asset),t()).unwrap();
 assert!(first.1.len()>12);
 w.nodes.iter_mut().find(|n|n.id==sweep).unwrap().modeling=Some(Settings::Surface{form:Form::Sweep{segments:32,scale:1.}});
 store(&mut live_doc,&w);
 assert_ne!(primitives::source_geometry_at(&live_doc,asset(&live_doc,&b.asset),t()).unwrap(),first);
 assert_eq!(live::owner(&live_doc,&w.id,&out),Some(b.clone()));assert_eq!(live_doc.compositions.len(),d.compositions.len());
 assert!(matches!(geometry::recipe(asset(&live_doc,&b.asset)),Some(geometry::Geometry::Solid(s))if s.shape==shape&&s.guide.as_deref()==Some(guide.as_str())));
 // A real generated native same-comp layer can immediately serve as a
 // native MoGraph source; subsequent graph modeling edits feed its actual
 // instance mesh, not a duplicate output composition or snapshot.
 let(mut instances,controller)=af::mograph3d::create(&live_doc,&b.layer).unwrap();
 let initial=af::mograph3d::plan(&instances,&controller,t(),af::parenting3d::IDENTITY).unwrap();
 assert_eq!(initial.source_item,b.asset);
 w.nodes.iter_mut().find(|n|n.id==sweep).unwrap().modeling=Some(Settings::Surface{form:Form::Sweep{segments:40,scale:1.}});
 store(&mut instances,&w);
 assert_eq!(af::mograph3d::plan(&instances,&controller,t(),af::parenting3d::IDENTITY).unwrap().source_item,b.asset);
 assert_eq!(instances.compositions.len(),d.compositions.len());
 assert!(primitives::source_geometry_at(&instances,asset(&instances,&b.asset),t()).unwrap().1.len()>first.1.len());
}
#[test]
fn graph_owned_cube_output_muting_and_feedback_is_native_and_atomic(){
 let(mut d,_) = af::starter::default_cube().unwrap();
 let mut w=wf::new_workflow("live-cube","Live native cube output");
 let n=wf::new_node(&w,"primitive_source");let raw=n.item.clone().unwrap();let input=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 edge(&d,&mut w,&smooth,0,&input,"Geometry");edge(&d,&mut w,&out,0,&smooth,"Geometry");
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(mut created,b)=live::create(&d,&w.id,&out).unwrap();
 assert_eq!(primitives::source_geometry_at(&created,asset(&created,&b.asset),t()).unwrap().1.len(),192);
 w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().muted=true;store(&mut created,&w);
 assert_eq!(asset(&created,&b.asset).primitive,asset(&created,&raw).primitive);
 w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().muted=false;store(&mut created,&w);
 assert_eq!(primitives::source_geometry_at(&created,asset(&created,&b.asset),t()).unwrap().1.len(),192);
 let mut invalid=w.clone();let mut n=wf::new_node(&invalid,"project_source");wf::bind(&created,&mut n,&b.asset).unwrap();let feedback=n.id.clone();invalid.nodes.push(n);
 edge(&created,&mut invalid,&smooth,0,&feedback,"Geometry");
 let before=created.clone();let mut book=wf::read(&created).unwrap();book.workflows[0]=invalid;
 assert!(wf::store(&mut created,&book).is_err());assert_eq!(created,before);
 assert!(primitives::edit_source(&created,&b.asset,"tamper".into(),asset(&created,&b.asset).primitive.clone().unwrap()).is_err());
}
#[test]
fn curve_profile_extrude_bevel_fill_live_same_comp_and_mograph(){
 for kind in ["profile_extrude","bevel_profile","fill_profile"]{
  let(mut d,guide_layer)=af::curve3d::create_preset(&editor::blank(),af::curve3d::CurvePreset::Circle).unwrap();
  let source=layer(&d,&guide_layer).source.clone().unwrap();
  let mut w=wf::new_workflow("live-curve-output","Live profile output");
  let mut n=wf::new_node(&w,"curve_guide");wf::bind(&d,&mut n,&source).unwrap();let guide=n.id.clone();w.nodes.push(n);
  let n=wf::new_node(&w,kind);let op=n.id.clone();w.nodes.push(n);
  let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
  edge(&d,&mut w,&op,0,&guide,"Profile");edge(&d,&mut w,&out,0,&op,"Geometry");
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  let(mut created,b)=live::create(&d,&w.id,&out).unwrap();
  assert_eq!(created.compositions.len(),d.compositions.len());assert_eq!(created.assets.len(),d.assets.len()+1);
  assert_eq!(layer(&created,&guide_layer),layer(&d,&guide_layer));
  assert_eq!(live::create(&created,&w.id,&out).unwrap().0,created);
  assert_eq!(wf::build(&created,&w,&out).unwrap().1,b.composition);
  let model=primitives::source_geometry_at(&created,asset(&created,&b.asset),t()).unwrap();
  if kind=="fill_profile"{assert!(model.0.iter().all(|v|v[2]==0.));}
  else{assert!(model.0.iter().any(|v|v[2]!=0.));}
  created.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap().object_transform.as_mut().unwrap().position=[68.,55.,0.];
  let pose=layer(&created,&b.layer).clone();
  let(mut instance_doc,controller)=af::mograph3d::create(&created,&b.layer).unwrap();
  let mut curve=af::curve3d::items(&instance_doc).unwrap().remove(&source).unwrap();curve.knots[0].anchor[0]+=12.;
  af::curve3d::store(&mut instance_doc,&source,curve).unwrap();instance_doc.validate().unwrap();
  assert_eq!(layer(&instance_doc,&b.layer).object_transform,pose.object_transform);
  assert_eq!(live::owner(&instance_doc,&w.id,&out),Some(b.clone()));
  assert_eq!(af::mograph3d::plan(&instance_doc,&controller,t(),af::parenting3d::IDENTITY).unwrap().source_item,b.asset);
  assert_ne!(primitives::source_geometry_at(&instance_doc,asset(&instance_doc,&b.asset),t()).unwrap(),model);
  assert_eq!(instance_doc.compositions.len(),d.compositions.len());
  let mut invalid=w.clone();let n=wf::new_node(&invalid,"profile_extrude");let ext=n.id.clone();invalid.nodes.push(n);
  assert!(wf::connect_in_document(&instance_doc,&mut invalid,&ext,0,Some(wf::Link{node:op,port:"Geometry".into()})).is_err());
  let reopened=Document::parse(&instance_doc.serialize().unwrap()).unwrap();assert_eq!(reopened,instance_doc);
 }
}


#[test]
fn new_persistent_native_mesh_has_neutral_pose_and_no_implicit_keys(){
    let(d,w,out,_,original)=profile_fixture();
    let (native,b)=live::create(&d,&w.id,&out).unwrap();
    let l=layer(&native,&b.layer);let pose=l.object_transform.as_ref().unwrap();
    assert_eq!(pose.rotation,[0.;3]);assert_eq!(pose.scale,[1.;3]);assert!(l.tracks.is_empty());
    assert_eq!(layer(&native,&original),layer(&d,&original));
    let mut authored=native.clone();authored.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap().object_transform.as_mut().unwrap().rotation=[15.,25.,35.];
    let reopened=Document::parse(&authored.serialize().unwrap()).unwrap();assert_eq!(reopened,authored);
    assert_eq!(live::create(&reopened,&w.id,&out).unwrap().0,reopened,"existing graph owner retains authored rotation");
    let mut s=Session::new(d.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:native.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&native);
}
