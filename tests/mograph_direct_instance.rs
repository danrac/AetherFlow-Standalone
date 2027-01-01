use aetherflow_headless as af;
use af::{document::{Document,Time},mograph::{self,Source},workflows::{self as wf,Book,Link}};
fn fixture()->(Document,wf::Workflow,String,String,String,String,String){
 let(mut d,base)=af::starter::default_cube().unwrap();let(other,o)=af::primitives::add(&d,"cube").unwrap();d=other;
 let mut w=wf::new_workflow("direct-instance","Native Instance");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&base)).unwrap();let source=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"extrude_face");let extrude=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"instance_source");let instance=n.id.clone();assert_eq!(wf::inputs(&n),vec!["Geometry","Target Geometry"]);assert_eq!(wf::outputs(&n),vec!["Instances"]);w.nodes.push(n);
 let n=wf::new_node(&w,"mograph_layer");let output=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"image_output");let viewer=n.id.clone();w.nodes.push(n);
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&o)).unwrap();let other=n.id.clone();w.nodes.push(n);
 for (to,from,port) in [(&extrude,&source,"Geometry"),(&smooth,&extrude,"Geometry"),(&output,&instance,"Instances"),(&viewer,&output,"Layer")]{wf::connect_in_document(&d,&mut w,to,0,Some(Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();(d,w,instance,smooth,viewer,base,other)
}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
#[test]
fn typed_instance_materializes_one_native_controller_and_keeps_actual_model_chain(){
 let(mut d,mut w,i,s,v,base,other)=fixture();let before=d.clone();
 let before_layers=d.composition().layers.len();let old=d.composition().layers.iter().find(|l|l.id==base).unwrap().clone();
 wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let mut w=read(&d);let n=w.nodes.iter().find(|n|n.id==i).unwrap();let owner=n.object_layer.clone().unwrap();let native=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
 assert_eq!(d.composition().layers.len(),before_layers+1);assert!(matches!(mograph::source(native),Some(Source::Mesh(id))if id==&base));
 let derived=af::mograph_geometry::override_item(&d,&owner).unwrap().to_owned();assert_ne!(derived,*old.source.as_ref().unwrap());
 let item=d.assets.iter().find(|a|a.id==derived).unwrap();let mesh=af::primitives::source_geometry_at(&d,item,Time::new(0,1).unwrap()).unwrap();assert!(mesh.1.len()>100);
 assert_eq!(d.composition().layers.iter().find(|l|l.id==base),Some(&old));
 let plan=af::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();assert!(!plan.placements.is_empty());
 let (rendered,comp)=wf::build_preview(&d,&w,&v).unwrap();assert_eq!(comp,d.composition().id);assert_eq!(rendered.composition().id,d.composition().id);assert_eq!(rendered.composition().layers.len(),d.composition().layers.len());
 let prev=d.clone();store(&mut d,&w);assert_eq!(prev,d,"same Store must not create another controller");
 let mut bad=w.clone();wf::connect_in_document(&d,&mut bad,&i,0,Some(Link{node:other,port:"Geometry".into()})).unwrap();let mut refused=d.clone();assert!(wf::store(&mut refused,&Book{version:1,workflows:vec![bad]}).is_err());assert_eq!(refused,d);
 wf::connect_in_document(&d,&mut w,&i,0,None).unwrap();store(&mut d,&w);assert!(af::mograph_geometry::override_item(&d,&owner).is_none());assert_eq!(d.composition().layers.len(),before_layers+1);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 assert_eq!(af::mograph_geometry::override_item(&d,&owner),Some(derived.as_str()));assert_eq!(d.composition().layers.len(),before_layers+1);
 let reopened=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(reopened,d);
 let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}
#[test]
#[ignore="Native Metal lease required"]
fn direct_instance_native_pixels_model_edit_and_raw_disconnect_restore(){
 let(mut d,mut w,i,s,v,base,_)=fixture();
 d.composition_mut().width=160;d.composition_mut().height=120;
 for l in &mut d.composition_mut().layers{if l.scene_3d&&l.camera.is_none()&&l.light.is_none(){l.visible=false;if l.id==base{l.object_transform.as_mut().unwrap().scale=[0.3;3];}}}
 store(&mut d,&w);
 wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let mut w=read(&d);let owner=w.nodes.iter().find(|n|n.id==i).unwrap().object_layer.clone().unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),45.);
 d.validate().unwrap();let t=Time::new(0,1).unwrap();
 let gpu=|doc:&Document|af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap().pixels;
 let modeled=gpu(&d);assert!(modeled.iter().any(|p|p[3]>0.5));
 let (p,comp)=wf::build_preview(&d,&w,&v).unwrap();assert_eq!(comp,d.composition().id);assert_eq!(gpu(&p),modeled);
 wf::connect_in_document(&d,&mut w,&i,0,None).unwrap();store(&mut d,&w);let raw=gpu(&d);assert_ne!(raw,modeled);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s,port:"Geometry".into()})).unwrap();store(&mut d,&w);assert_eq!(gpu(&d),modeled);
}

#[test]
fn auto_applied_same_graph_output_and_instance_share_one_live_derived_mesh(){
 let(mut d,mut w,i,s,_v,base,_)=fixture();
 let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&out,0,Some(Link{node:s.clone(),port:"Geometry".into()})).unwrap();
 store(&mut d,&w);
 let raw=d.composition().layers.iter().find(|l|l.id==base).unwrap().source.clone().unwrap();
 // The exact operation used by the normal editor's automatic 3D Output.
 let applied=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&out).unwrap();
 let derived=applied.composition().layers.iter().find(|l|l.id==base).unwrap().source.clone().unwrap();assert_ne!(derived,raw);
 let mut d=applied.clone();let mut w=read(&d);
 wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let w=read(&d);let owner=w.nodes.iter().find(|n|n.id==i).unwrap().object_layer.clone().unwrap();
 let plan=af::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();
 assert_eq!(plan.source_item,derived);assert!(af::mograph_geometry::override_item(&d,&owner).is_none(),"identical recipe shares real existing layer item");
 assert_eq!(d.composition().layers.len(),applied.composition().layers.len()+1);assert_eq!(d.assets.iter().filter(|a|a.kind=="mesh").count(),applied.assets.iter().filter(|a|a.kind=="mesh").count(),"no second derived mesh");
 let before=d.clone();let mut w=read(&d);
 let node=w.nodes.iter_mut().find(|n|n.id==s).unwrap();node.modeling=Some(af::modeling_nodes::Settings::SmoothSubdivision{levels:3,smoothing:1.,crease:0.});store(&mut d,&w);
 let item=d.assets.iter().find(|a|a.id==derived).unwrap();let expected=af::geometry::recipe(item).unwrap();assert!(matches!(expected,af::geometry::Geometry::Cube{source,steps}if source==&raw&&steps.len()==2));
 assert_eq!(af::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().source_item,derived);assert_eq!(d.assets.len(),before.assets.len());
 let reopened=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(reopened,d);
 let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 // Detach existing-layer output: Instance remains one native owner and now
 // legitimately needs its own native derived branch, with original source raw.
 let detached=af::modeling_nodes::detach_object_layer_geometry(&d,&w.id,&out).unwrap();detached.validate().unwrap();
 assert_eq!(detached.composition().layers.iter().find(|l|l.id==base).unwrap().source.as_deref(),Some(raw.as_str()));
 let item=af::mograph_geometry::override_item(&detached,&owner).unwrap();assert_eq!(af::geometry::recipe(detached.assets.iter().find(|a|a.id==item).unwrap()),Some(expected));
 assert_eq!(detached.composition().layers.len(),d.composition().layers.len());
}

#[test]
fn direct_target_geometry_wire_distinct_surface_live_edits_density_field_undo_reopen(){
 use af::mograph::{Node,SurfaceMode,SurfacePlacement};
 let(mut d,mut w,i,s,_v,base,other)=fixture();let original=d.clone();
 // Target can be wired first without materializing or copying a controller.
 wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:other.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 assert_eq!(d.composition().layers.len(),original.composition().layers.len());
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let owner=read(&d).nodes.iter().find(|n|n.id==i).unwrap().object_layer.clone().unwrap();
 let target_node=read(&d).nodes.iter().find(|n|n.id==other).unwrap().clone();let target=target_node.object_layer.unwrap();
 assert_ne!(base,target);assert_eq!(d.composition().layers.len(),original.composition().layers.len()+1);
 let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();assert_eq!(l.modifiers[1].id,"array-1");assert!(matches!(&l.modifiers[1].node,Some(Node::Surface{layer})if layer==&target));
 assert!(af::mograph_instance_source::target_wired(&d,&d.composition().id,&owner,"array-1"));
 let native_before=d.clone();let plan=|doc:&Document|af::mograph3d::plan(doc,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements;
 let p=plan(&d);d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position[0]+=45.;d.validate().unwrap();let q=plan(&d);assert_eq!(p.len(),q.len());assert_ne!(p[0].world,q[0].world);
 assert_eq!(p.iter().map(|p|&p.identity).collect::<Vec<_>>(),q.iter().map(|p|&p.identity).collect::<Vec<_>>());
 // Retarget the actual graph wire to another independent mesh; controller
 // identity and stage IDs remain stable. Restore original target afterward.
 let (next,third)=af::primitives::add(&d,"cube").unwrap();d=next;
 d.composition_mut().layers.iter_mut().find(|l|l.id==third).unwrap().object_transform.as_mut().unwrap().position[0]-=80.;
 let mut w=read(&d);let mut tn=wf::new_node(&w,"object_layer");wf::bind(&d,&mut tn,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut tn,Some(&third)).unwrap();let tnid=tn.id.clone();w.nodes.push(tn);
 wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:tnid,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let rewire=plan(&d);assert_ne!(rewire[0].world,q[0].world);assert_eq!(rewire.iter().map(|p|&p.identity).collect::<Vec<_>>(),q.iter().map(|p|&p.identity).collect::<Vec<_>>());
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:other.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);assert_eq!(plan(&d).iter().map(|p|p.world).collect::<Vec<_>>(),q.iter().map(|p|p.world).collect::<Vec<_>>());
 // Same target link, source graph geometry remains independently editable.
 let mut w=read(&d);let old_source=af::mograph_geometry::override_item(&d,&owner).unwrap().to_owned();w.nodes.iter_mut().find(|n|n.id==s).unwrap().modeling=Some(af::modeling_nodes::Settings::SmoothSubdivision{levels:3,smoothing:1.,crease:0.});store(&mut d,&w);assert_eq!(af::mograph_geometry::override_item(&d,&owner),Some(old_source.as_str()));assert_eq!(plan(&d).len(),q.len());
 // Surface modes and field weights edit the same existing stage, not a copy.
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:None});
 let mut field=af::modifiers::Modifier::new("field","field-1".into());field.node=Some(Node::Field(mograph::Field::Spherical));l.modifiers.push(field);l.modifiers[1].field_id=Some("field-1".into());af::editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);d.validate().unwrap();assert_eq!(plan(&d).len(),6);
 // Graph Density socket remains independent and follows the connected stage.
 let mut w=read(&d);let noise=wf::new_node(&w,"effect:voronoi");let noise_id=noise.id.clone();w.nodes.push(noise);
 let n=w.nodes.iter_mut().find(|n|n.id==i).unwrap();af::mograph_graph_density::set_target(&d,n,Some("array-1")).unwrap();assert_eq!(wf::inputs(n),vec!["Geometry","Target Geometry","Density"]);
 wf::connect_in_document(&d,&mut w,&i,2,Some(Link{node:noise_id,port:"Image".into()})).unwrap();store(&mut d,&w);
 assert!(d.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers[1].surface_density_workflow.is_some());
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut bad=read(&d);let src=bad.nodes.iter().find(|n|n.object_layer.as_deref()==Some(&base)).unwrap().id.clone();wf::connect_in_document(&d,&mut bad,&i,1,Some(Link{node:src,port:"Geometry".into()})).unwrap();let mut rejected=d.clone();assert!(wf::store(&mut rejected,&Book{version:1,workflows:vec![bad]}).is_err());assert_eq!(rejected,d);
 // Disconnect preserves last editable native Surface target and Density.
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,None).unwrap();let before=d.clone();store(&mut d,&w);assert!(!af::mograph_instance_source::target_wired(&d,&d.composition().id,&owner,"array-1"));assert!(matches!(&d.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers[1].node,Some(Node::Surface{layer})if layer==&target));
 let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);assert_ne!(d,native_before);
}

#[test]
fn old_direct_instance_without_target_socket_roundtrips_and_can_expose_it(){
 let(mut d,mut w,i,s,_v,_base,_)=fixture();let n=w.nodes.iter_mut().find(|n|n.id==i).unwrap();n.target_geometry_stage=None;n.inputs.remove(1);assert_eq!(wf::inputs(n),vec!["Geometry"]);store(&mut d,&w);
 wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s,port:"Geometry".into()})).unwrap();store(&mut d,&w);let raw=d.serialize().unwrap();assert_eq!(Document::parse(&raw).unwrap().serialize().unwrap(),raw);
 let mut w=read(&d);let n=w.nodes.iter_mut().find(|n|n.id==i).unwrap();af::mograph_instance_source::set_target_stage(&d,n,Some("array-1")).unwrap();assert_eq!(wf::inputs(n),vec!["Geometry","Target Geometry"]);store(&mut d,&w);
}

#[test]
#[ignore="Exclusive native Metal lease required"]
fn direct_target_native_surface_pixels_density_field_and_live_target_rebind(){
 use af::mograph::{Node,SurfacePlacement,SurfaceMode};
 let effects=std::env::var_os("AFS_STOCK_EFFECTS").expect("verified stock Effects folder");af::plugin_api::configure_external_effects(std::path::Path::new(&effects),std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
 let(mut d,mut w,i,_smooth,v,base,other)=fixture();
 // Reducing output pixel dimensions does not retarget the authored starter
 // camera. Keep objects centered on that original physical scene target.
 let center=d.composition().layers.iter().find(|l|l.id==base).unwrap().object_transform.as_ref().unwrap().position;
 d.composition_mut().width=320;d.composition_mut().height=240;
 let target=w.nodes.iter().find(|n|n.id==other).unwrap().object_layer.clone().unwrap();
 for (id,scale) in [(&base,[0.045;3]),(&target,[0.55,0.30,0.23])]{let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();l.visible=false;let obj=l.object_transform.as_mut().unwrap();obj.position=center;obj.rotation=[0.;3];obj.anchor=[0.;3];obj.scale=scale;}
 store(&mut d,&w);let src=w.nodes.iter().find(|n|n.object_layer.as_deref()==Some(&base)).unwrap().id.clone();wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:src,port:"Geometry".into()})).unwrap();store(&mut d,&w);let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:other,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let owner=read(&d).nodes.iter().find(|n|n.id==i).unwrap().object_layer.clone().unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=64;l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::Area,align_normal:true,faces:None});af::editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);d.validate().unwrap();
 let t=Time::new(0,1).unwrap();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
 let surface=gpu(&d);assert!(surface.iter().any(|p|p[3]>0.));let mut moved=d.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position[0]+=24.;moved.validate().unwrap();assert_ne!(gpu(&moved),surface);
 let (preview,comp)=wf::build_preview(&d,&read(&d),&v).unwrap();assert_eq!(comp,d.composition().id);assert_eq!(gpu(&preview),surface);
 let (next,third)=af::primitives::add(&d,"cube").unwrap();d=next;let l=d.composition_mut().layers.iter_mut().find(|l|l.id==third).unwrap();l.visible=false;let obj=l.object_transform.as_mut().unwrap();obj.position=[center[0]-38.,center[1]-20.,center[2]];obj.scale=[0.45,0.3,0.2];
 let mut w=read(&d);let old_target_node=w.nodes.iter().find(|n|n.object_layer.as_deref()==Some(&target)).unwrap().id.clone();let mut tn=wf::new_node(&w,"object_layer");wf::bind(&d,&mut tn,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut tn,Some(&third)).unwrap();let tnid=tn.id.clone();w.nodes.push(tn);
 wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:tnid,port:"Geometry".into()})).unwrap();store(&mut d,&w);assert_ne!(gpu(&d),surface);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:old_target_node,port:"Geometry".into()})).unwrap();store(&mut d,&w);assert_eq!(gpu(&d),surface);
 let mut w=read(&d);let mut noise=wf::new_node(&w,"effect:voronoi");noise.effect.as_mut().unwrap().params.insert("scale".into(),32.);noise.effect.as_mut().unwrap().params.insert("seed".into(),15.);let id=noise.id.clone();w.nodes.push(noise);let n=w.nodes.iter_mut().find(|n|n.id==i).unwrap();af::mograph_graph_density::set_target(&d,n,Some("array-1")).unwrap();wf::connect_in_document(&d,&mut w,&i,2,Some(Link{node:id.clone(),port:"Image".into()})).unwrap();store(&mut d,&w);
 let densed=gpu(&d);assert_ne!(densed,surface);let placements=af::mograph3d::plan(&d,&owner,t,af::parenting3d::IDENTITY).unwrap().placements;assert_eq!(placements.len(),64);assert!(placements.iter().any(|p|p.opacity>0.)&&placements.iter().any(|p|p.opacity==0.));
 let mut w=read(&d);w.nodes.iter_mut().find(|n|n.id==id).unwrap().effect.as_mut().unwrap().params.insert("seed".into(),19.);store(&mut d,&w);assert_ne!(gpu(&d),densed);
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let mut field=af::modifiers::Modifier::new("field","field-1".into());field.node=Some(Node::Field(mograph::Field::Spherical));l.modifiers.push(field);l.modifiers[1].field_id=Some("field-1".into());d.validate().unwrap();let fielded=gpu(&d);assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()),fielded);
}

#[test]
#[ignore="Requires immutable copied R72 user Surface/Path recovery fixture"]
fn actual_recovered_path_switches_to_surface_target_in_one_transaction(){
 let path=std::env::var_os("AF_R72_SURFACE_RECOVERY").expect("copied native R72 recovery");
 let mut d=af::storage::open(std::path::Path::new(&path)).unwrap();
 let mut w=read(&d);let n=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap();
 let i=n.id.clone();let owner=n.object_layer.clone().unwrap();let stage=n.target_geometry_stage.clone().unwrap();
 let previous=d.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers.iter().find(|m|m.id==stage).unwrap().clone();
 assert!(matches!(previous.node,Some(mograph::Node::Path{..})));
 let(next,target)=af::primitives::add(&d,"cube").unwrap();d=next;
 let mut t=wf::new_node(&w,"object_layer");wf::bind(&d,&mut t,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut t,Some(&target)).unwrap();let tid=t.id.clone();w.nodes.push(t);store(&mut d,&w);
 let before=d.clone();let mut w=read(&d);
 wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:tid,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let m=d.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers.iter().find(|m|m.id==stage).unwrap();
 assert!(matches!(&m.node,Some(mograph::Node::Surface{layer})if layer==&target));assert_eq!(m.id,previous.id);assert_eq!(m.copies,previous.copies);assert_eq!(m.tracks,previous.tracks);
 assert!(!af::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements.is_empty());
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}

#[test]
#[ignore="Requires immutable copied R72 user Surface/Path recovery fixture"]
fn actual_recovered_direct_primitive_target_hidden_native_identity_and_cleanup(){
 let path=std::env::var_os("AF_R72_SURFACE_RECOVERY").expect("actual copied R72 recovery");
 let mut d=af::storage::open(std::path::Path::new(&path)).unwrap();let before=d.clone();
 let mut w=read(&d);let n=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap();let i=n.id.clone();let owner=n.object_layer.clone().unwrap();
 let primitive=w.nodes.iter().find(|n|n.primitive_source.is_some()).unwrap();let target_node=primitive.id.clone();let asset=primitive.item.clone().unwrap();
 let layers=d.composition().layers.len();let assets=d.assets.len();
 wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:target_node.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 assert_eq!(d.composition().layers.len(),layers+1);assert_eq!(d.assets.len(),assets);
 let target=d.composition().layers.iter().find(|l|l.source.as_deref()==Some(&asset)).unwrap();let target_id=target.id.clone();assert!(!target.visible&&target.scene_3d);
 let plan=|d:&Document|af::mograph3d::plan(d,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements.iter().map(|p|p.world).collect::<Vec<_>>();
 let initial=plan(&d);assert!(!initial.is_empty());let exact=d.clone();let mut w=read(&d);store(&mut d,&w);assert_eq!(d,exact);
 w.nodes.iter_mut().find(|n|n.id==target_node).unwrap().primitive_source.as_mut().unwrap().dimensions[0]*=1.5;store(&mut d,&w);
 assert_ne!(plan(&d),initial);assert!(d.composition().layers.iter().any(|l|l.id==target_id&&!l.visible&&l.source.as_deref()==Some(&asset)));
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:exact.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&exact);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,None).unwrap();store(&mut d,&w);
 assert!(d.composition().layers.iter().any(|l|l.id==target_id&& !l.visible),"last native Surface still owns its target");
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let m=l.modifiers.iter_mut().find(|m|m.kind=="surface").unwrap();m.kind="array".into();m.node=None;m.surface_placement=None;m.surface_density_map=None;}
 let w=read(&d);store(&mut d,&w);
 assert!(!d.composition().layers.iter().any(|l|l.id==target_id),"unreferenced graph-owned hidden target retires");
 assert_eq!(d.assets.len(),assets);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}

#[test]
fn direct_graph_primitive_target_animates_once_and_adopts_same_native_layer(){
 use af::document::{Track,Key};
 let(mut d,src)=af::starter::default_cube().unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==src).unwrap().object_transform.as_mut().unwrap().rotation=[0.;3];
 let comp=d.composition().id.clone();let mut w=wf::new_workflow("native-hidden-target-animation","Native target animation");
 let mut source=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source,&comp).unwrap();wf::bind_object_layer(&d,&mut source,Some(&src)).unwrap();let s=source.id.clone();w.nodes.push(source);
 let primitive=wf::new_node(&w,"primitive_source");let p=primitive.id.clone();let asset=primitive.item.clone().unwrap();w.nodes.push(primitive);
 let instance=wf::new_node(&w,"instance_source");let i=instance.id.clone();w.nodes.push(instance);
 let mut target=wf::new_node(&w,"composition");wf::bind(&d,&mut target,&comp).unwrap();target.timeline_inputs=vec![None];let c=target.id.clone();w.nodes.push(target);
 store(&mut d,&w);wf::connect_in_document(&d,&mut w,&i,0,Some(Link{node:s,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&i,1,Some(Link{node:p.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let owner=read(&d).nodes.iter().find(|n|n.id==i).unwrap().object_layer.clone().unwrap();
 let target=d.composition().layers.iter().find(|l|l.source.as_deref()==Some(&asset)).unwrap();let tid=target.id.clone();let x=target.object_transform.as_ref().unwrap().position[0];let count=d.composition().layers.len();
 let key=|time:i64,value:f64|Key{time:Time::new(time,1).unwrap(),value:serde_json::json!(value),tangents:None};
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==tid).unwrap();l.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![key(0,x),key(1,x+40.)]});}
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let m=l.modifiers.iter_mut().find(|m|m.kind=="surface").unwrap();m.surface_placement=Some(mograph::SurfacePlacement{mode:mograph::SurfaceMode::Area,align_normal:true,faces:None});}
 af::editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);d.validate().unwrap();
 let plan=|d:&Document,t:i64|af::mograph3d::plan(d,&owner,Time::new(t,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements.into_iter().map(|p|(p.identity,p.world)).collect::<Vec<_>>();
 let zero=plan(&d,0);let one=plan(&d,1);assert!(!zero.is_empty());assert_eq!(zero.len(),one.len());
 for ((id,a),(id2,b)) in zero.iter().zip(&one){assert_eq!(id,id2);let a0=af::parenting3d::point(*a,[0.;3]);let b0=af::parenting3d::point(*b,[0.;3]);for axis in 0..3{assert!((b0[axis]-a0[axis]-if axis==0{40.}else{0.}).abs()<1e-8,"target translation once");}for k in 0..3{let mut v=[0.;3];v[k]=1.;let aa=af::parenting3d::point(*a,v);let bb=af::parenting3d::point(*b,v);for axis in 0..3{assert!(((aa[axis]-a0[axis])-(bb[axis]-b0[axis])).abs()<1e-9);}}}
 let reopen=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(plan(&reopen,1),one);assert_eq!(plan(&reopen,0),zero);
 let stage=d.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers.iter().find(|m|m.kind=="surface").unwrap();
 for sample in af::mograph3d::surface_samples(Some(&d),stage,Time::new(1,1).unwrap()).unwrap(){let n=sample.normal.unwrap();assert!((n[0]*n[0]+n[1]*n[1]+n[2]*n[2]-1.).abs()<1e-8);for k in 0..3{assert!((sample.frame[k][2]-n[k]).abs()<1e-8);}}
 // Independent animated Z rotation on the same real target moves every
 // deterministic sample around its own pivot once and rotates the geometric
 // normals; no baked keys or frame-history-dependent distribution.
 let mut rotated=d.clone();
 let rt=rotated.composition_mut().layers.iter_mut().find(|l|l.id==tid).unwrap();
 let initial_rotation=rt.object_transform.as_ref().unwrap().rotation[2];
 rt.tracks.push(Track{property:"objectRotationZ".into(),interpolation:"linear".into(),keys:vec![key(0,initial_rotation),key(1,initial_rotation+90.)]});
 let target_at_one=af::evaluate::object_transform(rt,Time::new(1,1).unwrap()).unwrap().unwrap().position;
 rotated.validate().unwrap();
 let target_stage=rotated.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers.iter().find(|m|m.kind=="surface").unwrap();
 let before_samples=af::mograph3d::surface_samples(Some(&d),stage,Time::new(1,1).unwrap()).unwrap();
 let turned_samples=af::mograph3d::surface_samples(Some(&rotated),target_stage,Time::new(1,1).unwrap()).unwrap();
 assert_eq!(before_samples.len(),turned_samples.len());
 for (a,b) in before_samples.iter().zip(&turned_samples){
    let n=a.normal.unwrap();let m=b.normal.unwrap();
    for (v,expected) in m.into_iter().zip([n[1],-n[0],n[2]]){assert!((v-expected).abs()<1e-6,"target rotation once in renderer Y-reflected space, before={n:?}, after={m:?}");}
    assert_eq!(a.sample_index,b.sample_index);assert_eq!(a.triangle,b.triangle);assert_eq!(a.barycentric,b.barycentric);
    let local:[f64;3]=std::array::from_fn(|i|a.frame[i][3]-target_at_one[i]);
    let expected=[local[1],-local[0],local[2]];
    for i in 0..3{assert!((b.frame[i][3]-target_at_one[i]-expected[i]).abs()<1e-6,"target world position rotated once in renderer space");}
 }
 let turned=plan(&rotated,1);assert_ne!(turned,one);assert_eq!(plan(&rotated,0),zero);
 let rotated_reopen=Document::parse(&rotated.serialize().unwrap()).unwrap();assert_eq!(plan(&rotated_reopen,1),turned);
 assert!(target_at_one.iter().all(|v|v.is_finite()));
 let w_id=read(&d).id;let attached=wf::connect_timeline_input(&d,&w_id,&c,0,&p,"Geometry").unwrap();
 assert_eq!(wf::attached_primitive_layer(&attached,&w_id,&p,&comp).unwrap(),Some(tid.clone()));assert_eq!(attached.composition().layers.len(),count);assert!(attached.composition().layers.iter().find(|l|l.id==tid).unwrap().visible);assert_eq!(plan(&attached,1),one);
 let detached=wf::disconnect_timeline_input(&attached,&w_id,&c,0).unwrap();
 assert_eq!(detached.composition().layers.len(),count);assert!(!detached.composition().layers.iter().find(|l|l.id==tid).unwrap().visible);assert_eq!(plan(&detached,1),one);
 assert_eq!(Document::parse(&detached.serialize().unwrap()).unwrap(),detached);
}

#[test]
#[ignore="Exclusive native Metal lease; graph-owned hidden surface adoption A/B"]
fn graph_owned_primitive_surface_native_pixels_hidden_adopt_demote_and_animation(){
 use af::document::{Key,Track};
 let(mut d,src)=af::starter::default_cube().unwrap();
 let center=d.composition().layers.iter().find(|l|l.id==src).unwrap().object_transform.as_ref().unwrap().position;
 d.composition_mut().width=320;d.composition_mut().height=240;
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==src).unwrap();l.visible=false;
 let tr=l.object_transform.as_mut().unwrap();tr.scale=[0.06;3];tr.rotation=[0.;3];}
 let comp=d.composition().id.clone();let mut w=wf::new_workflow("native-hidden-surface-pixels","Native hidden target pixels");
 let mut s=wf::new_node(&w,"object_layer");wf::bind(&d,&mut s,&comp).unwrap();wf::bind_object_layer(&d,&mut s,Some(&src)).unwrap();let source=s.id.clone();w.nodes.push(s);
 let mut p=wf::new_node(&w,"primitive_source");p.primitive_source.as_mut().unwrap().dimensions=[90.,70.,50.];let primitive=p.id.clone();let asset=p.item.clone().unwrap();w.nodes.push(p);
 let i=wf::new_node(&w,"instance_source");let instance=i.id.clone();w.nodes.push(i);
 let mut c=wf::new_node(&w,"composition");wf::bind(&d,&mut c,&comp).unwrap();let target=c.id.clone();w.nodes.push(c);
 store(&mut d,&w);wf::connect_in_document(&d,&mut w,&instance,0,Some(Link{node:source,port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let mut w=read(&d);wf::connect_in_document(&d,&mut w,&instance,1,Some(Link{node:primitive.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w);
 let owner=read(&d).nodes.iter().find(|n|n.id==instance).unwrap().object_layer.clone().unwrap();
 let target_layer=d.composition().layers.iter().find(|l|l.source.as_deref()==Some(&asset)).unwrap().id.clone();
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==target_layer).unwrap();assert!(!l.visible);let tr=l.object_transform.as_mut().unwrap();tr.position=center;tr.rotation=[0.;3];
 let key=|i,value|Key{time:Time::new(i,1).unwrap(),value:serde_json::json!(value),tangents:None};
 l.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![key(0,center[0]),key(1,center[0]+25.)]});}
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let m=l.modifiers.iter_mut().find(|m|m.kind=="surface").unwrap();m.copies=16;m.surface_placement=Some(mograph::SurfacePlacement{mode:mograph::SurfaceMode::Area,align_normal:true,faces:None});}
 af::editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);d.validate().unwrap();
 let gpu=|doc:&Document,seconds,label:&str|{
    let start=std::time::Instant::now();
    let image=af::render::at_time_gpu_cancelable(doc,Time::new(seconds,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    if let Some(dir)=std::env::var_os("AF_R74_SURFACE_OUTPUT"){
        let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        let raw=image.pixels.iter().flat_map(|p|p.iter().flat_map(|x|x.to_le_bytes())).collect::<Vec<_>>();
        std::fs::write(dir.join(format!("{label}.rgba32f")),raw).unwrap();
        std::fs::write(dir.join(format!("{label}.png")),af::render::png_bytes(&image).unwrap()).unwrap();
    }
    eprintln!("{label}: actual native {}x{} in {:.2}ms",image.width,image.height,start.elapsed().as_secs_f64()*1000.);
    image.pixels
 };
 let hidden0=gpu(&d,0,"hidden-0");let hidden1=gpu(&d,1,"hidden-1");assert_ne!(hidden0,hidden1);assert!(hidden0.iter().any(|p|p[3]>0.));
 let attached=wf::connect_timeline_input(&d,&w.id,&target,0,&primitive,"Geometry").unwrap();
 assert_eq!(wf::attached_primitive_layer(&attached,&w.id,&primitive,&comp).unwrap(),Some(target_layer));
 assert_eq!(attached.assets.len(),d.assets.len());assert_eq!(attached.compositions.len(),d.compositions.len());assert_eq!(attached.composition().layers.len(),d.composition().layers.len());
 let visible=gpu(&attached,0,"adopted-visible-0");assert_ne!(hidden0,visible,"explicit visible native target must contribute its actual geometry");
 let demoted=wf::disconnect_timeline_input(&attached,&w.id,&target,0).unwrap();
 assert_eq!(gpu(&demoted,0,"demoted-0"),hidden0);assert_eq!(gpu(&demoted,1,"demoted-1"),hidden1);
 let reopened=Document::parse(&demoted.serialize().unwrap()).unwrap();assert_eq!(gpu(&reopened,1,"reopened-1"),hidden1);
}
