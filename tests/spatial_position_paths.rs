use aetherflow_headless::{document::{Document,Key,Track,TemporalMode,Time},editor,evaluate,spatial_path as path,session::{Command,Session}};
fn track()->Track{
    Track{property:"position".into(),interpolation:"linear".into(),keys:vec![
        Key{time:Time::new(0,1).unwrap(),value:serde_json::json!([20.,80.]),tangents:None},
        Key{time:Time::new(1,1).unwrap(),value:serde_json::json!([100.,80.]),tangents:None},
    ]}
}
fn curve()->Track{
    let mut tr=track();
    path::set_handle(&mut tr,Time::new(0,1).unwrap(),false,Some([0.,-80.])).unwrap();
    path::set_handle(&mut tr,Time::new(1,1).unwrap(),true,Some([0.,-80.])).unwrap();
    tr
}
fn doc(tr:Track)->Document{
    let mut d=editor::blank();d.composition_mut().width=128;d.composition_mut().height=128;
    let l=&mut d.composition_mut().layers[0];l.position=[20.,80.];l.size=[8.,8.];l.transform=Default::default();l.color_linear=[0.9,0.3,0.05,1.];l.tracks=vec![tr];
    editor::feature(&mut d,"transform-2d.v1");
    if path::has_spatial(&d.composition().layers[0].tracks[0]){
        editor::feature(&mut d,path::FEATURE);editor::feature(&mut d,"weighted-tangents.v1");
    }
    d.validate().unwrap();d
}
#[test]
fn spatial_position_cubic_preserves_temporal_interpolation_and_legacy_line(){
    let straight=track();
    let tr=curve();
    let half=Time::new(1,2).unwrap();
    assert_eq!(evaluate::sample(&straight,half).unwrap(),serde_json::json!([60.,80.]));
    assert_eq!(evaluate::sample(&tr,half).unwrap(),serde_json::json!([60.,20.]));
    let mut smooth=tr.clone();smooth.interpolation="smooth".into();
    let u=0.25f64*0.25*(3.-2.*0.25);
    let expected=[20.+80.*(3.*u*u-2.*u*u*u),80.-240.*u*(1.-u)];
    let got=evaluate::sample(&smooth,Time::new(1,4).unwrap()).unwrap();
    let actual=aetherflow_headless::document::position(&got).unwrap();
    assert!((actual[0]-expected[0]).abs()<1e-10&&(actual[1]-expected[1]).abs()<1e-10);
    let mut hold=tr.clone();hold.keys[0].tangents.as_mut().unwrap().outgoing_mode=Some(TemporalMode::Hold);
    assert_eq!(evaluate::sample(&hold,half).unwrap(),serde_json::json!([20.,80.]));
    assert_eq!(evaluate::sample(&hold,Time::new(1,1).unwrap()).unwrap(),serde_json::json!([100.,80.]));
    let mut cleared=tr.clone();
    path::set_handle(&mut cleared,Time::new(0,1).unwrap(),false,None).unwrap();
    path::set_handle(&mut cleared,Time::new(1,1).unwrap(),true,None).unwrap();
    for frame in 0..=24{let time=Time::new(frame,24).unwrap();assert_eq!(evaluate::sample(&straight,time).unwrap(),evaluate::sample(&cleared,time).unwrap());}
    assert!(!path::has_spatial(&cleared));
}
#[test]
fn spatial_position_keys_roundtrip_undo_and_reject_lossy_split(){
    let original=doc(track());let original_layer=original.composition().layers[0].clone();
    let mut session=Session::new(original.clone()).unwrap();
    let curved=curve();
    session.apply(0,&[Command::Track{layer:original_layer.id.clone(),value:curved.clone()}]).unwrap();
    let after=session.snapshot().document;
    let reopened=Document::parse(&after.serialize().unwrap()).unwrap();
    assert_eq!(reopened,after);
    assert!(after.required_features.iter().any(|v|v==path::FEATURE));
    let mut layer=after.composition().layers[0].clone();
    let before=layer.clone();
    assert!(!aetherflow_headless::channels::can_split(&layer,"position"));
    assert!(aetherflow_headless::channels::split(&mut layer,"position").is_err());assert_eq!(layer,before);
    assert!(aetherflow_headless::channels::edit(&mut layer,"positionX",&serde_json::json!(12.),Time::new(0,1).unwrap(),true).is_err());
    assert_eq!(layer,before);
    let mut invalid=after.clone();invalid.required_features.retain(|f|f!=path::FEATURE);assert!(invalid.validate().is_err());
    let mut bad=curved.clone();bad.property="opacity".into();assert!(path::validate(&bad,&after.required_features).is_err());
    session.undo(1).unwrap();assert_eq!(session.snapshot().document,original);
    session.redo(2).unwrap();assert_eq!(session.snapshot().document,after);
}
#[test]
#[ignore="requires native GPU, actual Position path render rather than a UI graphic"]
fn gpu_spatial_position_path_midpoint_is_geometric_curve(){
    let straight=doc(track());let curved=doc(curve());let t=Time::new(1,2).unwrap();
    let read=|d:&Document|aetherflow_headless::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
    let a=read(&straight);let b=read(&curved);
    assert!(a.pixels[83*128+63][3]>0.9&&a.pixels[23*128+63][3]<0.01);
    assert!(b.pixels[23*128+63][3]>0.9&&b.pixels[83*128+63][3]<0.01);
    let restored=Document::parse(&curved.serialize().unwrap()).unwrap();
    assert_eq!(read(&restored).pixels,b.pixels);
    if let Some(file)=std::env::var_os("AF_SPATIAL_PATH_FIXTURE"){let p=std::path::PathBuf::from(file);std::fs::write(&p,aetherflow_headless::storage::project_bytes(&curved,&p).unwrap()).unwrap();}
}

fn separated_fixture()->Document{
    let mut d=editor::blank();let l=&mut d.composition_mut().layers[0];l.position=[20.,80.];
    let key=|num,den,value|Key{time:Time::new(num,den).unwrap(),value:serde_json::json!(value),tangents:None};
    let mut x=Track{property:"positionX".into(),interpolation:"smooth".into(),keys:vec![key(0,1,20.),key(1,3,100.),key(2,1,160.)]};
    // Independent explicit temporal tangent weights survive spatial anchor edits.
    x.keys[1].tangents=Some(aetherflow_headless::document::TemporalTangents{
        incoming:[0.25,0.15],outgoing:[0.40,0.70],incoming_mode:Some(TemporalMode::Bezier),outgoing_mode:Some(TemporalMode::Bezier),spatial:None
    });
    let y=Track{property:"positionY".into(),interpolation:"hold".into(),keys:vec![key(0,1,80.),key(5,7,140.),key(2,1,200.)]};
    l.tracks=vec![x,y];
    for f in ["transform-2d.v1","separate-dimensions.v1","weighted-tangents.v1","eased-tracks.v1"]{editor::feature(&mut d,f);}
    // Explicit interpolation side modes have a distinct feature gate.
    editor::feature(&mut d,"per-key-interpolation.v1");
    editor::materialize_sources(&mut d).unwrap();
    d.validate().unwrap();d
}
#[test]
fn separate_position_union_uses_native_evaluation_and_hold_discontinuity(){
    let d=separated_fixture();let l=&d.composition().layers[0];let p=path::editable_separated(&d,l).unwrap();
    let anchors=p.anchors().unwrap();
    let ts=[Time::new(0,1).unwrap(),Time::new(1,3).unwrap(),Time::new(5,7).unwrap(),Time::new(2,1).unwrap()];
    assert_eq!(anchors.iter().map(|a|a.time).collect::<Vec<_>>(),ts);
    assert_eq!(anchors.iter().map(|a|a.owns).collect::<Vec<_>>(),[[true,true],[true,false],[false,true],[true,true]]);
    for a in &anchors{assert_eq!(a.value,evaluate::layer_values(l,a.time).unwrap().0);}
    let paths=p.polylines().unwrap();assert_eq!(paths.len(),3);
    assert_eq!(paths[1].last().unwrap()[1],80.,"left limit of Hold, no spurious connecting line");
    assert_eq!(paths[2][0][1],140.,"actual next authored Y value");
    assert_eq!(paths[1].last().unwrap()[0],paths[2][0][0],"other coordinate remains continuous");
}
#[test]
fn separate_position_anchor_edit_keeps_independent_times_tangents_and_undo_reopen(){
    let original=separated_fixture();let l=&original.composition().layers[0];let p=path::editable_separated(&original,l).unwrap();
    let mut moved=p.clone();let only_x=Time::new(1,3).unwrap();
    moved.move_anchor(only_x,[125.,999.]).unwrap();
    assert_eq!(moved.tracks[1],p.tracks[1]);
    let mut expected=p.tracks[0].clone().unwrap();expected.keys[1].value=serde_json::json!(125.);
    assert_eq!(moved.tracks[0],Some(expected));
    let saved=moved.clone();assert!(moved.move_anchor(Time::new(1,2).unwrap(),[55.,66.]).is_err());assert_eq!(saved,moved);
    let end=Time::new(2,1).unwrap();moved.move_anchor(end,[180.,220.]).unwrap();
    let changed=moved.changed_tracks(&p);assert_eq!(changed.len(),2);
    let mut sess=Session::new(original.clone()).unwrap();
    let ops=changed.into_iter().map(|value|Command::Track{layer:l.id.clone(),value}).collect::<Vec<_>>();
    sess.apply(0,&ops).unwrap();
    let after=sess.snapshot().document;
    let edited=&after.composition().layers[0];assert!(edited.tracks.iter().all(|tr|tr.property!="position"));
    for tr in &edited.tracks{
        let prior=l.tracks.iter().find(|old|old.property==tr.property).unwrap();
        assert_eq!(tr.interpolation,prior.interpolation);
        assert_eq!(tr.keys.iter().map(|k|(k.time,k.tangents)).collect::<Vec<_>>(),prior.keys.iter().map(|k|(k.time,k.tangents)).collect::<Vec<_>>());
    }
    assert!(l.source.is_some());assert_eq!(edited.source,l.source);
    assert_eq!(after.assets,original.assets);
    assert!(!after.required_features.iter().any(|f|f==path::FEATURE));
    assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
    sess.undo(1).unwrap();assert_eq!(sess.snapshot().document,original);
    sess.redo(2).unwrap();assert_eq!(sess.snapshot().document,after);
}
