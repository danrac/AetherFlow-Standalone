
    use aetherflow_headless::{text3d::materials::{set,assign,delete,Material,DEFAULT_ID},document::Document,lighting::Surface};
    use aetherflow_headless::{editor, lighting, primitives, scene3d, document::Time, render};
    fn fixture()->(Document,String,String){
        let mut d=editor::blank();
        let c=d.composition_mut();c.width=160;c.height=120;c.scene_samples=16;
        c.layers[0].size=[160.,120.];c.layers[0].color_linear=[0.09,0.3,0.12,1.];c.layers[0].visible=false;
        editor::feature(&mut d,"scene-antialias.v1");editor::feature(&mut d,"scene-quality.v1");
        let (d,back)=primitives::add(&d,"cube").unwrap();
        let (mut d,cut)=primitives::add(&d,"cube").unwrap();
        for (id,scale,z) in [(&back,0.43,-24.),(&cut,0.20,35.)] {
            let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
            let t=l.object_transform.as_mut().unwrap();t.position=[80.35,60.35,z];t.scale=[scale;3];t.rotation=if id==&cut{[0.,0.,18.]}else{[0.;3]};
        }
        let d=set(&d,"holdout",Some(Material{name:"Alpha / Holdout".into(),surface:Surface{model:lighting::Model::Holdout,..Default::default()},graph:None})).unwrap();
        let d=assign(&d,&[cut.clone()],None,"holdout").unwrap();
        (d,back,cut)
    }
    #[test]
    fn geometry_holdout_strict_native_material_admission(){
        let (d,_,cut)=fixture();
        assert_eq!(lighting::surface(&d,&cut).unwrap().model,lighting::Model::Holdout);
        let mut bad=d.clone();bad.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().opacity=0.5;assert!(bad.validate().is_err());
        let mut bad=d.clone();bad.required_features.retain(|f|f!=lighting::HOLDOUT_FEATURE);assert!(bad.validate().is_err());
        let mut bad=d.clone();bad.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().scene_3d=false;assert!(bad.validate().is_err());
        let (solid,solid_id)=(editor::blank(),"solid-blue".to_string());
        let solid=scene3d::toggle(&solid,&[solid_id.clone()],true).unwrap();
        let solid=set(&solid,"holdout",Some(Material{name:"Cut".into(),surface:Surface{model:lighting::Model::Holdout,..Default::default()},graph:None})).unwrap();
        let solid=assign(&solid,&[solid_id.clone()],None,"holdout").unwrap();assert_eq!(lighting::surface(&solid,&solid_id).unwrap().model,lighting::Model::Holdout);
        let removed=delete(&solid,"holdout").unwrap();assert!(removed.composition().layers[0].material.is_none());
    }
    #[test]
    #[ignore="native GPU actual depth matte, AA, and export regression"]
    fn geometry_holdout_native_depth_coverage_export(){
        let (d,back,cut)=fixture();let t=Time::new(0,1).unwrap();
        let draw=|doc:&Document|render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
        let actual=draw(&d);let center=(60*160+80) as usize;
        assert_eq!(actual.pixels[center],[0.;4]);
        assert!(actual.pixels.iter().any(|p|p[3]==1.));
        assert!(actual.pixels.iter().any(|p|p[3]>0.&&p[3]<1.));
        let mut hidden=d.clone();hidden.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().visible=false;
        let base=draw(&hidden);assert_eq!(base.pixels[center][3],1.);
        // Actual secondary packet admission: positive ordinary cube contributes
        // its 12 shadow/AO and ray faces; Holdout contributes none, even
        // when all secondary passes are enabled simultaneously.
        let mut transport=d.clone();
        editor::feature(&mut transport,"render-engine-properties.v1");
        {let p=&mut transport.composition_mut().render_engine.final_render;
            p.geometry_ao=true;p.scene_reflections=true;p.scene_refraction=true;p.diffuse_bounce=true;}
        let normal=assign(&transport,&[cut.clone()],None,DEFAULT_ID).unwrap();
        let capture=aetherflow_headless::profile_capture::begin();let _=draw(&normal);let normal_report=capture.finish_report();
        let capture=aetherflow_headless::profile_capture::begin();let _=draw(&transport);let holdout_report=capture.finish_report();
        for name in ["3D opaque shadow/AO faces","3D reflection and refraction faces"]{
            let n=normal_report.counters.iter().find(|c|c.label==name).unwrap().sum;
            let h=holdout_report.counters.iter().find(|c|c.label==name).unwrap().sum;
            assert_eq!((n,h),(24,12),"{name}");
        }

        let inner_edges=actual.pixels.iter().zip(&base.pixels).filter(|(a,b)|a[3]>0.&&a[3]<1.&&b[3]==1.).count();
        assert!(inner_edges>20,"cutout has true antialiased interior edge: {inner_edges}");
        let mut reversed=d.clone();let order=&mut reversed.composition_mut().layer_order;let a=order.iter().position(|id|id==&back).unwrap();let b=order.iter().position(|id|id==&cut).unwrap();order.swap(a,b);
        assert_eq!(actual.pixels,draw(&reversed).pixels,"depth, not layer order");
        // Ordinary front geometry must remain visible through a farther holdout.
        let mut far=d.clone();far.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().object_transform.as_mut().unwrap().position[2]=-100.;
        assert_eq!(base.pixels,draw(&far).pixels,"far holdout is invisible to foreground/secondary transport");
        let mut plate=d.clone();plate.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap().visible=true;
        let plate_result=draw(&plate);assert_eq!(plate_result.pixels[center][3],1.);
        for (a,b) in plate_result.pixels[center][..3].iter().zip([0.09f32,0.3,0.12]){assert!((*a-b).abs()<0.002);}
        // An invisible 2D layer still separates native 3D depth groups.
        let mut separate=d.clone();let order=&mut separate.composition_mut().layer_order;*order=vec![back.clone(),"solid-blue".into(),cut.clone()];
        assert_eq!(base.pixels,draw(&separate).pixels);
        let mut layout=d.clone();aetherflow_headless::scene_render_settings::request_layout_viewport(&mut layout);
        let l=render::at_time_gpu_preview_cancelable(&layout,t,1,&||false).unwrap().readback_image().unwrap();assert_eq!(l.pixels[center][3],1.);
        let layers=d.composition().layer_order.iter().filter_map(|id|d.composition().layers.iter().find(|l|l.id==*id&&l.scene_3d)).collect::<Vec<_>>();let mut cpu=vec![[0.;4];160*120];scene3d::composite_cpu(&d,&layers,t,&mut cpu,0).unwrap();
        let alpha_error=cpu.iter().zip(&actual.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.125).count();
        assert_eq!(cpu[center],[0.;4]);assert!(alpha_error<=4,"CPU/GPU alpha coverage deviations: {alpha_error}");
        let reopened=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(actual.pixels,draw(&reopened).pixels);
        let gpu=render::at_time_gpu_cancelable(&d,t,&||false).unwrap();
        let png=aetherflow_headless::export::gpu_image_bytes(&gpu,aetherflow_headless::export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap();
        let png=image::load_from_memory(&png).unwrap().to_rgba8();assert_eq!(png.get_pixel(80,60).0,[0;4]);
        assert!(png.pixels().any(|p|p[3]>0&&p[3]<255));assert!(png.pixels().any(|p|p[3]==255));
        if let Some(dir)=std::env::var_os("AF_HOLDOUT_PROOFS"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();png.save(dir.join("native-depth-holdout.png")).unwrap();std::fs::write(dir.join("native-depth-holdout.afp"),d.serialize().unwrap()).unwrap();for (label,doc,pixels) in [("native-no-holdout",&hidden,&base),("native-below-2d",&plate,&plate_result),("native-far-holdout",&far,&draw(&far)),("native-layout",&layout,&l)]{std::fs::write(dir.join(format!("{label}.png")),render::png_bytes(pixels).unwrap()).unwrap();if label!="native-layout"{std::fs::write(dir.join(format!("{label}.afp")),doc.serialize().unwrap()).unwrap();}}}
    }
