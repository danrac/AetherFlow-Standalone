use aetherflow_headless as af;
use af::{capabilities::{control::{Headless,Request},dispatch::{Grant,Invocation}},session::Session};
use serde_json::{json,Value};
use std::{sync::atomic::AtomicBool,time::{Duration,Instant}};

fn fixture()->af::document::Document {
    let mut d=af::editor::blank();let c=d.composition_mut();c.width=128;c.height=96;c.layers.clear();c.layer_order.clear();
    for (id,size,position,color) in [("bg",[128.,96.],[0.,0.],[0.1,0.2,0.3,1.]),("fg",[32.,24.],[40.,40.],[0.8,0.1,0.2,1.])] {
        c.layers.push(af::creative::solid(id.into(),id.into(),size,position,color,None));c.layer_order.push(id.into());
    }
    af::editor::feature(&mut d,"transform-2d.v1");d.validate().unwrap();d
}

fn decode64(s:&str)->Vec<u8>{
    let mut out=Vec::new();let mut bits=0u32;let mut count=0u32;
    for c in s.bytes(){let v=match c{b'A'..=b'Z'=>c-b'A',b'a'..=b'z'=>c-b'a'+26,b'0'..=b'9'=>c-b'0'+52,b'+'=>62,b'/'=>63,b'='=>break,_=>panic!("invalid base64")};bits=(bits<<6)|u32::from(v);count+=6;if count>=8{count-=8;out.push((bits>>count)as u8);bits&=(1<<count)-1;}}
    out
}

#[test]
fn invalid_fast_review_does_not_dispatch_gpu_or_expand_scope(){
    let d=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let comp=s.document().composition().id.clone();
    let g=Grant::read_only(&s,&[comp.clone()]).unwrap();let mut h=Headless::new(s,g).unwrap();let cancel=AtomicBool::new(false);
    let req=|rev,composition,divisor,quality|Request::RenderFastReview{session:sid,revision:rev,preview:0,composition,frame:0,divisor,quality};
    for r in [req(0,comp.clone(),8,80),req(0,comp.clone(),1,95),req(1,comp.clone(),1,80),req(0,"ungranted".into(),1,80)] {assert!(h.call(&r,&cancel).is_err());}
    assert_eq!(h.call(&Request::Context,&cancel).unwrap().value["revision"],0);
    let v=json!({"action":"renderFastReview","session":sid,"revision":0,"preview":0,"composition":comp,"frame":0,"divisor":1,"quality":80});
    assert!(matches!(af::capabilities::control::read_live_command(serde_json::to_vec(&v).unwrap().as_slice()).unwrap(),Request::RenderFastReview{quality:80,..}));
    let mut v=v;v["allowUnsafe"]=json!(true);assert!(af::capabilities::control::read_live_command(serde_json::to_vec(&v).unwrap().as_slice()).is_err());
}

#[test]
#[ignore="exclusive actual native GPU: JPEG review must not authorize ordinary commit"]
fn actual_jpeg_draft_preview_no_exact_evidence(){
    let d=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let comp=s.document().composition().id.clone();
    let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&std::env::temp_dir().canonicalize().unwrap(),Default::default()).unwrap(),false).unwrap();g.allow_task_commit(&s).unwrap();let mut h=Headless::new(s,g).unwrap();let c=AtomicBool::new(false);
    let inv=|cap:&str,args,preview|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:cap.into(),arguments:args},preview};
    let p=h.call(&inv("creative.edit",json!({"compositionId":comp,"operation":{"kind":"property","layer":"fg","property":"opacity","value":0.4}}),None),&c).unwrap().value["previewId"].as_u64().unwrap();
    let out=h.call(&Request::RenderFastReview{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:2,quality:80},&c).unwrap();
    assert_eq!(out.value["commitEvidence"],false);assert_eq!(out.value["lossy"],true);assert_eq!(out.images[0].mime_type,"image/jpeg");assert_eq!(out.value["jpegQuality"],80);
    let decoded=image::load_from_memory_with_format(&decode64(&out.images[0].data),image::ImageFormat::Jpeg).unwrap();assert_eq!((decoded.width(),decoded.height()),(64,48));assert_eq!(out.value["width"],64);assert_eq!(out.value["height"],48);
    h.call(&inv("design.diagnostics",json!({"compositionId":comp,"frames":[0]}),Some(p)),&c).unwrap();
    let commit=Request::Commit{session:sid,revision:0,preview:p,label:"Actual JPEG must not approve".into()};
    assert_eq!(h.call(&commit,&c).err().unwrap().code,"CREATIVE_VALIDATION_REQUIRED");
    let png=h.call(&Request::Render{session:sid,revision:0,preview:p,composition:comp,frame:0,divisor:1},&c).unwrap();assert_eq!(png.images[0].mime_type,"image/png");
    assert_eq!(h.call(&commit,&c).unwrap().value["revision"],1);
}

#[test]
#[ignore="exclusive actual native GPU: model-facing async MIME/provenance"]
fn actual_mcp_fast_review_async(){
    let d=fixture();let s=Session::new(d).unwrap();let sid=s.session_id();let comp=s.document().composition().id.clone();let mut server=af::mcp::Server::new(s).unwrap();
    fn rpc(s:&mut af::mcp::Server,method:&str,params:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()}
    assert!(rpc(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"fast review fixture","version":"1"},"capabilities":{}})).get("error").is_none());
    assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let result=rpc(&mut server,"tools/list",json!({}));let tools=result["result"]["tools"].as_array().unwrap();
    let render=tools.iter().find(|v|v["name"]=="aetherflow.render").unwrap();assert!(render["inputSchema"]["properties"]["intent"]["enum"].as_array().unwrap().contains(&json!("fastReview")));
    let call=|s:&mut af::mcp::Server,name:&str,args:Value|{let v=rpc(s,"tools/call",json!({"name":name,"arguments":args}));assert_eq!(v["result"]["isError"],false,"{v}");v["result"].clone()};
    let start=call(&mut server,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"compositionId":comp,"frames":[0],"divisor":2,"intent":"fastReview","jpegQuality":90}));let id=start["structuredContent"]["jobId"].as_u64().unwrap();let t=Instant::now();
    loop {
        let result=call(&mut server,"aetherflow.renderJob",json!({"jobId":id,"action":"poll"}));let sc=&result["structuredContent"];
        if sc["status"]=="complete" {
            let f=&sc["frames"][0];assert_eq!(f["width"],64);assert_eq!(f["height"],48);assert_eq!(f["commitEvidence"],false);assert_eq!(f["jpegQuality"],90);
            let im=result["content"].as_array().unwrap().iter().find(|v|v["type"]=="image").unwrap();
            assert_eq!(im["mimeType"],"image/jpeg");let img=image::load_from_memory_with_format(&decode64(im["data"].as_str().unwrap()),image::ImageFormat::Jpeg).unwrap();assert_eq!((img.width(),img.height()),(64,48));break;
        }
        assert_eq!(sc["status"],"running");assert!(t.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(10));
    }
}
