use aetherflow_headless::{document::{Document,Time,Track,Key},editor,geometry,modeling_nodes as m,primitives,session::{Command,Session},workflows as wf};
fn at(n:i64)->Time{Time::new(n,1).unwrap()}
fn layer<'a>(d:&'a Document,c:&str,l:&str)->&'a aetherflow_headless::document::Layer{d.compositions.iter().find(|x|x.id==c).unwrap().layers.iter().find(|x|x.id==l).unwrap()}
fn item<'a>(d:&'a Document,id:&str)->&'a aetherflow_headless::document::ProjectItem{d.assets.iter().find(|a|a.id==id).unwrap()}
fn fixture()->(Document,String,String,String,String,wf::Workflow,String){
    let(mut d,l)=aetherflow_headless::starter::default_cube().unwrap();
    let c=d.composition().id.clone();let source=layer(&d,&c,&l).source.clone().unwrap();
    let (other,Command::ReplaceDocument{document})=editor::instance(&d,&source).unwrap()else{panic!()};d=document;
    d=aetherflow_headless::scene3d::toggle(&d,std::slice::from_ref(&other),true).unwrap();
    let selected=d.composition_mut().layers.iter_mut().find(|x|x.id==l).unwrap();
    selected.object_transform.as_mut().unwrap().rotation=[12.,24.,36.];
    selected.tracks.push(Track{property:"objectScaleZ".into(),interpolation:"linear".into(),keys:vec![Key{time:at(0),value:serde_json::json!(1.),tangents:None},Key{time:at(2),value:serde_json::json!(1.5),tangents:None}]});
    let mut w=wf::new_workflow("unified-geometry","Mixed normal workflow");
    let mut o=wf::new_node(&w,"object_layer");wf::bind(&d,&mut o,&c).unwrap();wf::bind_object_layer(&d,&mut o,Some(&l)).unwrap();
    assert_eq!(wf::outputs(&o),vec!["Layer","Geometry"]);assert_eq!(wf::inputs(&o).len(),10);
    let object=o.id.clone();w.nodes.push(o);
    let smooth=wf::new_node(&w,"smooth_subdivision");let smooth_id=smooth.id.clone();w.nodes.push(smooth);
    let out=wf::new_node(&w,"geometry_output");let sink=out.id.clone();w.nodes.push(out);
    let image=wf::new_node(&w,"image_output");let image_id=image.id.clone();w.nodes.push(image);
    wf::connect_in_document(&d,&mut w,&smooth_id,0,Some(wf::Link{node:object.clone(),port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&sink,0,Some(wf::Link{node:smooth_id,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&image_id,0,Some(wf::Link{node:object,port:"Layer".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    (d,c,l,other,source,w,sink)
}
#[test]
fn live_native_cube_subdivision_forks_only_target_and_reopens_updates_undo(){
    let(d,c,l,other,source,w,sink)=fixture();
    let mut s=Session::new(d.clone()).unwrap();
    let raw=primitives::source_geometry_at(&d,item(&d,&source),at(0)).unwrap();assert_eq!(raw.1.len(),12);
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let target=layer(&applied,&c,&l);let derived=target.source.clone().unwrap();assert_ne!(derived,source);
    let mut old=layer(&d,&c,&l).clone();old.source=Some(derived.clone());assert_eq!(*target,old,"all existing animation, material, pose and layer properties retained");
    assert_eq!(item(&applied,&source),item(&d,&source));assert_eq!(layer(&applied,&c,&other),layer(&d,&c,&other));
    assert_eq!(applied.compositions.len(),d.compositions.len());assert_eq!(applied.composition().id,c);
    assert_eq!(aetherflow_headless::lighting::surface(&applied,&l),aetherflow_headless::lighting::surface(&d,&l));
    let mesh=primitives::source_geometry_at(&applied,item(&applied,&derived),at(0)).unwrap();assert_eq!(mesh.1.len(),192);
    let cage_before=aetherflow_headless::scene3d::selection_geometry(&d,layer(&d,&c,&l),at(0)).unwrap();
    let cage_after=aetherflow_headless::scene3d::selection_geometry(&applied,target,at(0)).unwrap();
    assert_ne!(cage_before.0,cage_after.0);assert_eq!(cage_before.2,cage_after.2,"actual native world pivot preserved");
    assert!(m::object_geometry_applied(&applied,&w.id,&sink));assert_eq!(wf::read(&applied).unwrap().workflows[0],w);
    let reopened=Document::parse(&applied.serialize().unwrap()).unwrap();assert_eq!(reopened,applied);
    // Evaluate the same frame independently, reopen, and replay the exact
    // saved authoring graph. A live binding always retains the raw base
    // identity, never feeds its own derived output through Smooth again.
    for doc in [&applied,&reopened]{
        let rec=geometry::recipe(item(doc,&derived)).unwrap();
        assert!(matches!(rec,geometry::Geometry::Cube{source:base,steps} if base==&source&&steps.len()==1));
        let a=primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap();
        let b=primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap();
        assert_eq!(a,b);assert_eq!(a,mesh);
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&source),at(0)).unwrap(),raw);
    }
    let mut replayed=reopened.clone();let persisted=wf::read(&replayed).unwrap();
    wf::store(&mut replayed,&persisted).unwrap();assert_eq!(replayed,reopened);
    s.apply(s.revision(),&[Command::ReplaceDocument{document:applied.clone()}]).unwrap();assert_eq!(s.revision(),1);
    s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&applied);
    let mut updated=applied.clone();let mut b=wf::read(&updated).unwrap();
    let node=b.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap();
    node.modeling=Some(m::Settings::SmoothSubdivision{levels:3,smoothing:0.7,crease:0.1});
    wf::store(&mut updated,&b).unwrap();updated.validate().unwrap();
    assert_eq!(layer(&updated,&c,&l),target);assert_eq!(layer(&updated,&c,&other),layer(&d,&c,&other));
    let changed=primitives::source_geometry_at(&updated,item(&updated,&derived),at(0)).unwrap();assert_eq!(changed.1.len(),768);
    let updated_reopened=Document::parse(&updated.serialize().unwrap()).unwrap();assert_eq!(updated_reopened,updated);
    for doc in [&updated,&updated_reopened]{
        let rec=geometry::recipe(item(doc,&derived)).unwrap();
        assert!(matches!(rec,geometry::Geometry::Cube{source:base,steps} if base==&source&&steps.len()==1));
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap(),changed);
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap(),changed);
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&source),at(0)).unwrap(),raw);
        assert_eq!(layer(doc,&c,&other),layer(&d,&c,&other));
    }
    let mut replayed=updated_reopened.clone();let persisted=wf::read(&replayed).unwrap();
    wf::store(&mut replayed,&persisted).unwrap();assert_eq!(replayed,updated_reopened);
    s.apply(s.revision(),&[Command::ReplaceDocument{document:updated.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&applied);
    let mut invalid=b.clone();invalid.workflows[0].nodes.iter_mut().find(|n|n.id==sink).unwrap().inputs[0]=None;
    let mut unaffected=updated.clone();assert!(wf::store(&mut unaffected,&invalid).is_err());assert_eq!(unaffected,updated);
    assert!(m::apply_object_layer_geometry(&updated,&w.id,&sink).is_err());
    let detached=m::detach_object_layer_geometry(&updated,&w.id,&sink).unwrap();
    assert_eq!(layer(&detached,&c,&l),layer(&d,&c,&l));assert_eq!(item(&detached,&source),item(&d,&source));assert!(!m::object_geometry_applied(&detached,&w.id,&sink));
    assert_eq!(Document::parse(&detached.serialize().unwrap()).unwrap(),detached);
}
#[test]
fn native_geometry_output_and_ordinary_layer_branch_are_distinct_no_fake_socket(){
    let(d,c,l,_,source,w,sink)=fixture();
    let (compiled,_)=wf::build(&d,&w,&sink).unwrap();
    assert_eq!(layer(&compiled,&c,&l),layer(&d,&c,&l));
    let modeled=compiled.composition().layers.iter().find(|l| l.source.as_ref().is_some_and(|id|geometry::recipe(item(&compiled,id)).is_some())).unwrap();
    assert_eq!(primitives::source_geometry_at(&compiled,item(&compiled,modeled.source.as_deref().unwrap()),at(0)).unwrap().1.len(),192);
    let image=w.nodes.iter().find(|n|n.kind=="image_output").unwrap();
    let (ordinary,_)=wf::build(&d,&w,&image.id).unwrap();
    assert!(ordinary.composition().layers.iter().any(|l|l.source.as_ref()==Some(&source)));
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let (rebuilt,_)=wf::build(&applied,&w,&sink).unwrap();assert_eq!(layer(&rebuilt,&c,&l),layer(&applied,&c,&l));
    let mut direct=w.clone();let object=direct.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    wf::connect_in_document(&d,&mut direct,&sink,0,Some(wf::Link{node:object,port:"Geometry".into()})).unwrap();
    let (direct_built,_)=wf::build(&d,&direct,&sink).unwrap();assert!(direct_built.composition().layers.iter().any(|l|l.source.as_ref()==Some(&source)));
    assert!(wf::preset(&w).is_err(),"project-bound geometry cannot leak private IDs as preset");
    let (d2,sphere)=primitives::add(&d,"sphere").unwrap();let mut o=wf::new_node(&w,"object_layer");wf::bind(&d2,&mut o,&c).unwrap();wf::bind_object_layer(&d2,&mut o,Some(&sphere)).unwrap();
    assert_eq!(wf::outputs(&o),vec!["Layer","Geometry"]);assert!(o.object_geometry);
    // A real sphere source supports direct Geometry output, but cannot
    // masquerade as a quad-cube subdivision cage.
    let mut bad=wf::new_workflow("sphere","Sphere");o.id="object".into();bad.nodes.push(o);
    let o=wf::new_node(&bad,"geometry_output");let direct_sink=o.id.clone();bad.nodes.push(o);
    wf::connect_in_document(&d2,&mut bad,&direct_sink,0,Some(wf::Link{node:"object".into(),port:"Geometry".into()})).unwrap();
    assert!(wf::build(&d2,&bad,&direct_sink).is_ok());
    let n=wf::new_node(&bad,"smooth_subdivision");let target=n.id.clone();bad.nodes.push(n);
    wf::connect_in_document(&d2,&mut bad,&target,0,Some(wf::Link{node:"object".into(),port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d2,&mut bad,&direct_sink,0,Some(wf::Link{node:target,port:"Geometry".into()})).unwrap();
    assert!(wf::build(&d2,&bad,&direct_sink).is_err());
    let (d2,shape,_)=aetherflow_headless::shape_contents::create_item_layer(&d2,true).unwrap();
    let shape_layer=d2.composition().layers.iter().find(|l|l.source.as_ref()==Some(&shape)).unwrap();
    let mut invalid=wf::new_node(&w,"object_layer");wf::bind(&d2,&mut invalid,&c).unwrap();wf::bind_object_layer(&d2,&mut invalid,Some(&shape_layer.id)).unwrap();assert_eq!(wf::outputs(&invalid),vec!["Layer"]);
    let mut rebinding=w.clone();
    let object=rebinding.nodes.iter_mut().find(|n|n.object_geometry).unwrap();
    wf::bind_object_layer(&d2,object,Some(&shape_layer.id)).unwrap();
    let mut clone=d2.clone();assert!(wf::store(&mut clone,&wf::Book{version:1,workflows:vec![rebinding]}).is_err());assert_eq!(clone,d2,"incompatible type rebind requires disconnect");
    // Legacy (omitted marker) still has its original port set and JSON absence.
    let o=w.nodes.iter().find(|n|n.object_geometry).unwrap();let mut v=serde_json::to_value(o).unwrap();v.as_object_mut().unwrap().remove("object_geometry");
    let legacy:wf::Node=serde_json::from_value(v).unwrap();assert_eq!(wf::outputs(&legacy),vec!["Layer"]);assert!(serde_json::to_value(legacy).unwrap().get("object_geometry").is_none());
    d2.validate().unwrap();
}

#[test]
fn combined_manual_mute_live_subdivision_restores_exact_native_raw_source_and_unmutes(){
    let(d,c,l,other,source,w,sink)=fixture();
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let derived=layer(&applied,&c,&l).source.clone().unwrap();
    let original=primitives::source_geometry_at(&d,item(&d,&source),at(0)).unwrap();
    let subdivided=primitives::source_geometry_at(&applied,item(&applied,&derived),at(0)).unwrap();
    assert_eq!((original.1.len(),subdivided.1.len()),(12,192));
    let mut muted=applied.clone();let mut b=wf::read(&muted).unwrap();
    b.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap().muted=true;
    wf::store(&mut muted,&b).unwrap();muted.validate().unwrap();
    assert_eq!(layer(&muted,&c,&l),layer(&applied,&c,&l));
    assert_eq!(item(&muted,&derived).primitive,item(&d,&source).primitive,"manual bypass returns the exact raw native primitive route");
    assert_eq!(layer(&muted,&c,&other),layer(&d,&c,&other));
    let reopened=Document::parse(&muted.serialize().unwrap()).unwrap();assert_eq!(reopened,muted);
    for doc in [&muted,&reopened]{
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap(),original);
        assert_eq!(primitives::source_geometry_at(doc,item(doc,&derived),at(0)).unwrap(),original);
        assert_eq!(aetherflow_headless::scene3d::selection_geometry(doc,layer(doc,&c,&l),at(0)).unwrap(),
            aetherflow_headless::scene3d::selection_geometry(&d,layer(&d,&c,&l),at(0)).unwrap());
    }
    let mut edited=reopened.clone();let mut graph=wf::read(&edited).unwrap();
    let n=graph.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap();
    n.modeling=Some(m::Settings::SmoothSubdivision{levels:3,smoothing:1.,crease:0.});
    wf::store(&mut edited,&graph).unwrap();
    assert_eq!(primitives::source_geometry_at(&edited,item(&edited,&derived),at(0)).unwrap(),original);
    let mut graph=wf::read(&edited).unwrap();
    graph.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap().muted=false;
    let mut unmuted=edited.clone();wf::store(&mut unmuted,&graph).unwrap();unmuted.validate().unwrap();
    let rec=geometry::recipe(item(&unmuted,&derived)).unwrap();
    assert!(matches!(rec,geometry::Geometry::Cube{source:base,steps}if base==&source&&steps.len()==1));
    assert_eq!(primitives::source_geometry_at(&unmuted,item(&unmuted,&derived),at(0)).unwrap().1.len(),768);
    assert_eq!(item(&unmuted,&source),item(&d,&source));assert_eq!(layer(&unmuted,&c,&other),layer(&d,&c,&other));
    let mut restored=unmuted.clone();wf::store(&mut restored,&wf::read(&unmuted).unwrap()).unwrap();assert_eq!(restored,unmuted);
    for bad_kind in ["object","geometry_output"]{
        let mut bad=graph.clone();bad.workflows[0].nodes.iter_mut().find(|n|n.kind==bad_kind).unwrap().muted=true;
        let mut untouched=unmuted.clone();assert!(wf::store(&mut untouched,&bad).is_err());assert_eq!(untouched,unmuted);
    }
    let mut session=Session::new(edited.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:unmuted.clone()}]).unwrap();
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&edited);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&unmuted);
}

#[test]
#[ignore="exclusive native GPU lease"]
fn combined_manual_mute_live_subdivision_raw_native_pixels_exact(){
    let(mut d,c,l,other,_,w,sink)=fixture();
    // Keep the exact camera/light but reduce only output extent and use one
    // visible object; the comparison shares identical pixel settings.
    d.composition_mut().width=128;d.composition_mut().height=96;
    let target=d.composition_mut().layers.iter_mut().find(|x|x.id==l).unwrap();
    target.object_transform.as_mut().unwrap().scale=[0.3;3];target.tracks.clear();
    d.composition_mut().layers.iter_mut().find(|x|x.id==other).unwrap().visible=false;
    // Starter camera aims at original comp center; keep native coordinates.
    let gpu=|p:&Document|aetherflow_headless::render::at_time_gpu_cancelable(p,at(0),&||false).unwrap().readback_image().unwrap().pixels;
    let raw=gpu(&d);let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let smooth=gpu(&applied);assert_ne!(raw,smooth,"actual smoothed geometry must change native pixels");
    let mut muted=applied.clone();let mut b=wf::read(&muted).unwrap();b.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap().muted=true;
    wf::store(&mut muted,&b).unwrap();assert_eq!(gpu(&muted),raw);
    b.workflows[0].nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap().muted=false;
    wf::store(&mut muted,&b).unwrap();assert_eq!(gpu(&muted),smooth);
    assert_eq!(layer(&muted,&c,&l).source,layer(&applied,&c,&l).source);
}

#[test]
fn combined_normal_workflow_geometry_and_native_instances_use_independent_typed_branches(){
    use aetherflow_headless::{mograph,mograph_workflow as mw,render};
    let(mut d,c,l,other,_,mut w,sink)=fixture();
    d.composition_mut().width=160;d.composition_mut().height=96;
    let mut src=editor::blank().composition().layers[0].clone();src.id=editor::unique_layer_id(&d);src.name="Native QA MoGraph source".into();
    src.visible=false;src.size=[12.,10.];src.position=[30.,25.];src.color_linear=[1.,0.25,0.1,1.];
    let source=src.id.clone();d.composition_mut().layers.push(src);d.composition_mut().layer_order.push(source.clone());
    let owner=mograph::create(&mut d,mograph::Source::Layer(source)).unwrap();
    let ctrl=d.composition_mut().layers.iter_mut().find(|x|x.id==owner).unwrap();ctrl.modifiers[1].values.insert("x".into(),25.);
    w.width=160;w.height=96;w.fps=d.composition().fps.seconds() as u32;w.frames=(d.composition().duration.seconds()*w.fps as f64).round() as u32;
    let geometry_input=w.nodes.iter().find(|n|n.object_geometry).unwrap();
    assert_eq!(wf::outputs(geometry_input),vec!["Layer","Geometry"]);assert!(!geometry_input.object_instances);
    let mut instances=wf::new_node(&w,"object_layer");wf::bind(&d,&mut instances,&c).unwrap();wf::bind_object_layer(&d,&mut instances,Some(&owner)).unwrap();
    assert_eq!(wf::outputs(&instances),vec!["Layer","Instances"]);assert!(!instances.object_geometry);
    let input=instances.id.clone();w.nodes.push(instances);
    let out=wf::new_node(&w,mw::OUTPUT);let mograph=out.id.clone();w.nodes.push(out);
    wf::connect_in_document(&d,&mut w,&mograph,0,Some(wf::Link{node:input,port:"Instances".into()})).unwrap();
    let image=w.nodes.iter().find(|n|n.kind=="image_output").unwrap().id.clone();
    wf::connect_in_document(&d,&mut w,&image,0,Some(wf::Link{node:mograph,port:"Layer".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let derived=layer(&applied,&c,&l).source.clone().unwrap();
    assert_eq!(primitives::source_geometry_at(&applied,item(&applied,&derived),at(0)).unwrap().1.len(),192);
    let (preview,_)=wf::build_preview(&applied,&w,&image).unwrap();
    let mut isolated=applied.clone();for x in &mut isolated.composition_mut().layers{if x.id==l||x.id==other{x.visible=false;}}
    let expected=render::at_time(&isolated,at(0)).unwrap();let actual=render::at_time(&preview,at(0)).unwrap();
    assert!(expected.pixels.iter().any(|p|p[3]>0.));assert_eq!(expected.pixels,actual.pixels);
    assert!(wf::build(&applied,&w,&image).is_err(),"preview-only native MoGraph publication guard retained");
    assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
    assert_eq!(layer(&applied,&c,&owner),layer(&d,&c,&owner));
}
#[test]
fn live_cube_edge_bevel_native_shape_preserves_existing_layer_and_exact_raw_mute(){
    let(mut d,c,l,other,base,mut w,sink)=fixture();
    d.composition_mut().width=160;d.composition_mut().height=120;
    d.composition_mut().layers.iter_mut().find(|n|n.id==other).unwrap().visible=false;
    let n=w.nodes.iter_mut().find(|n|n.kind=="smooth_subdivision").unwrap();
    let id=n.id.clone();n.kind="edge_bevel".into();n.name="Edge Bevel".into();n.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:id.clone(),width:8.,segments:1,profile:None,bypass:false}});
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let raw=aetherflow_headless::render::at_time(&d,at(0)).unwrap().pixels;
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let derived=layer(&applied,&c,&l).source.clone().unwrap();assert_ne!(base,derived);
    let mesh=primitives::source_geometry_at(&applied,item(&applied,&derived),at(0)).unwrap();
    assert!(mesh.1.len()>12);eprintln!("native live bevel triangles={} vertices={}",mesh.1.len(),mesh.0.len());
    assert!(matches!(geometry::recipe(item(&applied,&derived)),Some(geometry::Geometry::StoneModifiers(s))if s.source_id()==base));
    assert_eq!(layer(&applied,&c,&other),layer(&d,&c,&other));
    assert_ne!(aetherflow_headless::render::at_time(&applied,at(0)).unwrap().pixels,raw);
    let mut changed=Document::parse(&applied.serialize().unwrap()).unwrap();
    w.nodes.iter_mut().find(|n|n.id==id).unwrap().muted=true;
    wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert_eq!(aetherflow_headless::render::at_time(&changed,at(0)).unwrap().pixels,raw);
    w.nodes.iter_mut().find(|n|n.id==id).unwrap().muted=false;
    wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert_eq!(primitives::source_geometry_at(&changed,item(&changed,&derived),at(0)).unwrap(),mesh);
    assert_eq!(item(&changed,&base),item(&d,&base));
    let mut expected=applied.clone();editor::feature(&mut expected,wf::MANUAL_MUTE_FEATURE);assert_eq!(changed,expected);
    let mut session=Session::new(d.clone()).unwrap();
    session.apply(0,&[Command::ReplaceDocument{document:applied.clone()}]).unwrap();
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&applied);
    // Width is live against the same immutable base. No progressive bevel.
    let Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{width,..}})=&mut w.nodes.iter_mut().find(|n|n.id==id).unwrap().modeling else{panic!()};
    *width=16.;
    let book=wf::Book{version:1,workflows:vec![w.clone()]};
    wf::store(&mut changed,&book).unwrap();
    let changed_mesh=primitives::source_geometry_at(&changed,item(&changed,&derived),at(0)).unwrap();
    assert_ne!(mesh,changed_mesh);
    let mut reopened=Document::parse(&changed.serialize().unwrap()).unwrap();wf::store(&mut reopened,&book).unwrap();assert_eq!(reopened,changed);
    assert_eq!(primitives::source_geometry_at(&reopened,item(&reopened,&derived),at(0)).unwrap(),changed_mesh);
    // Apply an initially muted bevel to an otherwise raw cube: must still
    // enroll the new live recipe feature for old readers to refuse safely.
    w.nodes.iter_mut().find(|n|n.id==id).unwrap().muted=true;
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let muted=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    assert!(muted.required_features.iter().any(|v|v==m::LIVE_CUBE_BEVEL_FEATURE));
    assert_eq!(aetherflow_headless::render::at_time(&muted,at(0)).unwrap().pixels,raw);
}
#[test]
fn detach_rewire_same_output_different_valid_chain_and_source_then_apply(){
    let(d,c,l,other,base,mut w,sink)=fixture();
    let original=layer(&d,&c,&l).clone();let other_original=layer(&d,&c,&other).clone();
    let mut session=Session::new(d.clone()).unwrap();
    let apply=m::apply_object_layer_geometry(session.document(),&w.id,&sink).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:apply.clone()}]).unwrap();
    let old=layer(&apply,&c,&l).source.clone().unwrap();
    let old_item=item(&apply,&old).clone();
    let detached=m::detach_object_layer_geometry(session.document(),&w.id,&sink).unwrap();
    assert_eq!(layer(&detached,&c,&l),&original);
    session.apply(session.revision(),&[Command::ReplaceDocument{document:detached.clone()}]).unwrap();
    // New branch, same output and same source.
    let object=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let mut new=wf::new_node(&w,"smooth_subdivision");
    new.modeling=Some(m::Settings::SmoothSubdivision{levels:3,smoothing:0.8,crease:0.2});
    let new_id=new.id.clone();w.nodes.push(new);
    wf::connect_in_document(&detached,&mut w,&new_id,0,Some(wf::Link{node:object.clone(),port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&detached,&mut w,&sink,0,Some(wf::Link{node:new_id.clone(),port:"Geometry".into()})).unwrap();
    let mut rewired=detached.clone();
    let mut book=wf::Book{version:1,workflows:vec![w.clone()]};
    wf::store(&mut rewired,&book).unwrap();
    assert!(m::object_geometry_readiness(&rewired,&w,&sink).is_ok());
    session.apply(session.revision(),&[Command::ReplaceDocument{document:rewired.clone()}]).unwrap();
    let revision=session.revision();
    let second=m::apply_object_layer_geometry(session.document(),&w.id,&sink).unwrap();
    session.apply(revision,&[Command::ReplaceDocument{document:second.clone()}]).unwrap();
    assert_eq!(session.revision(),revision+1);
    let fresh=layer(&second,&c,&l).source.clone().unwrap();assert_ne!(fresh,old);
    assert_eq!(item(&second,&old),&old_item);
    assert_eq!(primitives::source_geometry_at(&second,item(&second,&fresh),at(0)).unwrap().1.len(),768);
    assert_eq!(layer(&second,&c,&other),&other_original);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&rewired);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&second);
    // Same output, different source layer and independent bevel branch.
    let mut detached=m::detach_object_layer_geometry(&second,&w.id,&sink).unwrap();
    let mut other_node=wf::new_node(&w,"object_layer");wf::bind(&detached,&mut other_node,&c).unwrap();wf::bind_object_layer(&detached,&mut other_node,Some(&other)).unwrap();
    let other_id=other_node.id.clone();w.nodes.push(other_node);
    let bevel=wf::new_node(&w,"edge_bevel");let bevel_id=bevel.id.clone();w.nodes.push(bevel);
    wf::connect_in_document(&detached,&mut w,&bevel_id,0,Some(wf::Link{node:other_id.clone(),port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&detached,&mut w,&sink,0,Some(wf::Link{node:bevel_id.clone(),port:"Geometry".into()})).unwrap();
    book.workflows[0]=w.clone();wf::store(&mut detached,&book).unwrap();
    assert!(m::object_geometry_readiness(&detached,&w,&sink).is_ok());
    let bevel=m::apply_object_layer_geometry(&detached,&w.id,&sink).unwrap();
    let other_derived=layer(&bevel,&c,&other).source.clone().unwrap();
    assert_ne!(other_derived,base);
    assert_eq!(layer(&bevel,&c,&l),&original);assert_eq!(item(&bevel,&old),&old_item);
    assert!(matches!(geometry::recipe(item(&bevel,&other_derived)),Some(geometry::Geometry::StoneModifiers(s))if s.source_id()==base));
    assert_eq!(Document::parse(&bevel.serialize().unwrap()).unwrap(),bevel);
    // R67 supports downstream local Edge Bevel on this alternate native
    // certified Chip branch; an explicitly invalid width must still refuse.
    let d=m::detach_object_layer_geometry(&bevel,&w.id,&sink).unwrap();
    let mut n=wf::new_node(&w,"fracture_chip");let twist=n.id.clone();n.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::FractureChip{id:twist.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});w.nodes.push(n);
    wf::connect_in_document(&d,&mut w,&twist,0,Some(wf::Link{node:other_id,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&sink,0,Some(wf::Link{node:twist.clone(),port:"Geometry".into()})).unwrap();
    assert!(m::object_geometry_readiness(&d,&w,&sink).is_ok());
    let mut chipped=d.clone();book.workflows[0]=w.clone();wf::store(&mut chipped,&book).unwrap();
    let applied=m::apply_object_layer_geometry(&chipped,&w.id,&sink).unwrap();
    let chip_asset=layer(&applied,&c,&other).source.as_deref().unwrap();
    assert!(matches!(geometry::recipe(item(&applied,chip_asset)),Some(geometry::Geometry::MeshModifiers(_))));
    assert_eq!(layer(&applied,&c,&l),&original);
    let d=m::detach_object_layer_geometry(&applied,&w.id,&sink).unwrap();
    wf::connect_in_document(&d,&mut w,&bevel_id,0,Some(wf::Link{node:twist,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&sink,0,Some(wf::Link{node:bevel_id,port:"Geometry".into()})).unwrap();
    let bn=w.nodes.iter_mut().find(|n|n.kind=="edge_bevel").unwrap();let bid=bn.id.clone();bn.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:1.5,segments:4,profile:None,bypass:false}});
    assert!(m::object_geometry_readiness(&d,&w,&sink).is_ok());
    let mut bad=w.clone();bad.nodes.iter_mut().find(|n|n.id==bid).unwrap().modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:100.,segments:4,profile:None,bypass:false}});
    assert!(m::object_geometry_readiness(&d,&bad,&sink).is_err());
}
#[test]
fn contextual_native_extrude_and_smooth_apply_without_duplicate_geometry_wire(){
    let(d,c,l,other,base,mut w,sink)=fixture();
    let object=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let smooth=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
    let extrude=wf::new_node(&w,"extrude_face");let extrude_id=extrude.id.clone();w.nodes.push(extrude);
    wf::connect_in_document(&d,&mut w,&extrude_id,0,Some(wf::Link{node:object.clone(),port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&smooth,0,Some(wf::Link{node:extrude_id.clone(),port:"Geometry".into()})).unwrap();
    let mut d=d;
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert!(m::object_geometry_readiness(&d,&w,&sink).is_ok());
    let raw=layer(&d,&c,&l).clone();
    let native=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let derived=layer(&native,&c,&l).source.as_deref().unwrap();
    let mesh=primitives::source_geometry_at(&native,item(&native,derived),at(0)).unwrap();
    assert_eq!(mesh.1.len(),320);
    assert!(matches!(geometry::recipe(item(&native,derived)),Some(geometry::Geometry::Cube{source,steps})if source==&base&&matches!(&steps[0].op,aetherflow_headless::quad_model::Operation::Extrude{faces,..}if faces==&vec![aetherflow_headless::quad_model::Face::Top])));
    assert_eq!(layer(&native,&c,&other),layer(&d,&c,&other));
    // Generated native 3D Output comp and live Apply use exact same recipe.
    let (built,_)=wf::build(&d,&w,&sink).unwrap();
    let modeled=built.composition().layers.iter().find(|l|l.source.as_ref().is_some_and(|id|geometry::recipe(item(&built,id)).is_some())).unwrap();
    assert_eq!(primitives::source_geometry_at(&built,item(&built,modeled.source.as_deref().unwrap()),at(0)).unwrap(),mesh);
    let mut detached=m::detach_object_layer_geometry(&native,&w.id,&sink).unwrap();assert_eq!(layer(&detached,&c,&l),&raw);
    // Embedded Face Selection is editable with exactly one Geometry port.
    let n=w.nodes.iter_mut().find(|n|n.id==extrude_id).unwrap();
    n.inputs.truncate(1); // archived embedded face operation
    assert_eq!(wf::inputs(n),vec!["Geometry"]);
    n.modeling=Some(m::Settings::ExtrudeFace{amount:48.,faces:Some(vec![aetherflow_headless::quad_model::Face::Front])});
    let book=wf::Book{version:1,workflows:vec![w.clone()]};
    wf::store(&mut detached,&book).unwrap();
    let front=m::apply_object_layer_geometry(&detached,&w.id,&sink).unwrap();
    let derived=layer(&front,&c,&l).source.as_deref().unwrap();
    let front_mesh=primitives::source_geometry_at(&front,item(&front,derived),at(0)).unwrap();
    assert_ne!(front_mesh,mesh);
    assert_eq!(Document::parse(&front.serialize().unwrap()).unwrap(),front);
    // Old persisted two-port node + explicit Face Selection remain exact.
    let n=w.nodes.iter_mut().find(|n|n.id==extrude_id).unwrap();
    n.modeling=Some(m::Settings::ExtrudeFace{amount:48.,faces:None});n.inputs.resize(2,None);
    assert_eq!(wf::inputs(n),vec!["Geometry","Face Selection"]);
    assert!(serde_json::to_value(n).unwrap()["modeling"].get("faces").is_none());
    let mut selection=wf::new_node(&w,"face_selection");
    selection.modeling=Some(m::Settings::FaceSelection{faces:vec![aetherflow_headless::quad_model::Face::Front]});
    let select=selection.id.clone();w.nodes.push(selection);
    wf::connect_in_document(&detached,&mut w,&select,0,Some(wf::Link{node:object,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&detached,&mut w,&extrude_id,1,Some(wf::Link{node:select.clone(),port:"Face Selection".into()})).unwrap();
    assert_eq!(m::convert_face_selection_to_embedded(&w,&extrude_id).unwrap(),vec![aetherflow_headless::quad_model::Face::Front]);
    let mut explicit=detached.clone();wf::store(&mut explicit,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let explicit=m::apply_object_layer_geometry(&explicit,&w.id,&sink).unwrap();
    assert_eq!(primitives::source_geometry_at(&explicit,item(&explicit,layer(&explicit,&c,&l).source.as_deref().unwrap()),at(0)).unwrap(),front_mesh);
    // Different physical layer ancestor forbidden; no silently selected faces.
    let mut other_node=wf::new_node(&w,"object_layer");wf::bind(&detached,&mut other_node,&c).unwrap();wf::bind_object_layer(&detached,&mut other_node,Some(&other)).unwrap();let other_id=other_node.id.clone();w.nodes.push(other_node);
    wf::connect_in_document(&detached,&mut w,&select,0,Some(wf::Link{node:other_id,port:"Geometry".into()})).unwrap();
    assert!(m::object_geometry_readiness(&detached,&w,&sink).unwrap_err().contains("ancestor"));
    // Geometry itself never defaults.
    wf::connect_in_document(&detached,&mut w,&extrude_id,0,None).unwrap();
    assert!(m::object_geometry_readiness(&detached,&w,&sink).is_err());
}
#[test]
fn ordered_native_extrude_bevel_smooth_live_object_keeps_raw_base_sibling_and_reopens(){
    let(mut d,c,l,other,base,mut w,sink)=fixture();
    let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let smooth=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
    let extrude=wf::new_node(&w,"extrude_face");let ext=extrude.id.clone();w.nodes.push(extrude);
    let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:4.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
    for (to,from) in [(&ext,&src),(&bid,&ext),(&smooth,&bid)]{
        wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();
    }
    let book=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(&mut d,&book).unwrap();
    assert!(m::object_geometry_readiness(&d,&w,&sink).is_ok());
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    let asset=layer(&applied,&c,&l).source.as_deref().unwrap();
    let rec=geometry::recipe(item(&applied,asset)).unwrap();
    assert!(matches!(rec,geometry::Geometry::Cube{source,steps} if source==&base&&steps.len()==3));
    // Source and sibling remain actual original raw cage, not derived feedback.
    assert_eq!(item(&applied,&base),item(&d,&base));assert_eq!(layer(&applied,&c,&other),layer(&d,&c,&other));
    let mesh=primitives::source_geometry_at(&applied,item(&applied,asset),at(0)).unwrap();assert_eq!(mesh.1.len(),5120);
    let (derived,_)=wf::build(&d,&w,&sink).unwrap();
    let modeled=derived.composition().layers.iter().find(|l|l.source.as_ref().is_some_and(|id|geometry::recipe(item(&derived,id)).is_some())).unwrap();
    assert_eq!(primitives::source_geometry_at(&derived,item(&derived,modeled.source.as_deref().unwrap()),at(0)).unwrap(),mesh);
    let mut reopened=Document::parse(&applied.serialize().unwrap()).unwrap();wf::store(&mut reopened,&book).unwrap();assert_eq!(reopened,applied);
    let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:applied.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&applied);
    w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=true;
    wf::store(&mut reopened,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert_eq!(primitives::source_geometry_at(&reopened,item(&reopened,asset),at(0)).unwrap().1.len(),320);
    w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=false;
    wf::store(&mut reopened,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(primitives::source_geometry_at(&reopened,item(&reopened,asset),at(0)).unwrap(),mesh);
    let mut bad=w.clone();let e=bad.nodes.iter_mut().find(|n|n.id==bid).unwrap();e.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:100.,segments:1,profile:None,bypass:false}});
    let before=reopened.clone();assert!(wf::store(&mut reopened,&wf::Book{version:1,workflows:vec![bad]}).is_err());assert_eq!(reopened,before);
}
#[test]
fn terminal_cube_twist_bend_in_existing_layer_preserves_original_and_exact_bypass(){
    let(mut d,c,l,other,base,mut w,sink)=fixture();
    let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let smooth=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
    let n=wf::new_node(&w,"twist_geometry");let twist=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"bend_geometry");let bend=n.id.clone();w.nodes.push(n);
    // Native cube → Twist → Bend, both real geometry not transforms.
    for (to,from) in [(&twist,&src),(&bend,&twist),(&sink,&bend)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    let mut book=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(&mut d,&book).unwrap();
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let id=layer(&applied,&c,&l).source.clone().unwrap();
    let rec=geometry::recipe(item(&applied,&id)).unwrap();
    assert!(matches!(rec,geometry::Geometry::Deform(s)if s.steps.len()==2&&matches!(&s.source,aetherflow_headless::deformation::Source::Native{source}if source==&base)));
    let mesh=primitives::source_geometry_at(&applied,item(&applied,&id),at(0)).unwrap();
    assert_ne!(mesh,primitives::source_geometry_at(&d,item(&d,&base),at(0)).unwrap());
    assert_eq!(layer(&applied,&c,&other),layer(&d,&c,&other));assert_eq!(item(&applied,&base),item(&d,&base));
    let mut changed=Document::parse(&applied.serialize().unwrap()).unwrap();
    for nid in [&twist,&bend]{w.nodes.iter_mut().find(|n|&n.id==nid).unwrap().muted=true;}
    book.workflows[0]=w.clone();wf::store(&mut changed,&book).unwrap();
    assert_eq!(item(&changed,&id).primitive,item(&d,&base).primitive);
    for nid in [&twist,&bend]{w.nodes.iter_mut().find(|n|&n.id==nid).unwrap().muted=false;}
    book.workflows[0]=w.clone();wf::store(&mut changed,&book).unwrap();
    assert_eq!(primitives::source_geometry_at(&changed,item(&changed,&id),at(0)).unwrap(),mesh);
    // Smooth after deformation is invalid, not a fake topology claim.
    wf::connect_in_document(&changed,&mut w,&smooth,0,Some(wf::Link{node:bend,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&changed,&mut w,&sink,0,Some(wf::Link{node:smooth,port:"Geometry".into()})).unwrap();
    book.workflows[0]=w;let before=changed.clone();assert!(wf::store(&mut changed,&book).is_err());assert_eq!(changed,before);
}
#[test]
fn actual_terminal_segmented_extrude_graph_is_live_and_preserves_old_region(){
    use aetherflow_headless::quad_model::{Operation,Step,Face};
    let old=[Step{id:"extrude".into(),op:Operation::Extrude{faces:vec![Face::Top],amount:40.}}];
    let prior=aetherflow_headless::quad_model::evaluate(120.,&old).unwrap();
    let mut ops=old.to_vec();ops.push(Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments:4,profile:None}});
    let rounded=aetherflow_headless::quad_model::evaluate(120.,&ops).unwrap();
    assert!(rounded.mesh.1.len()>prior.mesh.1.len());
    assert!(rounded.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|x.0=="extrude")));
    assert!(rounded.lineage.iter().any(|x|x.root==Face::Top&&x.generated.is_none()));
    assert!(rounded.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|x.0=="bevel")));
    let (mut d,_c,_l,_other,_base,mut w,sink)=fixture();
    let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
    let ext=wf::new_node(&w,"extrude_face");let eid=ext.id.clone();w.nodes.push(ext);
    let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();
    bevel.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:4.,segments:4,profile:None,bypass:false}});w.nodes.push(bevel);
    for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    m::object_geometry_readiness(&d,&w,&sink).unwrap();
    let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
    assert!(applied.required_features.iter().any(|x|x==aetherflow_headless::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE));
    assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
    println!("CPU four-section convex extrude: {} triangles, source face+extruded side+bevel lineage retained",rounded.mesh.1.len());
}
#[test]
fn ordered_segmentation_bounded_inset_width_and_resolution(){
 use aetherflow_headless::quad_model::{Operation,Step,Face};
 let prefix=Step{id:"inset".into(),op:Operation::Inset{faces:vec![Face::Top],amount:0.25}};
 for segments in 2..=5{
   let g=aetherflow_headless::quad_model::evaluate(120.,&[prefix.clone(),Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments,profile:None}}]).unwrap();
   assert!(g.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|x.0=="inset")));
   println!("Inset {segments} sections: {} triangles",g.mesh.1.len());
 }
 assert!(aetherflow_headless::quad_model::evaluate(120.,&[prefix.clone(),Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:100.,segments:4,profile:None}}]).is_err());
 assert!(aetherflow_headless::quad_model::evaluate(120.,&[prefix.clone(),Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments:6,profile:None}}]).is_err());
 assert!(aetherflow_headless::quad_model::evaluate(120.,&[prefix,Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments:4,profile:None}},Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:1.,crease:0.}}]).is_ok());
}
#[test]
fn ordered_segmentation_unequal_caps_and_recovered_shape_explicit_guards(){
 use aetherflow_headless::quad_model::{Operation,Step,Face,CapTransform};
 let bevel=Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments:4,profile:None}};
 let ext=|id:&str,face,amount|Step{id:id.into(),op:Operation::Extrude{faces:vec![face],amount}};
 // Opposite unequal extrusions create a longer orthogonal box with two
 // distinct authored coplanar seam loops; both remain genuine face charts.
 let g=aetherflow_headless::quad_model::evaluate(120.,&[ext("top",Face::Top,24.),ext("bottom",Face::Bottom,42.),bevel.clone()]).unwrap();
 for id in ["top","bottom","bevel"]{assert!(g.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|x.0==id)));}
 println!("Unequal opposite caps: {} triangles, both identities retained",g.mesh.1.len());
 let adjacent=aetherflow_headless::quad_model::evaluate(120.,&[ext("top",Face::Top,96.73854064941406),ext("left",Face::Left,113.74275207519531),bevel.clone()]).unwrap();
 assert!(!adjacent.mesh.1.is_empty());println!("Adjacent unequal identity shoulder local sections: {} triangles",adjacent.mesh.1.len());
 // Read-only recovered user parameter values; no project change.
 let recovered=Step{id:"caps".into(),op:Operation::ExtrudeCaps{caps:vec![
 CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},
 CapTransform{face:Face::Left,distance:113.74275207519531,scale:1.,roll:0.},
 ]}};
 let mesh=aetherflow_headless::quad_model::evaluate(120.,&[recovered,bevel]).unwrap();
 assert!(mesh.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|x.0=="caps")));println!("Recovered adjacent transformed caps now use certified local bevel: {} triangles",mesh.mesh.1.len());
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_ordered_segmented_bevel_same_layer_and_restore(){
 use aetherflow_headless as af;
 let(mut d,layer)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();let mut w=wf::new_workflow("ordered-segmented-gpu","Ordered bevel proof");
 let mut src=wf::new_node(&w,"object_layer");wf::bind(&d,&mut src,&cid).unwrap();wf::bind_object_layer(&d,&mut src,Some(&layer)).unwrap();let sid=src.id.clone();w.nodes.push(src);
 let ext=wf::new_node(&w,"extrude_face");let eid=ext.id.clone();w.nodes.push(ext);
 let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();let step=|segments|m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:16.,segments,profile:None,bypass:false}};bevel.modeling=Some(step(4));w.nodes.push(bevel);
 let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
 for (to,from) in [(&eid,&sid),(&bid,&eid),(&oid,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let mut d=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();
 d.composition_mut().width=320;d.composition_mut().height=240;
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();l.object_transform.as_mut().unwrap().scale=[0.65;3];l.object_transform.as_mut().unwrap().rotation=[12.,15.,5.];let stable=l.source.clone().unwrap();
 let render=|d:&Document|af::render::at_time_gpu_cancelable(d,at(0),&||false).unwrap().readback_image().unwrap();let rounded=render(&d);assert!(rounded.pixels.iter().any(|p|p[3]>0.5));
 let update=|w:&mut wf::Workflow,segments|w.nodes.iter_mut().find(|n|n.id==bid).unwrap().modeling=Some(step(segments));
 update(&mut w,1);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let legacy=render(&d);assert_ne!(rounded.pixels,legacy.pixels);
 update(&mut w,4);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(render(&d).pixels,rounded.pixels);assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.as_deref(),Some(stable.as_str()));
 if let Some(dir)=std::env::var_os("AF_STACKED_BEVEL_PROOF"){
  let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
  for(name,image)in[("one-segment",&legacy),("four-segment",&rounded)]{std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(image,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}
 }
}
#[test]
fn actual_ordered_segmented_then_smooth_native_live_chain_and_lineage(){
 use aetherflow_headless::quad_model::{Operation,Step,Face};
 let ops=vec![Step{id:"extrude".into(),op:Operation::Extrude{faces:vec![Face::Top],amount:40.}},
 Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:4.,segments:4,profile:None}},
 Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}}];
 let rounded=aetherflow_headless::quad_model::evaluate(120.,&ops[..2]).unwrap();let smooth=aetherflow_headless::quad_model::evaluate(120.,&ops).unwrap();
 assert_ne!(rounded.mesh,smooth.mesh);assert!(smooth.mesh.1.len()>rounded.mesh.1.len());
 for step in ["extrude","bevel"]{assert!(smooth.lineage.iter().any(|r|r.generated.as_ref().is_some_and(|x|x.0==step)));}
 assert!(smooth.lineage.iter().any(|r|r.root==Face::Top&&r.generated.is_none()));
 assert!(smooth.uvs.iter().flatten().flatten().flatten().all(|x|x.is_finite()));
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();let s=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
 let e=wf::new_node(&w,"extrude_face");let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");let bid=b.id.clone();b.modeling=Some(m::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:4.,segments:4,profile:None,bypass:false}});w.nodes.push(b);
 for(to,from)in[(&eid,&src),(&bid,&eid),(&s,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let a=layer(&applied,&c,&l).source.clone().unwrap();
 let before=primitives::source_geometry_at(&applied,item(&applied,&a),at(0)).unwrap();
 let mut muted=applied.clone();w.nodes.iter_mut().find(|n|n.id==s).unwrap().muted=true;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let terminal=primitives::source_geometry_at(&muted,item(&muted,&a),at(0)).unwrap();assert_ne!(terminal,before);
 w.nodes.iter_mut().find(|n|n.id==s).unwrap().muted=false;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(primitives::source_geometry_at(&muted,item(&muted,&a),at(0)).unwrap(),before);
 assert_eq!(Document::parse(&muted.serialize().unwrap()).unwrap(),muted);
 println!("Native segmented→Smooth: {} terminal triangles → {} native refined triangles, lineage and same output retained",rounded.mesh.1.len(),smooth.mesh.1.len());
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_ordered_segmented_smooth_mute_restore(){
 use aetherflow_headless as af;
 let(mut d,layer)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();let mut w=wf::new_workflow("ordered-segmented-smooth-gpu","Ordered Smooth proof");
 let mut src=wf::new_node(&w,"object_layer");wf::bind(&d,&mut src,&cid).unwrap();wf::bind_object_layer(&d,&mut src,Some(&layer)).unwrap();let sid=src.id.clone();w.nodes.push(src);
 let ext=wf::new_node(&w,"extrude_face");let eid=ext.id.clone();w.nodes.push(ext);
 let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:16.,segments:4,profile:None,bypass:false}});w.nodes.push(bevel);
 let smooth=wf::new_node(&w,"smooth_subdivision");let sm=smooth.id.clone();w.nodes.push(smooth);
 let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
 for (to,from) in [(&eid,&sid),(&bid,&eid),(&sm,&bid),(&oid,&sm)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let mut d=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();
 d.composition_mut().width=320;d.composition_mut().height=240;
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();l.object_transform.as_mut().unwrap().scale=[0.65;3];l.object_transform.as_mut().unwrap().rotation=[12.,15.,5.];let stable=l.source.clone().unwrap();
 let render=|d:&Document|af::render::at_time_gpu_cancelable(d,at(0),&||false).unwrap().readback_image().unwrap();let refined=render(&d);assert!(refined.pixels.iter().any(|p|p[3]>0.5));
 w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=true;wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let terminal=render(&d);assert_ne!(refined.pixels,terminal.pixels);
 w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=false;wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(render(&d).pixels,refined.pixels);assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.as_deref(),Some(stable.as_str()));
}
#[test]
fn recovered_single_taper_actual_live_segmented_bevel_and_uv_charts(){
 use aetherflow_headless as af;use af::quad_model::{Operation,Step,Face,CapTransform};
 let cap=CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.};
 let extrude=Step{id:"cap".into(),op:Operation::ExtrudeCaps{caps:vec![cap.clone()]}};
 let bevel=Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:1.5,segments:2,profile:None}};
 let raw=af::quad_model::evaluate(204.8,&[extrude.clone()]).unwrap();
 let rounded=af::quad_model::evaluate(204.8,&[extrude.clone(),bevel.clone()]).unwrap();
 assert_ne!(raw.mesh,rounded.mesh);assert!(rounded.mesh.1.len()>raw.mesh.1.len());
 assert!(rounded.lineage.iter().any(|l|l.root==Face::Top&&l.generated.is_none()));
 assert!(rounded.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|q|q.0=="cap")));
 assert!(rounded.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|q|q.0=="bevel")));
 // Each original region's surviving triangle UV coordinates must match
 // at least one of the original face-varying affine triangle charts exactly.
 let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);
 let dot=|a:[f64;3],b:[f64;3]|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
 for (i,f) in rounded.mesh.1.iter().enumerate(){
  let line=&rounded.lineage[i];if line.generated.as_ref().is_some_and(|x|x.0=="bevel"){continue;}
  let uv=rounded.uvs[i].unwrap();
  for (j,index) in f.iter().enumerate(){
   let p=rounded.mesh.0[*index].map(f64::from);
   assert!(raw.mesh.1.iter().enumerate().any(|(k,t)|{
    if raw.lineage[k]!=*line{return false;}
    let[a,b,c]=t.map(|q|raw.mesh.0[q].map(f64::from));let u=sub(b,a);let v=sub(c,a);let q=sub(p,a);
    let (uu,vv,uvv,uq,vq)=(dot(u,u),dot(v,v),dot(u,v),dot(u,q),dot(v,q));let det=uu*vv-uvv*uvv;
    let x=(uq*vv-vq*uvv)/det;let y=(vq*uu-uq*uvv)/det;
    let err=std::array::from_fn::<_,3,_>(|i|p[i]-(a[i]+u[i]*x+v[i]*y));
    if x < -1e-5||y < -1e-5||x+y>1.00001||dot(err,err)>1e-6{return false;}
    let orig=raw.uvs[k].unwrap();(0..2).all(|l|(uv[j][l]-(orig[0][l]+(orig[1][l]-orig[0][l])*x+(orig[2][l]-orig[0][l])*y)).abs()<1e-5)
   }),"original UV chart missing for {line:?} {p:?}");
  }
 }
 // Exact recovered parameter pair on an actual existing Object Layer graph.
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top]),caps:vec![cap]});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:2,profile:None,bypass:false}});let bid=b.id.clone();w.nodes.push(b);
 for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=layer(&applied,&c,&l).source.clone().unwrap();
 assert!(applied.required_features.iter().any(|f|f==af::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE));
 let before=primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap();let mut muted=applied.clone();w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=true;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_ne!(primitives::source_geometry_at(&muted,item(&muted,&asset),at(0)).unwrap(),before);
 w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=false;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(primitives::source_geometry_at(&muted,item(&muted,&asset),at(0)).unwrap(),before);assert_eq!(Document::parse(&muted.serialize().unwrap()).unwrap(),muted);
 let mut missing=applied.clone();missing.required_features.retain(|f|f!=af::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE);assert!(missing.validate().is_err());
 println!("Recovered tapered cap native two-segment bevel: {} triangles, exact source UV charts and owner",rounded.mesh.1.len());
}
#[test]
fn recovered_taper_one_segment_physical_chord_and_owner(){
 use aetherflow_headless as af;use af::quad_model::{Operation,Step,Face,CapTransform};
 let cap=CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.};
 let extrude=Step{id:"cap".into(),op:Operation::ExtrudeCaps{caps:vec![cap.clone()]}};
 let chamfer=Step{id:"bevel".into(),op:Operation::Bevel{width:1.5}};
 let segmented=Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:1.5,segments:2,profile:None}};
 let raw=af::quad_model::evaluate(204.8,&[extrude.clone()]).unwrap();
 let one=af::quad_model::evaluate(204.8,&[extrude.clone(),chamfer.clone()]).unwrap();
 let two=af::quad_model::evaluate(204.8,&[extrude.clone(),segmented]).unwrap();
 assert_ne!(raw.mesh,one.mesh);assert_ne!(one.mesh,two.mesh);assert!(one.mesh.1.len()<two.mesh.1.len());
 assert!(one.lineage.iter().any(|l|l.root==Face::Top&&l.generated.is_none()));
 assert!(one.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|q|q.0=="cap")));
 assert!(one.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|q|q.0=="bevel")));
 let sm=Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}};
 assert!(af::quad_model::evaluate(204.8,&[extrude,chamfer,sm]).is_ok());
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top]),caps:vec![cap]});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:1,profile:None,bypass:false}});let bid=b.id.clone();w.nodes.push(b);
 for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=layer(&applied,&c,&l).source.clone().unwrap();
 assert!(applied.required_features.iter().any(|f|f==af::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE));
 let old=primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap();
 let mut changed=applied.clone();let n=w.nodes.iter_mut().find(|n|n.id==bid).unwrap();let Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{segments,..}})=&mut n.modeling else{panic!()};*segments=2;wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();
 assert_eq!(layer(&changed,&c,&l).source.as_deref(),Some(asset.as_str()));assert_ne!(primitives::source_geometry_at(&changed,item(&changed,&asset),at(0)).unwrap(),old);
 let mut s=Session::new(applied.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&applied);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 println!("Recovered tapered one-segment physical chord: {} triangles (two segments {}), same owner; native Smooth optional",one.mesh.1.len(),two.mesh.1.len());
}
#[test]
fn bounded_adjacent_identity_concave_chamfer_preserves_notch_and_live_faces(){
 use aetherflow_headless as af;use af::quad_model::{Operation,Step,Face,CapTransform};
 let caps=vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)];
 let ext=Step{id:"caps".into(),op:Operation::ExtrudeCaps{caps:caps.clone()}};
 let bevel=Step{id:"bevel".into(),op:Operation::Bevel{width:1.5}};
 let raw=af::quad_model::evaluate(204.8,&[ext.clone()]).unwrap();
 let local=af::quad_model::evaluate(204.8,&[ext.clone(),bevel.clone()]).unwrap();
 assert_ne!(raw.mesh,local.mesh);
 for cap in [Face::Top,Face::Left]{assert!(local.lineage.iter().any(|l|l.root==cap&&l.generated.is_none()));assert!(local.lineage.iter().any(|l|l.root==cap&&l.generated.as_ref().is_some_and(|x|x.0=="caps")));}
 assert!(local.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0=="bevel")));
 // All surviving rectangular source face UV values retain one of the
 // original renderer triangle affine charts, including coplanar seams.
 let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);
 let dot=|a:[f64;3],b:[f64;3]|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
 for (i,f) in local.mesh.1.iter().enumerate(){
  let line=&local.lineage[i];if line.generated.as_ref().is_some_and(|x|x.0=="bevel"){continue;}
  let uv=local.uvs[i].unwrap();
  for (j,index) in f.iter().enumerate(){
   let p=local.mesh.0[*index].map(f64::from);
   assert!(raw.mesh.1.iter().enumerate().any(|(k,t)|{
    if raw.lineage[k]!=*line{return false;}
    let[a,b,c]=t.map(|q|raw.mesh.0[q].map(f64::from));let u=sub(b,a);let v=sub(c,a);let q=sub(p,a);
    let (uu,vv,uvv,uq,vq)=(dot(u,u),dot(v,v),dot(u,v),dot(u,q),dot(v,q));let det=uu*vv-uvv*uvv;
    let x=(uq*vv-vq*uvv)/det;let y=(vq*uu-uq*uvv)/det;
    let err=std::array::from_fn::<_,3,_>(|i|p[i]-(a[i]+u[i]*x+v[i]*y));
    if x < -1e-5||y < -1e-5||x+y>1.00001||dot(err,err)>1e-6{return false;}
    let orig=raw.uvs[k].unwrap();(0..2).all(|l|(uv[j][l]-(orig[0][l]+(orig[1][l]-orig[0][l])*x+(orig[2][l]-orig[0][l])*y)).abs()<1e-5)
   }),"native source UV missing {line:?}");
  }
 }
 let covers=|g:&af::geometry::Evaluated,x:f64,y:f64|g.mesh.1.iter().any(|f|{
  let [a,b,c]=f.map(|i|g.mesh.0[i].map(f64::from));let det=(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]);if det.abs()<1e-8{return false;}
  let u=((x-a[0])*(c[1]-a[1])-(y-a[1])*(c[0]-a[0]))/det;
  let v=((b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]))/det;
  u>=-1e-7&&v>=-1e-7&&u+v<=1.+1e-7
 });
 assert!(!covers(&raw,-150.,150.)&&!covers(&local,-150.,150.),"large original notch must not be convexified");
 assert!(!covers(&raw,-102.7,102.7)&&covers(&local,-102.7,102.7),"actual inner chamfer fills only near reflex edge");
 assert!(af::quad_model::evaluate(204.8,&[ext.clone(),Step{id:"bad".into(),op:Operation::Bevel{width:100.}}]).is_err());
 assert!(af::quad_model::evaluate(204.8,&[ext.clone(),Step{id:"local-sections".into(),op:Operation::SegmentedBevel{width:1.5,segments:2,profile:None}}]).is_ok());
 let sm=Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}};
 let refined=af::quad_model::evaluate(204.8,&[ext.clone(),bevel.clone(),sm]).unwrap();
 assert!(refined.mesh.1.len()>local.mesh.1.len());assert!(!covers(&refined,-150.,150.));
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:1,profile:None,bypass:false}});let bid=b.id.clone();w.nodes.push(b);
 for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=layer(&applied,&c,&l).source.clone().unwrap();
 assert!(applied.required_features.iter().any(|f|f==af::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE));assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
 let before=primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap();
 let mut muted=applied.clone();w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=true;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_ne!(primitives::source_geometry_at(&muted,item(&muted,&asset),at(0)).unwrap(),before);
 w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=false;wf::store(&mut muted,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(primitives::source_geometry_at(&muted,item(&muted,&asset),at(0)).unwrap(),before);
 println!("Certified local concave identity shoulder: {} native triangles (Smooth {}), original notch retained and reflex chord fills locally",local.mesh.1.len(),refined.mesh.1.len());
}
#[test]
fn bounded_concave_actual_circular_sections_preserve_notch_and_live_graph(){
 use aetherflow_headless as af;use af::quad_model::{Operation,Step,Face,CapTransform};
 let caps=vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)];
 let ext=Step{id:"caps".into(),op:Operation::ExtrudeCaps{caps:caps.clone()}};
 let bevel=|segments|Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:1.5,segments,profile:None}};
 let raw=af::quad_model::evaluate(204.8,&[ext.clone()]).unwrap();
 let two=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(2)]).unwrap();
 let four=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(4)]).unwrap();
 assert_ne!(two.mesh,four.mesh);assert!(four.mesh.1.len()>two.mesh.1.len());
 let offset=1.5*(1.-std::f64::consts::FRAC_1_SQRT_2);let expected=[-102.4-offset,102.4+offset];
 assert!(two.mesh.0.iter().any(|p|(f64::from(p[0])-expected[0]).abs()<1e-3&&(f64::from(p[1])-expected[1]).abs()<1e-3),"actual concave circular midpoint on the reflex edge must exist");
 for cap in [Face::Top,Face::Left]{assert!(four.lineage.iter().any(|l|l.root==cap&&l.generated.is_none()));assert!(four.lineage.iter().any(|l|l.root==cap&&l.generated.as_ref().is_some_and(|x|x.0=="caps")));}
 // All surviving rectangular source face UV values retain one of the
 // original renderer triangle affine charts, including coplanar seams.
 let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);
 let dot=|a:[f64;3],b:[f64;3]|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
 for (i,f) in four.mesh.1.iter().enumerate(){
  let line=&four.lineage[i];if line.generated.as_ref().is_some_and(|x|x.0=="bevel"){continue;}
  let uv=four.uvs[i].unwrap();
  for (j,index) in f.iter().enumerate(){
   let p=four.mesh.0[*index].map(f64::from);
   assert!(raw.mesh.1.iter().enumerate().any(|(k,t)|{
    if raw.lineage[k]!=*line{return false;}
    let[a,b,c]=t.map(|q|raw.mesh.0[q].map(f64::from));let u=sub(b,a);let v=sub(c,a);let q=sub(p,a);
    let (uu,vv,uvv,uq,vq)=(dot(u,u),dot(v,v),dot(u,v),dot(u,q),dot(v,q));let det=uu*vv-uvv*uvv;
    let x=(uq*vv-vq*uvv)/det;let y=(vq*uu-uq*uvv)/det;
    let err=std::array::from_fn::<_,3,_>(|i|p[i]-(a[i]+u[i]*x+v[i]*y));
    if x < -1e-5||y < -1e-5||x+y>1.00001||dot(err,err)>1e-6{return false;}
    let orig=raw.uvs[k].unwrap();(0..2).all(|l|(uv[j][l]-(orig[0][l]+(orig[1][l]-orig[0][l])*x+(orig[2][l]-orig[0][l])*y)).abs()<1e-5)
   }),"native source UV missing {line:?}");
  }
 }
 let covers=|g:&af::geometry::Evaluated,x:f64,y:f64|g.mesh.1.iter().any(|f|{
  let [a,b,c]=f.map(|i|g.mesh.0[i].map(f64::from));let det=(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]);if det.abs()<1e-8{return false;}
  let u=((x-a[0])*(c[1]-a[1])-(y-a[1])*(c[0]-a[0]))/det;
  let v=((b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]))/det;u>=-1e-7&&v>=-1e-7&&u+v<=1.+1e-7
 });
 assert!(!covers(&raw,-150.,150.)&&!covers(&four,-150.,150.));
 assert!(!covers(&raw,-102.7,102.7)&&covers(&four,-102.7,102.7));
 let sm=Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}};
 let refined=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(4),sm]).unwrap();assert!(!covers(&refined,-150.,150.));
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:2,profile:None,bypass:false}});let bid=b.id.clone();w.nodes.push(b);
 for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=layer(&applied,&c,&l).source.clone().unwrap();
 assert!(applied.required_features.iter().any(|f|f==af::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE));
 let old=primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap();let mut changed=applied.clone();
 let n=w.nodes.iter_mut().find(|n|n.id==bid).unwrap();let Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{segments,..}})=&mut n.modeling else{panic!()};*segments=4;
 wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(layer(&changed,&c,&l).source.as_deref(),Some(asset.as_str()));assert_ne!(primitives::source_geometry_at(&changed,item(&changed,&asset),at(0)).unwrap(),old);
 let mut s=Session::new(applied.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&applied);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 println!("Local concave actual 2/4 sections {} / {} triangles → Smooth {}",two.mesh.1.len(),four.mesh.1.len(),refined.mesh.1.len());
}
#[test]
fn r67_recovered_adjacent_transformed_and_rolled_local_sections_live_graph_uv(){
 use aetherflow_headless as af;use af::quad_model::{Operation,Step,Face,CapTransform};
 for roll in [0.,12.]{
 let caps=vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll},CapTransform::identity(Face::Left,113.74275207519531)];
 let ext=Step{id:"caps".into(),op:Operation::ExtrudeCaps{caps:caps.clone()}};
 let bevel=|segments|Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:1.5,segments,profile:None}};
 let raw=af::quad_model::evaluate(204.8,&[ext.clone()]).unwrap();
 let two=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(2)]).unwrap();
 let four=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(4)]).unwrap();
 assert_ne!(two.mesh,four.mesh);assert!(four.mesh.1.len()>two.mesh.1.len());
 for segments in 1..=5{let op=if segments==1{Step{id:"bevel".into(),op:Operation::Bevel{width:1.5}}}else{bevel(segments)};let g=af::quad_model::evaluate(204.8,&[ext.clone(),op]).unwrap();assert!(g.mesh.1.len()>raw.mesh.1.len());println!("Roll {roll} resolution {segments} {} native triangles",g.mesh.1.len());}
 for cap in [Face::Top,Face::Left]{assert!(four.lineage.iter().any(|l|l.root==cap&&l.generated.is_none()));assert!(four.lineage.iter().any(|l|l.root==cap&&l.generated.as_ref().is_some_and(|x|x.0=="caps")));}
 // All surviving rectangular source face UV values retain one of the
 // original renderer triangle affine charts, including coplanar seams.
 let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);
 let dot=|a:[f64;3],b:[f64;3]|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
 for (i,f) in four.mesh.1.iter().enumerate(){
  let line=&four.lineage[i];if line.generated.as_ref().is_some_and(|x|x.0=="bevel"){continue;}
  let uv=four.uvs[i].unwrap();
  for (j,index) in f.iter().enumerate(){
   let p=four.mesh.0[*index].map(f64::from);
   assert!(raw.mesh.1.iter().enumerate().any(|(k,t)|{
    if raw.lineage[k]!=*line{return false;}
    let[a,b,c]=t.map(|q|raw.mesh.0[q].map(f64::from));let u=sub(b,a);let v=sub(c,a);let q=sub(p,a);
    let (uu,vv,uvv,uq,vq)=(dot(u,u),dot(v,v),dot(u,v),dot(u,q),dot(v,q));let det=uu*vv-uvv*uvv;
    let x=(uq*vv-vq*uvv)/det;let y=(vq*uu-uq*uvv)/det;
    let err=std::array::from_fn::<_,3,_>(|i|p[i]-(a[i]+u[i]*x+v[i]*y));
    if x < -1e-5||y < -1e-5||x+y>1.00001||dot(err,err)>1e-6{return false;}
    let orig=raw.uvs[k].unwrap();(0..2).all(|l|(uv[j][l]-(orig[0][l]+(orig[1][l]-orig[0][l])*x+(orig[2][l]-orig[0][l])*y)).abs()<1e-5)
   }),"native source UV missing {line:?}");
  }
 }
 let covers=|g:&af::geometry::Evaluated,x:f64,y:f64|g.mesh.1.iter().any(|f|{
  let [a,b,c]=f.map(|i|g.mesh.0[i].map(f64::from));let det=(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]);if det.abs()<1e-8{return false;}
  let u=((x-a[0])*(c[1]-a[1])-(y-a[1])*(c[0]-a[0]))/det;
  let v=((b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]))/det;u>=-1e-7&&v>=-1e-7&&u+v<=1.+1e-7
 });
 assert!(!covers(&raw,-150.,150.)&&!covers(&four,-150.,150.));
 
 let sm=Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}};
 let refined=af::quad_model::evaluate(204.8,&[ext.clone(),bevel(4),sm]).unwrap();assert!(!covers(&refined,-150.,150.));
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:2,profile:None,bypass:false}});let bid=b.id.clone();w.nodes.push(b);
 for (to,from) in [(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=layer(&applied,&c,&l).source.clone().unwrap();
 assert!(applied.required_features.iter().any(|f|f==af::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE));
 let mut missing=applied.clone();missing.required_features.retain(|f|f!=af::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE);assert!(missing.validate().is_err());
 let old=primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap();let mut changed=applied.clone();
 let n=w.nodes.iter_mut().find(|n|n.id==bid).unwrap();let Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{segments,..}})=&mut n.modeling else{panic!()};*segments=4;
 wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(layer(&changed,&c,&l).source.as_deref(),Some(asset.as_str()));assert_ne!(primitives::source_geometry_at(&changed,item(&changed,&asset),at(0)).unwrap(),old);
 let mut s=Session::new(applied.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&applied);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 println!("R67 local transformed roll{roll}: 2/4 sections {} / {} triangles → Smooth {}",two.mesh.1.len(),four.mesh.1.len(),refined.mesh.1.len());
 }
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r66_taper_and_local_concave_all_sections_mute_restore(){
 use aetherflow_headless as af;use af::quad_model::{Face,CapTransform};
 for concave in [false,true]{
  let(mut d,layer)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();let mut w=wf::new_workflow("r66-bevel-gpu","R66 native bevel proof");
  let mut src=wf::new_node(&w,"object_layer");wf::bind(&d,&mut src,&cid).unwrap();wf::bind_object_layer(&d,&mut src,Some(&layer)).unwrap();let sid=src.id.clone();w.nodes.push(src);
  let caps=if concave{vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)]}else{vec![CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.}]};
  let mut ext=wf::new_node(&w,"extrude_face");ext.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});let eid=ext.id.clone();w.nodes.push(ext);
  let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();let step=|segments|m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:1.5,segments,profile:None,bypass:false}};bevel.modeling=Some(step(1));w.nodes.push(bevel);
  let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.modeling=Some(m::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});smooth.muted=true;let sm=smooth.id.clone();w.nodes.push(smooth);
  let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
  for (to,from) in [(&eid,&sid),(&bid,&eid),(&sm,&bid),(&oid,&sm)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let mut d=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();
  d.composition_mut().width=400;d.composition_mut().height=320;
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();l.object_transform.as_mut().unwrap().scale=[0.65;3];l.object_transform.as_mut().unwrap().rotation=[12.,15.,5.];let stable=l.source.clone().unwrap();
  let render=|d:&Document|af::render::at_time_gpu_cancelable(d,at(0),&||false).unwrap().readback_image().unwrap();
  let store=|d:&mut Document,w:&wf::Workflow|{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();};
  let mut last=render(&d);assert!(last.pixels.iter().any(|p|p[3]>0.5));
  for segments in 2..=5{
   w.nodes.iter_mut().find(|n|n.id==bid).unwrap().modeling=Some(step(segments));store(&mut d,&w);
   let current=render(&d);let changed=current.pixels.iter().zip(&last.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0,"actual native GPU changed pixels at {segments} sections / concave {concave}");println!("{concave} {segments} changed {changed} pixels");last=current;
  }
  w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=false;store(&mut d,&w);let refined=render(&d);assert_ne!(refined.pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=true;store(&mut d,&w);assert_eq!(render(&d).pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=true;store(&mut d,&w);let raw=render(&d);assert_ne!(raw.pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=false;store(&mut d,&w);assert_eq!(render(&d).pixels,last.pixels);
  assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.as_deref(),Some(stable.as_str()));
  assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,last.pixels);
  if let Some(dir)=std::env::var_os("AF_R66_BEVEL_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("raw",&raw),("sections5",&last),("smooth",&refined)]{std::fs::write(dir.join(format!("concave-{concave}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
 }
}

#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r67_transformed_adjacent_and_roll_all_sections_mute_restore(){
 use aetherflow_headless as af;use af::quad_model::{Face,CapTransform};
 for roll in [0.,12.]{
  let(mut d,layer)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();let mut w=wf::new_workflow("r66-bevel-gpu","R66 native bevel proof");
  let mut src=wf::new_node(&w,"object_layer");wf::bind(&d,&mut src,&cid).unwrap();wf::bind_object_layer(&d,&mut src,Some(&layer)).unwrap();let sid=src.id.clone();w.nodes.push(src);
  let caps=vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll},CapTransform::identity(Face::Left,113.74275207519531)];
  let mut ext=wf::new_node(&w,"extrude_face");ext.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});let eid=ext.id.clone();w.nodes.push(ext);
  let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();let step=|segments|m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:1.5,segments,profile:None,bypass:false}};bevel.modeling=Some(step(1));w.nodes.push(bevel);
  let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.modeling=Some(m::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});smooth.muted=true;let sm=smooth.id.clone();w.nodes.push(smooth);
  let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
  for (to,from) in [(&eid,&sid),(&bid,&eid),(&sm,&bid),(&oid,&sm)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let mut d=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();
  d.composition_mut().width=400;d.composition_mut().height=320;
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();l.object_transform.as_mut().unwrap().scale=[0.65;3];l.object_transform.as_mut().unwrap().rotation=[12.,15.,5.];let stable=l.source.clone().unwrap();
  let render=|d:&Document|af::render::at_time_gpu_cancelable(d,at(0),&||false).unwrap().readback_image().unwrap();
  let store=|d:&mut Document,w:&wf::Workflow|{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();};
  let mut last=render(&d);assert!(last.pixels.iter().any(|p|p[3]>0.5));
  for segments in 2..=5{
   w.nodes.iter_mut().find(|n|n.id==bid).unwrap().modeling=Some(step(segments));store(&mut d,&w);
   let current=render(&d);let changed=current.pixels.iter().zip(&last.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0,"actual native GPU changed pixels at {segments} sections / roll {roll}");println!("{roll} {segments} changed {changed} pixels");last=current;
  }
  w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=false;store(&mut d,&w);let refined=render(&d);assert_ne!(refined.pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==sm).unwrap().muted=true;store(&mut d,&w);assert_eq!(render(&d).pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=true;store(&mut d,&w);let raw=render(&d);assert_ne!(raw.pixels,last.pixels);
  w.nodes.iter_mut().find(|n|n.id==bid).unwrap().muted=false;store(&mut d,&w);assert_eq!(render(&d).pixels,last.pixels);
  assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.as_deref(),Some(stable.as_str()));
  assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,last.pixels);
  if let Some(dir)=std::env::var_os("AF_R67_BEVEL_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("raw",&raw),("sections5",&last),("smooth",&refined)]{std::fs::write(dir.join(format!("roll-{roll}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
 }
}

#[test]
fn r67_single_rolled_actual_sections_and_safe_smooth(){
 use aetherflow_headless::quad_model::{self as q,Face,Operation,Step,CapTransform};
 let cap=Step{id:"cap".into(),op:Operation::ExtrudeCaps{caps:vec![CapTransform{face:Face::Top,distance:120.,scale:0.68,roll:12.}]}};
 for segments in 1..=5{
  let bevel=Step{id:"bevel".into(),op:if segments==1{Operation::Bevel{width:1.5}}else{Operation::SegmentedBevel{width:1.5,segments,profile:None}}};
  let mesh=q::evaluate(204.8,&[cap.clone(),bevel.clone()]).unwrap();
  if segments<=3{let s=Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:0.7,crease:0.2}};let refined=q::evaluate(204.8,&[cap.clone(),bevel,s]).unwrap();assert!(refined.mesh.1.len()>mesh.mesh.1.len());}
 }
}

#[test]
fn r67_local_feature_matches_actual_dispatch_and_near_zero_roll_legacy_reopen(){
 use aetherflow_headless as af;use af::quad_model::{Face,CapTransform};
 let(mut d,c,l,_,_,mut w,sink)=fixture();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();
 let mut e=wf::new_node(&w,"extrude_face");e.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top]),caps:vec![CapTransform{face:Face::Top,distance:120.,scale:0.68,roll:0.00001}]});let eid=e.id.clone();w.nodes.push(e);
 let mut b=wf::new_node(&w,"edge_bevel");let bid=b.id.clone();b.modeling=Some(m::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:1.5,segments:1,profile:None,bypass:false}});w.nodes.push(b);
 for(to,from)in[(&eid,&src),(&bid,&eid),(&sink,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let applied=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();
 assert!(!applied.required_features.iter().any(|f|f==af::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE),"R66 compatible actual convex branch must not require new marker");
 let asset=layer(&applied,&c,&l).source.clone().unwrap();assert_eq!(primitives::source_geometry_at(&applied,item(&applied,&asset),at(0)).unwrap().1.len(),212);
 assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
 let mut changed=applied.clone();let Some(m::Settings::ExtrudeCaps{caps,..})=&mut w.nodes.iter_mut().find(|n|n.id==eid).unwrap().modeling else{panic!()};caps[0].roll=12.;
 wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(layer(&changed,&c,&l).source.as_deref(),Some(asset.as_str()));
 assert!(changed.required_features.iter().any(|f|f==af::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE));let mut missing=changed.clone();missing.required_features.retain(|f|f!=af::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE);assert!(missing.validate().is_err());
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
}
