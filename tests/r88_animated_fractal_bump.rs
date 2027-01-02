// Actual native shader graph authoring and exclusive GPU witness.
use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,session::{Session,Command},surface_bump::Settings};
fn fixture()->(Document,String,String,String){
 let(mut d,cube)=af::starter::default_cube().unwrap();af::precision::set(&mut d,32).unwrap();
 let c=d.composition_mut();c.width=320;c.height=240;
 let l=c.layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[1.1,0.9,0.08];
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:0.,pitch:0.,distance:700.,focal:Some(600.),..Default::default()}).unwrap();
 let light=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();light.object_transform.as_mut().unwrap().rotation=[0.,50.,0.];light.light.as_mut().unwrap().intensity=2.;
 af::editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;q.direct_lights=true;}
 let mut w=wf::new_workflow("surface-bump","Live Pitting Bump");w.width=256;w.height=256;
 let mut n=wf::new_node(&w,&format!("effect:{}",af::effects::FRACTAL_NOISE_ID));
 for(k,v)in [("fractal_type",13.),("tile_cells",16.),("seed",17.),("overflow",0.),("opacity",100.)]{n.effect.as_mut().unwrap().params.insert(k.into(),v);}
 let height=n.id.clone();w.nodes.push(n);
 let mut fine=wf::new_node(&w,&format!("effect:{}",af::effects::FRACTAL_NOISE_ID));
 for(k,v)in[("fractal_type",9.),("tile_cells",12.),("seed",62.),("overflow",0.)]{fine.effect.as_mut().unwrap().params.insert(k.into(),v);}
 let fid=fine.id.clone();w.nodes.push(fine);let mut maps=wf::new_node(&w,"texture_maps");maps.maps.as_mut().unwrap().normal_strength=1.2;let nid=maps.id.clone();w.nodes.push(maps);
 let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&cube)).unwrap();let oid=obj.id.clone();w.nodes.push(obj);
 let mut material=wf::new_node(&w,"material");let surf=material.material.as_mut().unwrap();surf.enabled=true;surf.model=af::lighting::Model::MetallicRoughness;surf.color=[0.48;3];surf.roughness=0.42;surf.maps.bump=Some(Settings{distance:2.,..Default::default()});
 let mid=material.id.clone();w.nodes.push(material);let set=wf::new_node(&w,"set_material");let sid=set.id.clone();w.nodes.push(set);let out=wf::new_node(&w,"geometry_output");let output=out.id.clone();w.nodes.push(out);
 for(to,i,from,port)in[(&nid,0,&fid,"Image"),(&mid,1,&nid,"Normal"),(&mid,5,&height,"Image"),(&sid,0,&oid,"Geometry"),(&sid,1,&mid,"Material"),(&output,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 d=af::geometry_material::apply_direct(&d,&w.id,&output).unwrap();d.validate().unwrap();
 (d,cube,mid,height)
}
fn edit(d:&Document,mid:&str,b:Option<Settings>)->Document{let mut next=d.clone();let mut book=wf::read(d).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().maps.bump=b;wf::store(&mut next,&book).unwrap();next}
#[test]
fn native_graph_bump_roundtrip_dormant_and_undo(){
 let(d,cube,mid,_)=fixture();let active=af::lighting::surface(&d,&cube).unwrap();assert!(active.maps.active_bump().is_some()&&active.maps.has_height_source());assert_eq!(active.maps.displacement,0.);
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let off=edit(&d,&mid,None);assert!(af::lighting::surface(&off,&cube).unwrap().maps.active_bump().is_none());
 assert_eq!(d.composition().layers,off.composition().layers);
 let disabled=edit(&d,&mid,Some(Settings{enabled:false,distance:2.,..Default::default()}));
 let stored=wf::read(&disabled).unwrap().workflows[0].nodes.iter().find(|n|n.id==mid).unwrap().material.as_ref().unwrap().maps.bump.unwrap();
 assert!(!stored.enabled);assert_eq!(stored.distance,2.);assert!(af::lighting::surface(&disabled,&cube).unwrap().maps.active_bump().is_none());
 assert_eq!(Document::parse(&disabled.serialize().unwrap()).unwrap(),disabled);
 let mut disconnected=d.clone();let mut book=wf::read(&disconnected).unwrap();wf::connect_in_document(&disconnected,&mut book.workflows[0],&mid,5,None).unwrap();wf::store(&mut disconnected,&book).unwrap();assert!(af::lighting::surface(&disconnected,&cube).unwrap().maps.active_bump().is_none());assert!(book.workflows[0].nodes.iter().find(|n|n.id==mid).unwrap().material.as_ref().unwrap().maps.bump.is_some());
 let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:off}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}
#[test]
#[ignore="exclusive GPU; exact stock Pitting package"]
fn native_pitting_shader_normal_changes_under_moving_light_and_zero_exact(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());
 af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 let(d,cube,mid,_)=fixture();let neutral=edit(&d,&mid,None);let zero=edit(&d,&mid,Some(Settings{strength:0.,..Default::default()}));
 let read=|d:&Document|{af::gpu_scene::take_used();let i=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());i};
 let a=read(&neutral);assert_eq!(a.pixels,read(&zero).pixels);let disabled=edit(&d,&mid,Some(Settings{enabled:false,distance:2.,..Default::default()}));assert_eq!(a.pixels,read(&disabled).pixels);let b=read(&d);
 assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.005)).count()>100);
 let inverted=edit(&d,&mid,Some(Settings{distance:2.,invert:true,..Default::default()}));assert_ne!(b.pixels,read(&inverted).pixels);
 let mut no_normal=d.clone();let mut book=wf::read(&no_normal).unwrap();wf::connect_in_document(&no_normal,&mut book.workflows[0],&mid,1,None).unwrap();wf::store(&mut no_normal,&book).unwrap();
 assert!(af::lighting::surface(&no_normal,&cube).unwrap().maps.active_bump().is_some());assert_ne!(b.pixels,read(&no_normal).pixels,"actual prior Normal must still contribute independently");
 let mut moved=d.clone();let l=moved.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().rotation=[0.,-50.,0.];
 assert_ne!(b.pixels,read(&moved).pixels);assert_eq!(d.composition().layers.iter().find(|l|l.id==cube),moved.composition().layers.iter().find(|l|l.id==cube));
}
#[test]
#[ignore="exclusive native GPU; off-camera reflection witness"]
fn native_offcamera_bump_changes_reflection_only(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());
 af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 let mut d=af::editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 let(mut d,target)=af::primitives::add(&d,"cube").unwrap();let(mut d,mirror)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale,rotation)in[(&target,[305.,72.,200.],[0.45;3],[0.,90.,0.]),(&mirror,[128.,72.,0.],[3.,3.,0.01],[0.;3])]{
  let p=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap().object_transform.as_mut().unwrap();p.position=pos;p.scale=scale;p.rotation=rotation;
 }
 let light=af::lighting::Light{ambient:0.01,intensity:0.,fill:None,..Default::default()};
 af::lighting::set(&mut d,&mirror,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,metallic:1.,color:[0.9;3],roughness:0.04,..Default::default()},light.clone()).unwrap();
 af::lighting::set(&mut d,&target,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,color:[0.55,0.18,0.1],roughness:0.5,..Default::default()},light).unwrap();
 let(mut d,lid)=af::scene_lights::create(&d,af::scene_lights::Kind::Point).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[235.,72.,200.];l.light.as_mut().unwrap().intensity=4.;l.light.as_mut().unwrap().distance=100.;
 af::editor::feature(&mut d,"render-engine-properties.v1");af::editor::feature(&mut d,af::scene_render_settings::MAPPED_SECONDARY_FEATURE);
 let q=&mut d.composition_mut().render_engine.final_render;q.direct_lights=true;q.direct_shadows=false;q.geometry_ao=false;q.diffuse_bounce=false;q.environment_diffuse=false;q.environment_reflections=false;q.mapped_secondary=true;q.scene_reflections=true;
 let mut w=wf::new_workflow("surface-bump-secondary","Off-camera reflected Bump");w.width=128;w.height=128;
 let mut n=wf::new_node(&w,&format!("effect:{}",af::effects::FRACTAL_NOISE_ID));for(k,v)in [("fractal_type",13.),("tile_cells",8.),("seed",17.),("overflow",0.),("opacity",100.)]{n.effect.as_mut().unwrap().params.insert(k.into(),v);}
 let height=n.id.clone();w.nodes.push(n);let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&target)).unwrap();let oid=obj.id.clone();w.nodes.push(obj);
 let mut mat=wf::new_node(&w,"material");let s=mat.material.as_mut().unwrap();s.enabled=true;s.model=af::lighting::Model::MetallicRoughness;s.color=[0.55,0.18,0.1];s.roughness=0.5;s.maps.bump=Some(Settings{distance:2.,..Default::default()});let mid=mat.id.clone();w.nodes.push(mat);
 let n=wf::new_node(&w,"set_material");let sid=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 for(to,i,from,port)in[(&mid,5,&height,"Image"),(&sid,0,&oid,"Geometry"),(&sid,1,&mid,"Material"),(&out,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=af::geometry_material::apply_direct(&d,&w.id,&out).unwrap();
 let off=edit(&d,&mid,Some(Settings{strength:0.,..Default::default()}));let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let active=draw(&d);let neutral=draw(&off);
 let delta=active.pixels.iter().zip(&neutral.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();
 let mut no_a=d.clone();let mut no_b=off.clone();no_a.composition_mut().render_engine.final_render.scene_reflections=false;no_b.composition_mut().render_engine.final_render.scene_reflections=false;
 assert_eq!(draw(&no_a).pixels,draw(&no_b).pixels,"off-camera target must not be visible directly");assert!(delta>20,"actual reflected bump changed {delta} pixels");
 assert_eq!(active.pixels,draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels);
}

#[test]
fn actual_animated_fractal_native_bump_direct_and_live_source(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());
 af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 let(d,cube,mid,height)=fixture();
 let draw=|doc:&Document,i:i64|{af::gpu_scene::take_used();let out=af::render::at_time_gpu_cancelable(doc,Time::new(i,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());out};
 let mut rate=d.clone();let mut b=wf::read(&rate).unwrap();let w=&mut b.workflows[0];w.frames=72;w.fps=24;
 let n=w.nodes.iter_mut().find(|n|n.id==height).unwrap();n.effect.as_mut().unwrap().params.insert("evolution_rate".into(),90.);
 wf::store(&mut rate,&b).unwrap();rate.validate().unwrap();
 for variant in [&rate]{
   let frames:Vec<_>=(0..3).map(|i|draw(variant,i)).collect();
   assert_ne!(frames[0].pixels,frames[1].pixels);assert_ne!(frames[1].pixels,frames[2].pixels);
   assert!(frames[0].pixels.iter().zip(&frames[2].pixels).all(|(a,b)|a[3]==b[3]),"shader bump must not change true geometry coverage");
   let off=edit(variant,&mid,None);assert_eq!(draw(&off,0).pixels,draw(&off,2).pixels,"only bump changes over time");
   for i in [2,0,1]{assert_eq!(draw(variant,i).pixels,frames[i as usize].pixels);}
 }
 println!("Existing direct native Fractal evolution-rate Bump across 3 frames exact backward seeks, no geometry coverage change");
 if std::env::var_os("AF_EXISTING_DIRECT_ONLY").is_some(){return;}
 let mut keyed=rate.clone();let mut book=wf::read(&keyed).unwrap();let w=&mut book.workflows[0];let e=w.nodes.iter_mut().find(|n|n.id==height).unwrap().effect.as_mut().unwrap();e.params.insert("evolution_rate".into(),0.);
 e.animation.insert("evolution".into(),af::document::Track{property:"evolution".into(),interpolation:"linear".into(),keys:[0.,90.,180.].into_iter().enumerate().map(|(i,v)|af::document::Key{time:Time::new(i as i64,1).unwrap(),value:serde_json::json!(v),tangents:None}).collect()});
 let animated=e.clone();wf::store(&mut keyed,&book).unwrap();keyed.validate().unwrap();
 let mut comp=keyed.clone();let mut source=af::editor::blank().compositions.remove(0);source.id="animated-fractal-comp".into();source.name="Animated Fractal source comp".into();source.width=256;source.height=256;source.duration=Time::new(3,1).unwrap();source.layer_order.clear();source.layers.clear();
 let mut l=af::creative::solid("animated-fractal-layer".into(),"Live animated noise".into(),[256.,256.],[0.,0.],[1.;4],None);l.effects.push(animated);source.layer_order.push(l.id.clone());source.layers.push(l);comp.compositions.push(source);for f in ["composition-instances.v1","transform-2d.v1","color-effects.v1","image-effects.v1"]{af::editor::feature(&mut comp,f);}
 let mut book=wf::read(&comp).unwrap();let w=&mut book.workflows[0];let mut n=wf::new_node(w,"composition");wf::bind(&comp,&mut n,"animated-fractal-comp").unwrap();n.id=height.clone();let index=w.nodes.iter().position(|n|n.id==height).unwrap();w.nodes[index]=n;wf::store(&mut comp,&book).unwrap();comp.validate().unwrap();
 assert!(af::lighting::surface(&comp,&cube).unwrap().maps.active_bump().is_some());
 // The native Composition Input always owns one empty timeline socket.
 let verified=wf::read(&comp).unwrap();let w=&verified.workflows[0];let source=w.nodes.iter().find(|n|n.id==height).unwrap();assert_eq!(source.timeline_inputs,vec![None]);
 let other=w.nodes.iter().find(|n|n.kind=="effect"&&n.id!=height).unwrap();
 assert!(wf::connect_timeline_input(&comp,&w.id,&height,0,&other.id,"Image").is_err(),"a real connected timeline source must not enter the certified one-solid Bump path");
 for variant in [&keyed,&comp]{
   let frames:Vec<_>=(0..3).map(|i|draw(variant,i)).collect();assert_ne!(frames[0].pixels,frames[1].pixels);assert_ne!(frames[1].pixels,frames[2].pixels);assert!(frames[0].pixels.iter().zip(&frames[2].pixels).all(|(a,b)|a[3]==b[3]));
   let off=edit(variant,&mid,None);assert_eq!(draw(&off,0).pixels,draw(&off,2).pixels);
   let reopen=Document::parse(&variant.serialize().unwrap()).unwrap();for i in [2,0,1]{assert_eq!(draw(&reopen,i).pixels,frames[i as usize].pixels);}
 }
 let mut invalid=comp.clone();invalid.compositions.iter_mut().find(|c|c.id=="animated-fractal-comp").unwrap().layers[0].opacity=0.5;assert!(invalid.validate().is_err(),"partly transparent bump source must refuse");
 let mut invalid=comp.clone();invalid.compositions.iter_mut().find(|c|c.id=="animated-fractal-comp").unwrap().duration=Time::new(1,1).unwrap();assert!(invalid.validate().is_err(),"shorter bump source must refuse");
 println!("Keyed direct and native live composition Fractal Bump actual3-frame/reopen/seek, alpha and short source refusal");
}
