use aetherflow_headless as af;
use af::{document::{Document,Time},editor,render,region_render::RegionRect};
use std::time::{Duration,Instant};

fn city_fixture()->(Document,String){
    let mut d=editor::blank();let c=d.composition_mut();
    c.layers.clear();c.layer_order.clear();c.width=128;c.height=96;
    let sky=af::creative::solid("sky".into(),"Sky".into(),[128.,96.],[0.,0.],[0.08,0.12,0.18,1.],None);
    c.layers.push(sky);c.layer_order.push("sky".into());
    editor::feature(&mut d,"transform-2d.v1");

    let(mut d,cube)=af::primitives::add(&d,"cube").unwrap();
    let layer=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();
    let p=layer.object_transform.as_mut().unwrap();p.position=[60.,48.,0.];p.scale=[0.17;3];p.rotation=[6.,22.,0.];
    let(mut d,lid)=af::scene_lights::create(&d,af::scene_lights::Kind::Area).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();
    let p=l.object_transform.as_mut().unwrap();p.position=[185.,48.,110.];p.rotation=[0.;3];
    let a=l.light.as_mut().unwrap();a.area_width=40.;a.area_height=40.;a.intensity=24.;a.color=[1.,0.45,0.13];a.shadows=true;
    let mut fog=af::creative::solid("fog".into(),"Density overlay".into(),[128.,96.],[0.,0.],[0.,0.,0.,0.],None);
    let mut e=af::effects::new_effect("density3d");
    for(k,v)in [("source_shape",3.),("grid",0.),("steps",18.),("shadow_steps",3.),("source",0.7),("ambient",0.),("depth_clip",1.)]{e.params.insert(k.into(),v);}
    fog.effects=vec![e];d.composition_mut().layers.push(fog);d.composition_mut().layer_order.push("fog".into());
    for f in ["image-effects.v1","color-effects.v1","transform-2d.v1",af::volume_graph::FEATURE]{editor::feature(&mut d,f);}
    d.validate().unwrap();(d,lid)
}
fn ordinary(d:&Document)->Vec<[f32;4]>{
    let start=Instant::now();
    render::at_time_gpu_preview_cancelable(d,Time::new(0,1).unwrap(),1,&||start.elapsed()>Duration::from_secs(30)).unwrap().readback_image().unwrap().pixels
}
fn crop(p:&[[f32;4]],w:usize,r:[u32;4])->Vec<[f32;4]>{
    (r[1]as usize..r[3]as usize).flat_map(|y|p[y*w+r[0]as usize..y*w+r[2]as usize].iter().copied()).collect()
}
#[test]
fn proper_reduced_target_validation_cancels_before_gpu(){
    let (d,_)=city_fixture();let t=Time::new(0,1).unwrap();
    assert_eq!(render::at_time_gpu_fast_review_cancelable(&d,t,1,&||false).err().unwrap().code,"INVALID_ARGUMENTS");
    assert_eq!(render::at_time_gpu_fast_review_cancelable(&d,t,2,&||true).err().unwrap().code,"RENDER_SUPERSEDED");
}
#[test]
#[ignore="exclusive native GPU actual scene, fog and off-frame area light"]
fn genuine_projected_scene_and_density_review_preserves_full_and_area_light(){
    let(d,lid)=city_fixture();let t=Time::new(0,1).unwrap();
    let serialized=d.serialize().unwrap();
    let full=ordinary(&d);
    let draw=|d:&Document,divisor|{
        let start=Instant::now();let (frame,work)=render::at_time_gpu_fast_review_cancelable(d,t,divisor,&||start.elapsed()>Duration::from_secs(30)).unwrap();
        let im=frame.readback_image().unwrap();
        assert_eq!([im.width,im.height],[128/divisor,96/divisor]);
        assert_eq!(work.native_scene_groups,1);
        assert_eq!(work.native_scene_pixels,u64::from(im.width)*u64::from(im.height));
        assert_eq!(work.full_raster_fallbacks,0);
        eprintln!("native raster {}x{} {:.3}s",im.width,im.height,start.elapsed().as_secs_f64());im.pixels
    };
    for divisor in [2,4] {
        let lit=draw(&d,divisor);assert_eq!(lit,draw(&d,divisor));
        let mut off=d.clone();off.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().visible=false;
        let dark=draw(&off,divisor);
        assert!(lit.iter().zip(dark).any(|(a,b)|a[0]>b[0]+1e-5),"off-camera warm light must remain in true reduced raster");
    }
    assert_eq!(ordinary(&d),full,"exact Preview pixels must not depend on fast-review request or cache");
    assert_eq!(d.serialize().unwrap(),serialized);
}
#[test]
#[ignore="exclusive native GPU exact regional density + ordered 3D + independent sky"]
fn actual_region_density_matches_full_original_origin_and_counts_native_marches(){
    let (d,lid)=city_fixture();let t=Time::new(0,1).unwrap();
    let full=ordinary(&d);
    let draw=|d:&Document,rect|{
        let r=RegionRect::new(128,96,rect).unwrap();let start=Instant::now();let cap=af::profile_capture::begin();
        let f=render::at_time_gpu_preview_region_cancelable(d,t,r,&||start.elapsed()>Duration::from_secs(30)).unwrap();
        let got=f.readback_image().unwrap();
        let report=cap.finish_report();
        let count=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
        assert_eq!(count("Volume native exact ROI march pixels"),u64::from(got.width)*u64::from(got.height));
        assert!(count("3D region actual completed shading workgroups")<count("3D region full-frame baseline workgroups"));
        eprintln!("native ROI {:?} {:.3}s",rect,start.elapsed().as_secs_f64());
        got.pixels
    };
    for rect in [[4,6,40,32],[63,56,99,82]]{
        let actual=draw(&d,rect);assert_eq!(actual,crop(&full,128,rect));
        let mut off=d.clone();off.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().visible=false;
        let dark=ordinary(&off);assert_eq!(draw(&off,rect),crop(&dark,128,rect));
    }
    assert_eq!(ordinary(&d),full);
}

#[test]
fn valid_audio_and_nested_generated_sources_refuse_exact_roi_before_gpu(){
    af::plugin_api::configure_external_effects_from_user_preferences().unwrap();
    let(mut d,_)=city_fixture();let mut nested=d.composition().clone();nested.id="roi-nested-source".into();nested.layers.clear();nested.layer_order.clear();d.compositions.push(nested);
    for f in ["composition-instances.v1","project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    d.assets.push(af::document::ProjectItem{id:"roi-audio-source".into(),name:"Audio".into(),kind:"audio".into(),color_linear:[0.;4],path:Some("/tmp/cpu-only-nonexistent.wav".into()),duration:Some(1.),size:[1.,1.],shape:None,primitive:None,path_geometry:None});
    let t=Time::new(0,1).unwrap();let r=RegionRect::new(128,96,[4,6,40,32]).unwrap();
    for source in ["roi-audio-source","roi-nested-source"]{
        for effect in ["density3d","gradient"]{
            let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="fog").unwrap();l.source=Some(source.into());l.effects=vec![af::effects::new_effect(effect)];
            d.validate().unwrap();let e=render::at_time_gpu_preview_region_cancelable(&d,t,r,&||false).err().expect("special generated source must refuse before GPU");assert_eq!(e.code,"REGION_UNSUPPORTED","{source}/{effect} {e:?}");
        }
    }
}
