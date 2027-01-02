// Actual native Image workflow and exact enrolled stock package Pitting gate.
use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,session::{Command,Session}};
#[path="fractal_pitting_reference.rs"]mod cpu;
const ID:&str="com.aetherflow.builtin.fractal-noise";
fn fixture()->(Document,wf::Workflow,String){
 let mut d=af::editor::blank();af::precision::set(&mut d,32).unwrap();
 let mut w=wf::new_workflow("native-pitting","Native procedural stone pits");
 w.width=256;w.height=256;w.fps=24;w.frames=96;
 let mut n=wf::new_node(&w,&format!("effect:{ID}"));
 let e=n.effect.as_mut().unwrap();assert!(!e.params.keys().any(|k|k.starts_with("pit_")));
 for (k,v) in [("fractal_type",13.),("tile_cells",16.),("seed",17.),("overflow",0.),("evolution",0.),("evolution_rate",0.)]{e.params.insert(k.into(),v);}
 let id=n.id.clone();w.nodes.push(n);(d,w,id)
}
fn configure(){
 let path=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());
 af::plugin_api::configure_external_effects(&path,std::collections::BTreeSet::from([ID.to_owned()])).unwrap();
}
#[test]
fn pitting_native_parameter_contract_and_reopen_undo(){
 let(d,mut w,id)=fixture();
 let m=af::plugin_api::shipped_gpu_effect_manifest(ID).unwrap();assert_eq!(m.parameters.len(),57);
 assert_eq!(m.parameters[0].maximum.as_ref().unwrap().as_f64(),Some(15.));
 for (i,&v) in cpu::DEFAULT.iter().enumerate(){let p=&m.parameters[32+i];assert!((p.default.as_f64().unwrap()*0.01-v as f64).abs()<1e-6);assert!(p.id.starts_with("pit_"));}
 let mut d=d;wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let base=d.clone();w.nodes[0].effect.as_mut().unwrap().params.insert("pit_radius".into(),34.);
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let mut session=Session::new(base.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&base);
 let mut output=wf::new_node(&w,"image_output");output.inputs=vec![Some(wf::Link{node:id,port:"Image".into()})];let oid=output.id.clone();w.nodes.push(output);assert!(wf::build_preview(&base,&w,&oid).is_ok());
}
#[test]
#[ignore="exclusive native GPU and exact R76 stock package"]
fn actual_native_pitting_matches_cpu_dense_field_and_live_edits(){
 configure();let(d,mut w,node)=fixture();
 let time=Time::new(0,1).unwrap();let read=|w:&wf::Workflow,t|wf::evaluate_image_branch_gpu_cancelable(&d,w,&node,"Image",t,&||false).unwrap().readback_image().unwrap();
 let set=|w:&mut wf::Workflow,k:&str,v:f64|{w.nodes[0].effect.as_mut().unwrap().params.insert(k.into(),v);};
 let a=read(&w,time);let ref_values=cpu::sample(cpu::DEFAULT,17,0.,256);
 let mut max_err=0.0f32;for (p,r) in a.pixels.iter().zip(ref_values){max_err=max_err.max((p[0]-r).abs());assert!((p[0]-r).abs()<0.002,"native {} reference {r}",p[0]);assert!(p[0]==p[1]&&p[1]==p[2]&&p[3]==1.);}
 assert!(a.pixels.iter().filter(|p|p[0]==1.).count()>a.pixels.len()*3/4);assert_eq!(a.pixels,read(&w,Time::new(1,1).unwrap()).pixels);
 let write=|name:&str,image:&af::render::Image|{if let Some(root)=std::env::var_os("AF_PITTING_PROOF_OUT"){let root=std::path::PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();std::fs::write(root.join(format!("{name}.png")),af::render::png_bytes(image).unwrap()).unwrap();}};
 write("pitting-default",&a);set(&mut w,"pit_density",0.);assert!(read(&w,time).pixels.iter().all(|v|*v==[1.;4]));
 set(&mut w,"pit_density",100.);let b=read(&w,time);assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|b[0]<=a[0]+0.00001));write("pitting-dense",&b);
 set(&mut w,"pit_density",52.);set(&mut w,"pit_radius",40.);let c=read(&w,time);assert!(a.pixels.iter().zip(&c.pixels).all(|(a,c)|c[0]<=a[0]+0.00001));write("pitting-large",&c);
 set(&mut w,"pit_radius",26.);set(&mut w,"pit_softness",0.);set(&mut w,"pit_softness_variation",0.);let sharp=read(&w,time);write("pitting-sharp",&sharp);
 set(&mut w,"pit_softness",100.);let soft=read(&w,time);assert!(sharp.pixels.iter().zip(&soft.pixels).all(|(s,t)|s[0]<=t[0]+0.00001));write("pitting-soft",&soft);
 set(&mut w,"pit_softness",45.);set(&mut w,"pit_softness_variation",65.);set(&mut w,"offset_x",256.);let tiled=read(&w,time);assert!(a.pixels.iter().zip(&tiled.pixels).all(|(a,b)|(a[0]-b[0]).abs()<0.002));set(&mut w,"offset_x",0.);
 set(&mut w,"seed",19.);let other=read(&w,time);assert_ne!(a.pixels,other.pixels);write("pitting-seed",&other);
 set(&mut w,"seed",17.);set(&mut w,"evolution_rate",90.);assert_ne!(a.pixels,read(&w,Time::new(1,1).unwrap()).pixels);
 // The same native transform ABI works with manual non-tiled scale.
 set(&mut w,"tile_cells",0.);set(&mut w,"evolution_rate",0.);set(&mut w,"scale",24.);set(&mut w,"rotation",17.);
 let manual=read(&w,time);assert_ne!(manual.pixels,a.pixels);assert!(manual.pixels.iter().any(|p|p[0]<0.25));write("pitting-transformed",&manual);
 eprintln!("native Pitting pixel CPU max error {max_err}");
}

#[test]
#[ignore="exclusive native GPU and exact stock package fixture"]
fn actual_pitting_graph_drives_native_cube_material_maps_live(){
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
 let mut book=wf::read(&d).unwrap();let e=book.workflows[0].nodes.iter_mut().find(|n|n.id==noise).unwrap().effect.as_mut().unwrap();e.params.insert("pit_density".into(),100.);wf::store(&mut d,&book).unwrap();let b=draw(&d);let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>0.005)).count();assert!(delta>100,"native raw roughness + derived normal maps must change actual cube render");assert_eq!(d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.as_deref(),Some(owner.as_str()));assert_eq!(draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,b.pixels);
 let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);assert_eq!(draw(session.document()).pixels,a.pixels);eprintln!("native Pitting density edit changed {delta} pixels, owner and raw undo exact");
}
