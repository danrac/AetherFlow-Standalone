//! Actual authenticated mailbox path. A native normalized still above the
//! ordinary 1 MiB inspection cap must not lose an artist-authorized image.
use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::ImageAttachment,ipc::{Remote,Server as Ipc},live::Host};
use serde_json::{json,Value};
use std::{sync::mpsc,time::{Duration,Instant}};
fn rpc(s:&mut af::mcp::Server,method:&str,params:Value)->Value{
    s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()
}
fn mailbox(s:&mut af::mcp::Server,action:&str)->Value{
    rpc(s,"tools/call",json!({"name":"aetherflow.assistantMessages","arguments":{"action":action}}))["result"].clone()
}
#[test]
fn authenticated_large_native_normalized_png_above_inspection_cap_is_delivered_only_to_vision(){
    // Deterministic high-entropy RGB image; no external or user source.
    let mut state=0x3d25_f071u32;
    let pixels=(0..768*768*3).map(|_|{state^=state<<13;state^=state>>17;state^=state<<5;state as u8}).collect::<Vec<_>>();
    let mut png=vec![];
    {let mut encoder=png::Encoder::new(&mut png,768,768);encoder.set_color(png::ColorType::Rgb);encoder.set_depth(png::BitDepth::Eight);let mut writer=encoder.write_header().unwrap();writer.write_image_data(&pixels).unwrap();}
    let (attachment,_)=ImageAttachment::from_bytes(&png).unwrap();assert!(attachment.byte_len()>1024*1024);assert!(attachment.byte_len()<4*1024*1024);
    let actual=serde_json::to_value(&attachment).unwrap();let expected=actual["dataBase64"].as_str().unwrap().to_owned();
    let mut owner=af::session::Session::new(af::editor::blank()).unwrap();let original=owner.document().clone();
    let sid=owner.session_id();let comp=owner.document().composition().id.clone();
    let mut host=Host::default();let client=host.connect(&owner,Grant::read_only(&owner,&[comp]).unwrap()).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-large-reference-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();let remote=Remote::load(&ep).unwrap();
    let(progress,events)=mpsc::channel();let(go,wait)=mpsc::channel();
    let t=std::thread::spawn(move||{
        let mut s=af::mcp::Server::from_endpoint(Box::new(remote),"liveEditor").unwrap();
        assert!(rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"actual large attachment","version":"1"},"capabilities":{}})).get("error").is_none());
        assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(mailbox(&mut s,"register")["isError"],false);assert_eq!(mailbox(&mut s,"poll")["structuredContent"]["status"],"waiting");
        progress.send(1).unwrap();wait.recv().unwrap();
        assert_eq!(mailbox(&mut s,"poll")["structuredContent"]["status"],"waiting");
        assert_eq!(mailbox(&mut s,"unregister")["isError"],false);
        assert_eq!(mailbox(&mut s,"registerWithVision")["structuredContent"]["imageAttachmentsSupported"],true);
        assert_eq!(mailbox(&mut s,"poll")["structuredContent"]["status"],"waiting");progress.send(2).unwrap();wait.recv().unwrap();
        let received=mailbox(&mut s,"poll");assert_eq!(received["isError"],false);
        assert_eq!(received["structuredContent"]["status"],"accepted");
        assert_eq!(received["structuredContent"]["imageAttachments"],json!([actual]));
        let content=received["content"].as_array().unwrap();assert_eq!(content.len(),2);assert_eq!(content[1]["type"],"image");assert_eq!(content[1]["data"],expected);
        assert!(!content[0]["text"].as_str().unwrap().contains("dataBase64"));
        progress.send(3).unwrap();wait.recv().unwrap();
        let terminal=mailbox(&mut s,"poll");assert_eq!(terminal["structuredContent"]["status"],"waiting");assert!(terminal["structuredContent"].get("imageAttachments").is_none());
        progress.send(4).unwrap();
    });
    let step=|want:u8,host:&mut Host,owner:&mut af::session::Session|{let start=Instant::now();loop{host.poll_mut(owner);match events.try_recv(){Ok(v)=>{assert_eq!(v,want);break},Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(45));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}};
    step(1,&mut host,&mut owner);assert!(host.external_prompt_vision_claim(&owner).is_none());
    assert!(host.send_external_prompt_with_images(&owner,"Do not share with text-only client.".into(),vec![],None,vec![attachment.clone()],"invalid").is_err());go.send(()).unwrap();
    step(2,&mut host,&mut owner);let claim=host.external_prompt_vision_claim(&owner).unwrap();
    eprintln!("actual normalized PNG {} bytes",attachment.byte_len());
    host.send_external_prompt_with_images(&owner,"Inspect the actual attached image.".into(),vec![],None,vec![attachment],&claim).unwrap();go.send(()).unwrap();
    step(3,&mut host,&mut owner);host.cancel_external_prompt();assert_eq!(host.take_external_prompt_terminal(&owner),Some(None));go.send(()).unwrap();
    step(4,&mut host,&mut owner);t.join().unwrap();assert_eq!(owner.document(),&original);assert_eq!(owner.revision(),0);host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();
}
