use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},modeling_nodes::Settings,primitives,stone_modifiers::{self as st,Step},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn spec(k:f64)->af::curve_profile_workflow::Spec{
    use af::curve_profile_workflow::{Spec,Knot};
    Spec{closed:false,knots:vec![Knot{anchor:[100.,0.],incoming:[0.,0.],outgoing:[0.,k*100.]},Knot{anchor:[0.,100.],incoming:[k*100.,0.],outgoing:[0.,0.]}]}
}
fn guide(k:f64,z:f64)->af::curve3d::Curve{
    use af::curve3d::{Curve,Knot};
    Curve{closed:false,up:[0.,0.,1.],knots:vec![Knot{id:1,anchor:[100.,0.,0.],incoming:[0.;3],outgoing:[0.,k*100.,z],tracks:vec![]},Knot{id:2,anchor:[0.,100.,0.],incoming:[k*100.,0.,0.],outgoing:[0.;3],tracks:vec![]}]}
}
fn graph(in_3d:bool)->(Document,wf::Workflow,String,String,String,String){
    let mut d=af::editor::blank();let mut w=wf::new_workflow("custom-bevel","Native custom Edge Bevel");
    let src=wf::new_node(&w,"primitive_source");let sid=src.id.clone();w.nodes.push(src);
    let(mut p,asset,port)=if in_3d{
        let mut p=wf::new_node(&w,"curve_guide");let(next,_)=af::curve3d::create_guide_node(&d,&mut p).unwrap();d=next;
        let asset=p.item.clone().unwrap();af::curve3d::store(&mut d,&asset,guide(0.55,0.)).unwrap();(p,asset,"Curve3D")
    }else{let mut p=wf::new_node(&w,"curve_profile_2d");p.curve_profile=Some(spec(0.55));let asset=p.item.clone().unwrap();(p,asset,"Profile")};
    p.position=[25.,280.];let pid=p.id.clone();w.nodes.push(p);
    let mut bevel=wf::new_node(&w,"edge_bevel");bevel.mode="customBevelProfile".into();bevel.inputs.resize(2,None);
    bevel.modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"edge".into(),width:24.,segments:4,profile:None,bypass:false}});let b=bevel.id.clone();w.nodes.push(bevel);
    let out=wf::new_node(&w,"geometry_output");let o=out.id.clone();w.nodes.push(out);
    wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:pid.clone(),port:port.into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    (d,w,pid,b,o,asset)
}
fn mesh(d:&Document,id:&str)->std::sync::Arc<af::media::MeshGeometry>{
    primitives::source_geometry_at(d,d.assets.iter().find(|a|a.id==id).unwrap(),t()).unwrap()
}
fn closed(faces:&[[usize;3]])->bool{
    let mut edges=std::collections::BTreeMap::<(usize,usize),(usize,i32)>::new();
    for f in faces{for(a,b)in[(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}}
    edges.values().all(|e|*e==(2,0))
}
#[test]
fn native_custom_curve_samples_and_live_source_edits_same_output_undo_restore(){
    for in_3d in [false,true]{
        let(d,mut w,pid,b,o,asset)=graph(in_3d);let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
        let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();let old=mesh(&d,&owner.asset);
        assert!(closed(&old.1));assert!(old.1.len()>96);
        assert!(d.required_features.iter().any(|f|f==st::CUSTOM_BEVEL_PROFILE_FEATURE));
        let g=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();
        assert!(matches!(g,Geometry::StoneModifiers(s) if s.steps[0].bevel_profile()==Some(asset.as_str())));
        // Independent cubic sample at t=.5: (1+3+3k)/8 for each axis.
        let expected=(4.+3.*0.55)/8.;let half=100.;let target=half-24.+24.*expected;
        assert!(old.0.iter().any(|p|(f64::from(p[0])-target).abs()<1e-3&&(f64::from(p[1])-target).abs()<1e-3));
        let mut changed=d.clone();
        if in_3d{af::curve3d::store(&mut changed,&asset,guide(0.72,0.)).unwrap();}
        else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
        changed.validate().unwrap();let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(old,new);
        assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),old);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);
        // Disconnecting optional socket preserves owner and switches to the
        // real built-in circular evaluator, rather than deleting output.
        let mut detached=changed.clone();wf::connect_in_document(&changed,&mut w,&b,1,None).unwrap();wf::store(&mut detached,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let circle=mesh(&detached,&owner.asset);assert_ne!(circle,new);assert_eq!(circle.1.len(),236);
        assert_eq!(af::live_geometry_output::owner(&detached,&w.id,&o),Some(owner));
    }
}
#[test]
fn native_custom_profile_refuses_closed_concave_nonplanar_and_cyclic_wires(){
    let(d,mut w,pid,b,o,_)=graph(false);
    let mut bad=w.clone();bad.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile.as_mut().unwrap().closed=true;
    // Two knots cannot form a closed native contour; use actual closed preset.
    bad.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(Default::default());
    assert!(wf::connect_in_document(&d,&mut bad,&b,1,Some(wf::Link{node:pid.clone(),port:"Profile".into()})).is_err());
    let mut bad=w.clone();bad.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(-0.2));
    assert!(wf::connect_in_document(&d,&mut bad,&b,1,Some(wf::Link{node:pid.clone(),port:"Profile".into()})).is_err());
    assert!(wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:o,port:"Geometry".into()})).is_err());
    let mut fill=wf::new_node(&w,"fill_profile");let f=fill.id.clone();fill.position=[900.,300.];w.nodes.push(fill);
    assert!(wf::connect_in_document(&d,&mut w,&f,0,Some(wf::Link{node:pid,port:"Profile".into()})).is_err(),"closed solid guard must remain");
    let(mut d,mut w,pid,b,_,asset)=graph(true);af::curve3d::store(&mut d,&asset,guide(0.55,4.)).unwrap();
    assert!(wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:pid,port:"Curve3D".into()})).is_err());
}
#[test]
fn custom_profile_native_surface_scope_refuses_unapproved_curve_and_attached_graph_reconstructs_wire(){
    let(d,w,_,_,o,profile)=graph(false);let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
    let target=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
    let(d,source)=af::primitives::add(&d,"cube").unwrap();let(mut d,ctrl)=af::mograph3d::create(&d,&source).unwrap();
    af::editor::feature(&mut d,af::mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==ctrl).unwrap();l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(af::mograph::Node::Surface{layer:target.layer.clone()});l.modifiers[1].copies=12;
    d.validate().unwrap();
    let edit:af::creative::workflow::Edit=serde_json::from_value(serde_json::json!({"workflowId":"custom-profile-target-scope","createName":"Custom surface target","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[0,0]},{"action":"bindLayer","nodeId":"owner","layerId":ctrl}]})).unwrap();
    let c=d.composition().id.clone();
    assert!(af::creative::workflow::check_scope(&d,&c,&edit,&|id|id!=profile).is_err(),"custom section is independent native read dependency");
    af::creative::workflow::check_scope(&d,&c,&edit,&|_|true).unwrap();
    // A direct native custom recipe can reconstruct an actual inspectable
    // Profile wire (not hidden source bytes) when opened in Node Editor.
    let r=geometry::recipe(d.assets.iter().find(|a|a.id==target.asset).unwrap()).unwrap().clone();
    let(mut d,l)=geometry::add_recipe(&d,r.clone()).unwrap();let id=d.composition().layers.iter().find(|x|x.id==l).unwrap().source.clone().unwrap();
    af::editor::materialize_sources(&mut d).unwrap();
    let(d,attached)=af::modeling_nodes::attach_source_graph(&d,&id).unwrap();
    let w=wf::read(&d).unwrap().workflows.into_iter().find(|w|w.id==attached).unwrap();
    let bevel=w.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap();assert!(af::modeling_nodes::custom_bevel_socket(bevel));
    let p=w.nodes.iter().find(|n|n.id==bevel.inputs[1].as_ref().unwrap().node).unwrap();assert_eq!(p.item.as_deref(),Some(profile.as_str()));
    assert_eq!(geometry::recipe(d.assets.iter().find(|a|a.id==id).unwrap()),Some(&r));
}
#[test]
#[ignore="Root native GPU lease required"]
fn custom_profile_actual_native_gpu_live_edit_restore(){
    let(d,mut w,pid,_,o,_)=graph(false);let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
    d.composition_mut().width=400;d.composition_mut().height=320;
    let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
    for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
    let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let a=render(&d);assert!(a.pixels.iter().any(|p|p[3]>0.));
    w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let b=render(&d);assert_ne!(a.pixels,b.pixels);
    w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.55));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(render(&d).pixels,a.pixels);
}

fn ordered_graph(in_3d:bool)->(Document,wf::Workflow,String,String,String,String){
    let(mut d,mut w,pid,b,o,asset)=graph(in_3d);
    let src=w.nodes.iter().find(|n|n.primitive_source.is_some()).unwrap().id.clone();
    let ext=wf::new_node(&w,"extrude_face");let eid=ext.id.clone();w.nodes.push(ext);
    wf::connect_in_document(&d,&mut w,&eid,0,Some(wf::Link{node:src,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:eid,port:"Geometry".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    (d,w,pid,b,o,asset)
}
#[test]
fn ordered_live_custom_profile_2d_3d_undo_reopen_and_dependency_reads(){
 for in_3d in [false,true]{
   let(d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
   let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
   let old=mesh(&d,&owner.asset);assert!(closed(&old.1));
   let r=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();
   assert!(matches!(r,Geometry::Cube{steps,..}if af::quad_model::bevel_profile(&steps[1])==Some(profile.as_str())));
   let mut changed=d.clone();
   if in_3d{af::curve3d::store(&mut changed,&profile,guide(0.72,0.)).unwrap();}
   else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
   changed.validate().unwrap();let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(old,new);
   assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
   assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
   let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),old);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);
   let (scope,source)=af::primitives::add(&changed,"cube").unwrap();let(mut scope,ctrl)=af::mograph3d::create(&scope,&source).unwrap();
   af::editor::feature(&mut scope,af::mograph::UNIFIED_INSTANCE_FEATURE);
   let l=scope.composition_mut().layers.iter_mut().find(|l|l.id==ctrl).unwrap();l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(af::mograph::Node::Surface{layer:owner.layer.clone()});l.modifiers[1].copies=12;
   scope.validate().unwrap();
   let edit:af::creative::workflow::Edit=serde_json::from_value(serde_json::json!({"workflowId":"ordered-custom-target-scope","createName":"Custom surface target","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[0,0]},{"action":"bindLayer","nodeId":"owner","layerId":ctrl}]})).unwrap();
   let c=scope.composition().id.clone();assert!(af::creative::workflow::check_scope(&scope,&c,&edit,&|id|id!=profile).is_err());af::creative::workflow::check_scope(&scope,&c,&edit,&|_|true).unwrap();
   let mut detached=changed.clone();wf::connect_in_document(&changed,&mut w,&b,1,None).unwrap();wf::store(&mut detached,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
   assert_ne!(mesh(&detached,&owner.asset),new);
   println!("Ordered custom source {in_3d}, {} triangles, live source edit changed actual mesh, owner stable, scope independently checked",new.1.len());
 }
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn ordered_custom_profile_native_gpu_live_edit_restore(){
 let(d,mut w,pid,_,o,_)=ordered_graph(false);let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
 d.composition_mut().width=400;d.composition_mut().height=320;
 let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
 for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
 let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let a=render(&d);assert!(a.pixels.iter().any(|p|p[3]>0.));
 w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 assert_ne!(render(&d).pixels,a.pixels);
 w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.55));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(render(&d).pixels,a.pixels);
}
#[test]
fn ordered_custom_profile_existing_object_layer_applies_and_keeps_same_source(){
 let(mut d,l)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();
 let mut w=wf::new_workflow("native-ordered-existing-custom","Existing object profile bevel");
 let mut src=wf::new_node(&w,"object_layer");wf::bind(&d,&mut src,&comp).unwrap();wf::bind_object_layer(&d,&mut src,Some(&l)).unwrap();let sid=src.id.clone();w.nodes.push(src);
 let ext=wf::new_node(&w,"extrude_face");let eid=ext.id.clone();w.nodes.push(ext);
 let mut p=wf::new_node(&w,"curve_profile_2d");p.curve_profile=Some(spec(0.55));let pid=p.id.clone();w.nodes.push(p);
 let mut bevel=wf::new_node(&w,"edge_bevel");bevel.mode="customBevelProfile".into();bevel.inputs.resize(2,None);bevel.modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:12.,segments:4,profile:None,bypass:false}});let bid=bevel.id.clone();w.nodes.push(bevel);
 let out=wf::new_node(&w,"geometry_output");let oid=out.id.clone();w.nodes.push(out);
 for (to,from,slot,port) in [(&eid,&sid,0,"Geometry"),(&bid,&eid,0,"Geometry"),(&bid,&pid,1,"Profile"),(&oid,&bid,0,"Geometry")]{wf::connect_in_document(&d,&mut w,to,slot,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let before=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();let id=before.composition().layers.iter().find(|x|x.id==l).unwrap().source.clone().unwrap();let mesh_before=mesh(&before,&id);
 let mut changed=before.clone();w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();
 assert_eq!(changed.composition().layers.iter().find(|x|x.id==l).unwrap().source.as_deref(),Some(id.as_str()));assert_ne!(mesh(&changed,&id),mesh_before);
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
}
#[test]
fn ordered_custom_profile_then_smooth_keeps_live_shape_dependency(){
 let(d,mut w,pid,b,o,profile)=ordered_graph(false);
 let mut d=d;let s=wf::new_node(&w,"smooth_subdivision");let sid=s.id.clone();w.nodes.push(s);
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b,port:"Geometry".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
 let original=mesh(&d,&owner.asset);assert!(closed(&original.1));
 let mut changed=d.clone();w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(new,original);
 let g=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();
 assert!(matches!(g,Geometry::Cube{steps,..}if steps.len()==3&&af::quad_model::bevel_profile(&steps[1])==Some(profile.as_str())));
 assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner));
 assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_ordered_custom_segmented_smooth_live_profile_restore(){
 let(mut d,mut w,pid,b,o,_)=ordered_graph(false);
 let s=wf::new_node(&w,"smooth_subdivision");let sid=s.id.clone();w.nodes.push(s);
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b,port:"Geometry".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();
 let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();d.composition_mut().width=400;d.composition_mut().height=320;
 for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
 let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let a=render(&d);assert!(a.pixels.iter().any(|p|p[3]>0.));
 w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let changed=render(&d);
 assert_ne!(changed.pixels,a.pixels);
 w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.55));wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(render(&d).pixels,a.pixels);
 if let Some(dir)=std::env::var_os("AF_SMOOTH_CUSTOM_PROOF"){
 let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("before",&a),("edited",&changed)]{std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}
 }
}
#[test]
fn recovered_taper_custom_profile_four_segments_then_smooth_live_2d_3d(){
 use af::quad_model::{Face,CapTransform};
 for in_3d in [false,true]{
  let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
  let e=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=e.id.clone();
  e.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top]),caps:vec![CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.}]});
  let bevel=w.nodes.iter_mut().find(|n|n.id==b).unwrap();bevel.modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  let terminal=mesh(&d,&owner.asset);assert!(closed(&terminal.1));
  let mut d=d;let smooth=wf::new_node(&w,"smooth_subdivision");let sid=smooth.id.clone();w.nodes.push(smooth);
  wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
  wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid.clone(),port:"Geometry".into()})).unwrap();
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  let original=mesh(&d,&owner.asset);assert!(closed(&original.1));assert!(original.1.len()>terminal.1.len());
  let recipe=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();
  let evaluated=geometry::evaluate(&d,recipe,t()).unwrap();
  assert!(evaluated.lineage.iter().any(|l|l.root==Face::Top&&l.generated.is_none()));
  assert!(evaluated.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==eid)));
  assert!(evaluated.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==b)));
  let mut changed=d.clone();
  if in_3d{af::curve3d::store(&mut changed,&profile,guide(0.72,0.)).unwrap();}
  else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
  let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(new,original);
  assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
  assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
  let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),original);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);
  println!("Recovered taper custom {in_3d}: {} terminal → {} Smooth triangles; editable shape changes native geometry same owner",terminal.1.len(),original.1.len());
 }
}
#[test]
fn bounded_concave_actual_custom_profile_2d_3d_then_smooth_same_owner(){
 use af::quad_model::{Face,CapTransform};
 for in_3d in [false,true]{
  let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
  let e=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=e.id.clone();
  e.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)]});
  w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  let terminal=mesh(&d,&owner.asset);assert!(closed(&terminal.1));
  let mut d=d;let mut s=wf::new_node(&w,"smooth_subdivision");s.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=s.id.clone();w.nodes.push(s);
  wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
  wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let original=mesh(&d,&owner.asset);assert!(closed(&original.1));assert!(original.1.len()>terminal.1.len());
  let rec=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();let eval=geometry::evaluate(&d,rec,t()).unwrap();assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|l|l.0==eid)));assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|l|l.0==b)));
  let mut changed=d.clone();
  if in_3d{af::curve3d::store(&mut changed,&profile,guide(0.72,0.)).unwrap();}
  else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
  let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(new,original);assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
  assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
  let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),original);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);
  println!("Local concave custom {in_3d}: {} actual terminal→{} Smooth triangles, same live owner",terminal.1.len(),original.1.len());
 }
}
#[test]
fn r67_transformed_adjacent_custom_profile_2d_3d_then_smooth_same_owner(){
 use af::quad_model::{Face,CapTransform};
 for roll in [0.,12.]{
 for in_3d in [false,true]{
  let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
  let e=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=e.id.clone();
  e.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll},CapTransform::identity(Face::Left,113.74275207519531)]});
  w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  let terminal=mesh(&d,&owner.asset);assert!(closed(&terminal.1));
  let mut d=d;let mut s=wf::new_node(&w,"smooth_subdivision");s.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=s.id.clone();w.nodes.push(s);
  wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
  wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let original=mesh(&d,&owner.asset);assert!(closed(&original.1));assert!(original.1.len()>terminal.1.len());
  let rec=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();let eval=geometry::evaluate(&d,rec,t()).unwrap();assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|l|l.0==eid)));assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|l|l.0==b)));
  let mut changed=d.clone();
  if in_3d{af::curve3d::store(&mut changed,&profile,guide(0.72,0.)).unwrap();}
  else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
  let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(new,original);assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
  assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
  let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),original);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);
  println!("R67 transformed roll{roll} local concave custom {in_3d}: {} actual terminal→{} Smooth triangles, same live owner",terminal.1.len(),original.1.len());
 }
 }
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r66_taper_and_local_concave_custom_then_smooth_live_profile(){
 use af::quad_model::{Face,CapTransform};
 for concave in [false,true]{
  for in_3d in [false,true]{
   let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
   let caps=if concave{vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)]}else{vec![CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.}]};
   w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap().modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});
   w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
   let mut s=wf::new_node(&w,"smooth_subdivision");s.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=s.id.clone();w.nodes.push(s);
   wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
   wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
   wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
   d.composition_mut().width=400;d.composition_mut().height=320;
   for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
   let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
   let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
   let original=render(&d);assert!(original.pixels.iter().any(|p|p[3]>0.5));
   let edit=|d:&mut Document,w:&mut wf::Workflow,k|{if in_3d{af::curve3d::store(d,&profile,guide(k,0.)).unwrap();}else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(k));wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}};
   edit(&mut d,&mut w,0.72);let changed=render(&d);let count=changed.pixels.iter().zip(&original.pixels).filter(|(a,b)|a!=b).count();assert!(count>0,"actual profile edit does not render / concave {concave} / 3D {in_3d}");println!("custom concave {concave} 3D{in_3d} changed {count} actual pixels");
   assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,changed.pixels);assert_eq!(af::live_geometry_output::owner(&d,&w.id,&o),Some(owner.clone()));
   edit(&mut d,&mut w,0.55);assert_eq!(render(&d).pixels,original.pixels);
   if let Some(dir)=std::env::var_os("AF_R66_BEVEL_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("original",&original),("edited",&changed)]{std::fs::write(dir.join(format!("custom-concave-{concave}-3d-{in_3d}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
  }
 }
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r67_transformed_adjacent_and_roll_custom_then_smooth_live_profile(){
 use af::quad_model::{Face,CapTransform};
 for roll in [0.,12.]{
  for in_3d in [false,true]{
   let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
   let caps=vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll},CapTransform::identity(Face::Left,113.74275207519531)];
   w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap().modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});
   w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
   let mut s=wf::new_node(&w,"smooth_subdivision");s.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=s.id.clone();w.nodes.push(s);
   wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
   wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
   wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
   d.composition_mut().width=400;d.composition_mut().height=320;
   for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
   let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
   let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
   let original=render(&d);assert!(original.pixels.iter().any(|p|p[3]>0.5));
   let edit=|d:&mut Document,w:&mut wf::Workflow,k|{if in_3d{af::curve3d::store(d,&profile,guide(k,0.)).unwrap();}else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(k));wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}};
   edit(&mut d,&mut w,0.72);let changed=render(&d);let count=changed.pixels.iter().zip(&original.pixels).filter(|(a,b)|a!=b).count();assert!(count>0,"actual profile edit does not render / roll {roll} / 3D {in_3d}");println!("custom roll {roll} 3D{in_3d} changed {count} actual pixels");
   assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,changed.pixels);assert_eq!(af::live_geometry_output::owner(&d,&w.id,&o),Some(owner.clone()));
   edit(&mut d,&mut w,0.55);assert_eq!(render(&d).pixels,original.pixels);
   if let Some(dir)=std::env::var_os("AF_R67_BEVEL_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("original",&original),("edited",&changed)]{std::fs::write(dir.join(format!("custom-roll-{roll}-3d-{in_3d}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
  }
 }
}
#[test]
fn actual_r67_post_chip_custom_2d_3d_profile_live_dependency_and_smooth(){
 use af::quad_model::{Face,CapTransform};
 for in_3d in [false,true]{
  let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
  let e=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=e.id.clone();
  e.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
  let mut chip=wf::new_node(&w,"fracture_chip");let cid=chip.id.clone();chip.modeling=Some(Settings::StoneModifier{step:Step::FractureChip{id:cid.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});w.nodes.push(chip);
  wf::connect_in_document(&d,&mut w,&cid,0,Some(wf::Link{node:eid.clone(),port:"Geometry".into()})).unwrap();
  wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:cid.clone(),port:"Geometry".into()})).unwrap();
  w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  let terminal=mesh(&d,&owner.asset);assert!(closed(&terminal.1));
  let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=smooth.id.clone();w.nodes.push(smooth);
  wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();
  wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let original=mesh(&d,&owner.asset);assert!(closed(&original.1));assert!(original.1.len()>terminal.1.len());
  let rec=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();let eval=geometry::evaluate(&d,rec,t()).unwrap();
  for id in [&eid,&cid,&b]{assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|x|&x.0==id)));}
  assert!(d.required_features.iter().any(|x|x==af::mesh_modifiers::BEVEL_CUSTOM_FEATURE));
  let mut missing=d.clone();missing.required_features.retain(|x|x!=af::mesh_modifiers::BEVEL_CUSTOM_FEATURE);assert!(missing.validate().is_err());
  let mut changed=d.clone();if in_3d{af::curve3d::store(&mut changed,&profile,guide(0.72,0.)).unwrap();}else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(0.72));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
  let new=mesh(&changed,&owner.asset);assert!(closed(&new.1));assert_ne!(new,original);assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));
  let mut s=af::session::Session::new(d.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),original);s.redo(s.revision()).unwrap();assert_eq!(mesh(s.document(),&owner.asset),new);assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
  // The actual custom curve is an independent native surface-target read grant.
  let (scope,source)=af::primitives::add(&changed,"cube").unwrap();let(mut scope,ctrl)=af::mograph3d::create(&scope,&source).unwrap();af::editor::feature(&mut scope,af::mograph::UNIFIED_INSTANCE_FEATURE);
  let l=scope.composition_mut().layers.iter_mut().find(|l|l.id==ctrl).unwrap();l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(af::mograph::Node::Surface{layer:owner.layer.clone()});l.modifiers[1].copies=12;scope.validate().unwrap();
  let edit:af::creative::workflow::Edit=serde_json::from_value(serde_json::json!({"workflowId":"post-chip-custom-scope","createName":"Custom post-Chip target","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"owner","position":[0,0]},{"action":"bindLayer","nodeId":"owner","layerId":ctrl}]})).unwrap();let c=scope.composition().id.clone();
  assert!(af::creative::workflow::check_scope(&scope,&c,&edit,&|id|id!=profile).is_err());af::creative::workflow::check_scope(&scope,&c,&edit,&|_|true).unwrap();
  println!("Actual post-Chip custom Profile {in_3d}: {} terminal → {} Smooth triangles, profile edit changed live source and scope",terminal.1.len(),original.1.len());
 }
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r67_post_chip_custom_2d_3d_profile_edit_restore(){
 use af::quad_model::{Face,CapTransform};
 for in_3d in [false,true]{
  let(mut d,mut w,pid,b,o,profile)=ordered_graph(in_3d);
  let e=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=e.id.clone();e.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
  let mut chip=wf::new_node(&w,"fracture_chip");let cid=chip.id.clone();chip.modeling=Some(Settings::StoneModifier{step:Step::FractureChip{id:cid.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});w.nodes.push(chip);
  wf::connect_in_document(&d,&mut w,&cid,0,Some(wf::Link{node:eid,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:cid,port:"Geometry".into()})).unwrap();
  w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
  let mut sm=wf::new_node(&w,"smooth_subdivision");sm.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=sm.id.clone();w.nodes.push(sm);
  wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  d.composition_mut().width=400;d.composition_mut().height=320;for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
  let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
  let before=render(&d);assert!(before.pixels.iter().any(|p|p[3]>0.5));
  let edit=|d:&mut Document,w:&mut wf::Workflow,k|{if in_3d{af::curve3d::store(d,&profile,guide(k,0.)).unwrap();}else{w.nodes.iter_mut().find(|n|n.id==pid).unwrap().curve_profile=Some(spec(k));wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}};
  edit(&mut d,&mut w,0.72);let after=render(&d);let count=after.pixels.iter().zip(&before.pixels).filter(|(a,b)|a!=b).count();assert!(count>0);println!("Actual custom post-Chip 3D{in_3d} edit changed {count} GPU pixels");
  assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,after.pixels);assert_eq!(af::live_geometry_output::owner(&d,&w.id,&o),Some(owner));
  edit(&mut d,&mut w,0.55);assert_eq!(render(&d).pixels,before.pixels);
  if let Some(dir)=std::env::var_os("AF_R67_CUSTOM_CHIP_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("before",&before),("after",&after)]{std::fs::write(dir.join(format!("3d-{in_3d}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
 }
}

#[test]
fn valid_custom_profile_connection_raises_minimum_only_on_success_and_keeps_authored_disconnect(){
 for in_3d in [false,true]{
  let(mut d,mut w,p,b,o,asset)=graph(in_3d);let port=if in_3d{"Curve3D"}else{"Profile"};
  wf::connect_in_document(&d,&mut w,&b,1,None).unwrap();
  let resolution=|w:&wf::Workflow|{let n=w.nodes.iter().find(|n|n.id==b).unwrap();let Some(Settings::StoneModifier{step:Step::EdgeBevel{segments,..}})=&n.modeling else{panic!()};*segments};
  let set=|w:&mut wf::Workflow,value|{let n=w.nodes.iter_mut().find(|n|n.id==b).unwrap();let Some(Settings::StoneModifier{step:Step::EdgeBevel{segments,..}})=&mut n.modeling else{panic!()};*segments=value;};
  set(&mut w,1);
  if in_3d{let mut bad=d.clone();af::curve3d::store(&mut bad,&asset,guide(0.55,2.)).unwrap();let before=w.clone();assert!(wf::connect_in_document(&bad,&mut w,&b,1,Some(wf::Link{node:p.clone(),port:port.into()})).is_err());assert_eq!(w,before);}
  else{let mut bad=w.clone();bad.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(spec(-0.2));let before=bad.clone();assert!(wf::connect_in_document(&d,&mut bad,&b,1,Some(wf::Link{node:p.clone(),port:port.into()})).is_err());assert_eq!(bad,before);}
  let before=w.clone();assert!(wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:p.clone(),port:"Geometry".into()})).is_err());assert_eq!(w,before);
  set(&mut w,6);let before=w.clone();assert!(wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:p.clone(),port:port.into()})).is_err());assert_eq!(w,before);
  set(&mut w,1);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.clone();
  wf::connect_in_document(&d,&mut w,&b,1,Some(wf::Link{node:p.clone(),port:port.into()})).unwrap();assert_eq!(resolution(&w),2);
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let connected=d.clone();
  let mut session=af::session::Session::new(before.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:connected.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&connected);assert_eq!(Document::parse(&connected.serialize().unwrap()).unwrap(),connected);
  let (mut live,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&live,&w.id,&o).unwrap();let custom=mesh(&live,&owner.asset);
  wf::connect_in_document(&live,&mut w,&b,1,None).unwrap();assert_eq!(resolution(&w),2);wf::store(&mut live,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_ne!(mesh(&live,&owner.asset),custom);assert_eq!(af::live_geometry_output::owner(&live,&w.id,&o),Some(owner));
  set(&mut w,4);wf::connect_in_document(&live,&mut w,&b,1,Some(wf::Link{node:p,port:port.into()})).unwrap();assert_eq!(resolution(&w),4);
 }
}

#[test]
fn native_mcp_workflow_edit_minimum_profile_resolution_and_atomic_undo(){
 use af::session::{Session,Command};use serde_json::json;
 let d=af::editor::blank();let c=d.composition().id.clone();
 let create:af::creative::workflow::Edit=serde_json::from_value(json!({"workflowId":"profile-minimum-mcp","createName":"Native Profile minimum","actions":[
   {"action":"addNode","nodeId":"cube","nodeKind":"primitive_source","position":[0,0]},
   {"action":"addNode","nodeId":"profile","nodeKind":"curve_profile_2d","position":[0,200]},
   {"action":"addNode","nodeId":"bevel","nodeKind":"edge_bevel","position":[200,0]},
   {"action":"addNode","nodeId":"out","nodeKind":"geometry_output","position":[400,0]},
   {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"bevel","toInput":"Geometry"},
   {"action":"connect","fromNode":"bevel","fromPort":"Geometry","toNode":"out","toInput":"Geometry"}
 ]})).unwrap();
 let mut d=af::creative::workflow::apply(&d,&c,&create).unwrap();let mut book=wf::read(&d).unwrap();let row=book.workflows.iter_mut().find(|w|w.id=="profile-minimum-mcp").unwrap().nodes.iter_mut().find(|n|n.id=="bevel").unwrap();
 // This socket is deliberately exposed by the artist; native MCP Connect
 // uses exactly the same transaction as the pointer connection.
 row.mode="customBevelProfile".into();row.inputs.resize(2,None);row.modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:24.,segments:1,profile:None,bypass:false}});
 book.workflows.iter_mut().find(|w|w.id=="profile-minimum-mcp").unwrap().nodes.iter_mut().find(|n|n.id=="profile").unwrap().curve_profile=Some(spec(-0.2));wf::store(&mut d,&book).unwrap();
 let connect:af::creative::workflow::Edit=serde_json::from_value(json!({"workflowId":"profile-minimum-mcp","actions":[{"action":"connect","fromNode":"profile","fromPort":"Profile","toNode":"bevel","toInput":"Bevel Profile"}]})).unwrap();
 let mut s=Session::new(d.clone()).unwrap();let rev=s.revision();assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(connect.clone())}]).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&d);
 book.workflows.iter_mut().find(|w|w.id=="profile-minimum-mcp").unwrap().nodes.iter_mut().find(|n|n.id=="profile").unwrap().curve_profile=Some(spec(0.55));wf::store(&mut d,&book).unwrap();let mut s=Session::new(d.clone()).unwrap();let rev=s.revision();
 s.apply(rev,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(connect)}]).unwrap();assert_eq!(s.revision(),rev+1);let connected=s.document().clone();
 let book=wf::read(&connected).unwrap();let n=book.workflows.iter().find(|w|w.id=="profile-minimum-mcp").unwrap().nodes.iter().find(|n|n.id=="bevel").unwrap();assert_eq!(n.inputs[1].as_ref().unwrap().node,"profile");assert!(matches!(&n.modeling,Some(Settings::StoneModifier{step:Step::EdgeBevel{segments:2,..}})));
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&connected);assert_eq!(Document::parse(&connected.serialize().unwrap()).unwrap(),connected);
}

fn inward_spec(a:[f64;2],b:[f64;2])->af::curve_profile_workflow::Spec{
 use af::curve_profile_workflow::{Spec,Knot};
 Spec{closed:false,knots:vec![Knot{anchor:[100.,0.],incoming:[0.;2],outgoing:[a[0]-100.,a[1]]},Knot{anchor:[0.,100.],incoming:[b[0],b[1]-100.],outgoing:[0.;2]}]}
}
fn inward_guide(a:[f64;2],b:[f64;2])->af::curve3d::Curve{
 use af::curve3d::{Curve,Knot};
 Curve{closed:false,up:[0.,0.,1.],knots:vec![Knot{id:1,anchor:[100.,0.,0.],incoming:[0.;3],outgoing:[a[0]-100.,a[1],0.],tracks:vec![]},Knot{id:2,anchor:[0.,100.,0.],incoming:[b[0],b[1]-100.,0.],outgoing:[0.;3],tracks:vec![]}]}
}
#[test]
fn native_decorative_inward_profile_real_raw_cube_surface_and_live_edit(){
 for in_3d in [false,true]{
  let(mut d,mut w,p,b,o,profile)=graph(in_3d);let(d0,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();d=d0;let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();let old=mesh(&d,&owner.asset);
  assert!(!d.required_features.iter().any(|x|x==af::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE));
  let set=|d:&mut Document,w:&mut wf::Workflow,a,b|{
   if in_3d{af::curve3d::store(d,&profile,inward_guide(a,b)).unwrap();}
   else{w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec(a,b));wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
  };
  let mut changed=d.clone();set(&mut changed,&mut w,[90.,5.],[15.,10.]);changed.validate().unwrap();let inward=mesh(&changed,&owner.asset);assert_ne!(inward,old);assert!(closed(&inward.1));
  // The actual t=.5 cubic sample is below the chord, not a convex hull
  // approximation. Verify a physical section vertex at the edge plane.
  let x=100.-24.+24.*(0.125+0.375*0.9+0.375*0.15);let y=100.-24.+24.*(0.125+0.375*0.05+0.375*0.1);
  assert!(inward.0.iter().any(|p|{let a=f64::from(p[0]).abs();let b=f64::from(p[1]).abs();((a-x).abs()<1e-3&&(b-y).abs()<1e-3)||((a-y).abs()<1e-3&&(b-x).abs()<1e-3)}),"actual inward section coordinate must exist, expected {x} {y}");
  assert!(changed.required_features.iter().any(|x|x==af::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE));let mut missing=changed.clone();missing.required_features.retain(|x|x!=af::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE);assert!(missing.validate().is_err());
  assert_eq!(af::live_geometry_output::owner(&changed,&w.id,&o),Some(owner.clone()));assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
  let mut session=af::session::Session::new(d.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(mesh(session.document(),&owner.asset),old);session.redo(session.revision()).unwrap();assert_eq!(mesh(session.document(),&owner.asset),inward);
  // A control polygon may reverse locally but the exact cubic derivative
  // remains monotone. Actual curve, not just control points, is certified.
  let mut derivative=changed.clone();set(&mut derivative,&mut w,[30.,65.],[50.,40.]);derivative.validate().unwrap();assert_ne!(mesh(&derivative,&owner.asset),inward);
  // True axis reversal remains invalid; the prior committed graph survives.
  let mut bad=derivative.clone();
  if in_3d{af::curve3d::store(&mut bad,&profile,inward_guide([100.,-20.],[15.,10.])).unwrap();}
  else{w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec([100.,-20.],[15.,10.]));}
  let prior=w.clone();assert!(wf::connect_in_document(&bad,&mut w,&b,1,Some(wf::Link{node:p.clone(),port:if in_3d{"Curve3D"}else{"Profile"}.into()})).is_err());assert_eq!(w,prior);
  println!("Actual raw inward {in_3d} profile retained physical concave sample, {} triangles, same live owner",inward.1.len());
 }
}
#[test]
fn native_decorative_profile_exact_recovered_sequential_caps_then_smooth(){
 use af::quad_model::{Face,CapTransform};
 let(mut d,mut w,p,b,o,profile)=ordered_graph(false);
 let primitive=w.nodes.iter_mut().find(|n|n.primitive_source.is_some()).unwrap();primitive.primitive_source.as_mut().unwrap().dimensions=[204.8;3];
 let ext=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=ext.id.clone();
 ext.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:107.27539825439453,scale:0.6785311996936798,roll:0.},CapTransform::identity(Face::Left,76.98649406433105)]});
 let mut ext2=wf::new_node(&w,"extrude_face");let e2=ext2.id.clone();ext2.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Left]),caps:vec![CapTransform{face:Face::Left,distance:110.2482738494873,scale:0.6516153551638126,roll:0.}]});w.nodes.push(ext2);
 wf::connect_in_document(&d,&mut w,&e2,0,Some(wf::Link{node:eid.clone(),port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:e2.clone(),port:"Geometry".into()})).unwrap();
 w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:5.,segments:3,profile:None,bypass:false}});
 w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec([90.,5.],[15.,10.]));
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
 let terminal=mesh(&d,&owner.asset);assert!(closed(&terminal.1));
 let mut sm=wf::new_node(&w,"smooth_subdivision");sm.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=sm.id.clone();w.nodes.push(sm);
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let refined=mesh(&d,&owner.asset);assert!(closed(&refined.1));assert!(refined.1.len()>terminal.1.len());let rec=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();let eval=geometry::evaluate(&d,rec,t()).unwrap();
 for id in [&eid,&e2,&b]{assert!(eval.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|q|&q.0==id)));}
 let mut altered=d.clone();w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec([60.,25.],[25.,60.]));wf::store(&mut altered,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_ne!(mesh(&altered,&owner.asset),refined);assert_eq!(af::live_geometry_output::owner(&altered,&w.id,&o),Some(owner));
 assert!(altered.assets.iter().any(|a|a.id==profile));assert_eq!(Document::parse(&altered.serialize().unwrap()).unwrap(),altered);
 println!("Exact recovered sequential caps decoratively inward width5 Resolution3: {} → Smooth {} triangles",terminal.1.len(),refined.1.len());
}
#[test]
fn native_decorative_inward_post_chip_keeps_actual_local_mesh_stack(){
 use af::quad_model::{Face,CapTransform};
 let(mut d,mut w,p,b,o,_)=ordered_graph(false);
 w.nodes.iter_mut().find(|n|n.primitive_source.is_some()).unwrap().primitive_source.as_mut().unwrap().dimensions=[204.8;3];
 let ext=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=ext.id.clone();ext.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
 let mut chip=wf::new_node(&w,"fracture_chip");let cid=chip.id.clone();chip.modeling=Some(Settings::StoneModifier{step:Step::FractureChip{id:cid.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});w.nodes.push(chip);
 wf::connect_in_document(&d,&mut w,&cid,0,Some(wf::Link{node:eid.clone(),port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:cid.clone(),port:"Geometry".into()})).unwrap();
 w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:1.5,segments:4,profile:None,bypass:false}});
 w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec([90.,5.],[15.,10.]));
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();let terminal=mesh(&d,&owner.asset);
 let mut sm=wf::new_node(&w,"smooth_subdivision");sm.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=sm.id.clone();w.nodes.push(sm);
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b.clone(),port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let smooth=mesh(&d,&owner.asset);assert!(closed(&smooth.1));assert!(smooth.1.len()>terminal.1.len());
 let recipe=geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap();assert!(matches!(recipe,Geometry::MeshModifiers(_)));
 let evaluated=geometry::evaluate(&d,recipe,t()).unwrap();for id in [&eid,&cid,&b]{assert!(evaluated.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|q|&q.0==id)));}
 let mut changed=d.clone();w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec([60.,25.],[25.,60.]));wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_ne!(mesh(&changed,&owner.asset),smooth);assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 println!("Actual inward post-chip {} → Smooth {} triangles, source ancestry and live editable profile",terminal.1.len(),smooth.1.len());
}

#[test]
#[ignore="native GPU lease required"]
fn actual_gpu_r68_decorative_profile_raw_recovered_caps_and_post_chip_live_edits(){
 use af::quad_model::{Face,CapTransform};
 for case in 0..4 {
  let in_3d=case==1;let(mut d,mut w,p,b,o,profile)=if case<2{graph(in_3d)}else{ordered_graph(false)};
  if case>=2{
   w.nodes.iter_mut().find(|n|n.primitive_source.is_some()).unwrap().primitive_source.as_mut().unwrap().dimensions=[204.8;3];
   let ext=w.nodes.iter_mut().find(|n|n.kind=="extrude_face").unwrap();let eid=ext.id.clone();
   if case==2{
    ext.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:107.27539825439453,scale:0.6785311996936798,roll:0.},CapTransform::identity(Face::Left,76.98649406433105)]});
    let mut n=wf::new_node(&w,"extrude_face");let nid=n.id.clone();n.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Left]),caps:vec![CapTransform{face:Face::Left,distance:110.2482738494873,scale:0.6516153551638126,roll:0.}]});w.nodes.push(n);
    wf::connect_in_document(&d,&mut w,&nid,0,Some(wf::Link{node:eid,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:nid,port:"Geometry".into()})).unwrap();
   }else{
    ext.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
    let mut n=wf::new_node(&w,"fracture_chip");let nid=n.id.clone();n.modeling=Some(Settings::StoneModifier{step:Step::FractureChip{id:nid.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});w.nodes.push(n);
    wf::connect_in_document(&d,&mut w,&nid,0,Some(wf::Link{node:eid,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&b,0,Some(wf::Link{node:nid,port:"Geometry".into()})).unwrap();
   }
   w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:if case==2{5.}else{1.5},segments:if case==2{3}else{4},profile:None,bypass:false}});
   let mut sm=wf::new_node(&w,"smooth_subdivision");sm.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let sid=sm.id.clone();w.nodes.push(sm);
   wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:b,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&o,0,Some(wf::Link{node:sid,port:"Geometry".into()})).unwrap();
  }
  wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  let(mut d,_)=af::live_geometry_output::create(&d,&w.id,&o).unwrap();let owner=af::live_geometry_output::owner(&d,&w.id,&o).unwrap();
  d.composition_mut().width=400;d.composition_mut().height=320;for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[200.,160.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,30.,15.];l.object_transform.as_mut().unwrap().scale=[0.65;3];
  let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
  let before=render(&d);assert!(before.pixels.iter().any(|p|p[3]>0.5));
  let original=d.clone();let edit=|d:&mut Document,w:&mut wf::Workflow,a,c|{if in_3d{af::curve3d::store(d,&profile,inward_guide(a,c)).unwrap();}else{w.nodes.iter_mut().find(|n|n.id==p).unwrap().curve_profile=Some(inward_spec(a,c));wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}};
  edit(&mut d,&mut w,[90.,5.],[15.,10.]);let after=render(&d);let count=after.pixels.iter().zip(&before.pixels).filter(|(a,b)|a!=b).count();assert!(count>0,"case {case} actual geometry render changed");assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,after.pixels);assert_eq!(af::live_geometry_output::owner(&d,&w.id,&o),Some(owner));
  let mut session=af::session::Session::new(original.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(render(session.document()).pixels,before.pixels);session.redo(session.revision()).unwrap();assert_eq!(render(session.document()).pixels,after.pixels);
  println!("Decorative profile native case {case} changed {count} GPU pixels; same owner/reopen/Undo/Redo exact");
  if let Some(dir)=std::env::var_os("AF_R68_DECORATIVE_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("before",&before),("after",&after)]{std::fs::write(dir.join(format!("case-{case}-{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
 }
}
