// Large ordinary geometry, not the former plane-only exception. Native
// Session/file/renderer path; no replacement preview or fake timing.
use aetherflow_headless as af;
use af::{document::{Document,Time},modifiers::Modifier,session::{Session,Command}};
use std::time::{Duration,Instant};
fn t()->Time{Time::new(0,1).unwrap()}
fn base()->Document{
    let mut d=af::editor::blank();let c=d.composition_mut();c.width=512;c.height=512;
    for l in &mut c.layers{l.visible=false;}
    d
}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{
    d.composition().layers.iter().find(|l|l.id==id).unwrap()
}
fn layer_mut<'a>(d:&'a mut Document,id:&str)->&'a mut af::document::Layer{
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()
}
fn distribution(n:usize,kind:&str)->(Document,String){
    let (mut d,src)=af::primitives::add(&base(),kind).unwrap();
    {
        let l=layer_mut(&mut d,&src);l.visible=false;
        let obj=l.object_transform.as_mut().unwrap();
        obj.position=[10.,10.,0.];obj.scale=[0.012;3];obj.rotation=[0.;3];
    }
    let (mut d,owner)=af::mograph3d::create(&d,&src).unwrap();
    let l=layer_mut(&mut d,&owner);
    let (cols,rows)=if n==1000{(40,25)}else{(50,50)};
    let axis=|id:&str,copies:u32,x:f64,y:f64|{
        let mut m=Modifier::new("array",id.into());m.copies=copies;
        m.values.insert("x".into(),x);m.values.insert("y".into(),y);m
    };
    l.modifiers[1]=axis("array-1",cols,if n==1000{12.}else{5.},0.);
    l.modifiers.push(axis("array-2",rows,0.,if n==1000{19.}else{5.}));
    if n>=5000{l.modifiers.push(axis("array-3",2,250.,0.));}
    if n>=10000{l.modifiers.push(axis("array-4",2,0.,250.));}
    d.validate().unwrap();(d,owner)
}
fn direct(n:usize)->Document{
    let (mut d,src)=af::primitives::add(&base(),"cube").unwrap();
    let source=layer(&d,&src).clone();let asset=d.assets.iter().find(|a|Some(&a.id)==source.source.as_ref()).unwrap().clone();
    let color=af::lighting::surface(&d,&src).unwrap();
    // Distinct authored asset and scalar material per ordinary native layer.
    // Geometry remains the same cube primitive; this specifically proves
    // authoring freedom, not 1000 unique heavy topology sources.
    for i in 0..n{
        let mut a=asset.clone();a.id=format!("many-native-asset-{i}");a.name=a.id.clone();
        let mut l=source.clone();l.id=format!("many-native-layer-{i}");l.name=l.id.clone();l.source=Some(a.id.clone());l.visible=true;
        let tr=l.object_transform.as_mut().unwrap();tr.position=[10.+(i%40)as f64*12.,10.+(i/40)as f64*19.,0.];tr.scale=[0.014;3];tr.rotation=[0.,(i%11)as f64*3.,0.];
        let mut material=color.clone();material.color=[(i%13)as f64/14.+0.05,0.4,0.6];
        d.extensions.get_mut(af::lighting::EXT).unwrap()["materials"].as_object_mut().unwrap().insert(l.id.clone(),serde_json::to_value(material).unwrap());
        d.assets.push(a);d.composition_mut().layer_order.push(l.id.clone());d.composition_mut().layers.push(l);
    }
    layer_mut(&mut d,&src).visible=false;
    d.validate().unwrap();d
}
#[test]
fn thousand_authored_objects_and_materials_roundtrip_native_edit(){
    let d=direct(1000);let l=layer(&d,"many-native-layer-999");assert!(l.visible);
    assert!(d.assets.len()>1000);assert!(d.composition().layers.len()>1000);
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    let original=d.clone();let mut session=Session::new(d).unwrap();
    let (new,created)=af::primitives::add(session.document(),"cube").unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:new}]).unwrap();
    assert!(layer(session.document(),&created).scene_3d);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&original);
}
#[test]
fn native_opaque_cube_descriptor_counts_and_nonmesh_guards(){
    for count in [1000,5000,10000]{
        let (d,id)=distribution(count,"cube");
        let b=af::mograph3d::plan(&d,&id,t(),af::parenting3d::IDENTITY).unwrap();
        assert_eq!(b.placements.len(),count);
        assert_eq!(b.placements.iter().map(|p|p.identity.as_str()).collect::<std::collections::BTreeSet<_>>().len(),count);
        let first=b.placements[0].world;assert!(b.placements.iter().skip(1).all(|p|p.world!=first));
        assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    }
    let (mut bad,id)=distribution(10000,"cube");let l=layer_mut(&mut bad,&id);
    let mut extra=Modifier::new("array","overflow".into());extra.copies=2;l.modifiers.push(extra);
    assert_eq!(bad.validate().unwrap_err().code,"LIMIT_EXCEEDED");
    l_visibility_false(&mut bad,&id);
    assert_eq!(bad.validate().unwrap_err().code,"LIMIT_EXCEEDED","hidden controller still has safe per-owner allocation");
    let mut d=af::editor::blank();let proto=d.composition().layers[0].clone();
    for i in 0..256{let mut l=proto.clone();l.id=format!("legacy-artwork-{i}");l.name=l.id.clone();d.composition_mut().layer_order.push(l.id.clone());d.composition_mut().layers.push(l);}
    assert_eq!(d.validate().unwrap_err().code,"LIMIT_EXCEEDED");
}
fn l_visibility_false(d:&mut Document,id:&str){layer_mut(d,id).visible=false;}
fn draw(doc:&Document,label:&str)->Vec<[f32;4]>{
    let start=Instant::now();let cap=af::profile_capture::begin();let _=af::gpu_scene::take_used();
    let image=af::render::at_time_gpu_preview_cancelable(doc,t(),1,&||start.elapsed()>Duration::from_secs(35)).unwrap().readback_image().unwrap();
    assert!(af::gpu_scene::take_used(),"actual native GPU path not reached");
    let report=cap.finish_report();eprintln!("{label}: {:.3}s {}",start.elapsed().as_secs_f64(),serde_json::to_string(&report).unwrap());
    image.pixels
}
#[test]
#[ignore="exclusive native GPU"]
fn actual_thousand_authored_geometry_and_native_1k_5k_10k_cube_counts(){
    af::plugin_api::configure_external_effects_from_user_preferences().unwrap();
    let direct=direct(1000);
    let p=draw(&direct,"1000 independently authored cube layers/assets/material rows");
    assert!(p.iter().filter(|p|p[3]>0.5).count()>1000);
    for n in [1000,5000,10000]{
        let (d,id)=distribution(n,"cube");
        let p=draw(&d,&format!("{n} native generated cube placements"));
        assert!(p.iter().filter(|p|p[3]>0.5).count()>n/2);
        if n==10000 {
            assert_eq!(draw(&d,"10000 repeated"),p);
            let mut session=Session::new(d.clone()).unwrap();let rev=session.revision();
            session.apply(rev,&[Command::Visible{layer:id,value:false}]).unwrap();
            let hidden=af::render::at_time_gpu_preview_cancelable(session.document(),t(),1,&||false).unwrap().readback_image().unwrap().pixels;assert_ne!(hidden,p);
            session.undo(session.revision()).unwrap();assert_eq!(draw(session.document(),"10000 undo"),p);
        }
    }
}
#[test]
#[ignore="exclusive native GPU; refusal before allocation"]
fn actual_dense_high_topology_refuses_geometry_not_descriptor_count(){
    let (d,_)=distribution(1000,"sphere");
    // A sphere of this tessellation at a thousand occurrences exceeds the
    // bounded aggregate world triangle or transformed vertex demand.
    let result=af::render::at_time_gpu_preview_cancelable(&d,t(),1,&||false);
    assert!(matches!(result,Err(ref e) if e.code=="LIMIT_EXCEEDED" && e.message.contains("Native scene")), "{:?}",result.err());
}
#[test]
#[ignore="exclusive actual GPU world caster/secondary expanded placement proof"]
fn actual_six_thousand_offcamera_mesh_instances_retain_world_geometry(){
    let mut d=af::editor::blank();
    {let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=128;c.height=96;}
    let (mut d,id)=af::primitives::add(&d,"cube").unwrap();
    let tr=layer_mut(&mut d,&id).object_transform.as_mut().unwrap();
    tr.position=[64.,48.,0.];tr.scale=[0.25,0.25,0.03];
    af::lighting::set(&mut d,&id,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,color:[0.7,0.6,0.4],roughness:0.1,metallic:0.3,..Default::default()},af::lighting::Light{ambient:0.2,intensity:0.,..Default::default()}).unwrap();
    let (mut d,key)=af::scene_lights::create(&d,af::scene_lights::Kind::Directional).unwrap();
    let light=layer_mut(&mut d,&key).light.as_mut().unwrap();light.shadows=true;light.bias=0.05;
    for f in ["render-engine-properties.v1","bounded-scene-dispatch.v1"]{af::editor::feature(&mut d,f);}
    let q=&mut d.composition_mut().render_engine.final_render;q.geometry_ao=true;q.ao_samples=4;q.ao_radius=12;q.scene_reflections=true;q.reflection_samples=4;q.bounded_scene_dispatch=true;
    d.validate().unwrap();let original=d.clone();
    let (mut d,source)=af::primitives::add(&d,"cube").unwrap();let l=layer_mut(&mut d,&source);l.visible=false;let tr=l.object_transform.as_mut().unwrap();tr.position=[-10000.,48.,0.];tr.scale=[0.05;3];
    let (mut d,owner)=af::mograph3d::create(&d,&source).unwrap();
    let l=layer_mut(&mut d,&owner);l.modifiers[1].copies=60;l.modifiers[1].values.insert("x".into(),-20.);
    let mut rows=Modifier::new("array","remote-rows".into());rows.copies=50;rows.values.insert("x".into(),0.);rows.values.insert("y".into(),20.);
    let mut banks=Modifier::new("array","remote-banks".into());banks.copies=2;banks.values.insert("x".into(),-1200.);l.modifiers.extend([rows,banks]);
    d.validate().unwrap();assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().placements.len(),6000);
    let render=|d:&Document|{
        let start=Instant::now();let trace=af::profile_capture::begin();af::gpu_scene::take_used();
        let pixels=af::render::at_time_gpu_cancelable(d,t(),&||start.elapsed()>Duration::from_secs(30)).unwrap().readback_image().unwrap().pixels;
        assert!(af::gpu_scene::take_used());let report=trace.finish_report();
        eprintln!("actual offcamera case {:.3}s",start.elapsed().as_secs_f64());
        (pixels,report)
    };
    let (before,_)=render(&original);let (after,report)=render(&d);
    let max=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.max);
    let opaque=max("3D expanded world opaque caster faces");let secondary=max("3D expanded world secondary faces");
    eprintln!("actual native offcamera 6000 generated cubes, world opaque {opaque}, secondary {secondary}, visible raster {}",max("3D visible raster triangle records"));
    assert!(opaque>=72000&&secondary>=72000);assert_eq!(after,before,"remote off-camera objects remain world casters/reflection geometry without changing unrelated foreground pixels");
}

#[test]
#[ignore="exclusive native GPU off-camera light volume proof"]
fn actual_offcamera_warm_area_light_still_illuminates_visible_fog_with_dense_geometry(){
    let mut d=af::editor::blank();let c=d.composition_mut();c.width=128;c.height=96;
    let l=&mut c.layers[0];l.source=None;l.position=[0.;2];l.size=[128.,96.];l.tracks.clear();
    let mut e=af::effects::new_effect("density3d");
    for(k,v)in [("source_shape",3.),("grid",0.),("steps",18.),("shadow_steps",3.),("source",0.7),("ambient",0.),("depth_clip",1.)]{e.params.insert(k.into(),v);}
    l.effects=vec![e];for f in ["image-effects.v1","color-effects.v1",af::volume_graph::FEATURE]{af::editor::feature(&mut d,f);}
    d.validate().unwrap();
    let (mut d,light)=af::scene_lights::create(&d,af::scene_lights::Kind::Area).unwrap();
    let l=layer_mut(&mut d,&light);let p=l.object_transform.as_mut().unwrap();
    // Every emitter corner lies to the right of the 128px viewport even
    // before perspective magnification; the fixture light is not rasterized.
    p.position=[185.,48.,110.];p.rotation=[0.;3];
    let a=l.light.as_mut().unwrap();a.area_width=40.;a.area_height=40.;a.intensity=24.;a.color=[1.,0.45,0.13];a.shadows=true;
    assert_eq!(af::scene_lights::resolved(&d,t()).unwrap().len(),1);
    d.validate().unwrap();
    let draw=|d:&Document|{let start=Instant::now();af::render::at_time_gpu_preview_cancelable(d,t(),1,&||start.elapsed()>Duration::from_secs(30)).unwrap().readback_image().unwrap().pixels};
    let with_light=draw(&d);let mut off=d.clone();layer_mut(&mut off,&light).visible=false;
    let no_light=draw(&off);assert_ne!(with_light,no_light,"off-camera area light must still contribute to visible volume");
    let warm_delta=with_light.iter().zip(&no_light).filter(|(a,b)|a[0]>b[0]+1e-5&&a[0]>a[2]+1e-5).count();
    eprintln!("actual outside-frame area contributes warm volumetric scatter in {warm_delta} pixels");
    assert!(warm_delta>100);
    let (mut d,source)=af::primitives::add(&d,"cube").unwrap();
    let l=layer_mut(&mut d,&source);l.visible=false;let tr=l.object_transform.as_mut().unwrap();tr.position=[-10000.,48.,0.];tr.scale=[0.05;3];
    let (mut d,owner)=af::mograph3d::create(&d,&source).unwrap();let l=layer_mut(&mut d,&owner);
    l.modifiers[1].copies=40;l.modifiers[1].values.insert("x".into(),-20.);
    let mut rows=Modifier::new("array","remote-fog-rows".into());rows.copies=25;rows.values.insert("x".into(),0.);rows.values.insert("y".into(),20.);l.modifiers.push(rows);
    d.validate().unwrap();assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().placements.len(),1000);
    assert_eq!(draw(&d),with_light,"expanded remote geometry must not discard the active area light or change unrelated visible volume");
}

#[cfg(unix)]
#[test]
fn actual_authenticated_tcp_large_project_scope_and_native_create_discard(){
    use af::capabilities::{dispatch::Grant,ipc::{Remote,Server as Ipc},live::Host};
    use af::mcp::Server;
    use serde_json::{json,Value};
    use std::os::unix::fs::PermissionsExt;
    let mut original=direct(1000);let mut orphan=original.assets.iter().find(|a|a.kind=="mesh").unwrap().clone();orphan.id="unbound-native-asset".into();orphan.name=orphan.id.clone();original.assets.push(orphan);original.validate().unwrap();let mut owner=Session::new(original.clone()).unwrap();
    let comp=original.composition().id.clone();let sid=owner.session_id();let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-r91-native-scope-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();
    let assets=original.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>();
    // Explicit missing-source batch must fail atomically, without turning a
    // partial grant into a whole-project grant.
    let mut partial=Grant::read_only(&owner,&[comp.clone()]).unwrap();
    let mut invalid=assets.clone();invalid.push("no-such-asset".into());
    assert!(partial.allow_asset_sources(&owner,&invalid).is_err());
    assert!(partial.allow_save_new(&owner,root.join("denied.afp")).is_err());
    let mut grant=Grant::read_only(&owner,&[comp.clone()]).unwrap();
    grant.allow_asset_sources(&owner,&assets).unwrap();
    grant.allow_creative(&owner,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();
    grant.allow_task_commit(&owner).unwrap();grant.allow_save_new(&owner,root.join("large-native.afp")).unwrap();
    let mut host=Host::default();let client=host.connect(&owner,grant).unwrap();let server=Ipc::start(client,&root.join("connection.json"),sid).unwrap();let remote=Remote::load(server.path()).unwrap();
    let (tx,rx)=std::sync::mpsc::channel();let count=original.composition().layers.len();
    let worker=std::thread::spawn(move||{
        let mut m=Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
        let rpc=|m:&mut Server,method:&str,params:Value|m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();
        assert!(rpc(&mut m,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native large geometry fixture","version":"1"},"capabilities":{}})).get("error").is_none());
        assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let tool=|m:&mut Server,name:&str,args:Value|rpc(m,"tools/call",json!({"name":name,"arguments":args}));
        let ok=|m:&mut Server,name:&str,args:Value|{let v=tool(m,name,args);assert_eq!(v["result"]["isError"],false,"{v}");v["result"]["structuredContent"].clone()};
        let summary=ok(&mut m,"composition.inspect",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp}}));
        assert_eq!(summary["layerOrder"].as_array().unwrap().len(),count);
        assert!(summary["layerOrder"].as_array().unwrap().iter().any(|x|x=="many-native-layer-999"));
        let p=ok(&mut m,"creative.edit",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":{"kind":"object3d","object":{"id":"r91-native-scope-cube","assetId":"r91-native-scope-mesh","name":"Real new native geometry","geometry":{"kind":"primitive","primitive":"cube"},"position":[240,240,0],"rotation":[0,0,0],"scale":[0.1,0.1,0.1],"surface":{"color":[0.2,0.3,0.4],"roughness":0.5,"metallic":0.0}}}}}));
        let preview=p["previewId"].as_u64().unwrap();assert_eq!(p["createdLayers"][0]["layerId"],"r91-native-scope-cube");assert!(p["createdAssetIds"].as_array().unwrap().iter().any(|x|x=="r91-native-scope-mesh"));
        let info=ok(&mut m,"layer.inspect",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"arguments":{"compositionId":comp,"layerId":"r91-native-scope-cube"}}));
        assert_eq!(info["scene3d"],true);assert_eq!(info["sourceId"],"r91-native-scope-mesh");
        let denied=tool(&mut m,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"action":"commitQuick","label":"Must not bypass native preview"}));assert_eq!(denied["result"]["isError"],true);
        ok(&mut m,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":0,"action":"discard"}));
        tx.send(()).unwrap();
    });
    let start=Instant::now();loop{host.poll_mut(&mut owner);match rx.try_recv(){Ok(())=>break,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(20));std::thread::sleep(Duration::from_millis(3));},Err(e)=>panic!("native TCP worker failed: {e}")}}
    worker.join().unwrap();assert_eq!(owner.revision(),0);assert_eq!(owner.document(),&original);
    drop(server);std::fs::remove_dir_all(&root).unwrap();
}
#[test]
#[ignore="exclusive native GPU expanded indexed-source producer"]
fn actual_thousand_imported_indexed_placements_share_one_gpu_source(){
    let (mut d,owner)=distribution(1000,"cube");
    let src=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_layer.id.clone();
    let asset=layer(&d,&src).source.clone().unwrap();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-r91-indexed-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
    let path=root.join("indexed-grid.obj");let mut obj=String::new();
    let n=8usize;
    for y in 0..=n{for x in 0..=n{let u=x as f64/n as f64;let v=y as f64/n as f64;obj.push_str(&format!("v {} {} 0\nvt {u} {v}\n",2.*u-1.,2.*v-1.));}}
    obj.push_str("vn 0 0 1\n");
    for y in 0..n{for x in 0..n{let a=y*(n+1)+x+1;let b=a+1;let e=a+n+1;let c=e+1;obj.push_str(&format!("f {a}/{a}/1 {b}/{b}/1 {c}/{c}/1\nf {a}/{a}/1 {c}/{c}/1 {e}/{e}/1\n"));}}
    std::fs::write(&path,obj).unwrap();
    *d.assets.iter_mut().find(|a|a.id==asset).unwrap()=af::media::import(&path,&root,asset.clone()).unwrap();
    af::editor::feature(&mut d,"media-sources.v1");let tr=layer_mut(&mut d,&src).object_transform.as_mut().unwrap();tr.position=[11.37,11.19,0.];tr.scale=[0.014;3];
    af::render::request_adaptive_native_viewport(&mut d);d.validate().unwrap();
    let render=|local|{
        let start=Instant::now();let cap=af::profile_capture::begin();af::gpu_scene::take_used();
        let f=||af::render::at_time_gpu_preview_cancelable(&d,t(),2,&||start.elapsed()>Duration::from_secs(20));
        let gpu=if local{af::render::with_local_instance_projection_diagnostic(f)}else{af::render::with_legacy_world_projection_diagnostic(f)}.unwrap();
        assert!(af::gpu_scene::take_used());let image=gpu.readback_image().unwrap();(image.pixels,cap.finish_report())
    };
    let (reference,_)=render(false);af::gpu_scene::purge();let (actual,report)=render(true);
    let sum=|name:&str|report.counters.iter().find(|c|c.label==name).map_or(0,|c|c.sum);
    assert!(sum("3D GPU local packet producer dispatch")>0,"native GPU indexed producer not reached");
    assert_eq!(sum("MoGraph submitted mesh occurrences"),1000);
    assert_eq!(sum("MoGraph resolved immutable mesh assets"),1);
    let upload=sum("3D local source GPU upload bytes");
    eprintln!("actual local indexed native 1000 occurrences, one immutable source, upload {upload} bytes; dispatch {}",sum("3D GPU local packet producer dispatch"));
    assert!(upload>0&&upload<20000);
    let mut max=0f32;let mut mean=0f64;for(a,b)in reference.iter().zip(&actual){assert_eq!(a[3].to_bits(),b[3].to_bits());for j in 0..3{let e=(a[j]-b[j]).abs();max=max.max(e);mean+=e as f64;}}
    mean/=(reference.len()*3)as f64;assert!(max<=2e-4&&mean<=1e-6,"native indexed parity max {max}, mean {mean}");
    let (repeat,warm)=render(true);assert_eq!(actual,repeat);
    assert_eq!(warm.counters.iter().find(|c|c.label=="3D local source GPU upload bytes").map_or(0,|c|c.sum),0);
    std::fs::remove_dir_all(root).unwrap();
}
