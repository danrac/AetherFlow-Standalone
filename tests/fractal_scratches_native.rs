use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,session::{Command,Session}};
const ID:&str="com.aetherflow.builtin.fractal-noise";
fn fixture()->(Document,wf::Workflow,String){
 let mut d=af::editor::blank();af::precision::set(&mut d,32).unwrap();let mut w=wf::new_workflow("native-scratches","Native scratches");
 w.width=256;w.height=384;w.fps=24;w.frames=120;
 let mut n=wf::new_node(&w,&format!("effect:{ID}"));let e=n.effect.as_mut().unwrap();
 assert!(e.params.keys().all(|k|!k.starts_with("scratch_")));
 for(k,v)in[("fractal_type",15.),("tile_cells",6.),("seed",17.),("overflow",0.)]{e.params.insert(k.into(),v);}
 let id=n.id.clone();w.nodes.push(n);(d,w,id)
}
fn configure(){let path=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&path,std::collections::BTreeSet::from([ID.to_owned()])).unwrap();}
fn set(w:&mut wf::Workflow,k:&str,v:f64){w.nodes[0].effect.as_mut().unwrap().params.insert(k.into(),v);}
#[test]
fn native_scratches_contract_graph_typed_bounds_save_undo(){
 let(mut d,mut w,id)=fixture();let manifest=af::plugin_api::shipped_gpu_effect_manifest(ID).unwrap();
 assert_eq!(manifest.parameters.len(),57);assert_eq!(manifest.parameters[0].maximum.as_ref().unwrap().as_f64(),Some(15.));
 assert_eq!(manifest.parameters[46..].iter().map(|p|p.id.as_str()).collect::<Vec<_>>(),vec!["scratch_density","scratch_length","scratch_length_variation","scratch_width","scratch_width_variation","scratch_direction","scratch_scatter","scratch_curvature","scratch_irregularity","scratch_depth","scratch_softness"]);
 assert!(af::effects::valid(w.nodes[0].effect.as_ref().unwrap()));
 let mut invalid=w.clone();set(&mut invalid,"scratch_width",0.);assert!(!af::effects::valid(invalid.nodes[0].effect.as_ref().unwrap()));
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.clone();
 set(&mut w,"scratch_width",7.);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut s=Session::new(before.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);
 let mut output=wf::new_node(&w,"image_output");output.inputs=vec![Some(wf::Link{node:id,port:"Image".into()})];let oid=output.id.clone();w.nodes.push(output);assert!(wf::build_preview(&d,&w,&oid).is_ok());
}
#[test]
#[ignore="exclusive actual stock GPU"]
fn native_scratches_gpu_seam_coverage_and_independent_controls(){
 configure();let(d,w,node)=fixture();let t=Time::new(0,1).unwrap();
 let read=|w:&wf::Workflow,t|wf::evaluate_image_branch_gpu_cancelable(&d,w,&node,"Image",t,&||false).unwrap().readback_image().unwrap();
 let a=read(&w,t);assert_eq!([a.width,a.height],[256,384]);
 assert!(a.pixels.iter().all(|p|p[0]==p[1]&&p[1]==p[2]&&p[3]==1.&&p[0]>=0.&&p[0]<=1.));
 assert!(a.pixels.iter().filter(|p|p[0]<0.98).count()>20);assert!(a.pixels.iter().filter(|p|p[0]==1.).count()>a.pixels.len()/2);
 assert_eq!(a.pixels,read(&w,t).pixels);assert_eq!(a.pixels,read(&w,Time::new(1,1).unwrap()).pixels);
 for(k,v)in[("offset_x",256.),("offset_y",-384.)]{let mut q=w.clone();set(&mut q,k,v);let b=read(&q,t);let err=a.pixels.iter().zip(b.pixels).map(|(a,b)|(a[0]-b[0]).abs()).fold(0f32,f32::max);assert!(err<0.005,"periodic {k} max error {err}");}
 for k in ["scratch_density","scratch_depth"]{let mut q=w.clone();set(&mut q,k,0.);assert!(read(&q,t).pixels.iter().all(|p|*p==[1.;4]));}
 for(k,v)in[("scratch_density",100.),("scratch_length",140.),("scratch_length_variation",0.),("scratch_width",12.),("scratch_width_variation",0.),("scratch_direction",90.),("scratch_scatter",130.),("scratch_curvature",100.),("scratch_irregularity",100.),("scratch_depth",100.),("scratch_softness",100.),("seed",18.)]{let mut q=w.clone();set(&mut q,k,v);assert_ne!(a.pixels,read(&q,t).pixels,"actual {k} changes field");}
 let mut q=w.clone();set(&mut q,"scratch_width",12.);let wide=read(&q,t);assert!(wide.pixels.iter().filter(|p|p[0]<0.98).count()>a.pixels.iter().filter(|p|p[0]<0.98).count());
 let mut q=w.clone();set(&mut q,"tile_cells",0.);set(&mut q,"scale",48.);assert_ne!(a.pixels,read(&q,t).pixels);
 eprintln!("actual stock GPU Scratches periodic both axes, fine/wide and independent shape controls, fixed-seed and native time exact");
}

#[test]
#[ignore="exclusive native GPU and exact stock package fixture"]
fn actual_scratches_graph_drives_native_cube_material_maps_live(){
 let path=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&path,std::collections::BTreeSet::from([ID.to_owned()])).unwrap();let(_,mut w,noise)=fixture();let(mut d,cube)=af::starter::default_cube().unwrap();af::precision::set(&mut d,32).unwrap();
 {let c=d.composition_mut();c.width=320;c.height=240;let l=c.layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[1.1,0.9,0.08];}
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:0.,pitch:0.,distance:700.,focal:Some(600.),..Default::default()}).unwrap();let light=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();light.object_transform.as_mut().unwrap().rotation=[0.,50.,0.];light.light.as_mut().unwrap().intensity=2.;
 af::editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;q.direct_lights=true;}
 let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&cube)).unwrap();let obj_id=obj.id.clone();w.nodes.push(obj);
 let mut ids=vec![];for kind in ["texture_maps","material","set_material","geometry_output"]{let mut n=wf::new_node(&w,kind);if kind=="texture_maps"{n.maps.as_mut().unwrap().normal_strength=6.;}if kind=="material"{let s=n.material.as_mut().unwrap();s.enabled=true;s.model=af::lighting::Model::MetallicRoughness;s.color=[0.42;3];s.roughness=0.5;}ids.push(n.id.clone());w.nodes.push(n);}
 let(map,mat,set,out)=(&ids[0],&ids[1],&ids[2],&ids[3]);for(to,i,from,port)in[(map,0,&noise,"Image"),(mat,1,map,"Normal"),(mat,2,&noise,"Image"),(mat,5,&noise,"Image"),(set,0,&obj_id,"Geometry"),(set,1,mat,"Material"),(out,0,set,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=af::geometry_material::apply_direct(&d,&w.id,out).unwrap();let before=d.clone();let owner=d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.clone().unwrap();let t=Time::new(0,1).unwrap();
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};let a=draw(&d);
 let mut book=wf::read(&d).unwrap();let e=book.workflows[0].nodes.iter_mut().find(|n|n.id==noise).unwrap().effect.as_mut().unwrap();e.params.insert("scratch_width".into(),12.);wf::store(&mut d,&book).unwrap();let b=draw(&d);let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>0.005)).count();assert!(delta>100,"native raw roughness + derived normal maps must change actual cube render");assert_eq!(d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.as_deref(),Some(owner.as_str()));assert_eq!(draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,b.pixels);
 let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);assert_eq!(draw(session.document()).pixels,a.pixels);eprintln!("native Scratches width edit changed {delta} pixels, owner and raw undo exact");
}

#[test]
#[ignore="exclusive native GPU and exact stock package fixture"]
fn actual_scratches_graph_height_drives_native_shader_bump(){
 let path=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&path,std::collections::BTreeSet::from([ID.to_owned()])).unwrap();let(_,mut w,noise)=fixture();let(mut d,cube)=af::starter::default_cube().unwrap();af::precision::set(&mut d,32).unwrap();
 {let c=d.composition_mut();c.width=320;c.height=240;let l=c.layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[1.1,0.9,0.08];}
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:0.,pitch:0.,distance:700.,focal:Some(600.),..Default::default()}).unwrap();let light=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();light.object_transform.as_mut().unwrap().rotation=[0.,50.,0.];light.light.as_mut().unwrap().intensity=2.;
 af::editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;q.direct_lights=true;}
 let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&cube)).unwrap();let obj_id=obj.id.clone();w.nodes.push(obj);
 let mut ids=vec![];for kind in ["texture_maps","material","set_material","geometry_output"]{let mut n=wf::new_node(&w,kind);if kind=="texture_maps"{n.maps.as_mut().unwrap().normal_strength=6.;}if kind=="material"{let s=n.material.as_mut().unwrap();s.enabled=true;s.model=af::lighting::Model::MetallicRoughness;s.color=[0.42;3];s.roughness=0.5;s.maps.bump=Some(af::surface_bump::Settings{enabled:true,distance:1.5,strength:0.45,filter_width:1.,invert:false});}ids.push(n.id.clone());w.nodes.push(n);}
 let(map,mat,set,out)=(&ids[0],&ids[1],&ids[2],&ids[3]);for(to,i,from,port)in[(map,0,&noise,"Image"),(mat,1,map,"Normal"),(mat,2,&noise,"Image"),(mat,5,&noise,"Image"),(set,0,&obj_id,"Geometry"),(set,1,mat,"Material"),(out,0,set,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=af::geometry_material::apply_direct(&d,&w.id,out).unwrap();assert!(af::lighting::surface(&d,&cube).unwrap().maps.active_bump().is_some());let before=d.clone();let owner=d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.clone().unwrap();let t=Time::new(0,1).unwrap();
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};let a=draw(&d);
 let mut book=wf::read(&d).unwrap();let e=book.workflows[0].nodes.iter_mut().find(|n|n.id==noise).unwrap().effect.as_mut().unwrap();e.params.insert("scratch_width".into(),12.);wf::store(&mut d,&book).unwrap();let b=draw(&d);let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>0.005)).count();assert!(delta>100,"native raw roughness + derived normal maps must change actual cube render");assert_eq!(d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.as_deref(),Some(owner.as_str()));assert_eq!(draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,b.pixels);
 let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);assert_eq!(draw(session.document()).pixels,a.pixels);eprintln!("native Scratches width + active shader bump edit changed {delta} pixels, owner and raw undo exact");
}
