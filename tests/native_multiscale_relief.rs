use aetherflow_headless as af;
use af::{document::{Time,Document},render::{Image,ImageRole},texture_maps::{self as maps,Settings,Relief},workflows as wf,session::{Session,Command}};
fn synthetic(sign:f32)->Image {let n=256;Image{role:ImageRole::Color,width:n,height:n,time:Time::new(0,1).unwrap(),pixels:(0..n*n).map(|i|{let x=(i%n)as f32;let y=(i/n)as f32;let v=0.28*(0.18*(x*0.34).sin()*(y*0.24).cos()+sign*(x/n as f32-0.5)*1.1).exp();[v,v,v,1.]}).collect()}}
fn improved()->Settings{Settings{relief:Some(Relief{radius_percent:12.,illumination_reduction:1.}),..Default::default()}}
fn interior_mae(a:&Image,b:&Image)->f32{let mut sum=0.;let mut n=0;for y in 72..184{for x in 72..184{let i=y*256+x;for c in 0..3{sum+=(a.pixels[i][c]-b.pixels[i][c]).abs();n+=1;}}}sum/n as f32}
#[test]
fn synthetic_opposite_broad_exposure_is_removed_without_erasing_relief(){
 let a=synthetic(1.);let b=synthetic(-1.);let s=improved();for port in ["Normal","Height","Roughness","Occlusion"]{let old_a=maps::derive(&a,&Settings::default(),port).unwrap();let old_b=maps::derive(&b,&Settings::default(),port).unwrap();let new_a=maps::derive(&a,&s,port).unwrap();let new_b=maps::derive(&b,&s,port).unwrap();let old=interior_mae(&old_a,&old_b);let new=interior_mae(&new_a,&new_b);eprintln!("{port} old exposure MAE {old} new {new}");assert!(new<1e-5 && new<old/10.,"{port}");assert!(!new_a.role.is_color());assert!(new_a.pixels.iter().any(|p|p!=&new_a.pixels[128*256+128]),"retains variation {port}");}
 let normal=maps::derive(&a,&s,"Normal").unwrap();let height=maps::derive(&a,&s,"Height").unwrap();let mut low=s.clone();low.height=0.;assert_eq!(maps::derive(&a,&low,"Normal").unwrap().pixels,normal.pixels);assert!(maps::derive(&a,&low,"Height").unwrap().pixels.iter().all(|p|*p==[0.5,0.5,0.5,1.]));assert_ne!(height.pixels,maps::derive(&a,&low,"Height").unwrap().pixels);
 let mut inv=s.clone();inv.invert=true;let inv_n=maps::derive(&a,&inv,"Normal").unwrap();for(p,q)in normal.pixels.iter().zip(&inv_n.pixels){assert!((p[0]+q[0]-1.).abs()<1e-6&&(p[1]+q[1]-1.).abs()<1e-6&&(p[2]-q[2]).abs()<1e-6);}
 assert_eq!(maps::derive(&a,&s,"Roughness").unwrap().pixels,maps::derive(&a,&inv,"Roughness").unwrap().pixels);
 for p in normal.pixels{let len=((p[0]*2.-1.).powi(2)+(p[1]*2.-1.).powi(2)+(p[2]*2.-1.).powi(2)).sqrt();assert!((len-1.).abs()<1e-5);}
}
#[test]
fn flat_transparent_and_legacy_payloads_exact(){
 let mut s=improved();s.roughness=0.42;let input=Image{role:ImageRole::Color,width:8,height:8,time:Time::new(0,1).unwrap(),pixels:(0..64).map(|i|if i==25{[0.,0.,0.,0.]}else{[0.1,0.1,0.1,1.]}).collect()};
 for(port,v)in[("Normal",[0.5,0.5,1.,1.]),("Roughness",[0.42,0.42,0.42,1.]),("Height",[0.5,0.5,0.5,1.]),("Occlusion",[1.;4])]{let map=maps::derive(&input,&s,port).unwrap();assert!(map.pixels.iter().all(|p|p.iter().zip(v).all(|(a,b)|(a-b).abs()<1e-6)),"{port}");}
 let legacy=serde_json::json!({"normal_strength":2.,"roughness":0.5,"variation":0.3,"height":0.6,"metallic":0.,"occlusion":0.5,"invert":false});let val:Settings=serde_json::from_value(legacy.clone()).unwrap();assert_eq!(val,Settings::default());assert_eq!(serde_json::to_value(val).unwrap(),legacy);
 let mut bad=s.clone();bad.relief.as_mut().unwrap().radius_percent=f64::NAN;assert!(maps::derive(&input,&bad,"Height").is_err());
}
#[test]
fn graph_edit_is_native_typed_feature_guard_one_undo_reopen(){
 let mut d=af::editor::blank();af::editor::materialize_sources(&mut d).unwrap();let mut w=wf::new_workflow("relief","Editable Relief");w.width=16;w.height=16;let mut source=wf::new_node(&w,"object");wf::bind(&d,&mut source,&d.assets[0].id).unwrap();let sid=source.id.clone();w.nodes.push(source);let n=wf::new_node(&w,"texture_maps");let mid=n.id.clone();w.nodes.push(n);let output=wf::new_node(&w,"image_output");let oid=output.id.clone();w.nodes.push(output);
 wf::connect(&mut w,&mid,0,Some(wf::Link{node:sid,port:"Image".into()})).unwrap();wf::connect(&mut w,&oid,0,Some(wf::Link{node:mid.clone(),port:"Normal".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.clone();
 w.nodes.iter_mut().find(|n|n.id==mid).unwrap().maps=Some(improved());wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();assert!(d.required_features.iter().any(|f|f==maps::RELIEF_FEATURE));assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let(built,_)=wf::build(&d,&w,&oid).unwrap();let frame=af::render::at_frame(&built,0).unwrap();assert_eq!(frame.role,ImageRole::Normal);let mut bad=d.clone();bad.required_features.retain(|f|f!=maps::RELIEF_FEATURE);assert!(bad.validate().is_err());let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
}
#[test]
#[ignore="native GPU lease required"]
fn resident_multiscale_all_roles_match_native_cpu_reference(){
 let mut a=synthetic(1.);a.pixels[80*256+90]=[0.;4];a.pixels[80*256+91]=[0.1,0.1,0.1,0.5];let gpu=af::gpu_frame::GpuFrame::upload_image(&a,32,true).unwrap();let s=improved();for port in maps::PORTS{let actual=af::gpu_texture_map::derive(&gpu,&s,port,&||false).unwrap().readback_image().unwrap();let expected=maps::derive(&a,&s,port).unwrap();assert_eq!(actual.role,expected.role);let err=actual.pixels.iter().zip(&expected.pixels).map(|(a,b)|a.iter().zip(b).map(|(a,b)|(a-b).abs()).fold(0.,f32::max)).fold(0.,f32::max);eprintln!("{port} GPU/CPU max {err}");assert!(err<5e-5);}
}

fn copied_slate()->std::path::PathBuf{std::path::PathBuf::from(std::env::var_os("AF_RELIEF_SLATE_FIXTURE").expect("actual copied WAYOBIKAL slate fixture"))}
fn relight_slate(draw_native:&impl Fn(&Document)->Image){
 use af::{lighting,geometry_material as gm};let path=copied_slate();let bytes=std::fs::read(&path).unwrap();let(mut d,cube)=af::starter::default_cube().unwrap();
 {let c=d.composition_mut();c.width=320;c.height=240;let l=c.layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[1.4,1.0,0.035];}
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:0.,pitch:0.,distance:700.,focal:Some(600.),..Default::default()}).unwrap();
 let image_asset="wayobikal-copied-slate";d.assets.push(af::document::ProjectItem{id:image_asset.into(),name:"Actual copied WAYOBIKAL slate".into(),kind:"image".into(),path:Some(path.to_string_lossy().into_owned()),path_geometry:None,primitive:None,shape:None,duration:None,size:[768.;2],color_linear:[1.;4]});
 for f in ["project-items.v1","media-sources.v1","primitive-textures.v1","render-engine-properties.v1"]{af::editor::feature(&mut d,f);}
 let mut w=wf::new_workflow("relief-scene","Actual editable slate map derivation");w.width=768;w.height=768;
 let mut src=wf::new_node(&w,"project_source");wf::bind(&d,&mut src,image_asset).unwrap();let sid=src.id.clone();w.nodes.push(src);
 let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&cube)).unwrap();let obj_id=obj.id.clone();w.nodes.push(obj);
 let mut keys=vec![];for kind in ["texture_maps","material","set_material","geometry_output"]{let mut n=wf::new_node(&w,kind);if kind=="material"{let s=n.material.as_mut().unwrap();s.enabled=true;s.model=lighting::Model::MetallicRoughness;s.color=[0.42;3];s.roughness=0.65;s.metallic=0.;}keys.push(n.id.clone());w.nodes.push(n);}
 let (map,mat,set,out)=(&keys[0],&keys[1],&keys[2],&keys[3]);for(to,i,from,port)in[(map,0,&sid,"Image"),(mat,1,map,"Normal"),(mat,2,map,"Roughness"),(mat,4,map,"Occlusion"),(mat,5,map,"Height"),(set,0,&obj_id,"Geometry"),(set,1,mat,"Material"),(out,0,set,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=gm::apply_direct(&d,&w.id,out).unwrap();
 let light=d.composition().layers.iter().find(|l|l.light.is_some()&&l.object_transform.is_some()).unwrap().id.clone();{let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;q.direct_lights=true;}
 let set_angle=|d:&mut Document,angle:f64|{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().rotation=[0.,angle,0.];l.light.as_mut().unwrap().intensity=2.;};
 let draw=|d:&Document|{let im=draw_native(d);assert!(im.pixels.iter().filter(|p|p[3]>0.9).count()>100);im};
 let before=d.clone();let mut results=vec![];for (method,setting) in [("legacy",Settings::default()),("multiscale",Settings{relief:Some(Relief::default()),..Default::default()})]{
   let mut current=before.clone();let mut b=wf::read(&before).unwrap();b.workflows[0].nodes.iter_mut().find(|n|n.id==*map).unwrap().maps=Some(setting.clone());wf::store(&mut current,&b).unwrap();let surface=lighting::surface(&current,&cube).unwrap();assert!(surface.texture.is_none(),"neutral material must not contain baked source color");assert_eq!(surface.maps.recipes["Normal"],setting);
   for (label,angle) in [("positive",60.),("negative",-60.)]{set_angle(&mut current,angle);let actual=draw(&current);assert!(actual.pixels.iter().all(|p|(p[0]-p[1]).abs()<0.01&&(p[1]-p[2]).abs()<0.01),"neutral grayscale relighting");if let Some(dir)=std::env::var_os("AF_RELIEF_PROOF_DIR"){let dest=std::path::PathBuf::from(dir).join(format!("{method}-{label}-native.png"));std::fs::write(dest,af::export::image_bytes(&actual,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}results.push(actual);}
   assert_eq!(draw(&Document::parse(&current.serialize().unwrap()).unwrap()).pixels,results.last().unwrap().pixels);
 }
 let count=|a:&Image,b:&Image|a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(a[0]-b[0]).abs()>0.005).count();assert!(count(&results[0],&results[2])>50&&count(&results[1],&results[3])>50&&count(&results[2],&results[3])>50,"native editable maps alter both real grazing renders");eprintln!("native slate legacy→improved positive={} negative={}, opposite directions={}",count(&results[0],&results[2]),count(&results[1],&results[3]),count(&results[2],&results[3]));
 assert_eq!(std::fs::read(path).unwrap(),bytes);
}

#[test]
#[ignore="actual copied slate fixture; CPU-only native scene proof"]
fn native_graph_mapped_neutral_slate_relights_cpu(){relight_slate(&|d|af::render::at_time(d,Time::new(0,1).unwrap()).unwrap());}
#[test]
#[ignore="actual copied slate fixture and exclusive native GPU lease"]
fn native_graph_mapped_neutral_slate_relights_in_opposite_directions(){relight_slate(&|d|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im});}
