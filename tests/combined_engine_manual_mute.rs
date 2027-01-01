// Run against source that merges both candidate patches (not independent R57).
use aetherflow_headless::{document::{Document,Time},editor,lighting,primitives,render,scene_render_settings::{self as rs,Engine,Capability},storage,workflows as wf};
fn set(d:&mut Document,e:Engine){
    editor::feature(d,"render-engine-properties.v1");
    if !e.is_default(){editor::feature(d,rs::ENGINE_FEATURE);}
    d.composition_mut().render_engine.engine=e;
}
fn fixture()->(Document,String,String){
    let mut d=editor::blank();d.composition_mut().width=112;d.composition_mut().height=96;
    editor::materialize_sources(&mut d).unwrap();
    let source=d.composition().layers[0].source.clone().unwrap();
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().scale=[0.17;3];
    editor::feature(&mut d,"render-engine-properties.v1");
    d.composition_mut().render_engine.final_render.geometry_ao=true;
    let mut s=lighting::surface(&d,&id).unwrap();s.model=lighting::Model::MetallicRoughness;s.color=[0.35,0.48,0.6];s.transmission=0.55;
    let light=lighting::light(&d);lighting::set(&mut d,&id,s,light).unwrap();
    let mut w=wf::new_workflow("engine-manual-mute","Engine and authored workflow mute");w.width=64;w.height=48;
    let mut object=wf::new_node(&w,"object");wf::bind(&d,&mut object,&source).unwrap();let src=object.id.clone();w.nodes.push(object);
    let mut fx=wf::new_node(&w,"effect:invert");fx.inputs=vec![Some(wf::Link{node:src.clone(),port:"Image".into()})];fx.muted=true;let effect=fx.id.clone();w.nodes.push(fx);
    let mut sink=wf::new_node(&w,"image_output");sink.inputs=vec![Some(wf::Link{node:effect.clone(),port:"Image".into()})];w.nodes.push(sink);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();d.validate().unwrap();
    (d,src,effect)
}
fn graph_pixels(d:&Document,node:&str)->Vec<u8>{
    let w=wf::read(d).unwrap().workflows.remove(0);
    render::rgba8(&wf::evaluate_image_branch(d,&w,node,"Image",Time::new(0,1).unwrap()).unwrap())
}
fn roundtrip(mut d:Document,src:&str,fx:&str)->Document{
    assert_eq!(d.composition().render_engine.engine,Engine::Advanced3d);
    let book=wf::read(&d).unwrap();
    let authored=serde_json::to_value(&book).unwrap();
    assert!(book.workflows[0].nodes.iter().find(|n|n.id==fx).unwrap().muted);
    let original_mute=graph_pixels(&d,fx);assert_eq!(original_mute,graph_pixels(&d,src));
    assert!(rs::effective(&d).geometry_ao);
    set(&mut d,Engine::FastRaster);
    assert!(!rs::effective(&d).geometry_ao);
    assert!(!Engine::FastRaster.supports(Capability::Transmission));
    assert_eq!(serde_json::to_value(wf::read(&d).unwrap()).unwrap(),authored);
    let root=std::env::temp_dir().join(format!("combined-engine-mute-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path=root.join("combined.afp");let mut target=storage::SaveTarget::new(path.clone()).unwrap();target.save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(serde_json::to_value(wf::read(&d).unwrap()).unwrap(),authored);
    assert_eq!(graph_pixels(&d,fx),original_mute);
    assert!(d.composition().render_engine.final_render.geometry_ao);
    assert!(!rs::effective(&d).geometry_ao);
    set(&mut d,Engine::Advanced3d);
    assert!(rs::effective(&d).geometry_ao);
    assert!(Engine::Advanced3d.supports(Capability::Transmission));
    assert_eq!(serde_json::to_value(wf::read(&d).unwrap()).unwrap(),authored);
    assert_eq!(graph_pixels(&d,fx),original_mute);
    assert!(wf::read(&d).unwrap().workflows[0].nodes.iter().find(|n|n.id==fx).unwrap().muted);
    d
}
#[test]
fn engine_and_manual_mute_state_are_independent_through_save_reopen(){
    let(d,src,fx)=fixture();let before=d.clone();let after=roundtrip(d,&src,&fx);
    assert_eq!(after.composition().render_engine,before.composition().render_engine);
    assert_eq!(after.extensions,before.extensions);
    assert_eq!(after.composition().layers,before.composition().layers);
}
#[test]
#[ignore="exclusive GPU lease required"]
fn engine_and_manual_mute_restored_advanced_native_pixels_match(){
    let(d,src,fx)=fixture();let t=Time::new(0,1).unwrap();
    let render=|d:&Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
    let baseline=render(&d);
    let mut fast=d.clone();set(&mut fast,Engine::FastRaster);
    assert_ne!(render(&fast),baseline,"engine-only inactive optics must actually change native output");
    let restored=roundtrip(d,&src,&fx);
    assert_eq!(render(&restored),baseline,"restored advanced native pixels");
}
