use aetherflow_headless as af;
use af::{document::{Document,Time},lighting,scene_lights};
fn scene()->Document{
 let mut d=af::editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=128;c.height=96;
 let(mut d,id)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[64.,48.,0.];t.scale=[0.25,0.25,0.03];t.rotation=[0.;3];
 lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.7,0.6,0.4],roughness:0.1,metallic:0.3,..Default::default()},lighting::Light{ambient:0.2,intensity:0.,..Default::default()}).unwrap();
 let(mut d,key)=scene_lights::create(&d,scene_lights::Kind::Directional).unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();let light=l.light.as_mut().unwrap();light.shadows=true;light.bias=0.05;
 af::editor::feature(&mut d,"render-engine-properties.v1");af::editor::feature(&mut d,"bounded-scene-dispatch.v1");
 let p=&mut d.composition_mut().render_engine.final_render;p.geometry_ao=true;p.ao_samples=4;p.ao_radius=12;p.scene_reflections=true;p.reflection_samples=4;p.bounded_scene_dispatch=true;
 d.validate().unwrap();d
}
#[test]
#[ignore="exclusive native Metal world capacity test"]
fn actual_native_composition_offcamera_dense_spheres_do_not_drop_world_casters_or_rays(){
 let original=scene();let mut dense=original.clone();
 for i in 0..17{
  let(mut d,id)=af::primitives::add(&dense,"sphere").unwrap();
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let source=l.source.clone().unwrap();
  let t=l.object_transform.as_mut().unwrap();t.position=[-10000.-(i as f64)*400.,48.,0.];
  let p=d.assets.iter_mut().find(|a|a.id==source).unwrap().primitive.as_mut().unwrap();p.segments=64;
  dense=d;
 }
 dense.validate().unwrap();
 let t=Time::new(0,1).unwrap();let render=|d:&Document|{
  af::gpu_scene::take_used();let trace=af::profile_capture::begin();
  let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
  assert!(af::gpu_scene::take_used());(im.pixels,trace.finish_report())
 };
 let (before,_)=render(&original);let(after,report)=render(&dense);
 let sum=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
 let opaque=sum("3D expanded world opaque caster faces");let secondary=sum("3D expanded world secondary faces");
 assert!(opaque>65_535&&secondary>65_535,"actual world counts {opaque} {secondary}");
 assert_eq!(before,after,"offcamera remote faces must not alter visible geometry, AO or reflection");
 assert_eq!(render(&Document::parse(&dense.serialize().unwrap()).unwrap()).0,after);
 if let Some(dir)=std::env::var_os("AFS_WIDE_WORLD_PROOF"){
    let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("legacy.afp"),original.serialize().unwrap()).unwrap();
    std::fs::write(dir.join("dense.afp"),dense.serialize().unwrap()).unwrap();
    for (name,pixels) in [("legacy",&before),("dense",&after)]{
        let bytes=pixels.iter().flatten().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
        std::fs::write(dir.join(format!("{name}.raw")),bytes).unwrap();
        let image=af::render::Image{role:af::render::ImageRole::Color,width:128,height:96,time:t,pixels:pixels.clone()};
        std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(&image,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
    }
 }
 eprintln!("actual native dense authored scene {opaque} opaque and {secondary} secondary world faces, exact visible reference");
}
