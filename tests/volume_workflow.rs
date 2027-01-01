use aetherflow_headless::{editor,workflows as wf,volume_graph as vg,node_graph};
use aetherflow_headless::document::Time;
fn authored()->(aetherflow_headless::document::Document,wf::Workflow,String){
 let mut doc=editor::blank();let mut w=wf::new_workflow("volume-proof","Native volume");
 w.width=160;w.height=96;w.fps=24;w.frames=48;
 let mut f=wf::new_node(&w,vg::FIELD);
 assert_eq!(wf::outputs(&f),vec!["Volume"]);assert!(wf::inputs(&f).is_empty());
 let e=f.effect.as_mut().unwrap();e.params.insert("source_shape".into(),3.);e.params.insert("source".into(),0.75);e.params.insert("ambient".into(),0.55);
 let fid=f.id.clone();w.nodes.push(f);
 let r=wf::new_node(&w,vg::RENDER);let rid=r.id.clone();assert_eq!(wf::inputs(&r),vec!["Volume"]);assert_eq!(wf::outputs(&r),vec!["Image"]);w.nodes.push(r);
 wf::connect(&mut w,&rid,0,Some(wf::Link{node:fid,port:"Volume".into()})).unwrap();
 let o=wf::new_node(&w,"image_output");let oid=o.id.clone();w.nodes.push(o);wf::connect(&mut w,&oid,0,Some(wf::Link{node:rid,port:"Image".into()})).unwrap();
 let b=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(&mut doc,&b).unwrap();doc.validate().unwrap();
 (doc,w,oid)
}
#[test]fn typed_volume_graph_lowers_actual_native_density_and_roundtrips(){
 let (doc,w,oid)=authored();assert!(doc.required_features.iter().any(|f|f==vg::FEATURE));
 let bytes=serde_json::to_vec(&doc).unwrap();let restored:aetherflow_headless::document::Document=serde_json::from_slice(&bytes).unwrap();restored.validate().unwrap();
 assert_eq!(wf::read(&restored).unwrap().workflows[0],w);
 let (preview,id)=wf::build_preview(&restored,&w,&oid).unwrap();preview.validate().unwrap();
 let g=node_graph::get_for_composition(&preview,&id).unwrap();
 let e=g.nodes.iter().find_map(|n|n.effect.as_ref()).unwrap();assert_eq!(e.kind,"density3d");assert_eq!(e.params["source_shape"],3.);
 assert_eq!(wf::read(&preview).unwrap().workflows[0],w);
 assert!(wf::build(&doc,&w,&oid).is_err()); // no false persistent publication
 let mut bad=w.clone();let r=bad.nodes[1].id.clone();let f=bad.nodes[0].id.clone();
 assert!(wf::connect(&mut bad,&r,0,Some(wf::Link{node:f,port:"Image".into()})).is_err());
 let mut disconnected=w.clone();wf::connect(&mut disconnected,&r,0,None).unwrap();assert!(wf::build_preview(&doc,&disconnected,&oid).is_err());
}
#[test]fn typed_native_gpu_fog_edit_time_and_legacy_smoke(){
 let (doc,w,oid)=authored();let (mut preview,id)=wf::build_preview(&doc,&w,&oid).unwrap();preview.active_composition=Some(id);
 let image=|d:&aetherflow_headless::document::Document,f:i64|aetherflow_headless::render::at_time_gpu_preview_cancelable(d,Time::new(f,24).unwrap(),1,&||false).unwrap().readback_image().unwrap().pixels;
 let a=image(&preview,0);assert!(a.iter().any(|p|p[3]>0.));assert!(a.iter().any(|p|p[3]<0.95));
 assert_eq!(a,image(&preview,0));assert_ne!(a,image(&preview,24));assert_eq!(a,image(&preview,0));
 let mut edited=w.clone();edited.nodes[0].effect.as_mut().unwrap().params.insert("seed".into(),31.);
 let (mut next,id)=wf::build_preview(&doc,&edited,&oid).unwrap();next.active_composition=Some(id);assert_ne!(a,image(&next,0));
 let mut smoke=w.clone();smoke.nodes[0].effect.as_mut().unwrap().params.insert("source_shape".into(),0.);
 let (mut next,id)=wf::build_preview(&doc,&smoke,&oid).unwrap();next.active_composition=Some(id);let b=image(&next,0);assert!(b.iter().any(|p|p[3]>0.));assert_ne!(a,b);
}
#[test]fn native_direct_volume_with_actual_opaque_geometry_clip(){
 use aetherflow_headless as af;
 let mut d=af::editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=160;c.height=96;
 let (mut d,cube)=af::primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();let k=l.size[0].min(l.size[1])*0.32;let t=l.object_transform.as_mut().unwrap();t.position=[80.,48.,30.];t.scale=[22./k,22./k,10./k];
 let (mut d,_light)=af::scene_lights::create(&d,af::scene_lights::Kind::Directional).unwrap();
 let mut volume=af::editor::blank().compositions.remove(0).layers.remove(0);volume.id=af::editor::unique_layer_id(&d);volume.name="Actual native volume".into();volume.source=None;volume.size=[160.,96.];volume.position=[0.,0.];volume.tracks.clear();
 let mut e=af::effects::new_effect("density3d");for(k,v)in [("source_shape",3.),("source",0.7),("ambient",0.3),("span",100.),("grid",0.),("steps",32.)]{e.params.insert(k.into(),v);}volume.effects=vec![e];let volume_id=volume.id.clone();
 d.composition_mut().layers.push(volume);d.composition_mut().layer_order.push(volume_id.clone());
 af::editor::feature(&mut d,"image-effects.v1");af::editor::feature(&mut d,"color-effects.v1");af::editor::feature(&mut d,vg::FEATURE);d.validate().unwrap();
 let img=|d:&af::document::Document|af::render::at_time_gpu_preview_cancelable(d,Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap().pixels;
 let off=img(&d);let e=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==volume_id).unwrap().effects[0];e.params.insert("depth_clip".into(),1.);let on=img(&d);assert_ne!(on,off);
 let e=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==volume_id).unwrap().effects[0];e.params.insert("depth_clip".into(),0.);assert_eq!(off,img(&d));
}
#[test]fn live_native_volume_owner_updates_same_layer_current_comp_and_detaches(){
 let (doc,w,_)=authored();let comp=doc.composition().id.clone();let out=w.nodes[1].id.clone();let layers=doc.composition().layers.len();
 let (mut live,o)=vg::create(&doc,&w.id,&out).unwrap();let exact=live.clone();editor::materialize_sources(&mut live).unwrap();assert_eq!(live.composition().layers.iter().find(|l|l.id==o.layer).unwrap().source.as_deref(),Some(o.asset.as_str()));assert_eq!(live.composition().layers.iter().find(|l|l.id==o.layer),exact.composition().layers.iter().find(|l|l.id==o.layer));assert_eq!(live.compositions.len(),doc.compositions.len());assert_eq!(o.composition,comp);assert_eq!(live.composition().layers.len(),layers+1);
 let (_,again)=vg::create(&live,&w.id,&out).unwrap();assert_eq!(again,o);
 let mut book=wf::read(&live).unwrap();book.workflows[0].nodes[0].effect.as_mut().unwrap().params.insert("source".into(),1.25);wf::store(&mut live,&book).unwrap();live.validate().unwrap();
 let layer=live.composition().layers.iter().find(|l|l.id==o.layer).unwrap();assert_eq!(layer.effects[0].params["source"],1.25);assert_eq!(layer.effects[0].params["depth_clip"],1.);
 let restore:aetherflow_headless::document::Document=serde_json::from_slice(&serde_json::to_vec(&live).unwrap()).unwrap();restore.validate().unwrap();assert_eq!(vg::owner(&restore,&w.id,&out),Some(o.clone()));
 let detached=vg::detach(&restore,&w.id,&out).unwrap();assert!(vg::owner(&detached,&w.id,&out).is_none());assert_eq!(detached.composition().layers.iter().find(|l|l.id==o.layer).unwrap(),layer);
}
