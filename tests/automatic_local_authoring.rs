//! Real local model acceptance, never a simulated model or hand-authored target.
use aetherflow_headless as af;
use af::capabilities::{dispatch::Grant,external_prompts::Status,ipc::Server as Ipc,live::Host};
use serde_json::Value;
use std::{io::{BufRead,BufReader},process::{Command,Stdio},sync::mpsc,time::{Duration,Instant}};

#[test]
#[ignore = "Exclusive local model and native GPU lease, exact signed R82 bridge, disposable synthetic project"]
fn actual_selected_local_model_native_opacity_edit_and_undo() { run_scenario(false); }

#[test]
#[ignore = "Exclusive local model/GPU lease; actual model-created 1920x1080 title card, native gradient, typed null parent and drift"]
fn actual_selected_local_model_native_title_card() { run_scenario(true); }

fn run_scenario(title:bool) {
    let app=std::env::var("AF_TEST_SIGNED_APP").expect("signed R82 path");
    let script=std::env::var("AF_TEST_AUTOMATIC_ASSISTANT").expect("exact packaged host");
    let model=std::env::var("AF_TEST_LOCAL_MODEL").expect("exact installed model tag");
    let doc:af::document::Document=if title {
        let mut d=af::editor::blank();
        let c=d.composition_mut();c.width=1920;c.height=1080;c.duration=af::document::Time::new(5,1).unwrap();c.fps=af::document::Time::new(24,1).unwrap();
        d
    }else{serde_json::from_str(include_str!("../examples/two-solids.json")).unwrap()};
    let mut owner=af::session::Session::new(doc).unwrap();
    let original=owner.document().clone();let sid=owner.session_id();let comp=owner.document().composition().id.clone();
    let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-r82-author-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
    let mut grant=Grant::read_only(&owner,&[comp.clone()]).unwrap();
    let fonts=if title{std::collections::BTreeMap::from([("din".into(),std::path::PathBuf::from("/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf").canonicalize().unwrap())])}else{Default::default()};
    let resources=af::creative::Resources::new(&root,fonts).unwrap();
    grant.allow_creative(&owner,&[comp],resources,false).unwrap();
    grant.allow_task_commit(&owner).unwrap();
    let save_path=root.join("verified-result.afp");grant.allow_save_new(&owner,save_path.clone()).unwrap();
    let mut host=Host::default();let client=host.connect(&owner,grant).unwrap();let id=client.id();host.attach_external_prompt(id,&owner).unwrap();
    let ep=root.join("connection.json");let server=Ipc::start(client,&ep,sid).unwrap();
    let mut child=Command::new("/usr/bin/python3").args([&script,"--app",&app,"--connection",ep.to_str().unwrap(),"--model",&model,"--allow-edits"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let (tx,rx)=mpsc::channel();let reader=std::thread::spawn({let out=child.stdout.take().unwrap();move||for line in BufReader::new(out).lines(){let Ok(l)=line else{break};let Ok(v)=serde_json::from_str::<Value>(&l)else{continue};if tx.send(v).is_err(){break}}});
    let drive=|host:&mut Host,owner:&mut af::session::Session,want:&str,seconds|{let start=Instant::now();loop{host.poll_mut(owner);while let Ok(v)=rx.try_recv(){eprintln!("event {}",v);if v["event"]==want{return v}assert_ne!(v["event"],"closed");assert_ne!(v["event"],"modelFailed");}assert!(start.elapsed()<Duration::from_secs(seconds),"timeout {want}");std::thread::sleep(Duration::from_millis(10));}};
    let outcome=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let ready=drive(&mut host,&mut owner,"ready",110);assert_eq!(ready["model"],model);assert_eq!(ready["nativeAuthoring"],true);assert_eq!(host.external_prompt_status(&owner),Status::Ready);
        let brief=if title{"Create a clean editable AETHERFLOW title card in this 1920x1080 composition. Use a blue-to-violet gradient background, a separate editable title, then a native 2D null parent with gentle horizontal drift keyframes. Keep everything native and editable. Render exact frames 0 and 96, run diagnostics and commit verified work. Report honestly if any part is missing."}else{"Lower only the existing Blue base layer opacity to 65%. Preserve the Moving red layer and all animation. Use the actual native contract, render and check diagnostics, then commit the verified edit. Tell me what was done."};
        host.send_external_prompt(&owner,brief.into()).unwrap();
        let first=drive(&mut host,&mut owner,"replied",420);
        let reply=host.take_external_prompt_terminal(&owner).unwrap().unwrap();eprintln!("actual first reply: {reply}");
        assert_eq!(owner.revision(),1,"model must commit genuine native edit");
        if title{
            let d=owner.document();let c=d.composition();assert_eq!([c.width,c.height],[1920,1080]);
            let text=c.layers.iter().find(|l|l.source.as_ref().and_then(|id|af::text::source(d,id)).is_some_and(|src|src.content=="AETHERFLOW")).expect("actual native editable title");
            let parent=af::parenting::link(d,&text.id).and_then(|v|v.parent).expect("actual native title parent");
            let null=c.layers.iter().find(|l|l.id==parent&&l.kind=="null"&&!l.scene_3d).expect("actual 2D null");
            let track=null.tracks.iter().find(|t|t.property=="position"&&t.keys.len()>=2).expect("actual drift keys");
            assert_ne!(track.keys.first().unwrap().value,track.keys.last().unwrap().value);
            assert!(c.layers.iter().any(|l|l.id!=text.id&&l.size==[1920.,1080.]&&l.effects.iter().any(|e|e.enabled&&e.kind.to_lowercase().contains("gradient"))),"actual full-frame gradient effect required");
        }else{
            let mut expected=original.clone();
            expected.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap().opacity=0.65;
            assert_eq!(owner.document(),&expected,"only the requested native opacity changes");
        }
        let committed=owner.document().clone();
        host.send_external_prompt(&owner,"Save this verified project to the output already authorized by the owner. Do not create or choose any new path or change any layer.".into()).unwrap();
        drive(&mut host,&mut owner,"replied",180);
        assert!(host.take_external_prompt_terminal(&owner).unwrap().unwrap().contains("Native authorized save confirmed"));
        assert_eq!(af::storage::open(&save_path).unwrap(),committed,"host-selected native output contains the exact verified edit");
        assert_eq!(owner.document(),&committed);assert_eq!(owner.revision(),1);
        host.send_external_prompt(&owner,if title{"Undo the entire title-card edit you just committed, preserving the original empty composition."}else{"Undo only the edit you just committed. Verify the Blue base returns to 100% and all other layers remain untouched."}.into()).unwrap();
        let second=drive(&mut host,&mut owner,"replied",240);assert_ne!(first["promptId"],second["promptId"]);
        let reply=host.take_external_prompt_terminal(&owner).unwrap().unwrap();eprintln!("actual Undo reply: {reply}");
        assert_eq!(owner.revision(),2);assert_eq!(owner.document(),&original,"genuine model Undo must restore exact native document");
        assert_eq!(af::storage::open(&save_path).unwrap(),committed,"Undo must not silently overwrite the explicitly saved checkpoint");
    }));
    let _=Command::new("/bin/kill").args(["-TERM",&child.id().to_string()]).status();
    let until=Instant::now()+Duration::from_secs(12);while child.try_wait().unwrap().is_none()&&Instant::now()<until{host.poll_mut(&mut owner);std::thread::sleep(Duration::from_millis(10));}
    if child.try_wait().unwrap().is_none(){child.kill().unwrap();}child.wait().unwrap();reader.join().unwrap();host.disconnect(id);drop(server);std::fs::remove_dir_all(root).unwrap();
    outcome.unwrap();
}
