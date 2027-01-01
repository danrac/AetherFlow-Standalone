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
#[test]
fn wavefront_feature_default_wire_gate_and_undo(){
    let initial=editor::blank();
    assert!(!initial.composition().render_engine.final_render.wavefront_diffuse_gi);
    assert!(!initial.composition().render_engine.final_render.wavefront_banded_residency);
    assert!(!String::from_utf8(initial.serialize().unwrap()).unwrap().contains("wavefrontDiffuseGi"));
    assert!(!String::from_utf8(initial.serialize().unwrap()).unwrap().contains("wavefrontBandedResidency"));
    let mut missing=initial.clone();editor::feature(&mut missing,"render-engine-properties.v1");
    missing.composition_mut().render_engine.final_render.wavefront_diffuse_gi=true;
    assert!(missing.validate().is_err());
    let mut session=Session::new(initial.clone()).unwrap();
    let invalid:RenderSettingsPatch=serde_json::from_value(serde_json::json!({"finalRender":{"wavefrontBandedResidency":true}})).unwrap();
    assert!(session.apply(session.revision(),&[Command::CreativeRenderSettings{composition:initial.composition().id.clone(),settings:invalid}]).is_err());
    assert_eq!(session.snapshot().document,initial);
    let settings:RenderSettingsPatch=serde_json::from_value(serde_json::json!({"finalRender":{"boundedSceneDispatch":true,"wavefrontDiffuseGi":true,"wavefrontBandedResidency":true}})).unwrap();
    session.apply(session.revision(),&[Command::CreativeRenderSettings{composition:initial.composition().id.clone(),settings}]).unwrap();
    let next=session.snapshot().document;
    assert!(next.required_features.iter().any(|f|f==WAVEFRONT_DIFFUSE_GI_FEATURE));
    assert!(next.required_features.iter().any(|f|f==WAVEFRONT_BANDED_RESIDENCY_FEATURE));
    assert_eq!(storage::parse_project(&next.serialize().unwrap()).unwrap(),next);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,initial);
    session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,next);
    let off:RenderSettingsPatch=serde_json::from_value(serde_json::json!({"finalRender":{"boundedSceneDispatch":false}})).unwrap();
    session.apply(session.revision(),&[Command::CreativeRenderSettings{composition:initial.composition().id.clone(),settings:off}]).unwrap();
    let p=session.snapshot().document.composition().render_engine.final_render;
    assert!(!p.bounded_scene_dispatch&&!p.wavefront_diffuse_gi&&!p.wavefront_banded_residency);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,next);

}
fn box_add(d:&mut Document,position:[f64;3],size:[f64;3],surface:lighting::Surface,light:lighting::Light)->String{
    let (mut q,id)=primitives::add(d,"cube").unwrap();
    let l=q.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let k=l.size[0].min(l.size[1])*0.32;
    let t=l.object_transform.as_mut().unwrap();t.position=position;t.scale=size.map(|v|v/k);
    lighting::set(&mut q,&id,surface,light).unwrap();*d=q;id
}
fn fixture()->(Document,String){
    let mut d=editor::blank();let c=d.composition_mut();
    c.layers.clear();c.layer_order.clear();c.width=101;c.height=77;c.scene_samples=4;
    editor::feature(&mut d,"scene-antialias.v1");editor::feature(&mut d,"render-engine-properties.v1");
    for f in ["directional-diffuse-transport.v1","diffuse-path-samples.v1","diffuse-gi-denoise.v1","soft-shadows.v1"]{editor::feature(&mut d,f);}
    let light=lighting::Light{ambient:0.,intensity:0.15,direction:[-0.8,0.,0.6],color:[1.;3],fill:None,..Default::default()};
    let receiver=box_add(&mut d,[33.5,26.5,0.],[50.,45.,0.5],lighting::Surface{
        model:lighting::Model::MetallicRoughness,color:[0.65;3],roughness:0.8,ior:1.5,..Default::default()},light.clone());
    box_add(&mut d,[60.,26.5,26.],[0.5,40.,20.],lighting::Surface{model:lighting::Model::Conventional,color:[1.;3],emission:1.,..Default::default()},light);
    let (mut d,lid)=scene_lights::create(&d,scene_lights::Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[70.,0.,90.];tr.rotation=[0.,20.,0.];let light=l.light.as_mut().unwrap();light.intensity=1.8;light.shadows=true;light.softness=1.;light.shadow_samples=4;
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
#[ignore="native GPU: actual multiple local chunks, independent original ray counts, full-frame filter, exact alpha and repeat"]
fn wavefront_native_multichunk_matches_reference_with_deterministic_tolerance(){
    let (d,_)=fixture();let (stock,_)=render_native(&enable(&d,false));
    let (fast,p)=render_native(&enable(&d,true));let (repeated,_)=render_native(&enable(&d,true));
    let (max,rmse,changed)=quantitative(&stock,&fast);
    println!("native same-quality max={max}, RMSE={rmse}, changed={changed}");
    assert!(max<=1.0e-4,"exploratory numeric gate: not production parity");
    assert_eq!(fast,repeated);
    assert!(count(&p,"3D wavefront completed local chunks")>1);
    let active=count(&p,"3D wavefront captured final states");assert!(active>0);
    assert_eq!(active,count(&p,"3D wavefront actual recomposed states"));
    assert_eq!(active*16,count(&p,"3D wavefront original queued ray paths"));
    assert_eq!(count(&p,"3D wavefront final metadata readbacks"),1);
    assert_eq!(count(&p,"3D bounded resident scene preparation submissions"),1);
    assert_eq!(count(&p,"3D bounded resident scene complete full-frame filter/copy submissions"),1);
}
#[test]
#[ignore="native GPU: unsupported fractional opacity falls back to original exact render"]
fn wavefront_native_unsupported_alpha_stock_fallback_exact(){
    let (mut d,id)=fixture();
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().opacity=0.6;
    let (stock,_)=render_native(&enable(&d,false));let (fast,p)=render_native(&enable(&d,true));
    assert_eq!(stock,fast);assert!(count(&p,"3D wavefront unsupported group stock fallback")>0);
    assert_eq!(count(&p,"3D wavefront completed local chunks"),0);
}

#[test]
fn combined_renderer_typed_schema_and_local_shadow_default_gate(){
    use aetherflow_headless::{capabilities::dispatch::creative_operations,scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE};
    let schema=creative_operations(&["renderSettings".into()]).unwrap();
    let bytes=serde_json::to_vec(&schema["operationSchema"]).unwrap();
    assert!(bytes.len()<=14*1024);
    let text=String::from_utf8(bytes).unwrap();
    for name in ["wavefrontDiffuseGi","wavefrontBandedResidency","localOpaqueShadowAcceleration"]{assert!(text.contains(name));}
    let initial=editor::blank();
    assert!(!initial.composition().render_engine.final_render.local_opaque_shadow_acceleration);
    assert!(!String::from_utf8(initial.serialize().unwrap()).unwrap().contains("localOpaqueShadowAcceleration"));
    let mut missing=initial.clone();editor::feature(&mut missing,"render-engine-properties.v1");
    missing.composition_mut().render_engine.final_render.local_opaque_shadow_acceleration=true;assert!(missing.validate().is_err());
    let mut s=Session::new(initial.clone()).unwrap();
    let settings:RenderSettingsPatch=serde_json::from_value(serde_json::json!({"finalRender":{"localOpaqueShadowAcceleration":true}})).unwrap();
    s.apply(s.revision(),&[Command::CreativeRenderSettings{composition:initial.composition().id.clone(),settings}]).unwrap();
    let enabled=s.snapshot().document;assert!(enabled.required_features.iter().any(|f|f==LOCAL_OPAQUE_SHADOW_FEATURE));
    assert_eq!(storage::parse_project(&enabled.serialize().unwrap()).unwrap(),enabled);
    s.undo(s.revision()).unwrap();assert_eq!(s.snapshot().document,initial);
    s.redo(s.revision()).unwrap();assert_eq!(s.snapshot().document,enabled);
}

#[test]
#[ignore="actual native GPU: physical disk on GI secondary hit, stock/wavefront exact"]
fn wavefront_disk_area_light_secondary_direct_matches_stock(){
    use scene_lights::{AreaShape,Kind};
    let (mut d,_)=fixture();
    editor::feature(&mut d,"area-light.v1");editor::feature(&mut d,scene_lights::AREA_SHAPES_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();
    let mut s=scene_lights::Source{kind:Kind::Area,area_width:120.,area_height:120.,area_shape:AreaShape::Disk,shadows:true,..Default::default()};
    s.intensity=2.;l.light=Some(s);
    let (stock,_)=render_native(&enable(&d,false));let (wavefront,p)=render_native(&enable(&d,true));
    let (max,rmse,changed)=quantitative(&stock,&wavefront);
    println!("disk stock/wavefront max={max}, RMSE={rmse}, changed={changed}, alpha exact");
    // Same established native wavefront tolerance; the different dispatch
    // ordering can round floating sums by a tiny amount.
    assert!(max<=1e-4);
    assert_eq!(wavefront,render_native(&enable(&d,true)).0,"native wavefront repeat exact");
    assert!(count(&p,"3D wavefront captured final states")>0);
    let mut no_gi=d.clone();no_gi.composition_mut().render_engine.final_render.diffuse_bounce=false;
    assert_ne!(stock,render_native(&enable(&no_gi,false)).0,"fixture genuinely contributes indirect light");
    let mut rect=d.clone();rect.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap().light.as_mut().unwrap().area_shape=AreaShape::Rectangle;
    let (reference,_)=render_native(&enable(&rect,false));
    assert_ne!(stock,reference);
}
