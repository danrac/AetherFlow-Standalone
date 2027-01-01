use aetherflow_headless::{
    creative::scene_controls::RenderSettingsPatch,
    document::{Document,Time},
    editor,gpu_scene,lighting,primitives,render,scene_lights,
    scene_render_settings::{BOUNDED_SCENE_DISPATCH_FEATURE,WAVEFRONT_DIFFUSE_GI_FEATURE,WAVEFRONT_BANDED_RESIDENCY_FEATURE},
    session::{Command,Session},storage,
};
fn enable(doc:&Document,on:bool)->Document{
    let mut d=doc.clone();let p=&mut d.composition_mut().render_engine.final_render;
    p.bounded_scene_dispatch=true;p.wavefront_diffuse_gi=on;
    editor::feature(&mut d,"render-engine-properties.v1");
    editor::feature(&mut d,BOUNDED_SCENE_DISPATCH_FEATURE);
    if on{editor::feature(&mut d,WAVEFRONT_DIFFUSE_GI_FEATURE);}
    d
}
fn banded(d:&Document)->Document{
    let mut d=d.clone();
    assert!(d.composition().render_engine.final_render.wavefront_diffuse_gi);
    d.composition_mut().render_engine.final_render.wavefront_banded_residency=true;
    editor::feature(&mut d,WAVEFRONT_BANDED_RESIDENCY_FEATURE);
    d
}
fn box_add(d:&mut Document,position:[f64;3],size:[f64;3],surface:lighting::Surface,light:lighting::Light)->String{
    let (mut q,id)=primitives::add(d,"cube").unwrap();
    let l=q.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let k=l.size[0].min(l.size[1])*0.32;
    let t=l.object_transform.as_mut().unwrap();t.position=position;t.scale=size.map(|v|v/k);
    lighting::set(&mut q,&id,surface,light).unwrap();*d=q;id
}
fn fixture()->(Document,String){
    let mut d=editor::blank();let c=d.composition_mut();
    c.layers.clear();c.layer_order.clear();c.width=101;c.height=297;c.scene_samples=4;
    editor::feature(&mut d,"scene-antialias.v1");editor::feature(&mut d,"render-engine-properties.v1");
    for f in ["directional-diffuse-transport.v1","diffuse-path-samples.v1","diffuse-gi-denoise.v1","soft-shadows.v1"]{editor::feature(&mut d,f);}
    let light=lighting::Light{ambient:0.,intensity:0.15,direction:[-0.8,0.,0.6],color:[1.;3],fill:None,..Default::default()};
    let receiver=box_add(&mut d,[50.5,148.5,0.],[90.,275.,0.5],lighting::Surface{
        model:lighting::Model::MetallicRoughness,color:[0.65;3],roughness:0.8,ior:1.5,..Default::default()},light.clone());
    box_add(&mut d,[96.,148.5,26.],[0.5,260.,20.],lighting::Surface{model:lighting::Model::Conventional,color:[1.;3],emission:1.,..Default::default()},light);
    let (mut d,lid)=scene_lights::create(&d,scene_lights::Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[100.,120.,100.];tr.rotation=[0.,20.,0.];let light=l.light.as_mut().unwrap();light.intensity=1.8;light.shadows=true;light.softness=1.;light.shadow_samples=4;
    let p=&mut d.composition_mut().render_engine.final_render;p.diffuse_bounce=true;p.directional_diffuse_transport=true;p.diffuse_path_samples=16;p.diffuse_gi_denoise=true;
    p.scene_reflections=false;p.scene_refraction=false;p.environment_reflections=false;p.environment_diffuse=false;
    (d,receiver)
}
fn render_native(d:&Document)->(Vec<[f32;4]>,serde_json::Value){
    d.validate().unwrap();let _=gpu_scene::take_used();let cap=aetherflow_headless::profile_capture::begin();
    let im=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    assert!(gpu_scene::take_used());assert!(im.pixels.iter().flatten().all(|v|v.is_finite()));
    (im.pixels,serde_json::to_value(cap.finish_report()).unwrap())
}
fn count(p:&serde_json::Value,label:&str)->u64{
    p["counters"].as_array().unwrap().iter().find(|x|x["label"]==label).and_then(|x|x["sum"].as_u64()).unwrap_or(0)
}
fn quantitative(a:&[[f32;4]],b:&[[f32;4]])->(f64,f64,usize){
    assert_eq!(a.len(),b.len());
    let(mut max,mut sum,mut changed)=(0f64,0f64,0usize);
    for (a,b) in a.iter().zip(b){assert_eq!(a[3].to_bits(),b[3].to_bits());
        for i in 0..4{let e=(f64::from(a[i])-f64::from(b[i])).abs();max=max.max(e);sum+=e*e;changed+=usize::from(a[i].to_bits()!=b[i].to_bits());}
    }
    (max,(sum/(a.len()*4)as f64).sqrt(),changed)
}

#[test]
#[ignore="native GPU: complete real wavefront output, full neighborhood row ring wrap and exact fallback"]
fn native_ring_full_neighborhood_matches_unbanded_exact(){
    let (d,_)=fixture();let d=enable(&d,true);
    let (reference,_)=render_native(&d);
    let (ring,p)=render_native(&banded(&d));
    let (max,rmse,changed)=quantitative(&reference,&ring);
    println!("ring exact comparison max={max} RMSE={rmse} changed={changed}");
    assert_eq!(reference,ring,"full native ring must be raw bit-exact before use");
    assert_eq!(count(&p,"3D wavefront ring rows"),200);
    assert_eq!(count(&p,"3D wavefront ring filter bands"),4);
    assert_eq!(count(&p,"3D wavefront ring filtered original pixels"),101*297);
    assert_eq!(count(&p,"3D wavefront band metadata readbacks"),4);
    assert_eq!(count(&p,"3D wavefront logical full-frame ring filter complete"),1);
    assert_eq!(count(&p,"3D wavefront exact stock fallback chunks"),0);
    assert_eq!(count(&p,"3D wavefront captured final states"),count(&p,"3D wavefront actual recomposed states"));
    assert_eq!(count(&p,"3D admission actual readback buffer bytes"),16);
    let (repeat,_)=render_native(&d);assert_eq!(reference,repeat,"same resident resources restore full layout safely");
}
#[test]
#[ignore="native GPU: explicit banded opt-in falls back to exact full storage for unsupported alpha"]
fn native_ring_unsupported_alpha_full_storage_default_exact(){
    let (mut d,id)=fixture();d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().opacity=0.6;
    let d=enable(&d,true);
    let (stock,_)=render_native(&d);
    let (after,p)=render_native(&banded(&d));assert_eq!(stock,after);
    assert!(count(&p,"3D wavefront banded unsupported group full storage fallback")>0);
    assert_eq!(count(&p,"3D wavefront logical full-frame ring filter complete"),0);
}
