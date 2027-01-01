use aetherflow_headless::{capabilities::{control::{Endpoint,Request},preview_artifact},session::Session};
use std::sync::atomic::AtomicBool;
#[test]
fn exact_large_png_chunks_digest_limit_and_cancel(){
 let mut seed=0x12345678u32;
 let img=image::RgbaImage::from_fn(1024,1024,|_,_|{
  seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;image::Rgba(seed.to_le_bytes())
 });
 let mut out=std::io::Cursor::new(Vec::new());image::DynamicImage::ImageRgba8(img).write_to(&mut out,image::ImageFormat::Png).unwrap();
 let bytes=out.into_inner();assert!(bytes.len()>2*1024*1024&&bytes.len()<preview_artifact::MAX_ARTIFACT_BYTES);
 let cancel=AtomicBool::new(false);let a=preview_artifact::encode(&bytes,&cancel).unwrap();
 assert!(serde_json::to_vec(&a).unwrap().len()<32*1024*1024);
 assert_eq!(preview_artifact::decode(a.clone(),&cancel).unwrap(),bytes);
 let mut bad=a.clone();bad["chunks"][0]["sha256"]=serde_json::json!("bad");assert!(preview_artifact::decode(bad,&cancel).is_err());
 let mut bad=a.clone();bad["chunks"].as_array_mut().unwrap().swap(0,1);assert!(preview_artifact::decode(bad,&cancel).is_err());
 let mut bad=a.clone();bad["sha256"]=serde_json::json!("bad");assert!(preview_artifact::decode(bad,&cancel).is_err());
 assert_eq!(preview_artifact::encode(&vec![0;preview_artifact::MAX_ARTIFACT_BYTES+1],&cancel).unwrap_err().code,"LIMIT_EXCEEDED");
 cancel.store(true,std::sync::atomic::Ordering::Release);assert_eq!(preview_artifact::decode(a,&cancel).unwrap_err().code,"CANCELLED");
}
#[test]
#[ignore="exclusive actual native Metal Full preview, exact authorized copied saved project, real TCP loopback; AF_ARTIFACT_PROJECT required"]
fn actual_full_large_preview_retains_inline_guard_and_exact_authenticated_artifact(){
 use aetherflow_headless as af;
 use af::capabilities::{dispatch::Grant,live::Host,ipc::{Remote,Server}};
 use std::time::{Duration,Instant};
 let project=std::path::PathBuf::from(std::env::var_os("AF_ARTIFACT_PROJECT").unwrap());
 let original=std::fs::read(&project).unwrap();let d=af::storage::open(&project).unwrap();
 af::plugin_api::configure_external_effects_from_user_preferences().unwrap();
 let mut session=Session::new(d.clone()).unwrap();let comp=d.composition().id.clone();let sid=session.session_id();let rev=session.revision();
 let g=Grant::read_only(&session,&[comp.clone()]).unwrap();let mut h=Host::default();let client=h.connect(&session,g).unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-native-artifact-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).unwrap();}
 let endpoint=root.join("connection.json");let server=Server::start(client,&endpoint,sid).unwrap();let mut remote=Remote::load(&endpoint).unwrap();
 let (tx,rx)=std::sync::mpsc::channel();let worker=std::thread::spawn(move||{
  let cancel=AtomicBool::new(false);
  let inline=Request::Render{session:sid,revision:rev,preview:0,composition:comp.clone(),frame:0,divisor:1};
  assert_eq!(remote.execute(&inline,&cancel).unwrap_err().code,"LIMIT_EXCEEDED","actual Full inline 2 MiB guard must remain");
  let good=Request::RenderArtifact{session:sid,revision:rev,preview:0,composition:comp.clone(),frame:0,divisor:1};
  let mut output=remote.execute(&good,&cancel).unwrap();assert!(output.images.is_empty());
  let a=output.value.as_object_mut().unwrap().remove("artifact").unwrap();let bytes=preview_artifact::decode(a,&cancel).unwrap();assert!(bytes.len()>2*1024*1024);
  assert_eq!(output.value["width"],1920);assert_eq!(output.value["height"],1080);assert_eq!(output.value["divisor"],1);
  let bad=Request::RenderArtifact{session:sid,revision:rev+1,preview:0,composition:comp.clone(),frame:0,divisor:1};assert!(remote.execute(&bad,&cancel).is_err());
  let denied=Request::RenderArtifact{session:sid,revision:rev,preview:0,composition:"not-authorized".into(),frame:0,divisor:1};assert!(remote.execute(&denied,&cancel).is_err());
  tx.send(bytes).unwrap();
 });
 let start=Instant::now();let bytes=loop{h.poll_mut(&mut session);match rx.try_recv(){Ok(v)=>break v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(150));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};
 worker.join().unwrap();drop(server);
 let cancel=AtomicBool::new(false);let gpu=af::render::at_time_gpu_preview_cancelable(&d,af::document::Time::new(0,1).unwrap(),1,&||false).unwrap();
 let reference=af::export::gpu_image_bytes_profile_tone(&gpu,af::export::ImageFormat::Png8,af::color_finishing::OutputProfile::Legacy,d.composition().render_engine.tone_mapping,None,&cancel).unwrap();
 assert_eq!(reference,bytes);assert_eq!(std::fs::read(&project).unwrap(),original);
 eprintln!("Actual native exact Full PNG {} bytes authenticated artifact, inline 2MiB guard unchanged",bytes.len());std::fs::remove_dir_all(root).unwrap();
}
