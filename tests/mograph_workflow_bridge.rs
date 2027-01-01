use aetherflow_headless as af;
use af::{document::{Document,Time,Key,Track},editor,mograph::{self,Source},mograph_workflow as mw,workflows as wf,render,session::{Session,Command}};
use serde_json::json;
fn t(n:i64,d:i64)->Time{Time::new(n,d).unwrap()}
fn fixture()->(Document,String,String){
 let mut d=editor::blank();let c=d.composition_mut();c.width=160;c.height=96;
 let src=&mut c.layers[0];src.visible=false;src.size=[12.,10.];src.position=[30.,25.];src.color_linear=[1.,0.25,0.1,1.];
 src.tracks.push(Track{property:"position".into(),interpolation:"linear".into(),keys:vec![Key{time:t(0,1),value:json!([30.,25.]),tangents:None},Key{time:t(1,1),value:json!([45.,42.]),tangents:None}]});
 let id=src.id.clone();editor::feature(&mut d,"linear-tracks.v1");
 let owner=mograph::create(&mut d,Source::Layer(id.clone())).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
 l.modifiers[1].values.insert("x".into(),25.);l.modifiers[1].values.insert("delay".into(),0.25);
 d.validate().unwrap();(d,id,owner)
}
#[test]
fn live_normal_workflow_typed_controller_delayed_native_render_matches(){
 let(d,_,owner)=fixture();let (authored,id)=mw::attach_template(&d,&owner).unwrap();let before=authored.serialize().unwrap();
 assert_eq!(authored.compositions,d.compositions);assert_eq!(authored.assets,d.assets);
 let w=wf::read(&authored).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
 let source=&w.nodes[0];assert_eq!(source.kind,"object");assert_eq!(source.object_layer.as_deref(),Some(owner.as_str()));assert!(wf::outputs(source).contains(&"Instances"));
 assert_eq!(w.nodes[1].inputs[0].as_ref().unwrap().port,"Instances");assert!(wf::build(&authored,&w,&w.nodes[3].id).is_err());
 let (built,_)=wf::build_preview(&authored,&w,&w.nodes[3].id).unwrap();
 assert_eq!(built.assets,authored.assets);assert_eq!(built.composition().layers.len(),2);
 for time in [t(0,1),t(1,4),t(1,2),t(3,4)]{
   let expected=render::at_time(&d,time).unwrap();let actual=render::at_time(&built,time).unwrap();
   assert!(expected.pixels.iter().any(|p|p[3]>0.));assert_eq!(actual.pixels,expected.pixels,"native delayed source at {}",time.seconds());
 }
 assert_eq!(authored.serialize().unwrap(),before);
 let (same,again)=mw::attach_template(&authored,&owner).unwrap();assert_eq!(again,id);assert_eq!(same,authored);
 let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:authored.clone()}]).unwrap();
 session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,authored);
}
#[test]
fn refuses_wrong_socket_and_stale_source(){
 let(d,_,owner)=fixture();let (authored,id)=mw::attach_template(&d,&owner).unwrap();
 let mut w=wf::read(&authored).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
 let node=w.nodes[1].id.clone();let source=w.nodes[0].id.clone();
 assert!(wf::connect(&mut w,&node,0,Some(wf::Link{node:source,port:"Layer".into()})).is_err());
 w.nodes[0].object_layer=Some("missing".into());assert!(wf::build_preview(&authored,&w,&w.nodes[3].id).is_err());
}
#[test]
fn explicit_chain_disconnect_and_live_source_key_update_preserve_authority(){
 let(d,src,owner)=fixture();let (mut authored,id)=mw::attach_template(&d,&owner).unwrap();
 let w=wf::read(&authored).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
 let end=w.nodes[3].id.clone();
 let before=render::at_time(&d,t(1,2)).unwrap();
 authored.composition_mut().layers.iter_mut().find(|l|l.id==src).unwrap().tracks[0].keys[1].value=json!([90.,60.]);
 let expected=render::at_time(&authored,t(1,2)).unwrap();
 let (built,_)=wf::build_preview(&authored,&w,&end).unwrap();
 assert_ne!(expected.pixels,before.pixels);
 assert_eq!(render::at_time(&built,t(1,2)).unwrap().pixels,expected.pixels);
 let ctrl=authored.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
 let mut chain=mograph::InstanceChain::legacy(&ctrl.modifiers).unwrap();
 chain.output=None;ctrl.modifiers[0].instance_chain=Some(chain.clone());
 editor::feature(&mut authored,mograph::INSTANCE_CHAIN_FEATURE);
 authored.validate().unwrap();
 let (built,_)=wf::build_preview(&authored,&w,&end).unwrap();
 let clone=built.composition().layers.iter().find(|l|mograph::source(l).is_some()).unwrap();
 assert_eq!(mograph::explicit_chain(clone),Some(&chain));
 assert!(render::at_time(&built,t(1,2)).unwrap().pixels.iter().all(|p|p[3]==0.));
}
#[test]
fn typed_mograph_can_share_real_layer_stack_with_ordinary_object_layer(){
 let(mut d,src,owner)=fixture();let id=editor::unique_layer_id(&d);
 let mut second=d.composition().layers.iter().find(|l|l.id==src).unwrap().clone();
 second.id=id.clone();second.visible=true;second.name="Ordinary image layer".into();second.position=[130.,70.];second.color_linear=[0.1,0.9,0.2,1.];second.tracks.clear();
 d.composition_mut().layer_order.push(id.clone());d.composition_mut().layers.push(second);
 d.validate().unwrap();
 let(authored,wid)=mw::attach_template(&d,&owner).unwrap();
 let mut w=wf::read(&authored).unwrap().workflows.into_iter().find(|w|w.id==wid).unwrap();
 let mut object=wf::new_node(&w,"object_layer");
 wf::bind(&authored,&mut object,&authored.composition().id).unwrap();wf::bind_object_layer(&authored,&mut object,Some(&id)).unwrap();
 assert!(!wf::outputs(&object).contains(&"Instances"));
 let second_link=wf::Link{node:object.id.clone(),port:"Layer".into()};w.nodes.push(object);
 w.nodes[2].inputs.push(Some(second_link));
 let (built,_)=wf::build_preview(&authored,&w,&w.nodes[3].id).unwrap();
 let expected=render::at_time(&d,t(1,2)).unwrap();let actual=render::at_time(&built,t(1,2)).unwrap();
 assert_eq!(actual.pixels,expected.pixels);
}
