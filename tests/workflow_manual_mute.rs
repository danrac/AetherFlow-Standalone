use aetherflow_headless::{document::{Document,Time},editor,workflows as wf,render,session::{Session,Command},geometry,stone_modifiers::{Source,Stack,Step},modeling_nodes,storage};
fn link(node:&str,port:&str)->Option<wf::Link>{Some(wf::Link{node:node.into(),port:port.into()})}
fn fixture()->(Document,wf::Workflow,String,String,String){
 let mut d=editor::blank();editor::materialize_sources(&mut d).unwrap();
 let mut w=wf::new_workflow("manual-mute","Manual mute");w.width=64;w.height=48;
 let mut n=wf::new_node(&w,"object");wf::bind(&d,&mut n,&d.assets[0].id).unwrap();let src=n.id.clone();w.nodes.push(n);
 let mut effect=wf::new_node(&w,"effect:invert");effect.inputs=vec![link(&src,"Image")];let fx=effect.id.clone();w.nodes.push(effect);
 let mut sink=wf::new_node(&w,"image_output");sink.inputs=vec![link(&fx,"Image")];let out=sink.id.clone();w.nodes.push(sink);
 (d,w,src,fx,out)
}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
fn pixels(d:&Document,w:&wf::Workflow,n:&str)->Vec<u8>{render::rgba8(&wf::evaluate_image_branch(d,w,n,"Image",Time::new(0,1).unwrap()).unwrap())}
#[test]
fn ordinary_node_manual_mute_image_native_cpu_exact_undo_reopen(){
 let(mut d,mut w,src,fx,out)=fixture();store(&mut d,&w);
 assert!(!d.required_features.iter().any(|f|f==wf::MANUAL_MUTE_FEATURE));
 assert!(!String::from_utf8(d.serialize().unwrap()).unwrap().contains("\"muted\":"));
 let base=pixels(&d,&w,&src);let active=pixels(&d,&w,&fx);assert_ne!(base,active);
 let before=d.clone();let authored=w.nodes[1].clone();
 w.nodes[1].muted=true;store(&mut d,&w);d.validate().unwrap();
 assert!(d.required_features.iter().any(|f|f==wf::MANUAL_MUTE_FEATURE));
 let mut expected=authored.clone();expected.muted=true;assert_eq!(wf::read(&d).unwrap().workflows[0].nodes[1],expected);
 assert_eq!(pixels(&d,&w,&fx),base);let comp=wf::build(&d,&w,&out).unwrap().0;assert_eq!(render::rgba8(&render::at_frame(&comp,0).unwrap()),base);
 let path=std::env::temp_dir().join(format!("manual-mute-{}.afp",std::process::id()));std::fs::write(&path,d.serialize().unwrap()).unwrap();let reopened=storage::open(&path).unwrap();std::fs::remove_file(path).unwrap();assert_eq!(reopened,d);assert_eq!(pixels(&reopened,&wf::read(&reopened).unwrap().workflows[0],&fx),base);
 let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
 w.nodes[1].muted=false;store(&mut d,&w);assert_eq!(pixels(&d,&w,&fx),active);assert_eq!(w.nodes[1],authored);
 // A muted source or sink is explicit, not a transparent/stale picture.
 w.nodes[0].muted=true;store(&mut d,&w);assert!(wf::build(&d,&w,&out).unwrap_err().contains("muted"));
 w.nodes[0].muted=false;w.nodes[2].muted=true;store(&mut d,&w);assert!(wf::build(&d,&w,&out).unwrap_err().contains("muted"));
}
#[test]
fn timeline_bridge_mute_refreshes_actual_pixels_without_relinking(){
 let(mut d,mut w,src,fx,_)=fixture();let composition=d.composition().id.clone();
 let mut target=wf::new_node(&w,"composition");wf::bind(&d,&mut target,&composition).unwrap();let target_id=target.id.clone();w.nodes.push(target);
 store(&mut d,&w);d=wf::connect_timeline_input(&d,&w.id,&target_id,0,&fx,"Image").unwrap();
 let active=render::rgba8(&render::at_frame(&d,0).unwrap());let bridge=wf::timeline_bridges(&d).unwrap().bridges[0].clone();
 w=wf::read(&d).unwrap().workflows.remove(0);w.nodes.iter_mut().find(|n|n.id==fx).unwrap().muted=true;store(&mut d,&w);d.validate().unwrap();
 let muted=render::rgba8(&render::at_frame(&d,0).unwrap());assert_ne!(active,muted);let current=wf::timeline_bridges(&d).unwrap().bridges[0].clone();assert_eq!(current.connection_id,bridge.connection_id);assert_eq!(current.layer_id,bridge.layer_id);assert_ne!(current.source_fingerprint,bridge.source_fingerprint);
 let stored=d.clone();w.nodes.iter_mut().find(|n|n.id==src).unwrap().muted=true;
 assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).is_err());assert_eq!(d,stored,"invalid attached source mute must not leave stale cached pixels");
}
#[test]
fn attached_stone_unary_mute_preserves_recipe_and_refuses_missing_topology(){
 let (mut d,shape,_)=aetherflow_headless::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[220.,150.]).unwrap();
 let (mut d,mesh)=geometry::add_recipe(&d,geometry::Geometry::StoneModifiers(Stack{source:Source::Profile{shape,depth:65.},steps:vec![Step::chip(),Step::bevel()]})).unwrap();editor::materialize_sources(&mut d).unwrap();
 let asset=d.composition().layers.iter().find(|l|l.id==mesh).unwrap().source.clone().unwrap();
 let (mut d,id)=modeling_nodes::attach_source_graph(&d,&asset).unwrap();
 let mut book=wf::read(&d).unwrap();let wi=book.workflows.iter().position(|w|w.id==id).unwrap();
 let chip=book.workflows[wi].nodes.iter().position(|n|n.kind=="fracture_chip").unwrap();
 let bevel=book.workflows[wi].nodes.iter().position(|n|n.kind=="edge_bevel").unwrap();
 let original=book.workflows[wi].nodes[chip].clone();
 book.workflows[wi].nodes[chip].muted=true;wf::store(&mut d,&book).unwrap();d.validate().unwrap();
 let Some(geometry::Geometry::StoneModifiers(stack))=d.assets.iter().find(|a|a.id==asset).and_then(geometry::recipe)else{panic!()};
 assert_eq!(stack.steps.len(),2);assert_eq!(stack.steps[1].id(),book.workflows[wi].nodes[bevel].id);assert_eq!(serde_json::to_value(&stack.steps[0]).unwrap()["bypass"],true);
 let mut expected=original;expected.muted=true;assert_eq!(wf::read(&d).unwrap().workflows[wi].nodes[chip],expected);
 book.workflows[wi].nodes[bevel].muted=true;wf::store(&mut d,&book).unwrap();d.validate().unwrap();
 let Some(geometry::Geometry::StoneModifiers(stack))=d.assets.iter().find(|a|a.id==asset).and_then(geometry::recipe)else{panic!()};
 assert!(stack.steps.iter().all(|s|serde_json::to_value(s).unwrap()["bypass"]==true));
 let current=d.clone();let source=book.workflows[wi].nodes.iter().position(|n|n.kind=="object").unwrap();book.workflows[wi].nodes[source].muted=true;
 assert!(wf::store(&mut d,&book).is_err(),"attached source cannot provide valid native geometry");assert_eq!(d,current);
}
#[test]
fn inactive_multi_input_and_motion_ports_never_fake_a_value(){
 let(mut d,mut w,src,fx,out)=fixture();let mut composite=wf::new_node(&w,"composite");composite.inputs=vec![link(&src,"Image"),link(&fx,"Image")];composite.muted=true;let multi=composite.id.clone();w.nodes.push(composite);
 w.nodes.iter_mut().find(|n|n.id==out).unwrap().inputs[0]=link(&multi,"Image");store(&mut d,&w);
 assert!(wf::build(&d,&w,&out).unwrap_err().contains("muted"));
 let mut motion=wf::new_node(&w,"animation_sine");motion.muted=true;motion.inputs=vec![link(&src,"Layer")];let m=motion.id.clone();w.nodes.push(motion);
 assert!(!wf::source_has_port(w.nodes.last().unwrap(),"Geometry"));
 w.nodes.iter_mut().find(|n|n.id==out).unwrap().inputs[0]=link(&m,"Layer");store(&mut d,&w);
 assert_eq!(pixels(&d,&w,&m),pixels(&d,&w,&src),"muted unary layer motion is exact input, not generated Motion output");
}
#[test]
fn direct_motion_owner_manual_mute_removes_only_owned_operation(){
 let mut d=editor::demo();editor::materialize_sources(&mut d).unwrap();let comp=d.composition().id.clone();let layer="solid-red";
 let mut w=wf::new_workflow("mute-motion-owner","Native Motion owner");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&comp).unwrap();wf::bind_object_layer(&d,&mut n,Some(layer)).unwrap();let target=n.id.clone();w.nodes.push(n);
 let mut m=wf::new_node(&w,"animation_sine");m.motion.as_mut().unwrap().amplitude=20.;let motion=m.id.clone();w.nodes.push(m);
 let slot=wf::inputs(&w.nodes[0]).iter().position(|p|*p=="Position X").unwrap();
 wf::connect_in_document(&d,&mut w,&target,slot,link(&motion,"Motion")).unwrap();store(&mut d,&w);
 assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().animation_nodes.len(),1);
 let authored=w.nodes[1].motion.clone();
 w.nodes[1].muted=true;store(&mut d,&w);d.validate().unwrap();
 assert!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().animation_nodes.is_empty());
 assert_eq!(wf::read(&d).unwrap().workflows[0].nodes[1].motion,authored);
 let mut output=wf::new_node(&w,"image_output");output.inputs[0]=link(&target,"Layer");let out=output.id.clone();w.nodes.push(output);
 let built=wf::build(&d,&w,&out).unwrap().0;assert!(built.composition().layers.iter().all(|l|l.animation_nodes.is_empty()));
 w.nodes[1].muted=false;store(&mut d,&w);d.validate().unwrap();
 assert_eq!(d.composition().layers.iter().find(|l|l.id==layer).unwrap().animation_nodes.len(),1);
}
#[test]
fn muted_explicit_host_outputs_never_execute_or_reuse_saved_value(){
 let mut d=editor::blank();let mut w=wf::new_workflow("muted-host","Inactive host nodes");
 let mut gen=wf::new_node(&w,"image_generate");gen.muted=true;let gen_id=gen.id.clone();w.nodes.push(gen);
 let mut agent=wf::new_node(&w,"agent");agent.muted=true;let agent_id=agent.id.clone();w.nodes.push(agent);
 let mut caption=wf::new_node(&w,"captions");caption.muted=true;let caption_id=caption.id.clone();w.nodes.push(caption);
 store(&mut d,&w);
 assert!(aetherflow_headless::generation::workflow_settings(&d,&w.id,&gen_id).unwrap_err().contains("muted"));
 assert!(aetherflow_headless::agents::nodes::resolve(&Session::new(d.clone()).unwrap(),&w,&agent_id,&Default::default()).unwrap_err().contains("muted"));
 assert!(aetherflow_headless::caption_graph::evaluate(&d,&w,&caption_id).unwrap_err().contains("muted"));
}
#[test]
#[ignore="exclusive native Metal"]
fn visible_node_mute_reuses_exact_native_image_pixels_all_precisions(){
    let stock=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());
    aetherflow_headless::plugin_api::configure_external_effects(stock,std::collections::BTreeSet::from(["studio.aetherflow.invert".into()])).unwrap();
    for depth in [8,16,32]{
        let(mut d,mut w,src,fx,_out)=fixture();aetherflow_headless::precision::set(&mut d,depth).unwrap();store(&mut d,&w);
        let read=|d:&Document,w:&wf::Workflow,node:&str|wf::evaluate_image_branch_gpu_cancelable(d,w,node,"Image",Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels;
        let source=read(&d,&w,&src);let active=read(&d,&w,&fx);
        assert!(source.iter().any(|p|p[3]>0.1)&&source!=active,"actual nonblank invert at {depth}bpc");
        let original=w.nodes[1].clone();
        w.nodes[1].muted=true;store(&mut d,&w);assert_eq!(read(&d,&w,&fx),source);
        assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
        w.nodes[1].muted=false;store(&mut d,&w);assert_eq!(w.nodes[1],original);assert_eq!(read(&d,&w,&fx),active);
    }
}
