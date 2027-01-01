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
