use aetherflow_headless::{
    document::{Document, ProjectItem},
    editor, media, render,
    session::{Command, Session},
    tracking,
};
use std::{path::Path, sync::atomic::AtomicBool};
#[test]
#[ignore = "requires generated plate.mov and native media helper beside this test binary"]
fn decoded_plate_tracking_bake_corrections_and_keyed_export() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("out/tracking-keyer-demo/plate.mov");
    assert!(path.is_file());
    let mut d = editor::blank();
    d.composition_mut().width = 384;
    d.composition_mut().height = 256;
    let l = &mut d.composition_mut().layers[0];
    l.name = "Tracked plate".into();
    l.position = [0., 0.];
    l.size = [192., 128.];
    l.transform.scale = [2., 2.];
    l.tracks.clear();
    l.source = Some("plate-source".into());
    l.effects = vec![aetherflow_headless::effects::default_effect("chroma_key")];
    let id = l.id.clone();
    d.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        id: "plate-source".into(),
        name: "Synthetic plate".into(),
        kind: "video".into(),
        size: [192., 128.],
        path: Some(path.display().to_string()),
        duration: Some(1.),
        shape: None,
        color_linear: [1.; 4],
    });
    for f in [
        "project-items.v1",
        "media-sources.v1",
        "color-effects.v1",
        "image-effects.v1",
        "transform-2d.v1",
    ] {
        editor::feature(&mut d, f);
    }
    let mut target = editor::blank().composition().layers[0].clone();
    target.id = "attachment".into();
    target.name = "Tracked attachment".into();
    target.position = [160., 128.];
    target.size = [8., 8.];
    target.color_linear = [1., 1., 0., 1.];
    target.tracks.clear();
    d.composition_mut().layer_order.push(target.id.clone());
    d.composition_mut().layers.push(target);
    d.validate().unwrap();
    let mut t = tracking::new(&d, &id, 0, 0).unwrap();
    t.first = 0;
    t.last = 23;
    t.points[0].center = [64., 64.];
    t.points[0].feature_radius = 9.;
    t.points[0].search_radius = 30.;
    let mut second = t.points[0].clone();
    second.id = "point-2".into();
    second.name = "Point 2".into();
    second.center = [74., 64.];
    t.points.push(second);
    let cancel = AtomicBool::new(false);
    let t = tracking::analyze(&d, &t, 0, 23, &cancel, |_| {}).unwrap();
    let mut errors = vec![];
    for (point, p) in t.points.iter().enumerate() {
        assert_eq!(p.samples.len(), 24);
        for s in &p.samples {
            assert!(s.valid, "frame {}: {}", s.frame, s.reason);
            assert!((s.source.pts.seconds() - s.frame as f64 / 24.).abs() < 1e-8);
            let x = 64. + point as f64 * 10. + s.frame as f64 * 0.6;
            let y = 64. + s.frame as f64 * 0.35;
            errors.push((s.center[0] - x).hypot(s.center[1] - y));
        }
    }
    errors.sort_by(f64::total_cmp);
    assert!(errors[24] <= 0.5);
    assert!(errors[46] <= 1.);
    eprintln!(
        "decoded ProRes: coverage 48/48 median={} p95={} source px",
        errors[24], errors[46]
    );
    let backwards = tracking::analyze(&d, &t, 10, 0, &cancel, |_| {}).unwrap();
    assert!(backwards.points.iter().all(|p| p
        .samples
        .iter()
        .filter(|s| s.frame <= 10)
        .all(|s| s.valid)));
    assert!(
        !backwards.points[0]
            .samples
            .iter()
            .find(|s| s.frame == 10)
            .unwrap()
            .manual,
        "An automatic result used as a new seed stays automatic"
    );
    tracking::store(&mut d, std::slice::from_ref(&t)).unwrap();
    let keyed = tracking::bake(&d, &t.id, Some("attachment"), true, true, false).unwrap();
    assert!(tracking::bake(&keyed, &t.id, Some("attachment"), true, true, false).unwrap() == keyed);
    assert_eq!(
        tracking::read(&Document::parse(&keyed.serialize().unwrap()).unwrap()),
        tracking::read(&keyed)
    );
    let mut wrapped = t.clone();
    wrapped.last = 2;
    for point in &mut wrapped.points {
        for sample in &mut point.samples {
            sample.center = [64., 64.];
        }
    }
    for sample in &mut wrapped.points[1].samples {
        let angle: f64 = match sample.frame {
            0 => 0.,
            1 => 170.,
            _ => 190.,
        };
        sample.center = [
            64. + 20. * angle.to_radians().cos(),
            64. + 20. * angle.to_radians().sin(),
        ];
    }
    let mut wrapped_doc = d.clone();
    tracking::store(&mut wrapped_doc, &[wrapped]).unwrap();
    let wrapped_bake =
        tracking::bake(&wrapped_doc, &t.id, Some("attachment"), true, false, false).unwrap();
    let rotation = wrapped_bake
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "attachment")
        .unwrap()
        .tracks
        .iter()
        .find(|tr| tr.property == "rotation")
        .unwrap();
    assert!((rotation.keys[2].value.as_f64().unwrap() - 190.).abs() < 1e-6);
    let parented = aetherflow_headless::parenting::assign(
        &d,
        "attachment",
        Some(&id),
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
    )
    .unwrap();
    let parented_bake =
        tracking::bake(&parented, &t.id, Some("attachment"), true, true, false).unwrap();
    let target = parented_bake
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "attachment")
        .unwrap();
    let world = aetherflow_headless::parenting::world(
        &parented_bake,
        target,
        aetherflow_headless::document::Time::new(12, 24).unwrap(),
    )
    .unwrap();
    assert!((world[4] - 174.4).hypot(world[5] - 136.4) < 1.);
    let mut stretched = d.clone();
    stretched
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .transform
        .scale = [2., 1.];
    assert!(tracking::bake(&stretched, &t.id, Some("attachment"), true, true, false).is_err());
    let mut one = t.clone();
    one.points.truncate(1);
    let mut one_doc = d.clone();
    tracking::store(&mut one_doc, std::slice::from_ref(&one)).unwrap();
    let helper = tracking::bake(&one_doc, &t.id, None, false, false, false).unwrap();
    let helper_id = tracking::read(&helper)[0]
        .binding
        .as_ref()
        .unwrap()
        .target
        .clone();
    assert!(
        !helper
            .composition()
            .layers
            .iter()
            .find(|l| l.id == helper_id)
            .unwrap()
            .visible
    );
    let mut manually_edited = keyed.clone();
    let l = manually_edited
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == "attachment")
        .unwrap();
    l.tracks
        .iter_mut()
        .find(|tr| tr.property == "positionX")
        .unwrap()
        .keys[5]
        .value = serde_json::json!(123.);
    assert!(tracking::bake(
        &manually_edited,
        &t.id,
        Some("attachment"),
        true,
        true,
        false
    )
    .is_err());
    let mut changed_clock = d.clone();
    changed_clock.composition_mut().fps = aetherflow_headless::document::Time::new(30, 1).unwrap();
    assert!(tracking::validate_source(&changed_clock, &t).is_err());
    media::purge_caches();
    assert_eq!(tracking::read(&keyed)[0].points[0].samples.len(), 24);
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        0,
        &[Command::ReplaceDocument {
            document: keyed.clone(),
        }],
    )
    .unwrap();
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, d);
    let mut correction = t.clone();
    correction.points[0].anchors.push(tracking::Anchor {
        frame: 20,
        center: [76., 71.],
        offset: [0., 0.],
    });
    let before = correction.points[0]
        .samples
        .iter()
        .find(|s| s.frame == 20)
        .unwrap()
        .clone();
    let corrected = tracking::analyze(&d, &correction, 6, 12, &cancel, |_| {}).unwrap();
    assert_eq!(corrected.points[0].anchors, correction.points[0].anchors);
    assert_eq!(
        *corrected.points[0]
            .samples
            .iter()
            .find(|s| s.frame == 20)
            .unwrap(),
        before
    );
    assert!(tracking::analyze(&d, &t, 0, 23, &AtomicBool::new(true), |_| {}).is_err());
    let frame = render::at_frame(&keyed, 12).unwrap();
    assert!(frame.pixels[0][3] < 1e-6);
    assert!(frame.pixels[(136 * 384 + 144) as usize][3] > 0.9);
    let mut demo = keyed.clone();
    let mut background = editor::blank().composition().layers[0].clone();
    background.id = "replacement-background".into();
    background.name = "Replacement background".into();
    background.position = [0., 0.];
    background.size = [384., 256.];
    background.tracks.clear();
    background.color_linear = [0.08, 0.025, 0.22, 1.];
    demo.composition_mut()
        .layer_order
        .insert(0, background.id.clone());
    demo.composition_mut().layers.push(background);
    demo.validate().unwrap();
    let composited = render::at_frame(&demo, 12).unwrap();
    assert!((composited.pixels[0][0] - 0.08).abs() < 1e-5);
    assert!((composited.pixels[0][3] - 1.).abs() < 1e-6);
    let output = root.join("out/tracking-keyer-demo/Tracking and Keying.aetherflow.json");
    std::fs::write(&output, demo.serialize().unwrap()).unwrap();
    std::fs::write(
        root.join("out/tracking-keyer-demo/demo-frame.png"),
        render::png_bytes(&composited).unwrap(),
    )
    .unwrap();
    std::fs::write(
        root.join("out/tracking-keyer-demo/keyed-frame.png"),
        render::png_bytes(&frame).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore="requires actual generated tracking plate.mov, native GPU and decoder helper"]
fn gpu_stabilization_removes_source_jitter_with_uncropped_edges(){
    use aetherflow_headless::{stabilization,document::Time};
    let path=std::env::var_os("AF_STABILIZATION_PLATE").map(std::path::PathBuf::from)
        .unwrap_or_else(||Path::new(env!("CARGO_MANIFEST_DIR")).join("out/tracking-keyer-demo/plate.mov"));
    assert!(path.is_file(),"generate the existing deterministic tracking plate fixture first");
    let mut doc=editor::blank();
    doc.composition_mut().width=192;doc.composition_mut().height=128;
    let l=&mut doc.composition_mut().layers[0];l.name="Tracked plate".into();l.position=[0.,0.];l.size=[192.,128.];l.transform=Default::default();l.tracks.clear();l.source=Some("stabilize-plate".into());
    let id=l.id.clone();
    doc.assets.push(ProjectItem{primitive:None,path_geometry:None,id:"stabilize-plate".into(),name:"Synthetic moving plate".into(),kind:"video".into(),size:[192.,128.],path:Some(path.display().to_string()),duration:Some(1.),shape:None,color_linear:[1.;4]});
    for feature in ["project-items.v1","media-sources.v1","transform-2d.v1"]{editor::feature(&mut doc,feature);}
    doc.validate().unwrap();
    let mut t=tracking::new(&doc,&id,0,0).unwrap();
    t.first=0;t.last=23;t.reference=0;
    t.points[0].center=[64.,64.];t.points[0].feature_radius=9.;t.points[0].search_radius=30.;
    let t=tracking::analyze(&doc,&t,0,23,&AtomicBool::new(false),|_|{}).unwrap();
    tracking::store(&mut doc,std::slice::from_ref(&t)).unwrap();
    let stabilized=stabilization::apply(&doc,&t.id,stabilization::Options::default()).unwrap();
    let read=|d:&Document,f|render::at_time_gpu_cancelable(d,Time::new(f,24).unwrap(),&||false).unwrap().readback_image().unwrap();
    let centroid=|frame:&render::Image|{
        let (mut x,mut y,mut n)=(0.,0.,0.);
        for (i,p) in frame.pixels.iter().enumerate(){if p[0]>0.08&&p[0]>1.5*p[1]&&p[3]>0.9{
            x+=(i%192)as f64+0.5;y+=(i/192)as f64+0.5;n+=1.;
        }}
        assert!(n>500.);[x/n,y/n]
    };
    let reference=read(&doc,0);let original=read(&doc,23);
    let stable_ref=read(&stabilized,0);let stable_final=read(&stabilized,23);
    let a=centroid(&reference);let b=centroid(&original);let c=centroid(&stable_final);
    let before=(a[0]-b[0]).hypot(a[1]-b[1]);let after=(a[0]-c[0]).hypot(a[1]-c[1]);
    eprintln!("actual GPU moving-plate centroid before {before:.3}px, stabilized residual {after:.3}px");
    assert!(before>10.&&after<1.5);
    assert_eq!(reference.pixels,stable_ref.pixels);
    assert!(original.pixels.last().unwrap()[3]>0.9);
    assert!(stable_final.pixels.last().unwrap()[3]<0.1,"exposed edge must not be silently filled or enlarged");
    let reopened=Document::parse(&stabilized.serialize().unwrap()).unwrap();
    assert_eq!(read(&reopened,23).pixels,stable_final.pixels);
    if let Some(path)=std::env::var_os("AF_STABILIZATION_FIXTURE"){std::fs::write(path,stabilized.serialize().unwrap()).unwrap();}
}

#[test]
#[ignore="requires generated moving plate.mov, native GPU tracking and decoder"]
fn gpu_tracked_mask_path_follows_measured_source(){
    use aetherflow_headless::{document::{Mask,Shape,Time},mask_tracking,mask_animation,evaluate};
    let path=std::env::var_os("AF_STABILIZATION_PLATE").map(std::path::PathBuf::from)
        .unwrap_or_else(||Path::new(env!("CARGO_MANIFEST_DIR")).join("out/tracking-keyer-demo/plate.mov"));
    assert!(path.is_file(),"generate existing moving plate fixture");
    let mut doc=editor::blank();doc.composition_mut().width=192;doc.composition_mut().height=128;
    let l=&mut doc.composition_mut().layers[0];l.name="Tracked source".into();l.position=[0.,0.];l.size=[192.,128.];l.transform=Default::default();l.tracks.clear();l.source=Some("mask-track-source".into());
    let id=l.id.clone();
    doc.assets.push(ProjectItem{primitive:None,path_geometry:None,id:"mask-track-source".into(),name:"Moving source".into(),kind:"video".into(),size:[192.,128.],path:Some(path.display().to_string()),duration:Some(1.),shape:None,color_linear:[1.;4]});
    let mut target=editor::blank().composition().layers[0].clone();
    target.id="editable-tracked-mask".into();target.name="Editable tracked coverage".into();target.position=[0.,0.];target.size=[192.,128.];target.transform=Default::default();target.tracks.clear();target.color_linear=[1.,1.,1.,1.];
    target.masks=vec![Mask{id:Some("follow-feature".into()),name:Some("Follow feature".into()),shape:Shape{kind:"bezier".into(),points:[[50.,50.],[78.,50.],[78.,78.],[50.,78.]].into_iter().flat_map(|p|[p;3]).collect()},
        inverted:false,enabled:true,mode:"add".into(),opacity:1.,feather:0.,feather_y:None,expansion:0.}];
    let tid=target.id.clone();doc.composition_mut().layer_order.push(tid.clone());doc.composition_mut().layers.push(target);
    for feature in ["project-items.v1","media-sources.v1","shape-masks.v1","bezier-paths.v1",mask_animation::FEATURE_IDENTITIES]{editor::feature(&mut doc,feature);}
    doc.validate().unwrap();
    let mut t=tracking::new(&doc,&id,0,0).unwrap();t.first=0;t.last=23;t.reference=0;
    t.points[0].center=[64.,64.];t.points[0].feature_radius=9.;t.points[0].search_radius=30.;
    let t=tracking::analyze(&doc,&t,0,23,&AtomicBool::new(false),|_|{}).unwrap();
    tracking::store(&mut doc,std::slice::from_ref(&t)).unwrap();
    // Isolate the actual native GPU alpha of the tracked mask target, without
    // changing measured footage identity or transform.
    doc.composition_mut().layers[0].visible=false;
    let tracked=mask_tracking::apply(&doc,&t.id,&tid,"follow-feature",mask_tracking::Options::default(),false).unwrap();
    let read=|d:&Document,f|render::at_time_gpu_cancelable(d,Time::new(f,24).unwrap(),&||false).unwrap().readback_image().unwrap();
    let centroid=|frame:&render::Image|{
        let(mut x,mut y,mut n)=(0.,0.,0.);
        for(i,p)in frame.pixels.iter().enumerate(){let a=f64::from(p[3]);x+=((i%192)as f64+0.5)*a;y+=((i/192)as f64+0.5)*a;n+=a;}
        assert!(n>500.);[x/n,y/n]
    };
    let before=read(&doc,23);let start=read(&tracked,0);let end=read(&tracked,23);
    let a=centroid(&start);let b=centroid(&end);let fixed=centroid(&before);
    let s0=t.points[0].samples.iter().find(|s|s.frame==0).unwrap();
    let s1=t.points[0].samples.iter().find(|s|s.frame==23).unwrap();
    let delta=[s1.center[0]+s1.offset[0]-s0.center[0]-s0.offset[0],s1.center[1]+s1.offset[1]-s0.center[1]-s0.offset[1]];
    let error=(b[0]-a[0]-delta[0]).hypot(b[1]-a[1]-delta[1]);
    eprintln!("actual tracked native mask centroid delta {:?}, measured {:?}, residual {error:.3}px",[b[0]-a[0],b[1]-a[1]],delta);
    assert!(error<1.0&&(fixed[0]-a[0]).hypot(fixed[1]-a[1])<0.001);
    let target=tracked.composition().layers.iter().find(|l|l.id==tid).unwrap();
    let tr=target.tracks.iter().find(|tr|tr.property==mask_animation::property("follow-feature","path")).unwrap();
    assert_eq!(tr.keys.len(),25); // 24 actual observations plus boundary guard
    assert_ne!(evaluate::sample(tr,Time::new(0,1).unwrap()).unwrap(),evaluate::sample(tr,Time::new(23,24).unwrap()).unwrap());
    let reopened=Document::parse(&tracked.serialize().unwrap()).unwrap();
    assert_eq!(read(&reopened,23).pixels,end.pixels);
    if let Some(path)=std::env::var_os("AF_MASK_TRACKING_FIXTURE"){std::fs::write(path,tracked.serialize().unwrap()).unwrap();}
}
