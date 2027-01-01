#![cfg(unix)]
use aetherflow_headless::{capabilities::{control::{Endpoint,Request},dispatch::Grant,ipc,live::Host},document::ProjectItem,editor,session::Session};
use std::{io::{Read,Write},net::TcpStream,os::fd::AsRawFd,path::{Path,PathBuf},sync::{atomic::AtomicBool,mpsc},time::{Duration,Instant}};
struct Scratch(PathBuf);
impl Scratch{
    fn new()->Self{let p=std::env::temp_dir().join(format!("afs-ipc-large-{}",std::process::id()));std::fs::create_dir(&p).unwrap();Self(p.canonicalize().unwrap())}
}
impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn authenticated_large_context_fixture()->(Session,Host,ipc::Server,Scratch){
    let scratch=Scratch::new();let mut d=editor::blank();
    editor::feature(&mut d,"project-items.v1");
    for i in 0..128{
        d.assets.push(ProjectItem{id:format!("authorized-{i}"),name:format!("{i}-{}","A".repeat(7000)),kind:"solid".into(),size:[1.,1.],color_linear:[1.;4],path:None,primitive:None,path_geometry:None,shape:None,duration:None});
    }
    // A separately ungranted asset is never disclosed.
    d.assets.push(ProjectItem{id:"denied-source".into(),name:"Unrelated asset".into(),kind:"solid".into(),size:[1.,1.],color_linear:[1.;4],path:None,primitive:None,path_geometry:None,shape:None,duration:None});
    let session=Session::new(d).unwrap();let mut host=Host::default();
    let mut grant=Grant::read_only(&session,&[session.document().composition().id.clone()]).unwrap();
    let ids=(0..128).map(|i|format!("authorized-{i}")).collect::<Vec<_>>();
    grant.allow_asset_sources(&session,&ids).unwrap();let client=host.connect(&session,grant).unwrap();
    let server=ipc::Server::start(client,&scratch.0.join("endpoint.json"),session.session_id()).unwrap();
    (session,host,server,scratch)
}
fn slow_authenticated_read(path:&Path)->std::io::Result<Vec<u8>>{
    // Test-only endpoint created by this fixture; never print bearer token.
    let cfg:serde_json::Value=serde_json::from_slice(&std::fs::read(path)?).unwrap();
    let mut stream=TcpStream::connect(cfg["address"].as_str().unwrap())?;
    let size:libc::c_int=32768;
    let status=unsafe{libc::setsockopt(stream.as_raw_fd(),libc::SOL_SOCKET,libc::SO_RCVBUF,(&size as *const libc::c_int).cast(),std::mem::size_of_val(&size)as libc::socklen_t)};
    assert_eq!(status,0);stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let bytes=serde_json::to_vec(&serde_json::json!({"version":1,"token":cfg["token"],"request":{"action":"context"}})).unwrap();
    stream.write_all(&(bytes.len()as u32).to_be_bytes())?;stream.write_all(&bytes)?;
    // Ensure the native owner finishes while receive window is deliberately
    // not draining, simulating a larger preview reply's backpressure.
    std::thread::sleep(Duration::from_millis(250));
    let mut header=[0;4];stream.read_exact(&mut header)?;let len=u32::from_be_bytes(header)as usize;
    let mut bytes=vec![0;len];stream.read_exact(&mut bytes)?;
    if !(850_000..1_000_000).contains(&len){panic!("unexpected payload {len}: {}",String::from_utf8_lossy(&bytes));}Ok(bytes)
}
fn drive<T>(host:&mut Host,session:&mut Session,f:impl FnOnce()->T+Send+'static)->T where T:Send+'static{
    let(tx,rx)=mpsc::channel();std::thread::spawn(move||{tx.send(f()).unwrap();});
    let deadline=Instant::now()+Duration::from_secs(15);
    loop{host.poll_mut(session);match rx.try_recv(){Ok(r)=>return r,Err(mpsc::TryRecvError::Empty)=>{assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(2));},Err(e)=>panic!("{e}")}}
}
#[test]
fn native_authenticated_large_response_slow_reader_then_same_remote_scope(){
    let(mut session,mut host,server,_scratch)=authenticated_large_context_fixture();
    let p=server.path().to_owned();let start=Instant::now();
    let bytes=drive(&mut host,&mut session,move||slow_authenticated_read(&p)).expect("native authenticated response truncated under moderate backpressure");
    let v:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["result"]["value"]["assets"].as_array().unwrap().len(),128);
    eprintln!("authenticated native slow-reader complete {} bytes {:.3}s",bytes.len(),start.elapsed().as_secs_f64());
    let p=server.path().to_owned();
    let output=drive(&mut host,&mut session,move||{let mut r=ipc::Remote::load(&p).unwrap();r.execute(&Request::Context,&AtomicBool::new(false))}).unwrap();
    assert_eq!(output.value["assets"],v["result"]["value"]["assets"]);
    assert_eq!(output.value["sessionId"],session.session_id());
    assert_eq!(session.revision(),0);
    let path=server.path().to_owned();drop(server);assert!(!path.exists());
}
#[test]
fn accepted_stream_keeps_authentication_and_bounded_partial_request_deadline(){
    let(mut session,mut host,server,_scratch)=authenticated_large_context_fixture();
    let cfg:serde_json::Value=serde_json::from_slice(&std::fs::read(server.path()).unwrap()).unwrap();
    let addr=cfg["address"].as_str().unwrap().to_owned();
    let rejected=drive(&mut host,&mut session,move||{
        let mut stream=TcpStream::connect(addr).unwrap();stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let body=serde_json::to_vec(&serde_json::json!({"version":1,"token":"x".repeat(72),"request":{"action":"context"}})).unwrap();
        stream.write_all(&(body.len()as u32).to_be_bytes()).unwrap();stream.write_all(&body).unwrap();
        let mut header=[0;4];stream.read_exact(&mut header).unwrap_err().kind()
    });assert_eq!(rejected,std::io::ErrorKind::UnexpectedEof);
    let addr=cfg["address"].as_str().unwrap().to_owned();let start=Instant::now();
    let ended=drive(&mut host,&mut session,move||{
        let mut stream=TcpStream::connect(addr).unwrap();stream.set_read_timeout(Some(Duration::from_secs(7))).unwrap();
        stream.write_all(&1024u32.to_be_bytes()).unwrap();let mut header=[0;4];stream.read_exact(&mut header).unwrap_err().kind()
    });assert_eq!(ended,std::io::ErrorKind::UnexpectedEof);
    let elapsed=start.elapsed();assert!(elapsed>=Duration::from_secs(4)&&elapsed<Duration::from_secs(7),"{elapsed:?}");
    eprintln!("unauthenticated loopback rejected; incomplete framed request closes within {:?} of unchanged 5s deadline",elapsed);
    let p=server.path().to_owned();
    let output=drive(&mut host,&mut session,move||{let mut r=ipc::Remote::load(&p).unwrap();r.execute(&Request::Context,&AtomicBool::new(false))}).unwrap();
    assert_eq!(output.value["assets"].as_array().unwrap().len(),128);assert_eq!(session.revision(),0);
}
