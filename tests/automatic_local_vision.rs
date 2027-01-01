//! Genuine model consumption of selected native mailbox pixels, synthetic only.
use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::{ImageAttachment,Status},ipc::Server as Ipc,live::Host};
use serde_json::Value;
use std::{io::{BufRead,BufReader},process::{Command,Stdio},sync::mpsc,time::{Duration,Instant}};
#[test]
#[ignore = "Exclusive local model lease. Exact signed R82 native bridge and actual installed vision model."]
fn actual_selected_local_model_receives_native_selected_image_pixels() {
    let app=std::env::var("AF_TEST_SIGNED_APP").expect("signed R82");
    let script=std::env::var("AF_TEST_AUTOMATIC_ASSISTANT").expect("exact packaged host");
    let model=std::env::var("AF_TEST_LOCAL_MODEL").expect("exact installed model");
    let mut owner=af::session::Session::new(af::editor::blank()).unwrap();
    let original=owner.document().clone();let sid=owner.session_id();let comp=owner.document().composition().id.clone();
    let mut host=Host::default();let client=host.connect(&owner,Grant::read_only(&owner,&[comp]).unwrap()).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-r82-vision-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();
    let mut child=Command::new("/usr/bin/python3").args([&script,"--app",&app,"--connection",ep.to_str().unwrap(),"--model",&model,"--vision"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let(tx,rx)=mpsc::channel();let reader=std::thread::spawn({let out=child.stdout.take().unwrap();move||for line in BufReader::new(out).lines(){let Ok(l)=line else{break};let Ok(v)=serde_json::from_str::<Value>(&l)else{continue};if tx.send(v).is_err(){break}}});
    let drive=|host:&mut Host,owner:&mut af::session::Session,want:&str,seconds|{let start=Instant::now();loop{host.poll_mut(owner);while let Ok(v)=rx.try_recv(){eprintln!("event {}",v);if v["event"]==want{return v}assert_ne!(v["event"],"closed");assert_ne!(v["event"],"modelFailed");}assert!(start.elapsed()<Duration::from_secs(seconds),"timeout {want}");std::thread::sleep(Duration::from_millis(10));}};
    let outcome=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let ready=drive(&mut host,&mut owner,"ready",210);assert_eq!(ready["vision"],true);assert_eq!(ready["model"],model);assert_eq!(host.external_prompt_status(&owner),Status::Ready);
        // The artist message and filenames contain no color clue. Two
        // different exact native selected snapshots must produce different
        // genuine model answers, in fresh prompts, with no document edits.
        for (color,expected) in [([0u8,0,255],"blue"),([255u8,0,0],"red")]{
            let mut data=vec![];
            {let mut encoder=png::Encoder::new(&mut data,64,64);encoder.set_color(png::ColorType::Rgb);encoder.set_depth(png::BitDepth::Eight);let mut writer=encoder.write_header().unwrap();writer.write_image_data(&color.repeat(64*64)).unwrap();}
            let (attachment,_)=ImageAttachment::from_bytes(&data).unwrap();let claim=host.external_prompt_vision_claim(&owner).expect("real verified vision claimant");
            host.send_external_prompt_with_images(&owner,"Identify the solid color in this actual attached image. Reply only red or blue.".into(),vec![],None,vec![attachment],&claim).unwrap();
            drive(&mut host,&mut owner,"replied",120);
            let reply=host.take_external_prompt_terminal(&owner).unwrap().unwrap();assert_eq!(reply.trim().trim_end_matches('.').to_ascii_lowercase(),expected);
        }
        assert_eq!(owner.document(),&original);assert_eq!(owner.revision(),0);
    }));
    let _=Command::new("/bin/kill").args(["-TERM",&child.id().to_string()]).status();
    let until=Instant::now()+Duration::from_secs(12);while child.try_wait().unwrap().is_none()&&Instant::now()<until{host.poll_mut(&mut owner);std::thread::sleep(Duration::from_millis(10));}
    if child.try_wait().unwrap().is_none(){child.kill().unwrap();}child.wait().unwrap();reader.join().unwrap();host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();outcome.unwrap();
}
