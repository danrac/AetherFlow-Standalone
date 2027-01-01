use aetherflow_headless as af;
use af::{document::{Document,Time,Track,Key},editor,geometry,mograph,mograph3d,mograph_geometry as mg,mograph_workflow as mw,modeling_nodes::Settings,primitives,render,session::{Command,Session},workflows as wf};
use serde_json::json;
fn at(n:i64,d:i64)->Time{Time::new(n,d).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn item<'a>(d:&'a Document,id:&str)->&'a af::document::ProjectItem{d.assets.iter().find(|a|a.id==id).unwrap()}
fn geometry_input(n:&wf::Node)->usize{wf::inputs(n).iter().position(|x|*x=="Geometry").unwrap()}
fn fixture()->(Document,String,String,String,String,wf::Workflow,String,String){
    let(mut d,cube)=af::starter::default_cube().unwrap();
    d.composition_mut().width=160;d.composition_mut().height=120;
    let source=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();
    source.visible=false;source.object_transform.as_mut().unwrap().scale=[0.30;3];
    source.tracks.push(Track{property:"objectScaleZ".into(),interpolation:"linear".into(),keys:vec![Key{time:at(0,1),value:json!(0.3),tangents:None},Key{time:at(2,1),value:json!(0.5),tangents:None}]});
    let base=source.source.clone().unwrap();
    let(mut d,owner)=mograph3d::create(&d,&cube).unwrap();
    let ctrl=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    ctrl.modifiers[1].copies=3;ctrl.modifiers[1].values.insert("x".into(),45.);ctrl.modifiers[1].values.insert("delay".into(),0.25);
    let(mut d,sibling)=mograph3d::create(&d,&cube).unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==sibling).unwrap().visible=false;
    let owner_layer=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    let mut field=af::modifiers::Modifier::new("field","qa-field".into());field.node=Some(mograph::Node::Field(mograph::Field::Spherical));field.values.insert("extent".into(),280.);
    let mut transform=af::modifiers::Modifier::new("transform","qa-transform".into());transform.field_id=Some("qa-field".into());transform.values.insert("scale".into(),1.2);
    owner_layer.modifiers.extend([field,transform]);
    let chain=mograph::InstanceChain::legacy(&owner_layer.modifiers).unwrap();
    owner_layer.modifiers[0].instance_chain=Some(chain);editor::feature(&mut d,mograph::INSTANCE_CHAIN_FEATURE);
    let (d,wid)=mw::attach_template(&d,&owner).unwrap();
    let w=wf::read(&d).unwrap().workflows.into_iter().find(|w|w.id==wid).unwrap();
    let ctrl=w.nodes.iter().find(|n|n.object_mesh_instances).unwrap();let node=ctrl.id.clone();
    let sink=w.nodes.iter().find(|n|n.kind=="image_output").unwrap().id.clone();
    assert_eq!(wf::outputs(ctrl),vec!["Layer","Instances"]);assert_eq!(wf::inputs(ctrl).last(),Some(&"Geometry"));
    assert_eq!(w.nodes.iter().filter(|n|n.object_geometry).count(),1);
    assert!(mg::override_item(&d,&owner).is_none(),"raw template never duplicates a source asset");
    (d,cube,owner,sibling,base,w,node,sink)
}
fn store(d:&mut Document,w:&wf::Workflow){let mut book=wf::read(d).unwrap();let target=book.workflows.iter_mut().find(|v|v.id==w.id).unwrap();*target=w.clone();wf::store(d,&book).unwrap();d.validate().unwrap();}
fn connect_smooth(d:&Document,w:&mut wf::Workflow,node:&str)->String{
    let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let smooth=wf::new_node(w,"smooth_subdivision");let id=smooth.id.clone();w.nodes.push(smooth);
    wf::connect_in_document(d,w,&id,0,Some(wf::Link{node:source,port:"Geometry".into()})).unwrap();
    let i=geometry_input(w.nodes.iter().find(|n|n.id==node).unwrap());
    wf::connect_in_document(d,w,node,i,Some(wf::Link{node:id.clone(),port:"Geometry".into()})).unwrap();id
}
#[test]
fn direct_geometry_wire_existing_native_controller_preserves_source_sibling_chain_undo_reopen(){
    let(d,cube,owner,sibling,base,mut w,node,sink)=fixture();
    let raw_render=render::at_time(&d,at(1,1)).unwrap().pixels;
    let plan=mograph3d::plan(&d,&owner,at(1,1),af::parenting3d::IDENTITY).unwrap();
    let raw_places:Vec<_>=plan.placements.iter().map(|p|(p.world,p.identity.clone(),p.opacity,p.source_delay)).collect();
    assert!(raw_places.iter().any(|p|p.3.is_some_and(|v|v>0.)));
    let before_cage=af::scene3d::selection_geometry(&d,layer(&d,&owner),at(1,1)).unwrap();
    let smooth=connect_smooth(&d,&mut w,&node);let mut applied=d.clone();store(&mut applied,&w);
    let derived=mg::override_item(&applied,&owner).unwrap().to_owned();assert_ne!(derived,base);
    assert_eq!(applied.compositions,d.compositions,"source, owner, sibling, authored chain and all keys remain byte-for-byte");
    assert_eq!(item(&applied,&base),item(&d,&base));
    assert_eq!(applied.assets.len(),d.assets.len()+1);assert_eq!(layer(&applied,&cube).source.as_deref(),Some(base.as_str()));
    assert!(mg::override_item(&applied,&sibling).is_none());
    let new=mograph3d::plan(&applied,&owner,at(1,1),af::parenting3d::IDENTITY).unwrap();
    assert_eq!(new.source_layer,layer(&d,&cube));assert_eq!(new.source_item,derived);
    assert_eq!(new.placements.iter().map(|p|(p.world,p.identity.clone(),p.opacity,p.source_delay)).collect::<Vec<_>>(),raw_places);
    assert_eq!(mograph3d::plan(&applied,&sibling,at(1,1),af::parenting3d::IDENTITY).unwrap().source_item,base);
    let modeled=primitives::source_geometry_at(&applied,item(&applied,&derived),at(1,1)).unwrap();assert_eq!(modeled.1.len(),192);
    assert_ne!(before_cage.0,af::scene3d::selection_geometry(&applied,layer(&applied,&owner),at(1,1)).unwrap().0);
    let smooth_render=render::at_time(&applied,at(1,1)).unwrap().pixels;
    assert_ne!(smooth_render,raw_render,"actual CPU native renderer uses override, not merely planner metadata");
    let (preview,cid)=wf::build_preview(&applied,&w,&sink).unwrap();assert_eq!(cid,applied.composition().id);
    assert_eq!(preview.compositions,applied.compositions);assert_eq!(render::at_time(&preview,at(1,1)).unwrap().pixels,smooth_render);
    assert!(wf::build(&applied,&w,&sink).is_err(),"no duplicate generated composition publication");
    let reopened=Document::parse(&applied.serialize().unwrap()).unwrap();assert_eq!(reopened,applied);
    let mut twice=reopened.clone();store(&mut twice,&w);assert_eq!(twice,reopened);
    assert_eq!(render::at_time(&twice,at(1,1)).unwrap().pixels,smooth_render);
    let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:applied.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&applied);
    let n=w.nodes.iter_mut().find(|n|n.id==smooth).unwrap();n.modeling=Some(Settings::SmoothSubdivision{levels:3,smoothing:1.,crease:0.});
    let mut edited=applied.clone();store(&mut edited,&w);
    assert_eq!(mg::override_item(&edited,&owner),Some(derived.as_str()));assert_eq!(primitives::source_geometry_at(&edited,item(&edited,&derived),at(1,1)).unwrap().1.len(),768);
    assert!(matches!(geometry::recipe(item(&edited,&derived)),Some(geometry::Geometry::Cube{source,steps})if source==&base&&steps.len()==1));
    let i=geometry_input(w.nodes.iter().find(|n|n.id==node).unwrap());
    let link=w.nodes.iter().find(|n|n.id==node).unwrap().inputs[i].clone();
    wf::connect_in_document(&edited,&mut w,&node,i,None).unwrap();let mut detached=edited.clone();store(&mut detached,&w);
    assert!(mg::override_item(&detached,&owner).is_none());assert_eq!(render::at_time(&detached,at(1,1)).unwrap().pixels,raw_render);
    wf::connect_in_document(&detached,&mut w,&node,i,link).unwrap();store(&mut detached,&w);
    assert_eq!(detached.assets.len(),edited.assets.len());assert_eq!(mg::override_item(&detached,&owner),Some(derived.as_str()));
}
#[test]
fn geometry_mute_and_invalid_source_refuse_atomically_without_source_clones(){
    let(d,cube,owner,sibling,base,mut w,node,_)=fixture();let smooth=connect_smooth(&d,&mut w,&node);let mut applied=d.clone();store(&mut applied,&w);
    let asset=mg::override_item(&applied,&owner).unwrap().to_owned();
    w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().muted=true;
    let mut muted=applied.clone();store(&mut muted,&w);assert!(mg::override_item(&muted,&owner).is_none());assert_eq!(mograph3d::plan(&muted,&owner,at(1,1),af::parenting3d::IDENTITY).unwrap().source_item,base);
    w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().muted=false;store(&mut muted,&w);assert_eq!(mg::override_item(&muted,&owner),Some(asset.as_str()));
    assert_eq!(layer(&muted,&cube),layer(&d,&cube));assert_eq!(layer(&muted,&sibling),layer(&d,&sibling));
    let mut invalid=w.clone();let src=invalid.nodes.iter_mut().find(|n|n.object_geometry).unwrap();src.object_layer=Some(sibling.clone());
    let mut next=muted.clone();let mut book=wf::read(&next).unwrap();*book.workflows.iter_mut().find(|x|x.id==w.id).unwrap()=invalid;
    assert!(wf::store(&mut next,&book).is_err());assert_eq!(next,muted);
    let mut invalid=w.clone();assert!(wf::connect_in_document(&muted,&mut invalid,&smooth,0,Some(wf::Link{node:smooth.clone(),port:"Geometry".into()})).is_err());
    let mut invalid=w.clone();let i=geometry_input(invalid.nodes.iter().find(|n|n.id==node).unwrap());
    assert!(wf::connect_in_document(&muted,&mut invalid,&node,i,Some(wf::Link{node:node.clone(),port:"Instances".into()})).is_err());
}
#[test]
fn native_cube_template_creates_one_real_controller_and_preserves_render_face_cap(){
    let(d,cube)=af::starter::default_cube().unwrap();
    let base=layer(&d,&cube).source.clone().unwrap();
    let (mut created,id)=mw::attach_template(&d,&cube).unwrap();
    assert_eq!(created.composition().layers.len(),d.composition().layers.len()+1);
    assert_eq!(layer(&created,&cube),layer(&d,&cube));assert_eq!(item(&created,&base),item(&d,&base));
    let mut w=wf::read(&created).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
    let node=w.nodes.iter().find(|n|n.object_mesh_instances).unwrap().clone();let owner=node.object_layer.unwrap();
    assert!(mograph3d::generator(layer(&created,&owner)));
    let smooth=connect_smooth(&created,&mut w,&node.id);
    w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().modeling=Some(Settings::SmoothSubdivision{levels:6,smoothing:1.,crease:0.});
    created.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=2;
    store(&mut created,&w);
    let asset=mg::override_item(&created,&owner).unwrap();
    assert_eq!(primitives::source_geometry_at(&created,item(&created,asset),at(0,1)).unwrap().1.len(),49_152);
    let err=render::at_time(&created,at(0,1)).err().expect("native 2×49,152 exceeds exact 65,535 face cap");
    assert_eq!(err.code,"LIMIT_EXCEEDED");assert!(err.message.contains("65535 faces"));
}
#[test]
fn direct_cube_edge_bevel_native_instance_cache_mute_restore(){
    let(d,cube,owner,sibling,base,mut w,node,_)=fixture();
    let raw=render::at_time(&d,at(1,1)).unwrap().pixels;
    let id=connect_smooth(&d,&mut w,&node);
    let n=w.nodes.iter_mut().find(|n|n.id==id).unwrap();
    n.kind="edge_bevel".into();n.name="Edge Bevel".into();n.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:id.clone(),width:8.,segments:1,profile:None,bypass:false}});
    let mut applied=d.clone();store(&mut applied,&w);
    let asset=mg::override_item(&applied,&owner).unwrap().to_string();
    let mesh=primitives::source_geometry_at(&applied,item(&applied,&asset),at(1,1)).unwrap();
    assert!(mesh.1.len()>12);
    assert!(matches!(geometry::recipe(item(&applied,&asset)),Some(geometry::Geometry::StoneModifiers(s))if s.source_id()==base));
    assert_eq!(applied.compositions,d.compositions);assert_eq!(item(&applied,&base),item(&d,&base));assert!(mg::override_item(&applied,&sibling).is_none());
    let pixels=render::at_time(&applied,at(1,1)).unwrap().pixels;assert_ne!(pixels,raw);
    let mut changed=Document::parse(&applied.serialize().unwrap()).unwrap();
    w.nodes.iter_mut().find(|n|n.id==id).unwrap().muted=true;store(&mut changed,&w);
    assert!(mg::override_item(&changed,&owner).is_none());assert_eq!(render::at_time(&changed,at(1,1)).unwrap().pixels,raw);
    w.nodes.iter_mut().find(|n|n.id==id).unwrap().muted=false;store(&mut changed,&w);
    assert_eq!(mg::override_item(&changed,&owner),Some(asset.as_str()));
    assert_eq!(primitives::source_geometry_at(&changed,item(&changed,&asset),at(1,1)).unwrap(),mesh);
    assert_eq!(render::at_time(&changed,at(1,1)).unwrap().pixels,pixels);assert_eq!(layer(&changed,&cube),layer(&d,&cube));
}
#[test]
fn contextual_extrude_smooth_native_instances_without_duplicate_geometry(){
    let(d,cube,owner,sibling,base,mut w,node,_)=fixture();let raw=render::at_time(&d,at(1,1)).unwrap().pixels;
    let smooth=connect_smooth(&d,&mut w,&node);
    let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let extrude=wf::new_node(&w,"extrude_face");let id=extrude.id.clone();w.nodes.push(extrude);
    wf::connect_in_document(&d,&mut w,&id,0,Some(wf::Link{node:source,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&smooth,0,Some(wf::Link{node:id.clone(),port:"Geometry".into()})).unwrap();
    let mut applied=d.clone();store(&mut applied,&w);
    let asset=mg::override_item(&applied,&owner).unwrap().to_string();
    assert_eq!(primitives::source_geometry_at(&applied,item(&applied,&asset),at(1,1)).unwrap().1.len(),320);
    assert_ne!(render::at_time(&applied,at(1,1)).unwrap().pixels,raw);
    assert_eq!(applied.compositions,d.compositions);assert_eq!(item(&applied,&base),item(&d,&base));assert!(mg::override_item(&applied,&sibling).is_none());
    let mut reopened=Document::parse(&applied.serialize().unwrap()).unwrap();store(&mut reopened,&w);assert_eq!(reopened,applied);
    let i=geometry_input(w.nodes.iter().find(|n|n.id==node).unwrap());wf::connect_in_document(&applied,&mut w,&node,i,None).unwrap();
    store(&mut applied,&w);assert!(mg::override_item(&applied,&owner).is_none());assert_eq!(render::at_time(&applied,at(1,1)).unwrap().pixels,raw);assert_eq!(layer(&applied,&cube),layer(&d,&cube));
}
#[test]
fn graph_owned_primitive_same_native_source_feeds_actual_controller_without_derived_composition(){
    let (mut d,default_cube)=af::starter::default_cube().unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==default_cube).unwrap().visible=false;
    d.composition_mut().width=160;d.composition_mut().height=120;
    let mut w=wf::new_workflow("owned-primitive-native-mograph","Native primitive to controller");
    let primitive=wf::new_node(&w,"primitive_source");let base=primitive.item.clone().unwrap();let source=primitive.id.clone();w.nodes.push(primitive);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let spec=w.nodes[0].primitive_source.as_ref().unwrap().clone();
    let (l,Command::ReplaceDocument{document})=editor::instance(&d,&base).unwrap()else{panic!()};d=document;
    af::primitive_workflow::initialize_layer(&mut d,&l,&spec).unwrap();
    let src=d.composition_mut().layers.iter_mut().find(|x|x.id==l).unwrap();src.visible=false;src.object_transform.as_mut().unwrap().position=[960.,540.,0.];
    let (mut d,owner)=mograph3d::create(&d,&l).unwrap();
    let c=d.composition().id.clone();
    let mut ctrl=wf::new_node(&w,"object_layer");wf::bind(&d,&mut ctrl,&c).unwrap();wf::bind_object_layer(&d,&mut ctrl,Some(&owner)).unwrap();let ctrl_id=ctrl.id.clone();w.nodes.push(ctrl);
    let ext=wf::new_node(&w,"extrude_face");let ext_id=ext.id.clone();w.nodes.push(ext);
    wf::connect_in_document(&d,&mut w,&ext_id,0,Some(wf::Link{node:source.clone(),port:"Geometry".into()})).unwrap();
    let smooth=wf::new_node(&w,"smooth_subdivision");let s=smooth.id.clone();w.nodes.push(smooth);
    wf::connect_in_document(&d,&mut w,&s,0,Some(wf::Link{node:ext_id,port:"Geometry".into()})).unwrap();
    let i=geometry_input(w.nodes.iter().find(|n|n.id==ctrl_id).unwrap());
    wf::connect_in_document(&d,&mut w,&ctrl_id,i,Some(wf::Link{node:s,port:"Geometry".into()})).unwrap();
    let original=d.clone();let raw=render::at_time(&original,at(0,1)).unwrap().pixels;store(&mut d,&w);
    let asset=mg::override_item(&d,&owner).unwrap().to_owned();
    assert_ne!(asset,base);
    assert_eq!(d.compositions,original.compositions);assert_eq!(d.assets.len(),original.assets.len()+1);
    assert_eq!(item(&d,&base),item(&original,&base));
    assert_eq!(primitives::source_geometry_at(&d,item(&d,&asset),at(0,1)).unwrap().1.len(),320);
    assert!(matches!(geometry::recipe(item(&d,&asset)),Some(geometry::Geometry::Cube{source,..})if source==&base));
    assert_eq!(mograph3d::plan(&d,&owner,at(0,1),af::parenting3d::IDENTITY).unwrap().source_item,asset);
    let modeled=render::at_time(&d,at(0,1)).unwrap().pixels;assert_ne!(modeled,raw);
    let mut reopened=Document::parse(&d.serialize().unwrap()).unwrap();store(&mut reopened,&w);assert_eq!(reopened,d);
    // Change dimensions of the owned primitive. Native graph cache must use
    // the same source identity and actual nonunit source scale.
    w.nodes[0].primitive_source.as_mut().unwrap().dimensions=[170.,220.,280.];
    store(&mut d,&w);assert_eq!(mg::override_item(&d,&owner),Some(asset.as_str()));
    assert_ne!(af::primitives::source_scale(item(&d,&base)),af::primitives::source_scale(item(&original,&base)));
    assert_eq!(af::primitives::source_scale(item(&d,&asset)),af::primitives::source_scale(item(&d,&base)));
    assert_ne!(render::at_time(&d,at(0,1)).unwrap().pixels,modeled);
    // A second graph-owned primitive is not the controller's source.
    let other=wf::new_node(&w,"primitive_source");let other_id=other.id.clone();w.nodes.push(other);
    let extrude=w.nodes.iter().find(|n|n.kind=="extrude_face").unwrap().id.clone();
    wf::connect_in_document(&d,&mut w,&extrude,0,Some(wf::Link{node:other_id,port:"Geometry".into()})).unwrap();
    let before=d.clone();let mut book=wf::read(&d).unwrap();book.workflows[0]=w;
    assert!(wf::store(&mut d,&book).is_err());assert_eq!(d,before);
}
#[test]
fn ordered_convex_chamfer_native_mograph_exact_source_and_actual_pixels(){
    let(d,cube,owner,sibling,base,mut w,node,_)=fixture();
    let raw=render::at_time(&d,at(1,1)).unwrap().pixels;
    let smooth=connect_smooth(&d,&mut w,&node);
    let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let extrude=wf::new_node(&w,"extrude_face");let ext=extrude.id.clone();w.nodes.push(extrude);
    let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:4.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
    for (to,from) in [(&ext,&src),(&bid,&ext),(&smooth,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    let mut applied=d.clone();store(&mut applied,&w);let asset=mg::override_item(&applied,&owner).unwrap().to_owned();
    assert_eq!(primitives::source_geometry_at(&applied,item(&applied,&asset),at(1,1)).unwrap().1.len(),5120);
    assert_eq!(applied.compositions,d.compositions);assert_eq!(item(&applied,&base),item(&d,&base));assert!(mg::override_item(&applied,&sibling).is_none());
    let pixels=render::at_time(&applied,at(1,1)).unwrap().pixels;assert_ne!(pixels,raw);
    let mut reopened=Document::parse(&applied.serialize().unwrap()).unwrap();store(&mut reopened,&w);assert_eq!(reopened,applied);
    let i=geometry_input(w.nodes.iter().find(|n|n.id==node).unwrap());wf::connect_in_document(&applied,&mut w,&node,i,None).unwrap();store(&mut applied,&w);
    assert!(mg::override_item(&applied,&owner).is_none());assert_eq!(render::at_time(&applied,at(1,1)).unwrap().pixels,raw);assert_eq!(layer(&applied,&cube),layer(&d,&cube));
}
#[test]
fn graph_owned_primitive_ordered_chamfer_preserves_nonunit_source_scale_and_live_dimensions(){
    let (mut d,default_cube)=af::starter::default_cube().unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==default_cube).unwrap().visible=false;
    d.composition_mut().width=160;d.composition_mut().height=120;
    let mut w=wf::new_workflow("owned-primitive-native-mograph","Native primitive to controller");
    let primitive=wf::new_node(&w,"primitive_source");let base=primitive.item.clone().unwrap();let source=primitive.id.clone();w.nodes.push(primitive);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let spec=w.nodes[0].primitive_source.as_ref().unwrap().clone();
    let (l,Command::ReplaceDocument{document})=editor::instance(&d,&base).unwrap()else{panic!()};d=document;
    af::primitive_workflow::initialize_layer(&mut d,&l,&spec).unwrap();
    let src=d.composition_mut().layers.iter_mut().find(|x|x.id==l).unwrap();src.visible=false;src.object_transform.as_mut().unwrap().position=[960.,540.,0.];
    let (mut d,owner)=mograph3d::create(&d,&l).unwrap();
    let c=d.composition().id.clone();
    let mut ctrl=wf::new_node(&w,"object_layer");wf::bind(&d,&mut ctrl,&c).unwrap();wf::bind_object_layer(&d,&mut ctrl,Some(&owner)).unwrap();let ctrl_id=ctrl.id.clone();w.nodes.push(ctrl);
    let ext=wf::new_node(&w,"extrude_face");let ext_id=ext.id.clone();w.nodes.push(ext);
    wf::connect_in_document(&d,&mut w,&ext_id,0,Some(wf::Link{node:source.clone(),port:"Geometry".into()})).unwrap();
    let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:4.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
    wf::connect_in_document(&d,&mut w,&bid,0,Some(wf::Link{node:ext_id,port:"Geometry".into()})).unwrap();
    let smooth=wf::new_node(&w,"smooth_subdivision");let s=smooth.id.clone();w.nodes.push(smooth);
    wf::connect_in_document(&d,&mut w,&s,0,Some(wf::Link{node:bid,port:"Geometry".into()})).unwrap();
    let i=geometry_input(w.nodes.iter().find(|n|n.id==ctrl_id).unwrap());
    wf::connect_in_document(&d,&mut w,&ctrl_id,i,Some(wf::Link{node:s,port:"Geometry".into()})).unwrap();
    let original=d.clone();let raw=render::at_time(&original,at(0,1)).unwrap().pixels;store(&mut d,&w);
    let asset=mg::override_item(&d,&owner).unwrap().to_owned();
    assert_ne!(asset,base);
    assert_eq!(d.compositions,original.compositions);assert_eq!(d.assets.len(),original.assets.len()+1);
    assert_eq!(item(&d,&base),item(&original,&base));
    assert_eq!(primitives::source_geometry_at(&d,item(&d,&asset),at(0,1)).unwrap().1.len(),5120);
    assert!(matches!(geometry::recipe(item(&d,&asset)),Some(geometry::Geometry::Cube{source,..})if source==&base));
    assert_eq!(mograph3d::plan(&d,&owner,at(0,1),af::parenting3d::IDENTITY).unwrap().source_item,asset);
    let modeled=render::at_time(&d,at(0,1)).unwrap().pixels;assert_ne!(modeled,raw);
    let mut reopened=Document::parse(&d.serialize().unwrap()).unwrap();store(&mut reopened,&w);assert_eq!(reopened,d);
    // Change dimensions of the owned primitive. Native graph cache must use
    // the same source identity and actual nonunit source scale.
    w.nodes[0].primitive_source.as_mut().unwrap().dimensions=[170.,220.,280.];
    store(&mut d,&w);assert_eq!(mg::override_item(&d,&owner),Some(asset.as_str()));
    assert_ne!(af::primitives::source_scale(item(&d,&base)),af::primitives::source_scale(item(&original,&base)));
    assert_eq!(af::primitives::source_scale(item(&d,&asset)),af::primitives::source_scale(item(&d,&base)));
    assert_ne!(render::at_time(&d,at(0,1)).unwrap().pixels,modeled);
    // A second graph-owned primitive is not the controller's source.
    let other=wf::new_node(&w,"primitive_source");let other_id=other.id.clone();w.nodes.push(other);
    let extrude=w.nodes.iter().find(|n|n.kind=="extrude_face").unwrap().id.clone();
    wf::connect_in_document(&d,&mut w,&extrude,0,Some(wf::Link{node:other_id,port:"Geometry".into()})).unwrap();
    let before=d.clone();let mut book=wf::read(&d).unwrap();book.workflows[0]=w;
    assert!(wf::store(&mut d,&book).is_err());assert_eq!(d,before);
}
#[test]
fn terminal_native_cube_twist_after_ordered_chamfer_smooth_in_existing_mograph(){
    let(d,_,owner,sibling,base,mut w,node,_)=fixture();
    let raw=render::at_time(&d,at(1,1)).unwrap().pixels;
    let smooth=connect_smooth(&d,&mut w,&node);
    let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});
    let ext=wf::new_node(&w,"extrude_face");let e=ext.id.clone();w.nodes.push(ext);
    let mut bevel=wf::new_node(&w,"edge_bevel");let b=bevel.id.clone();bevel.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:b.clone(),width:4.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
    let mut twist=wf::new_node(&w,"twist_geometry");let t_id=twist.id.clone();
    let Some(Settings::Deform{step})=&mut twist.modeling else{panic!()};step.subdivisions=0;step.angle=30.;step.lower=-1000.;step.upper=1000.;w.nodes.push(twist);
    for (to,from) in [(&e,&src),(&b,&e),(&smooth,&b),(&t_id,&smooth)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    let i=geometry_input(w.nodes.iter().find(|n|n.id==node).unwrap());
    wf::connect_in_document(&d,&mut w,&node,i,Some(wf::Link{node:t_id.clone(),port:"Geometry".into()})).unwrap();
    let mut changed=d.clone();store(&mut changed,&w);let asset=mg::override_item(&changed,&owner).unwrap().to_owned();
    assert!(matches!(geometry::recipe(item(&changed,&asset)),Some(geometry::Geometry::Deform(s))if matches!(&s.source,af::deformation::Source::Recipe{geometry}if matches!(geometry.as_ref(),geometry::Geometry::Cube{source,steps}if source==&base&&steps.len()==3))));
    assert_ne!(render::at_time(&changed,at(1,1)).unwrap().pixels,raw);assert_eq!(changed.compositions,d.compositions);assert_eq!(item(&changed,&base),item(&d,&base));assert!(mg::override_item(&changed,&sibling).is_none());
    let mut reopened=Document::parse(&changed.serialize().unwrap()).unwrap();store(&mut reopened,&w);assert_eq!(reopened,changed);
    // A known bound-cut degenerate case remains an explicit native
    // refusal; the live layer and source are never partially overwritten.
    let mut bad=w.clone();let n=bad.nodes.iter_mut().find(|n|n.id==t_id).unwrap();
    let Some(Settings::Deform{step})=&mut n.modeling else{panic!()};step.lower=-102.4;step.upper=102.4;
    let before=changed.clone();let mut book=wf::read(&changed).unwrap();*book.workflows.iter_mut().find(|x|x.id==w.id).unwrap()=bad;
    assert!(wf::store(&mut changed,&book).unwrap_err().contains("Degenerate deformation"));assert_eq!(changed,before);
    wf::connect_in_document(&changed,&mut w,&node,i,None).unwrap();store(&mut changed,&w);assert!(mg::override_item(&changed,&owner).is_none());assert_eq!(render::at_time(&changed,at(1,1)).unwrap().pixels,raw);
}
