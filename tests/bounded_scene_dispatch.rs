use aetherflow_headless::{
    creative::scene_controls::RenderSettingsPatch,
    document::{Document,ProjectItem,Time},
    editor,gpu_scene,lighting,primitives,render,scene_lights,
    scene_render_settings::BOUNDED_SCENE_DISPATCH_FEATURE,
    session::{Command,Session},storage,text3d,
};
fn enable(doc:&Document,on:bool)->Document{
    let mut out=doc.clone();
    out.composition_mut().render_engine.final_render.bounded_scene_dispatch=on;
    if on {editor::feature(&mut out,"render-engine-properties.v1");editor::feature(&mut out,BOUNDED_SCENE_DISPATCH_FEATURE);}
    out
}
fn spatial(doc:&mut Document,n:u32){
    doc.composition_mut().scene_samples=n;
    if n>1{editor::feature(doc,"scene-antialias.v1");}
    if n>=16{editor::feature(doc,"scene-quality.v1");}
}
#[test]
fn bounded_dispatch_wire_contract_feature_gate_default_and_undo(){
    let initial=editor::blank();
    assert!(!initial.composition().render_engine.final_render.bounded_scene_dispatch);
    assert!(!String::from_utf8(initial.serialize().unwrap()).unwrap().contains("boundedSceneDispatch"));
    let mut missing=initial.clone();
    editor::feature(&mut missing,"render-engine-properties.v1");
    missing.composition_mut().render_engine.final_render.bounded_scene_dispatch=true;
    assert!(missing.validate().is_err());
    let mut session=Session::new(initial.clone()).unwrap();
    let settings:RenderSettingsPatch=serde_json::from_value(serde_json::json!({"finalRender":{"boundedSceneDispatch":true}})).unwrap();
    session.apply(session.revision(),&[Command::CreativeRenderSettings{composition:initial.composition().id.clone(),settings}]).unwrap();
    let next=session.snapshot().document;
    assert!(next.required_features.iter().any(|f|f==BOUNDED_SCENE_DISPATCH_FEATURE));
    assert_eq!(storage::parse_project(&next.serialize().unwrap()).unwrap(),next);
    assert!(!next.composition().render_engine.preview.bounded_scene_dispatch);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,initial);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,next);
}
fn serif_scene()->(Document,String){
    let mut doc=editor::blank();
    doc.composition_mut().layers.clear();doc.composition_mut().layer_order.clear();
    doc.composition_mut().width=129;doc.composition_mut().height=97;
    let source_path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aa-serif.svg");
    doc.assets.push(ProjectItem {
        id:"aa-serif".into(),name:"Thin serif L".into(),kind:"text".into(),size:[100.,100.],
        color_linear:[1.;4],path:Some(source_path.to_string_lossy().into_owned()),primitive:None,
        path_geometry:None,shape:None,duration:None,
    });
    for f in ["project-items.v1","media-sources.v1","live-text.v1"]{editor::feature(&mut doc,f);}
    doc.extensions.insert(aetherflow_headless::text::EXT.into(),serde_json::json!({"aa-serif":aetherflow_headless::text::TextSource{content:"L".into(),..Default::default()}}));
    let (id,Command::ReplaceDocument{document:next})=editor::instance(&doc,"aa-serif").unwrap() else {panic!()};
    doc=text3d::set(&next,&id,Some(text3d::Extrusion{depth:20.,bevel:Some(text3d::Bevel{width:0.8,depth:0.8,segments:3,smooth:true,..Default::default()}),..Default::default()})).unwrap();
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let tr=l.object_transform.as_mut().unwrap();
    tr.position=[25.3,8.2,5.];tr.rotation=[4.,-8.,1.];tr.scale=[0.72;3];
    lighting::set(&mut doc,&id,lighting::Surface{color:[0.55,0.42,0.3],model:lighting::Model::MetallicRoughness,metallic:0.8,roughness:0.18,..Default::default()},lighting::Light{ambient:0.05,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut doc,lid)=scene_lights::create(&doc,scene_lights::Kind::Area).unwrap();
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[100.,20.,70.];tr.rotation=[0.,30.,0.];
    let light=l.light.as_mut().unwrap();light.intensity=5.;light.area_width=18.;light.area_height=36.;light.shadows=true;
    (doc,id)
}
fn rgba(doc:&Document)->Vec<[f32;4]>{
    doc.validate().unwrap();let _=gpu_scene::take_used();
    let im=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    assert!(gpu_scene::take_used(),"resident GPU scene required");assert!(im.pixels.iter().flatten().all(|v|v.is_finite()));im.pixels
}
#[test]
#[ignore="native Metal/DX12 GPU; actual editable bevel and sample-resolve parity"]
fn native_serif_bevel_spatial_quality_is_unchanged_by_bounded_dispatch(){
    let (mut d,_)=serif_scene();
    // A true thin outline and smooth narrow highlight. Preserve every sample
    // instead of sharing the center's lighting to remove highlight variance.
    let mut prev=None;
    for n in [1,4,16]{
        spatial(&mut d,n);
        let a=rgba(&enable(&d,false));let cap=aetherflow_headless::profile_capture::begin();let b=rgba(&enable(&d,true));let proof=serde_json::to_value(cap.finish_report()).unwrap();
        let counters=proof["counters"].as_array().unwrap();
        let count=|label:&str|counters.iter().find(|x|x["label"]==label).and_then(|x|x["sum"].as_u64()).unwrap_or(0);
        assert!(count("3D bounded resident scene completed shading submissions")>1);
        assert_eq!(count("3D bounded resident scene preparation submissions"),1);
        assert_eq!(count("3D bounded resident scene complete full-frame filter/copy submissions"),1);
        assert_eq!(a,b,"changed {n}-sample native serif");
        assert!(a.iter().any(|p|p[3]>0.0));
        if n>1{assert!(a.iter().any(|p|p[3]>0.0&&p[3]<1.0));}
        if let Some(prior)=prev.as_ref(){assert_ne!(prior,&a,"spatial samples are not being evaluated");}
        prev=Some(a);
    }
}
#[test]
#[ignore="native Metal/DX12 GPU; real occluded depth and subpixel shadow/indirect contribution"]
fn native_occluded_shadow_and_directional_gi_keep_same_visibility(){
    let (mut d,_id)=serif_scene();
    let (mut next,floor)=primitives::add(&d,"cube").unwrap();
    let l=next.composition_mut().layers.iter_mut().find(|l|l.id==floor).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[64.,48.,-25.];tr.scale=[0.55,0.4,0.01];
    lighting::set(&mut next,&floor,lighting::Surface{color:[0.3,0.35,0.4],..Default::default()},lighting::Light{ambient:0.1,intensity:0.,fill:None,..Default::default()}).unwrap();
    d=next;
    editor::feature(&mut d,"render-engine-properties.v1");
    editor::feature(&mut d,aetherflow_headless::scene_render_settings::DIRECTIONAL_DIFFUSE_FEATURE);
    let pass=&mut d.composition_mut().render_engine.final_render;
    pass.diffuse_bounce=true;pass.directional_diffuse_transport=true;pass.transport_samples=4;
    pass.diffuse_path_samples=16;pass.diffuse_gi_denoise=true;
    editor::feature(&mut d,"diffuse-path-samples.v1");editor::feature(&mut d,"diffuse-gi-denoise.v1");
    spatial(&mut d,4);
    let a=rgba(&enable(&d,false));let cap=aetherflow_headless::profile_capture::begin();let b=rgba(&enable(&d,true));let proof=serde_json::to_value(cap.finish_report()).unwrap();
        let counters=proof["counters"].as_array().unwrap();
        let count=|label:&str|counters.iter().find(|x|x["label"]==label).and_then(|x|x["sum"].as_u64()).unwrap_or(0);
        assert!(count("3D bounded resident scene completed shading submissions")>1);
        assert_eq!(count("3D bounded resident scene preparation submissions"),1);
        assert_eq!(count("3D bounded resident scene complete full-frame filter/copy submissions"),1);assert_eq!(a,b);
    let mut no_shadow=d.clone();no_shadow.composition_mut().render_engine.final_render.direct_shadows=false;
    assert_ne!(a,rgba(&enable(&no_shadow,true)),"shadow test has no shadow witness");
    // Visible fractional alpha falls back; never promote the front to opaque.
    let title=d.composition_mut().layers.iter_mut().find(|l|l.extrusion.is_some()).unwrap();
    title.opacity=0.63;
    assert_eq!(rgba(&enable(&d,false)),rgba(&enable(&d,true)));
}
