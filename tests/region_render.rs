use aetherflow_headless::{document::{Document,Time},editor,gpu_scene,lighting,primitives,render,scene_lights,region_render::RegionRect,profile_capture};
fn scene()->Document{
    let mut d=editor::blank();d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();
    d.composition_mut().width=129;d.composition_mut().height=97;
    let(mut d,hero)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==hero).unwrap();l.size=[58.,58.];l.object_transform.as_mut().unwrap().position=[61.,47.,0.];l.object_transform.as_mut().unwrap().rotation=[18.,-23.,9.];
    lighting::set(&mut d,&hero,lighting::Surface{color:[0.46,0.3,0.2],model:lighting::Model::MetallicRoughness,metallic:0.55,roughness:0.34,..Default::default()},lighting::Light{ambient:0.08,intensity:0.,fill:None,..Default::default()}).unwrap();
    let(mut d,floor)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==floor).unwrap();l.object_transform.as_mut().unwrap().position=[65.,49.,-24.];l.object_transform.as_mut().unwrap().scale=[0.6,0.5,0.03];
    lighting::set(&mut d,&floor,lighting::Surface{color:[0.2,0.3,0.4],roughness:0.52,..Default::default()},lighting::Light::default()).unwrap();
    let(mut d,caster)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==caster).unwrap();l.object_transform.as_mut().unwrap().position=[135.,25.,22.];l.object_transform.as_mut().unwrap().scale=[0.2,0.2,0.25];
    lighting::set(&mut d,&caster,lighting::Surface{color:[0.68,0.1,0.08],..Default::default()},lighting::Light::default()).unwrap();
    let(mut d,lid)=scene_lights::create(&d,scene_lights::Kind::Area).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[100.,20.,90.];l.object_transform.as_mut().unwrap().rotation=[0.,22.,0.];let light=l.light.as_mut().unwrap();light.intensity=6.;light.area_width=28.;light.area_height=35.;light.shadows=true;
    d.validate().unwrap();d
}
fn full(d:&Document)->Vec<[f32;4]>{
    let _=gpu_scene::take_used();let im=render::at_time_gpu_preview_cancelable(d,Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap();
    assert!(gpu_scene::take_used());im.pixels
}
fn crop(p:&[[f32;4]],w:usize,r:[u32;4])->Vec<[f32;4]>{
    (r[1]as usize..r[3]as usize).flat_map(|y|p[y*w+r[0]as usize..y*w+r[2]as usize].iter().copied()).collect()
}
#[test]
fn native_region_output_shader_cpu_validates_and_uses_original_indices(){
    let source=format!("{}\n{}",include_str!("../shaders/reflection_denoise.wgsl"),include_str!("../shaders/scene_output_region.wgsl"));
    let m=wgpu::naga::front::wgsl::parse_str(&source).unwrap();
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),wgpu::naga::valid::Capabilities::all()).validate(&m).unwrap();
    assert!(source.contains("id.y*dimensions.width+id.x"));assert!(source.contains("textureStore(output,vec2<i32>(local.xy)"));
}
#[test]
fn invalid_rect_mixed_scope_and_wavefront_refuse_without_gpu(){
    assert!(RegionRect::new(129,97,[0,0,0,10]).is_err());
    assert!(RegionRect::new(129,97,[127,95,130,97]).is_err());
    let mut d=editor::blank();d.composition_mut().width=129;d.composition_mut().height=97;
    let r=RegionRect::new(129,97,[5,9,32,29]).unwrap();
    let e=render::at_time_gpu_preview_region_cancelable(&d,Time::new(0,1).unwrap(),r,&||false).err().unwrap();
    assert_eq!(e.code,"REGION_UNSUPPORTED");
    let mut d=scene();
    let p=&mut d.composition_mut().render_engine.preview;p.bounded_scene_dispatch=true;p.wavefront_diffuse_gi=true;
    for f in ["render-engine-properties.v1","bounded-scene-dispatch.v1","wavefront-diffuse-gi.v1"]{editor::feature(&mut d,f);}
    let e=render::at_time_gpu_preview_region_cancelable(&d,Time::new(0,1).unwrap(),r,&||false).err().unwrap();
    assert_eq!(e.code,"REGION_UNSUPPORTED","{e:?}");
}
#[test]
#[ignore="exclusive native GPU Region Render A/B, actual raw crop exactness and workgroup evidence"]
fn actual_native_preview_region_exact_full_crop_and_groups(){
    let mut d=scene();let time=Time::new(0,1).unwrap();
    for (samples,gi,gi_filter,reflections,reflection_filter) in [(1,false,false,false,false),(4,false,false,true,true),(4,true,true,false,false)]{
        d.composition_mut().scene_samples=samples;
        if samples>1{editor::feature(&mut d,"scene-antialias.v1");}
        editor::feature(&mut d,"render-engine-properties.v1");
        let p=&mut d.composition_mut().render_engine.preview;
        p.geometry_ao=gi||reflections;p.scene_reflections=reflections;p.reflection_denoise=reflection_filter;p.diffuse_bounce=gi;p.diffuse_gi_denoise=gi_filter;p.diffuse_path_samples=if gi{4}else{0};
        for f in ["geometry-ao.v1","scene-reflections.v1","reflection-denoise.v1","diffuse-bounce.v1","diffuse-gi-denoise.v1","diffuse-path-samples.v1"]{if aetherflow_headless::document::FEATURES.contains(&f){editor::feature(&mut d,f);}}
        d.validate().unwrap();
        let a=full(&d);assert!(a.iter().any(|p|p[3]>0.));
        for rect in [[37,19,79,64],[0,3,13,18],[117,83,129,97]]{
            let r=RegionRect::new(129,97,rect).unwrap();
            let _=gpu_scene::take_used();let cap=profile_capture::begin();
            let im=render::at_time_gpu_preview_region_cancelable(&d,time,r,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
            assert!(gpu_scene::take_used());assert_eq!([im.width,im.height],r.extent());
            assert_eq!(im.pixels,crop(&a,129,rect),"native region differs {rect:?}, {samples}/{gi}/{reflections}");
            let count=|label:&str|report.counters.iter().find(|v|v.label==label).map_or(0,|v|v.sum);
            // Review92's measured pacing is Preview-only and actual non-GI
            // packet attested. The GI case keeps the original strict ceiling.
            let paced=count("3D responsive bounded exact Preview Region dispatch");
            let ceiling=count("3D bounded resident scene maximum workgroups per submission");
            if gi{assert_eq!(paced,0);assert!(ceiling<=256);}else{assert_eq!(paced,1);assert_eq!(ceiling,2048);}
            let halo=if gi_filter||reflection_filter{4}else{0};
            let groups=(rect[2].saturating_add(halo).min(129).div_ceil(8)-rect[0].saturating_sub(halo)/8)*(rect[3].saturating_add(halo).min(97).div_ceil(8)-rect[1].saturating_sub(halo)/8);
            assert_eq!(count("3D region actual completed shading workgroups"),u64::from(groups));assert!(groups<129u32.div_ceil(8)*97u32.div_ceil(8));
            assert_eq!(count("3D region actual resolve workgroups"),u64::from(r.extent()[0].div_ceil(8)*r.extent()[1].div_ceil(8)));
            eprintln!("region {rect:?} {samples} samples halo={halo} groups={groups}/221 raw exact");
        }
        let cancelled=render::at_time_gpu_preview_region_cancelable(&d,time,RegionRect::new(129,97,[5,6,25,26]).unwrap(),&||true);
        assert!(matches!(cancelled,Err(e) if e.code=="RENDER_SUPERSEDED"));
        assert_eq!(a,full(&d),"region modified full scene output/cache identity");
    }
}

#[test]
fn visible_guide_region_respects_cancel_without_gpu(){
    let mut d=scene();let guide=editor::demo().composition().layers[0].clone();let id=guide.id.clone();
    d.composition_mut().layer_order.push(id.clone());d.composition_mut().layers.push(guide);
    let guided=aetherflow_headless::guide_layer::set(&d,&id,true).unwrap();
    let r=RegionRect::new(129,97,[5,9,32,29]).unwrap();
    let e=render::at_time_gpu_preview_region_cancelable(&guided,Time::new(0,1).unwrap(),r,&||true).err().unwrap();
    assert_eq!(e.code,"RENDER_SUPERSEDED");
}
#[test]
#[ignore="exclusive native GPU guide plus Region cross qualification"]
fn actual_region_final_oracle_excludes_guide_and_hidden_guide_preview_matches(){
    let clean=scene();let mut d=clean.clone();let guide=editor::demo().composition().layers[0].clone();let id=guide.id.clone();
    d.composition_mut().layer_order.push(id.clone());d.composition_mut().layers.push(guide);
    let mut guided=aetherflow_headless::guide_layer::set(&d,&id,true).unwrap();
    let r=RegionRect::new(129,97,[5,9,32,29]).unwrap();let t=Time::new(0,1).unwrap();
    let f=|d:&Document|render::at_time_gpu_region_cancelable(d,t,r,&||false).unwrap().readback_image().unwrap().pixels;
    assert_eq!(f(&clean),f(&guided));
    guided.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;
    let f=|d:&Document|render::at_time_gpu_preview_region_cancelable(d,t,r,&||false).unwrap().readback_image().unwrap().pixels;
    assert_eq!(f(&clean),f(&guided));
}
fn add_tail(mut d:Document)->(Document,Vec<String>,std::path::PathBuf){
    use aetherflow_headless::{document::ProjectItem,session::Command,text};
    let path=std::env::temp_dir().join(format!("native-region-overlay-{}.png",std::process::id()));
    let im=image::RgbaImage::from_fn(23,17,|x,y|image::Rgba([(x*11)as u8,(y*13)as u8,((x+y)*5)as u8,((x*7+y*3)%256)as u8]));
    im.save(&path).unwrap();
    let mut ids=vec![];
    for (name,kind,size,color,source) in [
        ("roi-panel","solid",[54.,31.],[0.15,0.6,0.8,0.64],None),
        ("roi-reference","image",[47.,35.],[1.;4],Some(path.to_string_lossy().into_owned())),
        ("roi-title","text",[60.,25.],[1.;4],Some(format!("{}/examples/text3d/counter.svg",env!("CARGO_MANIFEST_DIR"))))
    ]{
        let item=ProjectItem{id:name.into(),name:name.into(),kind:kind.into(),size,color_linear:color,path:source,
            primitive:None,path_geometry:None,shape:None,duration:None};
        d.assets.push(item);
        for f in ["project-items.v1","media-sources.v1","live-text.v1","transform-2d.v1"]{editor::feature(&mut d,f);}
        if kind=="text" {d.extensions.insert(text::EXT.into(),serde_json::json!({"roi-title":text::TextSource{content:"ROI".into(),size:22.,..Default::default()}}));}
        let (id,Command::ReplaceDocument{document})=editor::instance(&d,name).unwrap()else{panic!()};d=document;
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.position=if kind=="text"{[35.3,32.4]}else{[34.6,28.2]};l.opacity=0.77;
        l.transform.rotation=if kind=="image"{13.2}else{0.};
        ids.push(id);
    }
    d.validate().unwrap();(d,ids,path)
}
// Use the real canonical order (solid before scene 1, image between
// scenes 1 and 2, and text after scene 2).
fn ordered_mixed()->(Document,Vec<String>,std::path::PathBuf){
    let (mut d,ids,path)=add_tail(scene());
    let c=d.composition_mut();
    c.layer_order.retain(|id|!ids[..2].contains(id));
    c.layer_order.insert(0,ids[0].clone());
    let first=c.layer_order.iter().position(|id|c.layers.iter().any(|l|&l.id==id&&l.scene_3d&&l.camera.is_none()&&l.light.is_none())).unwrap();
    c.layer_order.insert(first+1,ids[1].clone());
    d.validate().unwrap();
    (d,ids,path)
}
#[test]
fn mixed_refraction_halo_full_native_stage_refuses_before_gpu(){
    let (mut d,_,path)=ordered_mixed();
    editor::feature(&mut d,"screen-refraction.v1");
    d.validate().unwrap();
    let e=render::at_time_gpu_preview_region_cancelable(&d,Time::new(0,1).unwrap(),RegionRect::new(129,97,[8,8,121,89]).unwrap(),&||false).err().unwrap();
    assert_eq!(e.code,"REGION_UNSUPPORTED");assert!(e.message.contains("entire composition"),"{e:?}");
    std::fs::remove_file(path).unwrap();
}
#[test]
#[ignore="exclusive GPU ordered mixed native groups, transformed 2D and exact raw rectangle"]
fn actual_ordered_mixed_3d_groups_original_coordinates_raw_exact(){
    let (mut d,ids,path)=ordered_mixed();let t=Time::new(0,1).unwrap();
    for depth in [8,16,32]{
        aetherflow_headless::precision::set(&mut d,depth).unwrap();d.validate().unwrap();
        let oracle=full(&d);
        for rect in [[31,21,71,65],[0,0,15,15],[117,83,129,97]]{
            let r=RegionRect::new(129,97,rect).unwrap();let cap=profile_capture::begin();
            let got=render::at_time_gpu_preview_region_cancelable(&d,t,r,&||false).unwrap().readback_image().unwrap();
            assert_eq!(got.pixels,crop(&oracle,129,rect));
            let report=cap.finish_report();let n=|name:&str|report.counters.iter().find(|v|v.label==name).map_or(0,|v|v.sum);
            assert_eq!(n("Region native ordered 3D stages"),2);
            assert_eq!(n("Region native ordered 2D stages"),3);
            assert!(n("3D region actual completed shading workgroups")<n("3D region full-frame baseline workgroups"));
        }
        assert_eq!(full(&d),oracle);
    }
    // Invisible ordinary separator must preserve group boundaries.
    d.composition_mut().layers.iter_mut().find(|l|l.id==ids[1]).unwrap().visible=false;
    d.validate().unwrap();
    let oracle=full(&d);let r=RegionRect::new(129,97,[31,21,71,65]).unwrap();
    let cap=profile_capture::begin();
    assert_eq!(render::at_time_gpu_preview_region_cancelable(&d,t,r,&||false).unwrap().readback_image().unwrap().pixels,crop(&oracle,129,r.pixels()));
    let p=cap.finish_report();assert_eq!(p.counters.iter().find(|x|x.label=="Region native ordered 3D stages").unwrap().sum,2);
    std::fs::remove_file(path).unwrap();
}
#[test]
#[ignore="exclusive native GPU mixed 2D/3D ROI exactness plus dispatch qualification"]
fn actual_native_region_tail_image_text_solid_raw_exact(){
    let (mut d,ids,path)=add_tail(scene());let time=Time::new(0,1).unwrap();
    let p=&mut d.composition_mut().render_engine.preview;
    p.geometry_ao=true;p.diffuse_bounce=true;p.diffuse_gi_denoise=true;p.diffuse_path_samples=4;
    for f in ["render-engine-properties.v1","geometry-ao.v1","diffuse-bounce.v1","diffuse-gi-denoise.v1","diffuse-path-samples.v1","scene-antialias.v1"]{if aetherflow_headless::document::FEATURES.contains(&f){editor::feature(&mut d,f);}}
    d.composition_mut().scene_samples=4;
    for depth in [8,16,32]{
        aetherflow_headless::precision::set(&mut d,depth).unwrap();
        d.validate().unwrap();
        let a=full(&d);
        let mut no_overlays=d.clone();for l in &mut no_overlays.composition_mut().layers{if ids.contains(&l.id){l.visible=false;}}
        let without=full(&no_overlays);
        assert!(a.iter().zip(&without).filter(|(x,y)|x!=y).count()>50,"actual overlays must be present");
        for rect in [[31,21,91,69],[0,0,15,15],[117,83,129,97]]{
            let r=RegionRect::new(129,97,rect).unwrap();let cap=profile_capture::begin();
            let im=render::at_time_gpu_preview_region_cancelable(&d,time,r,&||false).unwrap().readback_image().unwrap();
            let report=cap.finish_report();let count=|label:&str|report.counters.iter().find(|v|v.label==label).map_or(0,|v|v.sum);
            assert_eq!(im.pixels,crop(&a,129,rect),"mixed 2D/3D ROI exactness depth {depth} rect {rect:?}");
            assert!(count("3D region actual completed shading workgroups")<221);
            let [w,h]=r.extent();let groups=w.div_ceil(8)*h.div_ceil(8);
            assert_eq!(count("Region affine 2D overlay workgroups"),u64::from(groups)*2);
            assert_eq!(count("Region native 2D text copied original pixels"),u64::from(w)*u64::from(h));
            assert_eq!(count("Region native 2D text full-domain source pixels"),129*97);
            eprintln!("mixed 2D/3D depth {depth} rect {rect:?}, 3D groups={}, two affine overlays groups={}, text-only full-domain raster + exact ROI native copy; raw exact",count("3D region actual completed shading workgroups"),groups*2);
        }
        assert_eq!(a,full(&d));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore="exclusive native GPU visible editor Guide overlay original-coordinate raw ROI exactness"]
fn actual_native_visible_guide_solid_image_region_raw_exact(){
    let (mut d,ids,path)=add_tail(scene());let time=Time::new(0,1).unwrap();
    d=aetherflow_headless::guide_layer::set(&d,&ids[0],true).unwrap();
    d=aetherflow_headless::guide_layer::set(&d,&ids[1],true).unwrap();
    for depth in [8,16,32]{
        aetherflow_headless::precision::set(&mut d,depth).unwrap();d.validate().unwrap();
        let clean=render::at_time_gpu_preview_cancelable(&d,time,1,&||false).unwrap();
        let display=aetherflow_headless::guide_layer::overlay(&d,time,1,&clean,&||false).unwrap().readback_image().unwrap();
        let production=clean.readback_image().unwrap();assert!(display.pixels.iter().zip(&production.pixels).filter(|(a,b)|a!=b).count()>50);
        for rect in [[31,21,91,69],[0,0,15,15],[117,83,129,97]]{
            let r=RegionRect::new(129,97,rect).unwrap();let cap=profile_capture::begin();
            let actual=render::at_time_gpu_preview_region_cancelable(&d,time,r,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
            assert_eq!(actual.pixels,crop(&display.pixels,129,rect),"visible Guide exact native ROI depth {depth} rect {rect:?}");
            let count=|label:&str|report.counters.iter().find(|v|v.label==label).map_or(0,|v|v.sum);
            assert_eq!(count("Region native editor Guide layers"),2);assert_eq!(count("Region native Guide copied original pixels"),u64::from(actual.width)*u64::from(actual.height)*2);
            assert!(count("3D region actual completed shading workgroups")<221);
            let final_oracle=render::at_time_gpu_region_cancelable(&d,time,r,&||false).unwrap().readback_image().unwrap();
            let mut hidden=d.clone();for layer in &mut hidden.composition_mut().layers{if layer.guide_layer{layer.visible=false;}}
            let final_hidden=render::at_time_gpu_region_cancelable(&hidden,time,r,&||false).unwrap().readback_image().unwrap();assert_eq!(final_oracle.pixels,final_hidden.pixels,"Final ROI must never include Guide");
        }
    }
    std::fs::remove_file(path).unwrap();
}


#[test]
#[ignore="exclusive Metal exact ordered mixed screen-refraction dependency halo"]
fn actual_ordered_mixed_screen_refraction_halo_exact(){
    let (mut d,_,path)=ordered_mixed();let t=Time::new(0,1).unwrap();
    let heroes:Vec<String>=d.composition().layers.iter().filter(|l|l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.kind!="null").map(|l|l.id.clone()).collect();
    for id in &heroes{
        let mut s=lighting::surface(&d,id).unwrap();s.transmission=0.83;s.ior=2.7;
        lighting::set(&mut d,id,s,lighting::Light::default()).unwrap();
    }
    editor::feature(&mut d,"screen-refraction.v1");
    d.validate().unwrap();
    let oracle=full(&d);let mut no_screen=d.clone();no_screen.required_features.retain(|f|f!="screen-refraction.v1");
    let legacy=full(&no_screen);
    assert!(oracle.iter().zip(&legacy).any(|(a,b)|a!=b),"actual screen refraction must causally change pixels");
    for rect in [[45,32,75,56],[0,0,12,12],[118,84,129,97]]{
        let r=RegionRect::new(129,97,rect).unwrap();let cap=profile_capture::begin();
        let got=render::at_time_gpu_preview_region_cancelable(&d,t,r,&||false).unwrap().readback_image().unwrap();
        assert_eq!(got.pixels,crop(&oracle,129,rect));
        let report=cap.finish_report();let n=|name:&str|report.counters.iter().find(|v|v.label==name).map_or(0,|v|v.sum);
        assert_eq!(n("Region native ordered 3D stages"),2);
        assert!(n("Region exact prior backdrop copied pixels")>0);
        assert!(n("3D region actual completed shading workgroups")<n("3D region full-frame baseline workgroups"));
    }
    std::fs::remove_file(path).unwrap();
}

fn add_levels_adjustments(mut d:Document)->Document{
    let mut effect=aetherflow_headless::effects::default_effect(aetherflow_headless::plugin_api::BUILTIN_LEVELS_ID);
    effect.params.insert("rgbGamma".into(),1.17);effect.params.insert("redGamma".into(),0.93);
    effect.params.insert("rgbClipWhite".into(),0.);effect.params.insert("redClipWhite".into(),0.);
    effect.params.insert("alphaOutputBlack".into(),0.12);effect.amount=0.8;
    let mut grade=aetherflow_headless::creative::solid("roi-levels-partial".into(),"Native partial Levels".into(),[129.,97.],[64.5,48.5],[0.;4],None);
    grade.kind="adjustment".into();grade.opacity=0.57;grade.effects=vec![effect.clone()];
    let c=d.composition_mut();let index=c.layer_order.iter().position(|id|c.layers.iter().any(|l|&l.id==id&&l.scene_3d&&l.camera.is_none()&&l.light.is_none())).unwrap()+1;
    c.layer_order.insert(index,grade.id.clone());c.layers.push(grade);
    effect.params.insert("blueGamma".into(),1.09);effect.amount=1.;
    let mut last=aetherflow_headless::creative::solid("roi-levels-tail".into(),"Native tail Levels".into(),[129.,97.],[64.5,48.5],[0.;4],None);
    last.kind="adjustment".into();last.effects=vec![effect];last.opacity=1.;
    d.composition_mut().layer_order.push(last.id.clone());d.composition_mut().layers.push(last);
    editor::feature(&mut d,"adjustment-layers.v1");editor::feature(&mut d,"color-effects.v1");editor::feature(&mut d,"image-effects.v1");
    d.validate().unwrap();d
}
fn bits(p:&[[f32;4]])->Vec<u32>{p.iter().flatten().map(|v|v.to_bits()).collect()}
#[test]
#[ignore="exclusive native GPU: exact stock Levels adjustment mixed Region 8/16/32, alpha/HDR and partial-opacity parity"]
fn actual_native_levels_adjustment_region_exact_original_crop(){
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences().unwrap();
    let (base,_,path)=ordered_mixed();let mut d=add_levels_adjustments(base.clone());let t=Time::new(0,1).unwrap();
    for depth in [8,16,32]{
        aetherflow_headless::precision::set(&mut d,depth).unwrap();d.validate().unwrap();
        let mut ungraded=base.clone();aetherflow_headless::precision::set(&mut ungraded,depth).unwrap();
        let oracle=full(&d);let before=full(&ungraded);
        assert!(oracle.iter().zip(&before).any(|(a,b)|bits(&[*a])!=bits(&[*b])),"actual authored grade not applied");
        assert!(oracle.iter().any(|p|p[3]>0.&&p[3]<1.),"translucent coverage must be exercised");
        for rect in [[31,21,71,65],[0,0,15,15],[117,83,129,97]]{
            let r=RegionRect::new(129,97,rect).unwrap();let cap=profile_capture::begin();
            let im=render::at_time_gpu_preview_region_cancelable(&d,t,r,&||false).unwrap().readback_image().unwrap();let p=cap.finish_report();
            assert_eq!(bits(&im.pixels),bits(&crop(&oracle,129,rect)),"exact pointwise Levels region depth {depth}, {rect:?}");
            let n=|k:&str|p.counters.iter().find(|x|x.label==k).map_or(0,|x|x.sum);
            assert_eq!(n("Region native pointwise Levels adjustment stages"),2);
            assert_eq!(n("Region native pointwise Levels adjustment pixels"),u64::from(im.width)*u64::from(im.height)*2);
            assert!(n("3D region actual completed shading workgroups")<n("3D region full-frame baseline workgroups"));
        }
        assert_eq!(bits(&full(&d)),bits(&oracle),"ROI must not change ordinary Full");
    }
    std::fs::remove_file(path).unwrap();
}
#[test]
fn region_levels_adjustment_refuses_mask_and_unqualified_effect_before_gpu(){
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences().unwrap();
    let (base,_,path)=ordered_mixed();let d=add_levels_adjustments(base);let t=Time::new(0,1).unwrap();let rect=RegionRect::new(129,97,[31,21,71,65]).unwrap();
    for mode in 0..2{
        let mut bad=d.clone();let grade=bad.composition_mut().layers.iter_mut().find(|l|l.id=="roi-levels-tail").unwrap();
        if mode==0{grade.masks=serde_json::from_value(serde_json::json!([{"shape":{"kind":"rectangle","points":[[8,4],[24,20]]},"mode":"add","enabled":true,"inverted":false,"opacity":0.5}])).unwrap();
            for feature in ["shape-masks.v1","masked-adjustment-layers.v1"]{editor::feature(&mut bad,feature);}
        }else{grade.effects=vec![aetherflow_headless::effects::default_effect("invert")];}
        bad.validate().unwrap();
        let e=render::at_time_gpu_preview_region_cancelable(&bad,t,rect,&||false).err().unwrap();assert_eq!(e.code,"REGION_UNSUPPORTED");assert!(e.message.contains("Levels"),"{e:?}");
    }
    std::fs::remove_file(path).unwrap();
}
