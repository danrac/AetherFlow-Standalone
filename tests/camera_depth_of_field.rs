use aetherflow_headless::{document::{Document,Time},editor,evaluate,primitives,render,scene3d,scene_render_settings::{self as rs,CameraDepthOfField,Engine,Lens},session::{Command,Session},storage};
fn camera_fixture()->(Document,String,String){
    let mut d=editor::blank();d.composition_mut().width=128;d.composition_mut().height=96;
    let (mut d,front)=primitives::add(&d,"cube").unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==front).unwrap().object_transform.as_mut().unwrap();
    t.scale=[0.13;3];t.position=[40.,48.,0.];
    let (mut d,near)=primitives::add(&d,"cube").unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==near).unwrap().object_transform.as_mut().unwrap();
    t.scale=[0.1;3];t.position=[84.,48.,60.];
    let (d,a)=scene3d::create_camera(&d).unwrap();
    let (d,b)=scene3d::create_camera(&d).unwrap();
    let d=scene3d::activate_camera(&d,Some(&a)).unwrap();
    (d,a,b)
}
fn camera<'a>(d:&'a Document,id:&str)->&'a aetherflow_headless::document::Camera{
    d.composition().layers.iter().find(|l|l.id==id).unwrap().camera.as_ref().unwrap()
}
fn assign(d:&mut Document,id:&str,v:CameraDepthOfField){
    editor::feature(d,rs::CAMERA_DOF_FEATURE);
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().camera.as_mut().unwrap().depth_of_field=Some(v);
    d.validate().unwrap();
}
#[test]
fn camera_lens_owner_legacy_switch_keys_disable_save_undo(){
    let (mut legacy,a,b)=camera_fixture();
    let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();let half=Time::new(1,2).unwrap();
    editor::feature(&mut legacy,"render-engine-properties.v1");
    legacy.composition_mut().render_engine.final_render.lens=Lens{radius:9,focus_distance:192,samples:8};
    legacy.composition_mut().render_engine.preview.lens=Lens{radius:3,focus_distance:180,samples:4};
    let bytes=legacy.serialize().unwrap();
    assert!(!String::from_utf8(bytes.clone()).unwrap().contains("depthOfField"));
    assert_eq!(storage::parse_project(&bytes).unwrap().serialize().unwrap(),bytes);
    assert_eq!(rs::effective_lens(&legacy,t0).unwrap(),rs::EvaluatedLens{radius:9.,focus_distance:192.,samples:8,method:rs::DepthOfFieldMethod::PhysicalAperture});
    let mut d=legacy.clone();assign(&mut d,&a,CameraDepthOfField{enabled:true,aperture_radius:14.5,focus_distance:200.,method:rs::DepthOfFieldMethod::PhysicalAperture});
    assign(&mut d,&b,CameraDepthOfField{enabled:false,aperture_radius:25.,focus_distance:350.,method:rs::DepthOfFieldMethod::PhysicalAperture});
    assert_eq!(rs::effective_lens(&d,t0).unwrap().radius,14.5);
    let switched=scene3d::activate_camera(&d,Some(&b)).unwrap();
    assert_eq!(rs::active_camera(&switched,t0).unwrap().id,b);
    assert_eq!(rs::effective_lens(&switched,t0).unwrap().radius,0.);
    assert_eq!(camera(&switched,&b).depth_of_field.unwrap().aperture_radius,25.);
    let mut session=Session::new(d.clone()).unwrap();
    let layer=session.document().composition().layers.iter().find(|l|l.id==a).unwrap().clone();
    session.apply(session.revision(),&[editor::property(&layer,"cameraApertureRadius",serde_json::json!(14.5),t0,true),editor::property(&layer,"cameraFocusDistance",serde_json::json!(200.),t0,true)]).unwrap();
    let layer=session.document().composition().layers.iter().find(|l|l.id==a).unwrap().clone();
    session.apply(session.revision(),&[editor::property(&layer,"cameraApertureRadius",serde_json::json!(30.5),t1,true),
        editor::property(&layer,"cameraFocusDistance",serde_json::json!(240.),t1,true)]).unwrap();
    let keyed=session.document().clone();
    assert_eq!(rs::effective_lens(&keyed,half).unwrap(),rs::EvaluatedLens{radius:22.5,focus_distance:220.,samples:8,method:rs::DepthOfFieldMethod::PhysicalAperture});
    let l=keyed.composition().layers.iter().find(|l|l.id==a).unwrap();
    let nav=aetherflow_headless::editor_camera::Navigation::from_camera(&keyed,l,half).unwrap();
    let piloted=aetherflow_headless::editor_camera::preview_document(&keyed,&nav).unwrap();
    assert_eq!(rs::effective_lens(&piloted,half).unwrap(),rs::effective_lens(&keyed,half).unwrap());
    let mut free=nav.clone();free.pilot_camera=None;
    let free=aetherflow_headless::editor_camera::preview_document(&keyed,&free).unwrap();
    assert_eq!(rs::effective_lens(&free,half).unwrap(),legacy.composition().render_engine.final_render.lens.into());
    assert_eq!(evaluate::value(keyed.composition().layers.iter().find(|l|l.id==a).unwrap(),"cameraApertureRadius",half).unwrap().as_f64(),Some(22.5));
    let mut off=keyed.clone();let mut v=camera(&off,&a).depth_of_field.unwrap();v.enabled=false;assign(&mut off,&a,v);
    session.apply(session.revision(),&[Command::ReplaceDocument{document:off.clone()}]).unwrap();
    assert_eq!(rs::effective_lens(&off,half).unwrap().radius,0.);
    assert_eq!(camera(&off,&a).depth_of_field.unwrap().aperture_radius,14.5);
    assert_eq!(off.composition().layers.iter().find(|l|l.id==a).unwrap().tracks,keyed.composition().layers.iter().find(|l|l.id==a).unwrap().tracks);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&keyed);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&off);
    let root=std::env::temp_dir().join(format!("camera-dof-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
    let p=root.join("camera-dof.afp");storage::SaveTarget::new(p.clone()).unwrap().save(&off,storage::Fault::None).unwrap();
    let opened=storage::open(&p).unwrap();assert_eq!(opened,off);std::fs::remove_dir_all(root).unwrap();
    let mut restored=opened;let mut v=camera(&restored,&a).depth_of_field.unwrap();v.enabled=true;assign(&mut restored,&a,v);
    assert_eq!(rs::effective_lens(&restored,half).unwrap().radius,22.5);
    editor::feature(&mut restored,rs::ENGINE_FEATURE);restored.composition_mut().render_engine.engine=Engine::FastRaster;
    assert_eq!(rs::effective_lens(&restored,half).unwrap().radius,0.);
    restored.composition_mut().render_engine.engine=Engine::Advanced3d;
    assert_eq!(rs::effective_lens(&restored,half).unwrap().radius,22.5);
    assert_eq!(restored.composition().render_engine.final_render.lens,legacy.composition().render_engine.final_render.lens);
    let mut invalid=restored.clone();invalid.composition_mut().layers.iter_mut().find(|l|l.id==a).unwrap().camera.as_mut().unwrap().depth_of_field.as_mut().unwrap().focus_distance=0.;
    assert!(invalid.validate().is_err());
}
#[test]
#[ignore="exclusive GPU lease required"]
fn actual_native_per_camera_optics_match_legacy_and_independent_camera_switch(){
    let (mut legacy,a,b)=camera_fixture();let t=Time::new(0,1).unwrap();
    editor::feature(&mut legacy,"render-engine-properties.v1");
    legacy.composition_mut().render_engine.final_render.lens=Lens{radius:12,focus_distance:192,samples:4};
    let gpu=|d:&Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
    let old=gpu(&legacy);
    let mut d=legacy.clone();assign(&mut d,&a,CameraDepthOfField{enabled:true,aperture_radius:12.,focus_distance:192.,method:rs::DepthOfFieldMethod::PhysicalAperture});
    assign(&mut d,&b,CameraDepthOfField{enabled:false,aperture_radius:30.,focus_distance:240.,method:rs::DepthOfFieldMethod::PhysicalAperture});
    assert_eq!(gpu(&d),old,"explicit camera optics must match the original native finite-aperture projection");
    let off=scene3d::activate_camera(&d,Some(&b)).unwrap();let pinhole=gpu(&off);
    assert_ne!(pinhole,old,"actual depth of field must affect native rendered image");
    let mut explicit_off=d.clone();let mut v=camera(&explicit_off,&a).depth_of_field.unwrap();v.enabled=false;assign(&mut explicit_off,&a,v);
    assert_eq!(gpu(&explicit_off),pinhole);
    let restored=scene3d::activate_camera(&off,Some(&a)).unwrap();assert_eq!(gpu(&restored),old);
    let mut fast=restored.clone();editor::feature(&mut fast,rs::ENGINE_FEATURE);fast.composition_mut().render_engine.engine=Engine::FastRaster;
    assert_eq!(rs::effective_lens(&fast,t).unwrap().radius,0.);
    fast.composition_mut().render_engine.engine=Engine::Advanced3d;assert_eq!(gpu(&fast),old);
}

#[test]
fn explicit_camera_hardware_method_typed_save_reopen_undo_and_engine_capabilities(){
    use rs::DepthOfFieldMethod::*;
    let (mut d,a,b)=camera_fixture();
    editor::feature(&mut d,"render-engine-properties.v1");
    d.composition_mut().render_engine.final_render.lens=Lens{radius:12,focus_distance:192,samples:8};
    let old=d.serialize().unwrap();assert!(!String::from_utf8(old.clone()).unwrap().contains("hardwareDepthBlur"));
    let comp=d.composition().id.clone();let time=Time::new(0,1).unwrap();
    let mut session=Session::new(d.clone()).unwrap();
    let original=session.document().clone();
    session.apply(session.revision(),&[Command::CreativeCameraDofMethod{composition:comp.clone(),layer:a.clone(),method:HardwareDepthBlur}]).unwrap();
    let selected=session.document().clone();
    let authored=camera(&selected,&a).depth_of_field.unwrap();
    assert_eq!(authored.method,HardwareDepthBlur);assert!(authored.enabled);assert_eq!(authored.aperture_radius,12.);assert_eq!(authored.focus_distance,192.);
    assert!(camera(&selected,&b).depth_of_field.is_none());
    assert!(selected.required_features.iter().any(|f|f==rs::HARDWARE_DOF_FEATURE));
    let bytes=selected.serialize().unwrap();assert_eq!(storage::parse_project(&bytes).unwrap().serialize().unwrap(),bytes);
    let mut bad=selected.clone();bad.required_features.retain(|f|f!=rs::HARDWARE_DOF_FEATURE);assert!(bad.validate().is_err());
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&original);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&selected);
    let mut fast=selected.clone();editor::feature(&mut fast,rs::ENGINE_FEATURE);fast.composition_mut().render_engine.engine=Engine::FastRaster;
    assert_eq!(rs::effective_lens(&fast,time).unwrap().method,HardwareDepthBlur);assert_eq!(rs::effective_lens(&fast,time).unwrap().radius,12.);
    rs::set_camera_dof_method(&mut fast,&comp,&a,PhysicalAperture).unwrap();
    assert_eq!(rs::effective_lens(&fast,time).unwrap().radius,0.);assert_eq!(camera(&fast,&a).depth_of_field.unwrap().aperture_radius,12.);
    fast.composition_mut().render_engine.engine=Engine::Advanced3d;
    assert_eq!(rs::effective_lens(&fast,time).unwrap().radius,12.);
    let bad=Command::CreativeCameraDofMethod{composition:comp,layer:"missing".into(),method:HardwareDepthBlur};
    assert!(session.apply(session.revision(),&[bad]).is_err());assert_eq!(session.document(),&selected);
}
