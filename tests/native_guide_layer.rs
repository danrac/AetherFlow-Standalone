use aetherflow_headless as af;
use af::{document::{Document,Time},guide_layer};
fn fixture()->(Document,String){
    let mut d=af::editor::demo();
    d.composition_mut().width=64;d.composition_mut().height=48;
    let l=&mut d.composition_mut().layers[0];
    l.name="Reference overlay".into();l.position=[12.,8.];l.size=[32.,24.];l.opacity=0.5;l.tracks.clear();l.effects.clear();
    l.color_linear=[1.,0.,0.,1.];
    let id=l.id.clone();(d,id)
}
#[test]
fn persisted_flag_native_cpu_render_exclusion_and_restore(){
    let(d,id)=fixture();d.validate().unwrap();
    let t=Time::new(0,1).unwrap();
    let original=af::render::at_time(&d,t).unwrap();
    let guided=guide_layer::set(&d,&id,true).unwrap();
    let mut removed=d.clone();removed.composition_mut().layers.retain(|l|l.id!=id);removed.composition_mut().layer_order.retain(|x|x!=&id);
    assert_eq!(af::render::at_time(&guided,t).unwrap().pixels,af::render::at_time(&removed,t).unwrap().pixels);
    assert_eq!(guide_layer::set(&guided,&id,false).unwrap(),d);
    assert_eq!(af::render::at_time(&guide_layer::set(&guided,&id,false).unwrap(),t).unwrap().pixels,original.pixels);
    let bytes=serde_json::to_vec(&guided).unwrap();assert_eq!(Document::parse(&bytes).unwrap(),guided);
    let path=std::env::temp_dir().join(format!("native-guide-{}-{}.afp",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut target=af::storage::SaveTarget::new(path.clone()).unwrap();
    target.save(&guided,af::storage::Fault::None).unwrap();target.verify_saved().unwrap();
    assert_eq!(af::storage::open(&path).unwrap(),guided);std::fs::remove_file(path).unwrap();
    assert!(!serde_json::to_string(&d).unwrap().contains("guideLayer"));
}
#[test]
fn impossible_dependencies_and_3d_refused(){
    let(d,id)=fixture();
    let mut mapped=d.clone();mapped.extensions.insert("org.example.consumer".into(),serde_json::json!({"layer":id}));
    assert!(guide_layer::set(&mapped,&id,true).is_err());
    let mut spatial=d.clone();spatial.composition_mut().layers[0].scene_3d=true;
    assert!(guide_layer::set(&spatial,&id,true).is_err());
}
#[test]
#[ignore="explicit native GPU lease"]
fn actual_gpu_reference_overlay_resident_base_stays_exact(){
    let(d,id)=fixture();let t=Time::new(0,1).unwrap();
    let guided=guide_layer::set(&d,&id,true).unwrap();
    let mut removed=d.clone();removed.composition_mut().layers.retain(|l|l.id!=id);removed.composition_mut().layer_order.retain(|x|x!=&id);
    for divisor in [1,2,4]{
        let raw=|doc:&Document|af::render::at_time_gpu_preview_cancelable(doc,t,divisor,&||false).unwrap();
        let clean=raw(&guided);let before=clean.readback_image().unwrap().pixels;
        assert_eq!(before,raw(&removed).readback_image().unwrap().pixels);
        let shown=guide_layer::overlay(&guided,t,divisor,&clean,&||false).unwrap().readback_image().unwrap().pixels;
        assert_ne!(shown,before);
        assert_eq!(clean.readback_image().unwrap().pixels,before);
        assert_eq!(raw(&guided).readback_image().unwrap().pixels,before);
    }
    let final_raw=|doc:&Document|af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap().pixels;
    assert_eq!(final_raw(&guided),final_raw(&removed));
}

fn nested(child:&Document)->Document{
    use af::session::{Session,Command};
    let cid=child.composition().id.clone();let mut s=Session::new(child.clone()).unwrap();
    s.apply(s.revision(),&[Command::CreateComposition{ id:"guide-parent".into(),name:"Parent".into(),width:64,height:48,fps:Time::new(24,1).unwrap(),duration:Time::new(1,1).unwrap()}]).unwrap();
    let mut d=s.snapshot().document;d.active_composition=Some("guide-parent".into());
    let (_,cmd)=af::editor::instance(&d,&cid).unwrap();
    let mut s=Session::new(d).unwrap();s.apply(s.revision(),&[cmd]).unwrap();s.snapshot().document
}
#[test]
fn nested_guides_never_render(){
    let(d,id)=fixture();let guided=guide_layer::set(&d,&id,true).unwrap();
    let mut removed=d.clone();removed.composition_mut().layers.retain(|l|l.id!=id);removed.composition_mut().layer_order.retain(|x|x!=&id);
    let t=Time::new(0,1).unwrap();
    assert_eq!(af::render::at_time(&nested(&guided),t).unwrap().pixels,af::render::at_time(&nested(&removed),t).unwrap().pixels);
}
#[test]
#[ignore="explicit native GPU lease"]
fn actual_still_guide_over_3d_scene_and_nested_clean_final(){
    use af::document::ProjectItem;
    let(d,id)=fixture();let (mut d,_)=af::primitives::add(&d,"cube").unwrap();
    let dir=std::env::temp_dir().join(format!("guide-reference-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let reference=dir.join("reference.png");
    let image=image::RgbaImage::from_fn(32,24,|x,y|image::Rgba([if x<16{240}else{20},if y<12{230}else{20},60,255]));
    image.save(&reference).unwrap();
    d.assets.push(ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(reference.to_string_lossy().into_owned()),duration:None,id:"guide-fixture-image".into(),name:"Reference artwork".into(),kind:"image".into(),size:[32.,24.],color_linear:[1.;4]});
    af::editor::feature(&mut d,"project-items.v1");
    af::editor::feature(&mut d,"media-sources.v1");
    af::editor::feature(&mut d,"transform-2d.v1");
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.source=Some("guide-fixture-image".into());l.opacity=0.4;l.transform.rotation=18.;
    d.validate().unwrap();
    let guided=guide_layer::set(&d,&id,true).unwrap();let mut removed=d.clone();removed.composition_mut().layers.retain(|l|l.id!=id);removed.composition_mut().layer_order.retain(|x|x!=&id);
    let t=Time::new(0,1).unwrap();
    let final_frame=|doc:&Document|af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
    assert_eq!(final_frame(&guided).pixels,final_frame(&removed).pixels);
    assert_eq!(final_frame(&nested(&guided)).pixels,final_frame(&nested(&removed)).pixels);
    let base=af::render::at_time_gpu_preview_cancelable(&guided,t,1,&||false).unwrap();
    let before=base.readback_image().unwrap();
    let over=guide_layer::overlay(&guided,t,1,&base,&||false).unwrap().readback_image().unwrap();
    assert_ne!(before.pixels,over.pixels);assert_eq!(base.readback_image().unwrap().pixels,before.pixels);
    if let Ok(output)=std::env::var("AF_GUIDE_NATIVE_FIXTURE"){
        let dst=std::path::Path::new(&output);std::fs::create_dir_all(dst).unwrap();
        let asset=dst.join("reference.png");std::fs::copy(&reference,&asset).unwrap();
        let mut saved=guided.clone();saved.assets.iter_mut().find(|a|a.id=="guide-fixture-image").unwrap().path=Some(asset.to_string_lossy().into_owned());
        af::storage::SaveTarget::new(dst.join("guide-scene.afp")).unwrap().save(&saved,af::storage::Fault::None).unwrap();
        std::fs::write(dst.join("guide-editor.png"),af::render::png_bytes(&over).unwrap()).unwrap();
        std::fs::write(dst.join("guide-final-clean.png"),af::render::png_bytes(&before).unwrap()).unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}
