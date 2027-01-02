use aetherflow_headless as af;
use af::{capabilities::{control::{Headless,Request,InspectionSpec,InspectionMode},dispatch::{Grant,Invocation}},document::Document,editor,session::Session};
use serde_json::{json,Value};
use std::{sync::atomic::AtomicBool,time::{Duration,Instant}};
fn fixture()->(Document,String,String){let mut d=editor::blank();d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();d.composition_mut().width=128;d.composition_mut().height=96;let(mut d,cube)=af::primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[64.,48.,0.];l.object_transform.as_mut().unwrap().scale=[0.3;3];af::lighting::set(&mut d,&cube,af::lighting::Surface{color:[0.4,0.2,0.1],..Default::default()},af::lighting::Light::default()).unwrap();let(mut d,light)=af::scene_lights::create(&d,af::scene_lights::Kind::Point).unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap().object_transform.as_mut().unwrap().position=[64.,40.,100.];let tail=af::creative::solid("tail".into(),"Native 2D overlay".into(),[24.,24.],[52.,36.],[0.2,0.8,0.3,0.7],None);d.composition_mut().layers.push(tail);d.composition_mut().layer_order.push("tail".into());editor::feature(&mut d,"transform-2d.v1");d.validate().unwrap();(d,cube,"tail".into())}
fn spec(mode:InspectionMode)->InspectionSpec{InspectionSpec{mode,layer_ids:vec![],region:None}}
#[test]
fn independent_inspection_native_scope_and_invalid_region_refuse_before_gpu(){let(d,cube,_)=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let comp=s.document().composition().id.clone();let g=Grant::read_only(&s,&[comp.clone()]).unwrap();let mut h=Headless::new(s,g).unwrap();let cancel=AtomicBool::new(false);let request=|inspection,divisor,revision,composition|Request::RenderInspection{session:sid,revision,preview:0,composition,frame:0,divisor,inspection};
 for (inspection,divisor) in [(InspectionSpec{mode:InspectionMode::Full,layer_ids:vec![],region:Some([0,0,200,96])},1),(InspectionSpec{mode:InspectionMode::Layout,layer_ids:vec![],region:Some([1,1,10,10])},1),(InspectionSpec{mode:InspectionMode::Full,layer_ids:vec![],region:Some([1,1,10,10])},2),(InspectionSpec{mode:InspectionMode::Layers,layer_ids:vec![cube],region:None},1),(spec(InspectionMode::Full),8)]{assert!(h.call(&request(inspection,divisor,0,comp.clone()),&cancel).is_err());}
 assert!(h.call(&request(spec(InspectionMode::Full),4,1,comp.clone()),&cancel).is_err());assert!(h.call(&request(spec(InspectionMode::Full),4,0,"denied".into()),&cancel).is_err());let c=h.call(&Request::Context,&cancel).unwrap();assert_eq!(c.value["revision"],0);
 // The actual typed transport remains deny_unknown_fields, not arbitrary pass JSON.
 let bad=json!({"action":"renderInspection","session":sid,"revision":0,"preview":0,"composition":comp,"frame":0,"divisor":4,"inspection":{"mode":"full","enableUnsafePass":true}});assert!(af::capabilities::control::read_live_command(serde_json::to_vec(&bad).unwrap().as_slice()).is_err());}
fn decode64(s:&str)->Vec<u8>{let mut out=Vec::new();let mut bits=0u32;let mut count=0u32;for c in s.bytes(){let v=match c{b'A'..=b'Z'=>c-b'A',b'a'..=b'z'=>c-b'a'+26,b'0'..=b'9'=>c-b'0'+52,b'+'=>62,b'/'=>63,b'='=>break,_=>panic!("invalid base64")};bits=(bits<<6)|u32::from(v);count+=6;if count>=8{count-=8;out.push((bits>>count)as u8);bits&=(1<<count)-1;}}out}
#[test]
#[ignore="exclusive actual native Metal independent inspection, original pixel ROI comparison, no fake render"]
fn actual_native_full_region_layer_light_layout_inspection_and_no_commit_evidence(){let(d,_,tail)=fixture();let s=Session::new(d.clone()).unwrap();let sid=s.session_id();let comp=d.composition().id.clone();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();let mut h=Headless::new(s,g).unwrap();let cancel=AtomicBool::new(false);
 let inspection=|spec,divisor,preview|Request::RenderInspection{session:sid,revision:0,preview,composition:comp.clone(),frame:0,divisor,inspection:spec};
 let full=h.call(&Request::Render{session:sid,revision:0,preview:0,composition:comp.clone(),frame:0,divisor:1},&cancel).unwrap();let image=|out:&af::capabilities::control::Output|image::load_from_memory(&decode64(&out.images[0].data)).unwrap().to_rgba8();let baseline=image(&full);
 let rect=[35,20,88,72];let roi=h.call(&inspection(InspectionSpec{mode:InspectionMode::Full,layer_ids:vec![],region:Some(rect)},1,0),&cancel).unwrap();assert_eq!(roi.value["commitEvidence"],false);assert_eq!(roi.value["width"],53);assert_eq!(roi.value["height"],52);let crop=image::imageops::crop_imm(&baseline,35,20,53,52).to_image();assert_eq!(image(&roi),crop);
 for mode in [InspectionMode::Layout,InspectionMode::DirectLighting,InspectionMode::MaterialLook,InspectionMode::Layers]{let mut s=spec(mode);if mode==InspectionMode::Layers{s.layer_ids=vec![tail.clone()];}let out=h.call(&inspection(s,2,0),&cancel).unwrap();assert_eq!(out.value["width"],64);assert_eq!(out.value["height"],48);assert_eq!(out.value["commitEvidence"],false);assert!(image(&out).pixels().any(|p|p[3]!=0));eprintln!("actual {:?} inspected 64x48 wall {}ms",mode,out.value["renderWallMs"]);}
 let again=h.call(&Request::Render{session:sid,revision:0,preview:0,composition:comp.clone(),frame:0,divisor:1},&cancel).unwrap();assert_eq!(image(&again),baseline,"inspection does not mutate authored quality or cached full output");
 let inv=|cap:&str,args,preview|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:cap.into(),arguments:args},preview};let p=h.call(&inv("creative.edit",json!({"compositionId":comp,"operation":{"kind":"property","layer":tail,"property":"opacity","value":0.4}}),None),&cancel).unwrap().value["previewId"].as_u64().unwrap();let out=h.call(&inspection(spec(InspectionMode::Full),2,p),&cancel).unwrap();assert_eq!(out.value["commitEvidence"],false);h.call(&inv("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&cancel).unwrap();assert_eq!(h.call(&Request::Commit{session:sid,revision:0,preview:p,label:"Must not approve inspection".into()},&cancel).err().unwrap().code,"CREATIVE_VALIDATION_REQUIRED");assert_eq!(h.call(&Request::Context,&cancel).unwrap().value["revision"],0);
}
#[test]
#[ignore="exclusive actual native Metal model-facing async inspection request"]
fn actual_mcp_async_inspection_poll_independent_resolution(){let(d,_,tail)=fixture();let s=Session::new(d.clone()).unwrap();let sid=s.session_id();let comp=d.composition().id.clone();let mut server=af::mcp::Server::new(s).unwrap();fn rpc(s:&mut af::mcp::Server,method:&str,params:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()}
 assert!(rpc(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native inspection fixture","version":"1"},"capabilities":{}})).get("error").is_none());assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());let call=|s:&mut af::mcp::Server,name:&str,args:Value|{let v=rpc(s,"tools/call",json!({"name":name,"arguments":args}));assert_eq!(v["result"]["isError"],false,"{v}");v["result"].clone()};
 let start=call(&mut server,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"compositionId":comp,"frames":[0],"divisor":4,"intent":"inspection","inspection":{"mode":"layers","layerIds":[tail]}}));let id=start["structuredContent"]["jobId"].as_u64().unwrap();let t=Instant::now();loop{let result=call(&mut server,"aetherflow.renderJob",json!({"jobId":id,"action":"poll"}));let sc=&result["structuredContent"];if sc["status"]=="complete"{assert_eq!(sc["frames"][0]["width"],32);assert_eq!(sc["frames"][0]["height"],24);assert_eq!(sc["frames"][0]["commitEvidence"],false);assert!(result["content"].as_array().unwrap().iter().any(|c|c["type"]=="image"));break}assert!(t.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(10));}
 assert_eq!(call(&mut server,"aetherflow.session",json!({}))["structuredContent"]["revision"],0);
}

#[test]
fn native_fast_preview_modes_and_scope_refusals_without_gpu(){
 let(d,_,_)=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let comp=s.document().composition().id.clone();let g=Grant::read_only(&s,&[comp.clone()]).unwrap();let mut h=Headless::new(s,g).unwrap();let cancel=AtomicBool::new(false);
 let discover=h.call(&Request::Discover,&cancel).unwrap();assert_eq!(discover.value["reviewModes"][1]["name"],"Fast Preview");
 let request=|mode,divisor,revision,composition,region,layer_ids|Request::RenderInspection{session:sid,revision,preview:0,composition,frame:0,divisor,inspection:InspectionSpec{mode,layer_ids,region}};
 for mode in [InspectionMode::FastPreview,InspectionMode::FastPreviewFog,InspectionMode::LayoutFog]{
    assert!(h.call(&request(mode,2,1,comp.clone(),None,vec![]),&cancel).is_err());
    assert!(h.call(&request(mode,2,0,"ungranted".into(),None,vec![]),&cancel).is_err());
    assert!(h.call(&request(mode,1,0,comp.clone(),Some([0,0,10,10]),vec![]),&cancel).is_err());
    assert!(h.call(&request(mode,2,0,comp.clone(),None,vec!["other".into()]),&cancel).is_err());
 }
 let raw=json!({"action":"renderInspection","session":sid,"revision":0,"preview":0,"composition":comp,"frame":0,"divisor":2,"inspection":{"mode":"fastPreviewFog"}});
 assert!(matches!(af::capabilities::control::read_live_command(serde_json::to_vec(&raw).unwrap().as_slice()).unwrap(),Request::RenderInspection{inspection:InspectionSpec{mode:InspectionMode::FastPreviewFog,..},..}));
}
#[test]
#[ignore="exclusive GPU: real textured Fast Preview plus exact Final marker parity; optional actual city benchmark"]
fn actual_native_fast_preview_texture_and_final_parity(){
 use af::{render,scene_render_settings as rs,document::Time};
 let(d,cube,_)=fixture();let mut d=d;
 let root=std::env::temp_dir().join(format!("hardware-shader-{}",uuid::Uuid::new_v4().simple()));std::fs::create_dir_all(root.join("Media")).unwrap();
 let path=root.join("pattern.png");
 let im=image::ImageBuffer::from_fn(64,64,|x,y|if ((x/16)+(y/16))%2==0{image::Rgba([255u8,35,20,255])}else{image::Rgba([20u8,60,255,255])});
 im.save(&path).unwrap();d.assets.push(af::media::import(&path,&root.join("Media"),"shader-pattern".into()).unwrap());
 editor::feature(&mut d,"media-sources.v1");let mut surface=af::lighting::surface(&d,&cube).unwrap();surface.color=[1.;3];surface.texture=Some("shader-pattern".into());
 af::lighting::set(&mut d,&cube,surface,af::lighting::Light{ambient:0.35,intensity:0.8,..Default::default()}).unwrap();editor::feature(&mut d,"render-engine-properties.v1");
 d.composition_mut().render_engine.preview.direct_shadows=true;d.composition_mut().render_engine.preview.geometry_ao=true;
 let before=d.serialize().unwrap();let t=Time::new(0,1).unwrap();let draw_final=|doc:&Document|render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
 let exact=draw_final(&d);let mut work=d.clone();rs::request_hardware_viewport(&mut work,false);
 let capture=af::profile_capture::begin();let (fast,raster)=render::at_time_gpu_hardware_preview_cancelable(&work,t,2,&||false).unwrap();let report=capture.finish_report();let image=fast.readback_image().unwrap();
 let count=|label:&str|report.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum);
 assert_eq!(count("3D opaque shadow/AO faces"),0);assert_eq!(count("3D reflection and refraction faces"),0);
 assert!(image.pixels.iter().filter(|p|p[3]>0.95&&p[0]>p[2]*1.4).count()>10);
 assert!(image.pixels.iter().filter(|p|p[3]>0.95&&p[2]>p[0]*1.4).count()>10);
 assert_eq!(draw_final(&work).pixels,exact.pixels);assert_eq!(d.serialize().unwrap(),before);eprintln!("Actual hardware raster work {raster:?}");
 if let Some(path)=std::env::var_os("AF_FAST_PREVIEW_CITY"){
    let city=af::storage::open(std::path::Path::new(&path)).unwrap();let time=af::evaluate::frame_time(city.composition(),0).unwrap();
    let mut hw=city.clone();rs::request_hardware_viewport(&mut hw,true);
    for divisor in [2,4]{
        let start=Instant::now();let _=render::at_time_gpu_preview_cancelable(&city,time,divisor,&||false).unwrap();let ordinary=start.elapsed();
        let start=Instant::now();let (f,work)=render::at_time_gpu_hardware_preview_cancelable(&hw,time,divisor,&||false).unwrap();let fast=start.elapsed();
        assert_eq!([f.width(),f.height()],[city.composition().width.div_ceil(divisor),city.composition().height.div_ceil(divisor)]);
        eprintln!("CITY same divisor {divisor}: authored {ordinary:?} fast {fast:?}; {work:?}");
    }
 }
 let _=std::fs::remove_dir_all(root);
}

#[test]
#[ignore="exclusive GPU: authenticated native owner IPC + actual MCP async Fast Preview mode/Final alias"]
fn authenticated_mcp_fast_preview_and_native_owner_scope(){
 use af::capabilities::{ipc,live::Host};
 let(d,_,_)=fixture();let mut s=Session::new(d.clone()).unwrap();let sid=s.session_id();let comp=d.composition().id.clone();
 let grant=Grant::read_only(&s,&[comp.clone()]).unwrap();let mut host=Host::default();let client=host.connect(&s,grant).unwrap();
 let dir=std::env::temp_dir().join(format!("fast-preview-ipc-{}",uuid::Uuid::new_v4().simple()));std::fs::create_dir_all(&dir).unwrap();let ep=dir.join("endpoint.json");
 let _server=ipc::Server::start(client,&ep,sid).unwrap();let (tx,rx)=std::sync::mpsc::channel();
 std::thread::spawn(move||{
   let outcome=(||->af::Result<()>{
      let mut server=af::mcp::Server::from_endpoint(Box::new(ipc::Remote::load(&ep)?),"liveEditor")?;
      let rpc=|server:&mut af::mcp::Server,method:&str,params:Value|server.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();
      assert!(rpc(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"fast preview auth fixture","version":"1"},"capabilities":{}})).get("error").is_none());assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
      let call=|s:&mut af::mcp::Server,name:&str,args:Value|{let v=rpc(s,"tools/call",json!({"name":name,"arguments":args}));assert_eq!(v["result"]["isError"],false,"{v}");v["result"].clone()};
      for (intent,inspection,divisor) in [("inspection",Some(json!({"mode":"layout"})),2),("inspection",Some(json!({"mode":"fastPreviewFog"})),2),("final",None,1)]{
        let mut args=json!({"sessionId":sid,"expectedRevision":0,"compositionId":comp,"frames":[0],"divisor":divisor,"intent":intent});if let Some(i)=inspection{args["inspection"]=i;}
        let start=call(&mut server,"aetherflow.render",args);let id=start["structuredContent"]["jobId"].as_u64().unwrap();let t=Instant::now();
        loop {let result=call(&mut server,"aetherflow.renderJob",json!({"jobId":id,"action":"poll"}));let frame=&result["structuredContent"]["frames"][0];
          if result["structuredContent"]["status"]=="complete"{assert!(result["content"].as_array().unwrap().iter().any(|x|x["type"]=="image"));if intent=="inspection"{assert_eq!(frame["commitEvidence"],false);assert!(frame["sourceExtent"].is_array());}break}
          assert!(t.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(15));
        }
      }
      Ok(())
   })();let _=tx.send(outcome);
 });
 let start=Instant::now();loop{host.poll_mut(&mut s);match rx.try_recv(){Ok(out)=>{out.unwrap();break},Err(std::sync::mpsc::TryRecvError::Disconnected)=>panic!("MCP worker interrupted"),Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(90));std::thread::sleep(Duration::from_millis(4));}}}
 assert_eq!(s.revision(),0);assert_eq!(s.document(),&d);let _=std::fs::remove_dir_all(dir);
}
