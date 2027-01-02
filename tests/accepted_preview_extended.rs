//! Bounded exact accepted-frame domains; no GPU until explicitly qualified.
use aetherflow_headless as af;
use af::{capabilities::{control::{Endpoint,Request},dispatch::{Grant,Invocation},ipc::{Remote,Server},live::Host},session::{Command,Session}};
use serde_json::json;
use std::{path::Path,sync::atomic::AtomicBool,time::{Duration,Instant}};
const GRID:&str="com.aetherflow.builtin.grid";
fn write_hdr(path:&Path,shift:f32){
    use exr::prelude::{Image,Encoding,SpecificChannels,WritableImage};
    Image::from_encoded_channels((64,32),Encoding::SMALL_LOSSLESS,
      SpecificChannels::rgba(|exr::math::Vec2(x,_)|if x<32{(4.+shift,0.2,0.1,1.)}else{(0.1,0.8,3.+shift,1.)}))
      .write().to_file(path).unwrap();
    let b=std::fs::read(path).unwrap();assert_eq!(&b[..8],&[0x76,0x2f,0x31,0x01,2,0,0,0]);
}
fn asset(id:&str,path:&Path,size:[f64;2])->af::document::ProjectItem{
    af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),
        duration:None,id:id.into(),name:id.into(),kind:"image".into(),size,color_linear:[1.;4]}
}
#[test]
#[ignore="exclusive native GPU; actual committed raw chart + verified stock Grid + scanline EXR HDRI, exact repeated delivery and owner adoption"]
fn native_accepted_grid_exr_cube_uv_and_isolated_temporal_comp(){
    let stock=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").expect("fresh exact Grid stock effects"));
    af::plugin_api::configure_external_effects(stock,[GRID.to_owned()].into_iter().collect()).unwrap();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("accepted-extended-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let hdr=root.join("native-hdr.exr");write_hdr(&hdr,0.);
    let tex=root.join("texture.png");image::RgbaImage::from_fn(16,16,|x,y|image::Rgba([(x*13)as u8,(y*13)as u8,70,255])).save(&tex).unwrap();
    let mut d=af::editor::blank();
    {let c=d.composition_mut();c.width=160;c.height=120;
     let l=&mut c.layers[0];l.kind="solid".into();l.source=None;l.size=[160.,120.];l.position=[0.,0.];l.transform=Default::default();l.tracks.clear();l.color_linear=[0.18,0.2,0.25,1.];l.effects=vec![af::effects::new_effect(GRID)];}
    for f in ["image-effects.v1","color-effects.v1","project-items.v1","media-sources.v1","motion-blur.v1"]{af::editor::feature(&mut d,f);}
    d.assets.push(asset("native-hdr",&hdr,[64.,32.]));d.assets.push(asset("chart-image",&tex,[16.;2]));
    let (mut d,id)=af::primitives::add(&d,"cube").unwrap();let comp=d.composition().id.clone();
    {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[80.,60.,0.];tr.scale=[0.21;3];tr.rotation=[-12.,25.,0.];}
    af::lighting::set(&mut d,&id,af::lighting::Surface{color:[1.;3],model:af::lighting::Model::MetallicRoughness,texture:Some("chart-image".into()),roughness:0.4,..Default::default()},
      af::lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let mut row=af::uv_placement::Placement::identity(af::quad_model::Face::Front);row.scale=[1.25,1.];row.offset=[0.17,-0.2];
    d=af::uv_placement::assign(&d,&comp,&id,vec![row]).unwrap();
    let mut unused=d.composition().clone();unused.id="unrelated-temporal-comp".into();unused.name="Unrelated temporal composition".into();unused.layers.clear();unused.layer_order.clear();unused.motion_blur.enabled=true;
    d.compositions.push(unused);af::editor::feature(&mut d,"composition-instances.v1");d.validate().unwrap();
    let mut s=Session::new(d).unwrap();
    let settings=serde_json::from_value(json!({"environment":{"action":"set","source":"native-hdr","intensity":1.0,"rotation":0.,"reflections":0.5},"preview":{"environmentDiffuse":true,"environmentReflections":true}})).unwrap();
    s.apply(s.revision(),&[Command::CreativeRenderSettings{composition:comp.clone(),settings}]).unwrap();
    let sid=s.session_id();let rev=s.revision();
    let comps=s.document().compositions.iter().map(|c|c.id.clone()).collect::<Vec<_>>();
    let assets=s.document().assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>();
    let mut g=Grant::read_only(&s,&comps).unwrap();g.allow_asset_sources(&s,&assets).unwrap();g.allow_persistent_previews(&s).unwrap();
    g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();
    let ep=root.join("connection.json");let mut h=Host::default();h.set_view(&s,0,vec![],None);h.set_authored_viewer(&s,0,1,true);
    let client=h.connect(&s,g).unwrap();let client_id=client.id();let server=Server::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();
    let (tx,rx)=std::sync::mpsc::channel();
    let worker=std::thread::spawn(move||{
      let cancel=AtomicBool::new(false);let req=|cap:&str,args:serde_json::Value,p|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args},preview:p};
      let prep=remote.execute(&req("creative.edit",json!({"compositionId":comp,"operation":{"kind":"transform3d","layer":id,"position":[74.,60.,0.],"rotation":[-12.,25.,0.],"scale":[0.21,0.21,0.21]}}),None),&cancel).unwrap();
      let p=prep.value["previewId"].as_u64().unwrap();let render=Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:1};
      let first=remote.execute(&render,&cancel).unwrap();
      assert_eq!(first.value["rawFrameRetainedForOwnerViewer"],true,"real Grid/HDRI/chart eligibility");
      assert_eq!(first.value["exactNativeFrameReused"],false);
      let png=af::capabilities::preview_artifact::decode(first.value["artifact"].clone(),&cancel).unwrap();
      let second=remote.execute(&render,&cancel).unwrap();assert_eq!(second.value["exactNativeFrameReused"],true);assert_eq!(second.value["renderWallMs"],0.0);
      assert_eq!(af::capabilities::preview_artifact::decode(second.value["artifact"].clone(),&cancel).unwrap(),png);
      eprintln!("accepted Grid/HDRI/chart Full native={}ms exact retrieval={}ms",first.value["renderWallMs"],second.value["exactRetrievalWallMs"]);
      // Wrong extent cannot borrow exact Full pixels.
      let wrong=Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:2};
      assert_eq!(remote.execute(&wrong,&cancel).err().unwrap().code,"VIEWER_DEMAND_MISMATCH");
      remote.execute(&req("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&cancel).unwrap();
      remote.execute(&Request::Commit{session:sid,revision:rev,preview:p,label:"Accepted extended exact preview".into()},&cancel).unwrap();tx.send(png).unwrap();
    });
    let start=Instant::now();let png=loop{h.poll_mut(&mut s);match rx.try_recv(){Ok(p)=>break p,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(45));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};worker.join().unwrap();
    let witness=h.take_accepted_preview().expect("native committed exact known domain frame");assert!(witness.matches_owner(&s,0,1));assert!(!witness.matches_owner(&s,0,2));
    let frame=witness.frame_if_current(s.document(),s.session_id(),s.revision(),0,1,&||false).unwrap();let cancel=AtomicBool::new(false);
    let bytes=af::export::gpu_image_bytes_profile_tone(&frame,af::export::ImageFormat::Png8,af::color_finishing::OutputProfile::Legacy,s.document().composition().render_engine.tone_mapping,None,&cancel).unwrap();assert_eq!(bytes,png);
    let fresh=af::render::at_time_gpu_preview_cancelable(s.document(),af::document::Time::new(0,1).unwrap(),1,&||false).unwrap();
    assert_eq!(fresh.readback_image().unwrap().pixels,frame.readback_image().unwrap().pixels);
    // Source rewrite with original mtime still invalidates accepted evidence.
    let old_mtime=std::fs::metadata(&hdr).unwrap().modified().unwrap();write_hdr(&hdr,0.5);
    std::fs::File::options().write(true).open(&hdr).unwrap().set_times(std::fs::FileTimes::new().set_modified(old_mtime)).unwrap();
    assert!(witness.frame_if_current(s.document(),s.session_id(),s.revision(),0,1,&||false).is_none());
    h.disconnect(client_id);assert!(witness.invalidated());
    s.undo(s.revision()).unwrap();assert!(!witness.matches_owner(&s,0,1));drop(server);std::fs::remove_dir_all(root).unwrap();
}

/// Two compositions alone do not imply a render dependency. An explicitly
/// authored empty workflow is positive; any nonempty composition-input
/// graph, actual nested source or active motion-blur is still refused by
/// this narrow accepted-frame certificate.
#[test]
#[ignore="exclusive actual native GPU; bounded positive and negative accepted-frame dependency domains"]
fn native_accepted_empty_workflow_and_reachable_temporal_refusals(){
    for (case,retain) in [("explicit-empty",true),("nonempty-composition-input",false),("nested-source",false),("active-motion",false)]{
        let mut d=af::editor::blank();d.composition_mut().width=96;d.composition_mut().height=64;
        let comp=d.composition().id.clone();
        let mut other=d.composition().clone();other.id="unrelated-motion".into();other.name="Other composition".into();
        other.layers.clear();other.layer_order.clear();other.motion_blur.enabled=true;
        d.compositions.push(other);
        af::editor::feature(&mut d,"composition-instances.v1");af::editor::feature(&mut d,"motion-blur.v1");
        let mut book=af::workflows::read(&d).unwrap();
        if case=="nonempty-composition-input"{
            let mut n=af::workflows::new_node(&book.workflows[0],"composition");
            n.item=Some("unrelated-motion".into());n.item_kind="composition".into();
            book.workflows[0].nodes.push(n);
        }
        af::workflows::store(&mut d,&book).unwrap();
        assert!(d.extensions.contains_key("org.aetherflow.workflows"));
        if case=="nested-source"{
            let (_,cmd)=af::editor::instance(&d,"unrelated-motion").unwrap();
            let Command::ReplaceDocument{document}=cmd else{panic!("nested instance edit");};d=document;
        }
        if case=="active-motion"{d.composition_mut().motion_blur.enabled=true;}
        d.validate().unwrap();
        let mut owner=Session::new(d).unwrap();let sid=owner.session_id();let rev=owner.revision();
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("accepted-empty-{}-{}",case,uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();#[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
        let comps=owner.document().compositions.iter().map(|c|c.id.clone()).collect::<Vec<_>>();
        let assets=owner.document().assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>();
        let mut grant=Grant::read_only(&owner,&comps).unwrap();grant.allow_asset_sources(&owner,&assets).unwrap();grant.allow_persistent_previews(&owner).unwrap();
        grant.allow_creative(&owner,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();
        let ep=root.join("connection.json");let mut host=Host::default();host.set_view(&owner,0,vec![],None);host.set_authored_viewer(&owner,0,1,true);
        let client=host.connect(&owner,grant).unwrap();let client_id=client.id();let server=Server::start(client,&ep,sid).unwrap();let mut remote=Remote::load(&ep).unwrap();
        let (tx,rx)=std::sync::mpsc::channel();
        let worker=std::thread::spawn(move||{
            let cancel=AtomicBool::new(false);
            let prep=remote.execute(&Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:"creative.edit".into(),arguments:json!({"compositionId":comp,"operation":{"kind":"shape","id":"spatial-review-shape","name":"New simple shape","size":[16.,12.],"position":[24.,32.],"color":[0.1,0.2,0.8,1.]}})},preview:None},&cancel).unwrap();
            let p=prep.value["previewId"].as_u64().unwrap();
            let req=Request::RenderViewerAuthoredArtifact{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:1};
            let first=remote.execute(&req,&cancel).unwrap();
            assert_eq!(first.value["rawFrameRetainedForOwnerViewer"],retain,"{case}");
            assert_eq!(first.value["exactNativeFrameReused"],false);
            let png=af::capabilities::preview_artifact::decode(first.value["artifact"].clone(),&cancel).unwrap();
            let repeated=remote.execute(&req,&cancel).unwrap();
            assert_eq!(repeated.value["exactNativeFrameReused"],retain,"{case}");
            assert_eq!(af::capabilities::preview_artifact::decode(repeated.value["artifact"].clone(),&cancel).unwrap(),png);
            tx.send(()).unwrap();
        });
        let start=Instant::now();loop{host.poll_mut(&mut owner);match rx.try_recv(){Ok(())=>break,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{case}: {e}")}}
        worker.join().unwrap();assert_eq!(owner.revision(),rev);
        host.disconnect(client_id);assert!(host.take_accepted_preview().is_none());
        drop(server);std::fs::remove_dir_all(root).unwrap();
    }
}
