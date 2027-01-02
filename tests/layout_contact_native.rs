use aetherflow_headless as af;
use af::{document::{Document,Time},scene_render_settings as settings};
use std::time::Instant;
fn fixture()->Document{
 let mut d=af::editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=192;
 let(mut d,base)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==base).unwrap();let k=l.size[0].min(l.size[1]);
 let t=l.object_transform.as_mut().unwrap();t.position=[128.,100.,0.];t.scale=[200./k,160./k,20./k];t.rotation=[12.,15.,0.];
 let(mut d,front)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==front).unwrap();let k=l.size[0].min(l.size[1]);
 let t=l.object_transform.as_mut().unwrap();t.position=[132.,98.,-5.];t.scale=[70./k,65./k,35./k];t.rotation=[12.,15.,0.];
 d.validate().unwrap();d
}
#[test]
fn layout_contact_marker_disposable_scope_and_invalid_values(){
 let d=fixture();let before=d.serialize().unwrap();let mut work=d.clone();settings::request_layout_viewport(&mut work);settings::request_layout_contact(&mut work,95,12);
 assert_eq!(work.composition(),d.composition());assert_eq!(d.serialize().unwrap(),before);
 let key="org.aetherflow.layout-contact-preview";assert!(work.extensions.contains_key(key));
 for (s,r) in [(0,12),(101,12),(80,0),(80,25)]{settings::request_layout_contact(&mut work,s,r);assert!(!work.extensions.contains_key(key));}
}
#[test]
#[ignore="actual GPU Layout contact guide, alpha, local intersections and authored parity"]
fn actual_native_layout_contact_intersections_and_final_parity(){
 let d=fixture();let time=Time::new(0,1).unwrap();
 let exact=|d:&Document|af::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
 let base=exact(&d);
 let mut layout=d.clone();settings::request_layout_viewport(&mut layout);
 let preview=|d:&Document|af::render::at_time_gpu_preview_cancelable(d,time,1,&||false).unwrap().readback_image().unwrap();
 let start=Instant::now();let off=preview(&layout);let baseline_ms=start.elapsed().as_secs_f64()*1000.;
 settings::request_layout_contact(&mut layout,95,12);
 let report=af::profile_capture::begin();let start=Instant::now();let on=preview(&layout);let ms=start.elapsed().as_secs_f64()*1000.;let report=report.finish_report();
 assert_eq!(report.counters.iter().find(|c|c.label=="Layout contact AO native groups").map(|c|c.sum),Some(1));
 let mut changed=0;let mut dark=0;let mut unchanged=0;
 for (a,b) in off.pixels.iter().zip(&on.pixels){
    assert_eq!(a[3],b[3],"coverage must be identical");assert!(b.iter().all(|v|v.is_finite()));
    if a==b{unchanged+=1;}else{changed+=1;assert!(b[..3].iter().zip(&a[..3]).all(|(x,y)|x<=&(y+1e-5)));if a[0]>0.15&&b[0]<a[0]*0.65{dark+=1;}}
    if a[3]!=1.0{assert_eq!(a,b,"transparent or partial geometry unmodified");}
 }
 assert!(changed>20&&dark>5&&unchanged>off.pixels.len()/2,"contact selective not uniform: changed {changed}, strongly dark {dark}, unchanged {unchanged}");
 assert_eq!(on.pixels,preview(&layout).pixels);
 assert_eq!(base.pixels,exact(&layout).pixels,"Final/export ignores viewport marker");
 settings::request_layout_contact(&mut layout,0,10);assert_eq!(off.pixels,preview(&layout).pixels);
 eprintln!("native layout contact off {:.2}ms on {:.2}ms changed={} strong={} unchanged={}",baseline_ms,ms,changed,dark,unchanged);
}


#[test]
#[ignore="native GPU: mixed opaque contacts and actual partial-alpha imported plane"]
fn actual_layout_contact_excludes_partial_alpha_inside_mixed_group(){
 use af::{editor,session::Command};
 let mut d=fixture();
 let root=std::env::temp_dir().join(format!("af-layout-contact-{}",uuid::Uuid::new_v4()));
 std::fs::create_dir_all(&root).unwrap();
 struct Cleanup(std::path::PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
 let _cleanup=Cleanup(root.clone());
 let path=root.join("partial.png");image::RgbaImage::from_pixel(36,36,image::Rgba([230,50,10,96])).save(&path).unwrap();
 let item=af::media::import(&path,&root.join("Media"),"contact-partial".into()).unwrap();
 d.assets.push(item);editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
 let(plane,Command::ReplaceDocument{document})=editor::centered_instance(&d,"contact-partial").unwrap()else{panic!()};
 let mut d=af::scene3d::toggle(&document,std::slice::from_ref(&plane),true).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==plane).unwrap();l.opacity=1.;
 let tr=l.object_transform.as_mut().unwrap();tr.position=[30.,25.,35.];tr.rotation=[0.;3];tr.scale=[1.;3];
 d.validate().unwrap();settings::request_layout_viewport(&mut d);let t=Time::new(0,1).unwrap();
 let view=|d:&Document|af::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();
 let off=view(&d);settings::request_layout_contact(&mut d,95,12);
 let capture=af::profile_capture::begin();let on=view(&d);let report=capture.finish_report();
 assert_eq!(report.counters.iter().find(|c|c.label=="Layout contact AO native groups").map(|c|c.sum),Some(1));
 let mut partial=0;let mut opaque_changed=0;
 for (a,b) in off.pixels.iter().zip(&on.pixels){
   assert_eq!(a[3],b[3]);
   if a[3]>0.01&&a[3]<0.99{partial+=1;assert_eq!(a,b,"partial-alpha imported pixels must be unchanged");}
   if a[3]==1.&&a!=b{opaque_changed+=1;}
 }
 assert!(partial>100&&opaque_changed>20,"mixed actual partial alpha={partial}, opaque contacts={opaque_changed}");
}
