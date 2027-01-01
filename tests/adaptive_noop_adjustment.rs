use aetherflow_headless as af;
use af::{document::{Document,Time},render,editor};
fn fixture()->Document {
 let (mut d,_)=af::primitives::add(&editor::blank(),"cube").unwrap();
 d.composition_mut().width=160;d.composition_mut().height=96;
 let mut grade=af::creative::solid("test-grade".into(),"Empty grade".into(),[160.,96.],[0.,0.],[1.;4],None);
 grade.kind="adjustment".into();grade.tracks.clear();grade.effects.clear();
 d.composition_mut().layer_order.push(grade.id.clone());d.composition_mut().layers.push(grade);
 editor::feature(&mut d,"adjustment-layers.v1");editor::feature(&mut d,"color-effects.v1");editor::feature(&mut d,"transform-2d.v1");d.validate().unwrap();d
}
fn grade(d:&mut Document)->&mut af::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id=="test-grade").unwrap()}
#[test]
fn actual_empty_disabled_and_static_zero_adjustments_admit_without_dropping_layers(){
 let root=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(root,["studio.aetherflow.invert".to_string()].into()).unwrap();
 let mut d=fixture();assert!(render::adaptive_native_3d_supported(&d));
 grade(&mut d).effects.push(af::effects::new_effect("invert"));assert!(!render::adaptive_native_3d_supported(&d));
 grade(&mut d).effects[0].enabled=false;assert!(render::adaptive_native_3d_supported(&d));
 grade(&mut d).effects[0].enabled=true;grade(&mut d).opacity=0.;assert!(render::adaptive_native_3d_supported(&d));
 grade(&mut d).tracks.push(serde_json::from_value(serde_json::json!({"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0.},{"time":{"num":1,"den":1},"value":1.}]})).unwrap());assert!(!render::adaptive_native_3d_supported(&d));
 let t=Time::new(0,1).unwrap();assert_eq!(render::at_time_gpu_interactive_preview_cancelable(&d,t,4,&||false).err().unwrap().code,"UNSUPPORTED_INTERACTIVE_PREVIEW");
 assert!(d.composition().layer_order.iter().any(|id|id=="test-grade"));
}
#[test]
#[ignore="exclusive native Metal and exact authorized actual recovered rev50"]
fn actual_rev50_empty_grade_keeps_true_native_quarter_half_layers(){
 let p=std::path::PathBuf::from(std::env::var_os("AF_INTERACTIVE_REV50").unwrap());let raw=std::fs::read(&p).unwrap();let d=af::storage::open(&p).unwrap();
 af::plugin_api::configure_external_effects_from_user_preferences().unwrap();
 let g=d.composition().layers.iter().find(|l|l.kind=="adjustment"&&l.name.starts_with("Reference Grade")).unwrap();assert!(g.visible&&g.effects.is_empty());
 assert!(render::adaptive_native_3d_supported(&d));let t=Time::new(0,1).unwrap();
 let draw=|q|{let start=std::time::Instant::now();let capture=af::profile_capture::begin();
 let img=render::at_time_gpu_interactive_preview_cancelable(&d,t,q,&||start.elapsed()>std::time::Duration::from_secs(70)).unwrap().readback_image().unwrap();let report=capture.finish_report();
 assert_eq!([img.width,img.height],[1920/q,1080/q]);assert_eq!(report.counters.iter().filter(|c|c.label=="3D adaptive native reduced projection requests").map(|c|c.sum).sum::<u64>(),1);
 assert!(img.pixels.iter().any(|p|p[0]>0.1&&p[3]>0.1));eprintln!("actual rev50 divisor {q} native reduced {}x{} elapsed {:.3}s",img.width,img.height,start.elapsed().as_secs_f64());img.pixels};
 let q=draw(4);let h=draw(2);assert_ne!(q.len(),h.len());
 let start=std::time::Instant::now();let capture=af::profile_capture::begin();let full=render::at_time_gpu_preview_cancelable(&d,t,1,&||start.elapsed()>std::time::Duration::from_secs(150)).unwrap().readback_image().unwrap();let report=capture.finish_report();
 assert_eq!([full.width,full.height],[1920,1080]);assert_eq!(report.counters.iter().filter(|c|c.label=="3D adaptive native reduced projection requests").map(|c|c.sum).sum::<u64>(),0);assert!(full.pixels.iter().any(|p|p[0]>0.1&&p[3]>0.1));eprintln!("actual rev50 ordinary Full Preview 1920x1080 elapsed {:.3}s",start.elapsed().as_secs_f64());assert_eq!(raw,std::fs::read(&p).unwrap());assert!(d.composition().layers.iter().any(|l|l.id==g.id));
}

#[test]
#[ignore="exclusive native Metal synthetic no-op pixel equality"]
fn actual_native_noop_adjustment_preserves_ordered_reduced_and_full_pixels(){
 let mut d=fixture();let root=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(root,["studio.aetherflow.invert".to_string()].into()).unwrap();
 let t=Time::new(0,1).unwrap();let draw=|d:&Document|{let a=render::at_time_gpu_interactive_preview_cancelable(d,t,4,&||false).unwrap().readback_image().unwrap();let b=render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();(a.pixels,b.pixels)};
 let empty=draw(&d);grade(&mut d).effects.push(af::effects::new_effect("invert"));grade(&mut d).effects[0].enabled=false;assert_eq!(draw(&d),empty);grade(&mut d).effects[0].enabled=true;grade(&mut d).opacity=0.;assert_eq!(draw(&d),empty);
 grade(&mut d).opacity=1.;assert_eq!(render::at_time_gpu_interactive_preview_cancelable(&d,t,4,&||false).err().unwrap().code,"UNSUPPORTED_INTERACTIVE_PREVIEW");let active=render::at_time_gpu_preview_cancelable(&d,t,1,&||false).unwrap().readback_image().unwrap();assert_ne!(active.pixels,empty.1);
}
