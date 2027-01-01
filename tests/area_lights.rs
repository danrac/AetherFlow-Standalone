use aetherflow_headless::{
    document::Time,
    editor, lighting, primitives, render,
    scene_lights::{self, Kind},
    session::{Command, Session},
    storage,
};

#[test]
fn rectangle_projects_real_area_with_partial_occlusion_and_one_sided_emission() {
    let (mut d, id) = scene_lights::create(&editor::blank(), Kind::Area).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.object_transform.as_mut().unwrap().position = [0., 0., 10.];
    let s = l.light.as_mut().unwrap();
    s.area_width = 4.;
    s.area_height = 8.;
    s.shadows = true;
    let time = Time::new(0, 1).unwrap();
    let shade = |d: &aetherflow_headless::document::Document,
                 blockers: &[scene_lights::Occluder]| {
        let lights = scene_lights::resolved(d, time).unwrap();
        scene_lights::contribution(
            &lighting::Surface {
                specular: 0.,
                ..Default::default()
            },
            [0.; 3],
            [0., 0., 1.],
            [0., 0., 1.],
            [1.; 3],
            &lights,
            blockers,
        )[0]
    };
    // Four equal cells at (+/-1,+/-2,10), cosines at both ends = 10/sqrt(105).
    let expected = 32. * 100. / (105. * 105.);
    assert!((shade(&d, &[]) - expected).abs() < 1e-10);
    let left = [
        [[-20., -20., 5.], [0., -20., 5.], [0., 20., 5.]],
        [[-20., -20., 5.], [0., 20., 5.], [-20., 20., 5.]],
    ];
    assert!((shade(&d, &left) - expected * 0.5).abs() < 1e-10);
    let mut bad = d.clone();
    bad.required_features.retain(|f| f != "area-light.v1");
    assert!(bad.validate().is_err());
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .rotation[1] = 180.;
    assert_eq!(shade(&d, &[]), 0.);
    let mut session = Session::new(d.clone()).unwrap();
    for (t, v) in [(0, 4.), (1, 20.)] {
        let snap = session.snapshot();
        let l = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        session
            .apply(
                snap.revision,
                &[editor::property(
                    l,
                    "lightAreaWidth",
                    serde_json::json!(v),
                    Time::new(t, 1).unwrap(),
                    true,
                )],
            )
            .unwrap();
    }
    let reopened =
        storage::parse_project(&session.snapshot().document.serialize().unwrap()).unwrap();
    assert_eq!(
        scene_lights::resolved(&reopened, Time::new(1, 2).unwrap()).unwrap()[0]
            .source
            .area_width,
        12.
    );
    session.undo(session.revision()).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    let bad = scene_lights::Source {
        kind: Kind::Area,
        area_width: 0.,
        ..Default::default()
    };
    assert!(session
        .apply(
            session.revision(),
            &[Command::LightSettings {
                layer: id,
                value: bad
            }]
        )
        .is_err());
}

#[test]
#[ignore = "requires native GPU"]
fn rectangle_native_panel_orientation_size_and_pass_sample_count() {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 128;
    c.height = 96;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let t = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    t.position = [64., 48., 0.];
    t.scale = [3., 3., 0.01];
    t.rotation = [0.; 3];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            enabled: true,
            color: [0.6; 3],
            specular: 0.,
            ..Default::default()
        },
        lighting::Light {
            ambient: 0.,
            intensity: 0.,
            fill: None,
            ..Default::default()
        },
    )
    .unwrap();
    let (mut d, id) = scene_lights::create(&d, Kind::Area).unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    let q = &mut d.composition_mut().render_engine;
    q.preview.transport_samples = 1;
    q.final_render.transport_samples = 16;
    let time = Time::new(0, 1).unwrap();
    let draw = |width, rotation, preview| {
        let mut doc = d.clone();
        let l = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let t = l.object_transform.as_mut().unwrap();
        t.position = [64., 48., 100.];
        t.rotation = [0., rotation, 0.];
        let s = l.light.as_mut().unwrap();
        s.area_width = width;
        s.area_height = 60.;
        doc.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let f = if preview {
            render::at_time_gpu_preview_cancelable(&doc, time, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(&doc, time, &|| false)
        }
        .unwrap();
        let image = f.readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        image.pixels[48 * 128 + 64][0]
    };
    let wide = draw(120., 0., false);
    assert!(wide > 0.2 && wide < 0.43);
    assert!(draw(20., 0., false) < 0.1);
    assert_eq!(draw(120., 180., false), 0.);
    assert!(draw(120., 0., true) > wide + 0.02);
    assert_eq!(draw(120., 0., false), wide);
}

#[test]
fn disk_and_square_are_native_physical_emitters_and_preserve_rectangle_defaults(){
    use scene_lights::AreaShape;
    let (mut d,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
    let t=Time::new(0,1).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.object_transform.as_mut().unwrap().position=[0.,0.,10.];
    let s=l.light.as_mut().unwrap();s.area_width=8.;s.area_height=8.;s.shadows=true;
    let serial=d.serialize().unwrap();
    assert!(!String::from_utf8_lossy(&serial).contains("area_shape"));
    let shade=|doc:&aetherflow_headless::document::Document,blockers:&[scene_lights::Occluder]|{
        let l=scene_lights::resolved(doc,t).unwrap();
        scene_lights::contribution(&lighting::Surface{specular:0.,..Default::default()},[0.;3],[0.,0.,1.],[0.,0.,1.],[1.;3],&l,blockers)[0]
    };
    let legacy=shade(&d,&[]);
    let mut sess=Session::new(d.clone()).unwrap();
    let apply_shape=|sess:&mut Session,shape| {
        let mut value=sess.document().composition().layers.iter().find(|l|l.id==id).unwrap().light.clone().unwrap();
        value.area_shape=shape;
        sess.apply(sess.revision(),&[Command::LightSettings{layer:id.clone(),value}]).unwrap();
    };
    apply_shape(&mut sess,AreaShape::Square);
    assert_eq!(shade(sess.document(),&[]),legacy,"square is identical to equal-sided legacy rectangle");
    apply_shape(&mut sess,AreaShape::Disk);
    let resolved=scene_lights::resolved(sess.document(),t).unwrap();
    let emitter=resolved[0].area.unwrap();
    assert_eq!(emitter.shape,AreaShape::Disk);
    assert_eq!(resolved[0].source.emitter_area(),16.*std::f64::consts::PI);
    let mut expected=0.;
    for i in 0..emitter.samples {
        let p=emitter.sample([0.,0.,10.],i);
        let radial2=p[0]*p[0]+p[1]*p[1];
        assert!(radial2<16. && p[2]==10.);
        expected+=16.*std::f64::consts::PI*100./(100.+radial2).powi(2)/emitter.samples as f64;
    }
    assert!((shade(sess.document(),&[])-expected).abs()<1e-12);
    let blockers=[[[ -20.,-20.,5.],[0.,-20.,5.],[0.,20.,5.]], [[-20.,-20.,5.],[0.,20.,5.],[-20.,20.,5.]]];
    assert!((shade(sess.document(),&blockers)-expected*0.5).abs()<1e-12);
    let mut back=sess.document().clone();
    back.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation[1]=180.;
    assert_eq!(shade(&back,&[]),0.);
    let mut bad=sess.document().clone();bad.required_features.retain(|f|f!=scene_lights::AREA_SHAPES_FEATURE);
    assert!(bad.validate().is_err());
    assert_eq!(storage::parse_project(&sess.document().serialize().unwrap()).unwrap(),*sess.document());
    sess.undo(sess.revision()).unwrap();sess.undo(sess.revision()).unwrap();
    assert_eq!(sess.document(),&d);
}
#[test]
fn disk_concentric_mapping_is_inside_symmetric_equal_area(){
    use scene_lights::concentric_disk;
    let n=256;let(mut sx,mut sy,mut r2)=(0.,0.,0.);
    for i in 0..n {for j in 0..n{
        let x=(i as f64+0.5)/n as f64-0.5;
        let y=(j as f64+0.5)/n as f64-0.5;
        let (u,v)=concentric_disk(x,y);
        assert!(u*u+v*v<=0.25+1e-12);
        sx+=u;sy+=v;r2+=u*u+v*v;
    }}
    assert!(sx.abs()<1e-10 && sy.abs()<1e-10);
    assert!((r2/(n*n) as f64-0.125).abs()<1e-5);
    assert_eq!(concentric_disk(0.,0.),(0.,0.));
}
#[test]
fn linked_shape_reads_animated_width_and_refuses_independent_height_keys(){
    use scene_lights::AreaShape;
    let (mut d,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.light.as_mut().unwrap().area_height=123.;
    let mut session=Session::new(d).unwrap();
    let shape=|session:&mut Session,shape| {
        let mut value=session.document().composition().layers.iter().find(|l|l.id==id).unwrap().light.clone().unwrap();value.area_shape=shape;
        session.apply(session.revision(),&[Command::LightSettings{layer:id.clone(),value}])
    };
    shape(&mut session,AreaShape::Disk).unwrap();
    for (t,v) in [(0,40.),(1,80.)]{
        let l=session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
        let cmd=editor::property(l,"lightAreaWidth",serde_json::json!(v),Time::new(t,1).unwrap(),true);
        session.apply(session.revision(),&[cmd]).unwrap();
    }
    let check=|session:&Session|scene_lights::resolved(session.document(),Time::new(1,2).unwrap()).unwrap()[0].clone();
    let light=check(&session);
    assert_eq!(light.source.area_width,60.);assert_eq!(light.source.effective_area_height(),60.);
    let layer=session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
    assert_eq!(aetherflow_headless::evaluate::value(layer,"lightAreaHeight",Time::new(1,2).unwrap()).unwrap().as_f64(),Some(60.));
    let refused=editor::property(layer,"lightAreaHeight",serde_json::json!(70.),Time::new(0,1).unwrap(),false);
    assert!(session.apply(session.revision(),&[refused]).is_err());
    shape(&mut session,AreaShape::Rectangle).unwrap();
    assert_eq!(check(&session).source.effective_area_height(),123.);
    let l=session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
    let cmd=editor::property(l,"lightAreaHeight",serde_json::json!(90.),Time::new(0,1).unwrap(),true);
    session.apply(session.revision(),&[cmd]).unwrap();
    let before=session.snapshot();
    assert!(shape(&mut session,AreaShape::Square).is_err());
    assert_eq!(session.snapshot().document,before.document);
}

#[test]
#[ignore="requires actual native GPU; physical disk vs square direct and exact alpha"]
fn disk_native_panel_one_sample_projected_area_and_shape_orientation(){
    use scene_lights::AreaShape;
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=96;c.height=64;
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    tr.position=[48.,32.,0.];tr.scale=[3.,3.,0.01];tr.rotation=[0.;3];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,color:[0.6;3],specular:0.,..Default::default()},
        lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut d,id)=scene_lights::create(&d,Kind::Area).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,scene_lights::AREA_SHAPES_FEATURE);
    d.composition_mut().render_engine.final_render.transport_samples=1;
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[48.,32.,120.];tr.rotation=[0.;3];
    let s=l.light.as_mut().unwrap();s.area_width=80.;s.area_height=80.;
    let draw=|area_shape,rotation,samples|{
        let mut doc=d.clone();doc.composition_mut().render_engine.final_render.transport_samples=samples;
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.light.as_mut().unwrap().area_shape=area_shape;l.object_transform.as_mut().unwrap().rotation[1]=rotation;
        doc.validate().unwrap();let _=aetherflow_headless::gpu_scene::take_used();
        let image=render::at_time_gpu_cancelable(&doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());image.pixels
    };
    let rect=draw(AreaShape::Rectangle,0.,1);let square=draw(AreaShape::Square,0.,1);let disk=draw(AreaShape::Disk,0.,1);let back=draw(AreaShape::Disk,180.,1);
    assert_eq!(rect,square);
    let i=32*96+48;
    assert!(rect[i][0]>0.1);
    assert!((disk[i][0]/rect[i][0]-std::f32::consts::FRAC_PI_4).abs()<1e-5);
    assert_eq!(back[i][0],0.);
    assert!(rect.iter().zip(&disk).all(|(a,b)|a[3].to_bits()==b[3].to_bits()));
    let many=draw(AreaShape::Disk,0.,16);
    assert_ne!(disk,many);assert_eq!(many,draw(AreaShape::Disk,0.,16));
}

#[test]
fn combined_fast_engine_keeps_authored_disk_shape_and_effective_direct_light(){
    use aetherflow_headless::scene_render_settings::{self as rs,Engine,Capability};
    let(mut d,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
    let light=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap();
    light.area_shape=scene_lights::AreaShape::Disk;light.area_width=80.;light.area_height=80.;
    editor::feature(&mut d,scene_lights::AREA_SHAPES_FEATURE);editor::feature(&mut d,"render-engine-properties.v1");
    let before=d.clone();let resolved=scene_lights::resolved(&d,Time::new(0,1).unwrap()).unwrap();
    editor::feature(&mut d,rs::ENGINE_FEATURE);d.composition_mut().render_engine.engine=Engine::FastRaster;d.validate().unwrap();
    assert!(Engine::FastRaster.supports(Capability::DirectLight));assert!(!Engine::FastRaster.supports(Capability::DirectShadow));
    let switched=scene_lights::resolved(&d,Time::new(0,1).unwrap()).unwrap();
    assert_eq!(switched.len(),resolved.len());
    for(a,b)in switched.iter().zip(&resolved){assert_eq!(a.source,b.source);assert_eq!(a.emission,b.emission);assert_eq!(a.vector,b.vector);}
    assert_eq!(d.composition().layers,before.composition().layers);assert_eq!(d.composition().render_engine.final_render,before.composition().render_engine.final_render);
    let reopened=storage::parse_project(&d.serialize().unwrap()).unwrap();assert_eq!(reopened,d);
    let mut session=Session::new(before.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
}

#[test]
#[ignore="exclusive native GPU lease"]
fn combined_fast_engine_native_disk_direct_area_and_advanced_restore(){
    use aetherflow_headless::scene_render_settings::{self as rs,Engine};
    use scene_lights::AreaShape;
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=96;c.height=64;
    let(mut d,id)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    tr.position=[48.,32.,0.];tr.scale=[3.,3.,0.01];tr.rotation=[0.;3];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,color:[0.6;3],specular:0.,..Default::default()},
        lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let(mut d,id)=scene_lights::create(&d,Kind::Area).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,scene_lights::AREA_SHAPES_FEATURE);editor::feature(&mut d,rs::ENGINE_FEATURE);
    d.composition_mut().render_engine.final_render.transport_samples=1;
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[48.,32.,120.];tr.rotation=[0.;3];
    let s=l.light.as_mut().unwrap();s.area_width=80.;s.area_height=80.;s.area_shape=AreaShape::Disk;
    let draw=|doc:&aetherflow_headless::document::Document|{
        doc.validate().unwrap();let _=aetherflow_headless::gpu_scene::take_used();
        let image=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(aetherflow_headless::gpu_scene::take_used());image.pixels
    };
    let advanced=draw(&d);let mut fast=d.clone();fast.composition_mut().render_engine.engine=Engine::FastRaster;
    let fast_disk=draw(&fast);let mut square=fast.clone();square.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().area_shape=AreaShape::Square;
    let fast_square=draw(&square);let i=32*96+48;assert!(fast_square[i][0]>0.1);
    assert!((fast_disk[i][0]/fast_square[i][0]-std::f32::consts::FRAC_PI_4).abs()<1e-5);
    assert!(fast_disk.iter().zip(&fast_square).all(|(a,b)|a[3].to_bits()==b[3].to_bits()));
    let mut effective=d.clone();effective.composition_mut().render_engine.final_render=Engine::FastRaster.effective(effective.composition().render_engine.final_render);
    assert_eq!(draw(&effective),fast_disk);
    fast.composition_mut().render_engine.engine=Engine::Advanced3d;assert_eq!(draw(&fast),advanced);
}
