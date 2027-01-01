//! Actual native frame + selected native reference, no model/renderer substitute.
use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::ImageAttachment,ipc::{Remote,Server as Ipc},live::Host};
use serde_json::{json,Value};
use std::{sync::mpsc,time::{Duration,Instant}};
fn rpc(s:&mut af::mcp::Server,method:&str,params:Value)->Value{
    s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()
}
fn tool(s:&mut af::mcp::Server,name:&str,args:Value)->Value{
    rpc(s,"tools/call",json!({"name":name,"arguments":args}))["result"].clone()
}
fn ok(s:&mut af::mcp::Server,name:&str,args:Value)->Value{
    let v=tool(s,name,args);assert_eq!(v["isError"],false,"{v}");v
}
fn decode64(s:&str)->Vec<u8>{let mut out=Vec::new();let(mut bits,mut count)=(0u32,0u32);for c in s.bytes(){let v=match c{b'A'..=b'Z'=>c-b'A',b'a'..=b'z'=>c-b'a'+26,b'0'..=b'9'=>c-b'0'+52,b'+'=>62,b'/'=>63,b'='=>break,_=>panic!("invalid base64")};bits=(bits<<6)|u32::from(v);count+=6;if count>=8{count-=8;out.push((bits>>count)as u8);bits&=(1<<count)-1;}}out}
fn image(v:&Value)->image::RgbaImage{image::load_from_memory(&decode64(v["data"].as_str().unwrap())).unwrap().to_rgba8()}
#[test]
#[ignore="Exclusive native GPU; authenticated exact selected reference matched crop, stale/cancel refusal"]
fn actual_mcp_reference_crop_matches_native_returned_pixels_and_selected_reference(){
    let doc:af::document::Document=serde_json::from_str(include_str!("../examples/two-solids.json")).unwrap();
    let mut owner=af::session::Session::new(doc).unwrap();let original=owner.document().clone();let sid=owner.session_id();let comp=owner.document().composition().id.clone();
    let mut host=Host::default();let client=host.connect(&owner,Grant::read_only(&owner,&[comp.clone()]).unwrap()).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-reference-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();let remote=Remote::load(&ep).unwrap();
    let(progress,events)=mpsc::channel();let(go,wait)=mpsc::channel();
    let t=std::thread::spawn(move||{
        let mut s=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
        assert!(rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"actual native reference crop","version":"1"},"capabilities":{}})).get("error").is_none());
        assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(ok(&mut s,"aetherflow.assistantMessages",json!({"action":"registerWithVision"}))["structuredContent"]["imageAttachmentsSupported"],true);
        ok(&mut s,"aetherflow.assistantMessages",json!({"action":"poll"}));progress.send(1).unwrap();wait.recv().unwrap();
        let accepted=ok(&mut s,"aetherflow.assistantMessages",json!({"action":"poll"}));assert_eq!(accepted["structuredContent"]["status"],"accepted");
        let start=ok(&mut s,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"compositionId":comp,"frames":[0],"divisor":1}));let job=start["structuredContent"]["jobId"].as_u64().unwrap();
        let began=Instant::now();let completed=loop{let v=ok(&mut s,"aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));if v["structuredContent"]["status"]=="complete"{break v}assert!(began.elapsed()<Duration::from_secs(60));std::thread::sleep(Duration::from_millis(15));};
        let rendered=image(completed["content"].as_array().unwrap().iter().find(|v|v["type"]=="image").unwrap());
        let request=json!({"jobId":job,"imageIndex":0,"attachmentIndex":1,"currentRect":[1,0,3,2]});
        let result=ok(&mut s,"aetherflow.compareReference",request.clone());
        assert_eq!(result["structuredContent"]["commitEvidence"],false);
        assert_eq!(result["structuredContent"]["fit"]["scale"],1.0);
        let frames=result["content"].as_array().unwrap().iter().filter(|v|v["type"]=="image").map(image).collect::<Vec<_>>();
        assert_eq!(frames.len(),2);assert_eq!(frames[0],image::imageops::crop_imm(&rendered,1,0,2,2).to_image());
        assert!(frames[1].pixels().all(|p|p.0==[0,0,255,255]),"actual second attached reference, not first red");
        assert_eq!(tool(&mut s,"aetherflow.compareReference",json!({"jobId":job+1,"imageIndex":0,"attachmentIndex":1,"currentRect":[1,0,3,2]}))["isError"],true);
        progress.send(2).unwrap();wait.recv().unwrap();
        assert_eq!(tool(&mut s,"aetherflow.compareReference",request)["isError"],true,"cancelled prompt cannot release reference");
        progress.send(3).unwrap();
    });
    let step=|want:u8,host:&mut Host,owner:&mut af::session::Session|{let start=Instant::now();loop{host.poll_mut(owner);match events.try_recv(){Ok(v)=>{assert_eq!(v,want);break},Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(75));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}};
    step(1,&mut host,&mut owner);
    let attachment=|color:[u8;3]|{let mut data=vec![];{let mut encoder=png::Encoder::new(&mut data,4,2);encoder.set_color(png::ColorType::Rgb);encoder.set_depth(png::BitDepth::Eight);let mut writer=encoder.write_header().unwrap();writer.write_image_data(&color.repeat(8)).unwrap();}ImageAttachment::from_bytes(&data).unwrap().0};
    let claim=host.external_prompt_vision_claim(&owner).unwrap();
    host.send_external_prompt_with_images(&owner,"Compare the selected second reference.".into(),vec![],None,vec![attachment([255,0,0]),attachment([0,0,255])],&claim).unwrap();go.send(()).unwrap();
    step(2,&mut host,&mut owner);host.cancel_external_prompt();go.send(()).unwrap();step(3,&mut host,&mut owner);t.join().unwrap();
    assert_eq!(owner.document(),&original);assert_eq!(owner.revision(),0);host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();
}
