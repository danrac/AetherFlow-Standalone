use aetherflow_headless::{document::{Document,Time},editor,lighting,primitives,render,scene_render_settings::{self as rs,Engine,Capability},session::{Command,Session},storage};
fn set_engine(d:&mut Document, engine:Engine){
    editor::feature(d,"render-engine-properties.v1");
    if !engine.is_default(){editor::feature(d,rs::ENGINE_FEATURE);}
    d.composition_mut().render_engine.engine=engine;
}
fn fast_fixture()->(Document,String){
    let mut base=editor::blank();
    base.composition_mut().width=112;base.composition_mut().height=96;
    let (mut d,id)=primitives::add(&base,"cube").unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().scale=[0.17;3];
    editor::feature(&mut d,"render-engine-properties.v1");
    d.composition_mut().render_engine.final_render.geometry_ao=true;
    d.composition_mut().render_engine.preview.diffuse_bounce=true;
    d
        .composition_mut().render_engine.final_render.lens.radius=4;
    let mut s=lighting::surface(&d,&id).unwrap();
    s.model=lighting::Model::MetallicRoughness;s.color=[0.35,0.48,0.6];
    // Authored optics are intentionally nonzero: Fast disables them only in the render copy.
    s.transmission=0.55;
    let light=lighting::light(&d);lighting::set(&mut d,&id,s,light).unwrap();
    (d,id)
}
#[test]
fn actual_project_engine_capability_owner_roundtrip_and_undo(){
    let (base,id)=fast_fixture();
    assert!(base.validate().is_ok());
    let authored=base.composition().render_engine;
    let base_surface=lighting::surface(&base,&id).unwrap();
    assert_eq!(base_surface.transmission,0.55);
    let mut switched=base.clone();set_engine(&mut switched,Engine::FastRaster);
    assert!(switched.validate().is_ok());
    assert_eq!(switched.composition().render_engine.preview,authored.preview);
    assert_eq!(switched.composition().render_engine.final_render,authored.final_render);
    assert_eq!(lighting::surface(&switched,&id),Some(base_surface.clone()));
    assert_eq!(switched.extensions,base.extensions);
    assert_eq!(switched.composition().layers,base.composition().layers);
    assert_eq!(switched.assets,base.assets);
    assert!(!Engine::FastRaster.supports(Capability::Transmission));
    assert!(Engine::FastRaster.supports(Capability::VectorCompositing));
    let active=rs::effective(&switched);
    assert!(!active.geometry_ao&&!active.background_transmission&&!active.direct_shadows);
    assert_eq!(active.lens,rs::Lens::default());
    let root=std::env::temp_dir().join(format!("engine-proof-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path=root.join("engine.afp");
    let mut target=storage::SaveTarget::new(path.clone()).unwrap();
    target.save(&switched,storage::Fault::None).unwrap();
    let opened=storage::open(&path).unwrap();
    assert_eq!(opened,switched);
    let mut session=Session::new(base.clone()).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:switched.clone()}]).unwrap();
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&base);
    session.redo(session.revision()).unwrap();assert_eq!(session.document(),&switched);
    set_engine(&mut switched,Engine::Advanced3d);
    assert_eq!(switched.composition().render_engine,authored);
    assert_eq!(lighting::surface(&switched,&id),Some(base_surface));
    assert!(!serde_json::to_value(authored).unwrap().as_object().unwrap().contains_key("engine"));
    let wire=serde_json::from_str::<aetherflow_headless::creative::scene_controls::RenderSettingsPatch>(r#"{"engine":"fastRaster"}"#).unwrap();
    assert_eq!(wire.apply(&authored).unwrap().engine,Engine::FastRaster);
    let shown=aetherflow_headless::creative::scene_controls::render_inspection(&opened.composition().render_engine);
    assert_eq!(shown["engine"],"fastRaster");
    assert_eq!(shown["finalRender"]["geometryAo"],true);
    assert_eq!(shown["effectiveFinalRender"]["geometryAo"],false);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore="exclusive GPU lease required, actual native vector/raster/optics"]
fn actual_native_fast_vector_and_raster_preservation(){
    let t=Time::new(0,1).unwrap();
    let gpu=|d:&Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
    let root=std::env::temp_dir().join(format!("engine-vector-proof-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let svg=root.join("vector.svg");
    std::fs::write(&svg,r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><path fill="#f0a040" d="M4 30 Q30 0 56 32 Q30 64 4 30 Z"/></svg>"##).unwrap();
    let item=aetherflow_headless::media::import(&svg,&root,"engine-vector".into()).unwrap();
    let mut d=editor::blank();d.composition_mut().width=96;d.composition_mut().height=96;d.assets.push(item);
    let layer=&mut d.composition_mut().layers[0];layer.source=Some("engine-vector".into());layer.size=[64.,64.];layer.position=[16.,16.];
    editor::feature(&mut d,"project-items.v1");editor::feature(&mut d,"media-sources.v1");
    let before=gpu(&d);set_engine(&mut d,Engine::FastRaster);
    render::reset_cpu_pixel_path_counters();
    assert_eq!(gpu(&d),before);
    assert_eq!(render::cpu_pixel_path_counters(),Default::default());
    assert!(before.iter().any(|p|p[3]>0.));std::fs::remove_dir_all(root).unwrap();
    let (base,id)=fast_fixture();
    // Lens is validated by the CPU owner test; keep this tiny GPU fixture
    // focused on AO and actual transmissive surface behavior.
    let mut base=base;base.composition_mut().render_engine.final_render.lens=rs::Lens::default();
    let original=gpu(&base);
    let mut fast=base.clone();set_engine(&mut fast,Engine::FastRaster);
    let fast_pixels=gpu(&fast);
    let mut manual=base.clone();
    manual.composition_mut().render_engine.final_render=Engine::FastRaster.effective(manual.composition().render_engine.final_render);
    let mut opaque=lighting::surface(&manual,&id).unwrap();opaque.transmission=0.;
    let light=lighting::light(&manual);lighting::set(&mut manual,&id,opaque,light).unwrap();
    assert_eq!(gpu(&manual),fast_pixels);
    assert_ne!(original,fast_pixels,"real authored advanced optics change native output");
    set_engine(&mut fast,Engine::Advanced3d);
    assert_eq!(gpu(&fast),original);
    assert_eq!(fast.composition().render_engine,base.composition().render_engine);
}
