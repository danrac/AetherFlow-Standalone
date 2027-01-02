use aetherflow_headless as af;
use af::{document::{Document,Time},editor,effects,scene_lights::{self,Kind,AreaShape},render};
fn fog()->Document{
 let mut d=editor::blank();let c=d.composition_mut();c.width=128;c.height=96;let l=&mut c.layers[0];l.source=None;l.position=[0.;2];l.size=[128.,96.];l.tracks.clear();
 let mut e=effects::new_effect("density3d");for(k,v)in [("source_shape",3.),("grid",0.),("steps",18.),("shadow_steps",3.),("source",0.7),("ambient",0.)]{e.params.insert(k.into(),v);}
 l.effects=vec![e];for f in ["image-effects.v1","color-effects.v1",af::volume_graph::FEATURE]{editor::feature(&mut d,f);}d.validate().unwrap();d
}
#[test]
#[ignore="exclusive native GPU volume lighting proof"]
fn actual_native_spot_ambient_and_area_shading_volume(){
 let d=fog();let t=Time::new(0,1).unwrap();let image=|d:&Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
 let zero=image(&d);
 let (mut spot,id)=scene_lights::create(&d,Kind::Spot).unwrap();let l=spot.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let pose=l.object_transform.as_mut().unwrap();pose.position=[64.,48.,150.];pose.rotation=[0.;3];let source=l.light.as_mut().unwrap();source.intensity=2.;source.cone_angle=50.;source.cone_feather=30.;source.distance=250.;
 let lit=image(&spot);assert_eq!(lit,image(&spot));assert_ne!(zero,lit);assert!(lit.iter().any(|p|p[0]>0.01));
 let mut doors=spot.clone();let source=doors.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap();source.barn_doors.enabled=true;source.barn_doors.left=65.;source.barn_doors.right=55.;editor::feature(&mut doors,scene_lights::BARN_DOORS_FEATURE);assert_ne!(lit,image(&doors));
 spot.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation=[0.,70.,0.];let away=image(&spot);assert_ne!(lit,away);
 let (mut ambient,id)=scene_lights::create(&d,Kind::Ambient).unwrap();ambient.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().intensity=0.4;let am=image(&ambient);assert_ne!(am,zero);assert!(am.iter().any(|p|p[0]>0.));
 let(mut area,id)=scene_lights::create(&d,Kind::Area).unwrap();let l=area.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let pose=l.object_transform.as_mut().unwrap();pose.position=[64.,48.,110.];pose.rotation=[0.;3];let src=l.light.as_mut().unwrap();src.area_width=85.;src.area_height=40.;src.intensity=2.;
 let ar=image(&area);assert_ne!(ar,zero);assert!(ar.iter().any(|p|p[0]>0.));let l=area.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.light.as_mut().unwrap().area_shape=AreaShape::Disk;editor::feature(&mut area,scene_lights::AREA_SHAPES_FEATURE);let disk=image(&area);assert_ne!(ar,disk);
}

#[test]
#[ignore="exclusive native GPU dense opaque blocker BVH proof"]
fn actual_native_dense_volume_blockers_clip_the_field_without_compositing_geometry(){
 let mut d=fog();
 for i in 0..12 {
  let(next,id)=af::primitives::add(&d,"cube").unwrap();d=next;
  let p=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
  p.position=[20.+(i%4)as f64*29.,20.+(i/4)as f64*27.,22.];p.scale=[0.12,0.12,0.12];
 }
 let t=Time::new(0,1).unwrap();
 let mut e=effects::new_effect("density3d");for(k,v)in [("source_shape",3.),("grid",0.),("steps",24.),("shadow_steps",4.),("source",0.8),("ambient",1.),("depth_clip",1.)]{e.params.insert(k.into(),v);}
 let input=af::gpu_frame::GpuFrame::upload_image(&render::Image{role:render::ImageRole::Color,width:128,height:96,time:t,pixels:vec![[0.;4];128*96]},32,true).unwrap();
 let clipped=af::volume::render(&d,&e,&input,&||false).unwrap().readback_image().unwrap();
 e.params.insert("depth_clip".into(),0.);
 let plain=af::volume::render(&d,&e,&input,&||false).unwrap().readback_image().unwrap();
 assert!(plain.pixels.iter().zip(&clipped.pixels).any(|(a,b)|a[3]>b[3]+0.002));
 assert!(plain.pixels.iter().zip(&clipped.pixels).all(|(a,b)|b[3]<=a[3]+0.00001));
 e.params.insert("depth_clip".into(),1.);
 assert_eq!(clipped.pixels,af::volume::render(&d,&e,&input,&||false).unwrap().readback_image().unwrap().pixels);
}

#[test]
#[ignore="exclusive native GPU: approximate preview-only fog, transparent skipped volume and exact ordinary render isolation"]
fn procedural_fog_hardware_analytic_box_is_optional_and_skips_simulation(){
 let mut d=fog();d.composition_mut().layers[0].effects[0].params.insert("ambient".into(),0.4);
 let t=Time::new(0,1).unwrap();let mut hw=d.clone();
 af::scene_render_settings::request_hardware_viewport(&mut hw,true);
 let capture=af::profile_capture::begin();let (frame,stats)=render::at_time_gpu_hardware_preview_cancelable(&hw,t,2,&||false).unwrap();let on=frame.readback_image().unwrap();let report=capture.finish_report();
 assert!(stats.fog.no_geometry>=1);assert_eq!(stats.fog.omitted_no_coherent_depth,0);
 let count=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
 assert!(count("Hardware approximate fog dispatches")>=1);assert_eq!(count("Volume native simulation dispatches"),0);assert_eq!(count("Volume native march dispatches"),0);
 assert!(on.pixels.iter().any(|p|p[3]>0.1));assert!(on.pixels.iter().all(|p|p.iter().all(|v|v.is_finite())));
 af::scene_render_settings::request_hardware_viewport(&mut hw,false);
 let off=render::at_time_gpu_hardware_preview_cancelable(&hw,t,2,&||false).unwrap().0.readback_image().unwrap();
 assert_ne!(off.pixels,on.pixels);
 let final_render=|d:&Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
 assert_eq!(final_render(&d),final_render(&hw));
}

#[test]
#[ignore="exclusive native GPU: same-raster front-depth clipping and unsupported mixed-stage omission"]
fn hardware_fog_clips_to_native_front_geometry_and_omits_mixed_scope(){
 let mut d=fog();let fog_id=d.composition().layers[0].id.clone();
 let e=&mut d.composition_mut().layers[0].effects[0];
 for (k,v) in [("center_z",-80.),("span",120.),("aspect_x",3.),("aspect_z",0.5),("ambient",0.8),("opacity",10.)]{e.params.insert(k.into(),v);}
 let (mut d,cube)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();let pose=l.object_transform.as_mut().unwrap();
 pose.position=[64.,48.,35.];pose.scale=[0.16;3];pose.rotation=[0.;3];l.opacity=1.;
 d.composition_mut().layer_order=vec![cube.clone(),fog_id.clone()];d.validate().unwrap();
 let t=Time::new(0,1).unwrap();
 let review=|d:&Document,on:bool,div:u32|{
  let mut work=d.clone();af::scene_render_settings::request_hardware_viewport(&mut work,on);
  let (frame,stats)=render::at_time_gpu_hardware_preview_cancelable(&work,t,div,&||false).unwrap();
  (frame.readback_image().unwrap(),stats)
 };
 for divisor in [1,2]{
  let (off,_)=review(&d,false,divisor);let (on,stats)=review(&d,true,divisor);
  assert!(stats.fog.clipped>=1,"{stats:?}");assert_eq!(stats.fog.omitted_no_coherent_depth,0);
  let center=(off.height as usize/2)*off.width as usize+off.width as usize/2;
  assert!(off.pixels[center][3]>0.95,"cube center not occupied");
  assert_eq!(off.pixels[center],on.pixels[center],"behind-cube fog must not veil center pixel");
  assert!(off.pixels.iter().zip(&on.pixels).any(|(a,b)|a[3]<0.01&&b[3]>0.1),"unblocked background should show fog");
  assert_eq!(on.pixels,review(&d,true,divisor).0.pixels);
 }
 let mut mixed=d.clone();let mut separator=mixed.composition().layers.iter().find(|l|l.id==fog_id).unwrap().clone();
 separator.id="fog-separator".into();separator.name="Independent 2D stage".into();separator.effects.clear();separator.opacity=0.25;
 mixed.composition_mut().layers.push(separator);mixed.composition_mut().layer_order=vec![cube,"fog-separator".into(),fog_id];mixed.validate().unwrap();
 let (off,_)=review(&mixed,false,2);let(on,stats)=review(&mixed,true,2);
 assert_eq!(on.pixels,off.pixels);assert_eq!(stats.fog.clipped,0);assert!(stats.fog.omitted_no_coherent_depth>=1);
}

#[test]
#[ignore="exclusive native GPU: mixed native opaque and partial-alpha group; only proven pixels admit fog"]
fn hardware_fog_mixed_alpha_group_preserves_uncertified_pixels(){
 use af::session::Command;
 let root=std::env::temp_dir().join(format!("af-fog-alpha-plane-{}",std::process::id()));
 std::fs::create_dir(&root).unwrap();
 struct Cleanup(std::path::PathBuf);
 impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
 let _cleanup=Cleanup(root.clone());
 let path=root.join("partial.png");
 // Deliberately partial alpha despite the layer's exact unit opacity.
 image::RgbaImage::from_pixel(64,64,image::Rgba([230,50,10,96])).save(&path).unwrap();
 let mut d=fog();let fog_id=d.composition().layers[0].id.clone();
 let e=&mut d.composition_mut().layers[0].effects[0];
 for(k,v)in[("center_z",-80.),("span",120.),("aspect_x",3.),("aspect_z",0.5),("ambient",0.8),("opacity",10.)]{e.params.insert(k.into(),v);}
 let item=af::media::import(&path,&root.join("Media"),"partial-rgba".into()).unwrap();
 d.assets.push(item);editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
 let (plane,Command::ReplaceDocument{document})=editor::centered_instance(&d,"partial-rgba").unwrap()else{panic!()};
 let mut d=af::scene3d::toggle(&document,std::slice::from_ref(&plane),true).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==plane).unwrap();l.opacity=1.;
 let tr=l.object_transform.as_mut().unwrap();tr.position=[90.,48.,35.];tr.rotation=[0.;3];tr.scale=[0.45,0.45,1.];
 let (mut d,cube)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();l.opacity=1.;
 let tr=l.object_transform.as_mut().unwrap();tr.position=[32.,48.,35.];tr.rotation=[0.;3];tr.scale=[0.10;3];
 d.composition_mut().layer_order=vec![cube,plane,fog_id];d.validate().unwrap();
 let t=Time::new(0,1).unwrap();
 let review=|on:bool|{
  let mut work=d.clone();af::scene_render_settings::request_hardware_viewport(&mut work,on);
  let (frame,stats)=render::at_time_gpu_hardware_preview_cancelable(&work,t,2,&||false).unwrap();
  (frame.readback_image().unwrap(),stats)
 };
 let(off,_)=review(false);
 let(on,stats)=review(true);
 assert!(stats.fog.clipped>=1,"{stats:?}");assert_eq!(stats.fog.omitted_no_coherent_depth,0);
 // Both actual premultiplied native source alpha classes must be present.
 let partial=off.pixels.iter().zip(&on.pixels).filter(|(a,_)|a[3]>0.1&&a[3]<0.9).collect::<Vec<_>>();
 assert!(partial.len()>10,"fixture must contain actual partial-alpha source pixels");
 assert!(partial.iter().all(|(a,b)|a==b),"partial-alpha/coverage must not be falsely treated as solid depth or veiled by fog");
 let opaque=off.pixels.iter().zip(&on.pixels).filter(|(a,_)|a[3]==1.).collect::<Vec<_>>();
 assert!(opaque.len()>10,"fixture must contain actual opaque foreground geometry");
 assert!(opaque.iter().all(|(a,b)|a==b),"fog behind the foreground cube must not veil it");
 assert!(off.pixels.iter().zip(&on.pixels).any(|(a,b)|a[3]==0.&&b[3]>0.1),"empty background must still receive fog in mixed group");
 assert_eq!(on.pixels,review(true).0.pixels);
}
