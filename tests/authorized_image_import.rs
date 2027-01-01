use aetherflow_headless::{capabilities::{dispatch::Grant,control::Request,ipc,live::Host},creative,editor,mcp,session::Session,storage};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},sync::atomic::AtomicBool,time::{Duration,Instant}};
struct Scratch(PathBuf);
impl Scratch{
    fn new()->Self{let p=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-authorized-import-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&p).unwrap();Self(p)}
    fn dir(&self,n:&str)->PathBuf{let p=self.0.join(n);std::fs::create_dir(&p).unwrap();p}
    fn png(&self,n:&str,color:[u8;4])->PathBuf{let p=self.0.join(n);image::RgbaImage::from_pixel(8,8,image::Rgba(color)).save(&p).unwrap();p}
}
impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn grant(s:&Session,root:&Path)->Grant{
    let c=s.document().composition().id.clone();
    let mut g=Grant::read_only(s,&[c.clone()]).unwrap();
    g.allow_creative(s,&[c],creative::Resources::new(root,Default::default()).unwrap(),false).unwrap();
    g.allow_task_commit(s).unwrap();g
}
fn rpc(m:&mut mcp::Server,id:u64,method:&str,params:Value)->Value{
    m.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap()).unwrap()
}
fn call(m:&mut mcp::Server,id:u64,name:&str,arguments:Value)->Value{rpc(m,id,"tools/call",json!({"name":name,"arguments":arguments}))}
#[test]
fn actual_live_mcp_exact_import_one_undo_and_scope_refresh(){
    let scratch=Scratch::new();let mut session=Session::new(editor::blank()).unwrap();let before=session.snapshot().document;let sid=session.session_id();
    let resources=scratch.dir("Resources");let dest=scratch.dir("Media");let snapshots=scratch.0.join("Snapshots");
    let a=scratch.png("slate.png",[128,64,32,255]);let b=scratch.png("limestone.png",[80,180,64,255]);
    let expected_a=std::fs::read(&a).unwrap();let expected_b=std::fs::read(&b).unwrap();
    let mut g=grant(&session,&resources);
    g.allow_host_image_imports(&session,&[a.clone(),b.clone()],&snapshots,&dest).unwrap();
    let catalog=g.context(&session).unwrap()["authorizedImports"].clone();
    assert_eq!(catalog.as_array().unwrap().len(),2);
    assert!(!catalog.to_string().contains(&scratch.0.to_string_lossy().to_string()));
    let ids=catalog.as_array().unwrap().iter().map(|v|v["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    // Snapshot authority binds exact bytes at enrollment, not a later changed source.
    image::RgbaImage::from_pixel(8,8,image::Rgba([1,2,3,255])).save(&a).unwrap();
    let mut host=Host::default();let client=host.connect(&session,g).unwrap();
    let endpoint=scratch.0.join("connection.json");let server=ipc::Server::start(client,&endpoint,sid);
    if cfg!(windows){assert!(server.is_err());return;}let _server=server.unwrap();
    let (tx,rx)=std::sync::mpsc::channel();
    let dest_assert=dest.clone();let ids_assert=ids.clone();
    let worker=std::thread::spawn(move||{
        let mut m=mcp::Server::from_endpoint(Box::new(ipc::Remote::load(&endpoint).unwrap()),"liveEditor").unwrap();
        assert!(rpc(&mut m,1,"initialize",json!({"protocolVersion":mcp::PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"authorized-import-test","version":"1"}}))["error"].is_null());
        assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let listing=rpc(&mut m,2,"tools/list",json!({}));
        assert!(listing["result"]["tools"].as_array().unwrap().iter().any(|v|v["name"]=="aetherflow.importAuthorizedImages"));
        let ctx=call(&mut m,3,"aetherflow.session",json!({}));
        assert_eq!(ctx["result"]["structuredContent"]["liveEditor"],true);
        let wrong=call(&mut m,4,"aetherflow.importAuthorizedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":[ids_assert[0],"../out-of-scope.png"]}));
        assert_eq!(wrong["result"]["isError"],true);
        assert_eq!(std::fs::read_dir(&dest_assert).unwrap().count(),2,"unauthorized request creates no new native copies beyond owner-enrolled preparations");
        let path_request=call(&mut m,5,"aetherflow.importAuthorizedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":[ids_assert[0]],"path":"/etc/passwd"}));
        assert_eq!(path_request["result"]["isError"],true);
        let stale=call(&mut m,11,"aetherflow.importAuthorizedImages",json!({"sessionId":sid,"expectedRevision":99,"ids":ids_assert}));
        assert_eq!(stale["result"]["isError"],true);
        let out=call(&mut m,6,"aetherflow.importAuthorizedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":ids_assert}));
        assert_eq!(out["result"]["isError"],false,"{out}");
        let imported=out["result"]["structuredContent"]["imported"].as_array().unwrap().clone();
        let ctx=call(&mut m,7,"aetherflow.session",json!({}));
        for item in &imported{
            assert!(ctx["result"]["structuredContent"]["assets"].as_array().unwrap().iter().any(|a|a["id"]==item["assetId"]));
        }
        let repeated=call(&mut m,8,"aetherflow.importAuthorizedImages",json!({"sessionId":sid,"expectedRevision":1,"ids":ids_assert}));
        assert_eq!(repeated["result"]["isError"],true);
        let undo=call(&mut m,9,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":1,"action":"undo"}));
        assert_eq!(undo["result"]["isError"],false);
        let redo=call(&mut m,10,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":2,"action":"redo"}));
        assert_eq!(redo["result"]["isError"],false);
        tx.send(imported).unwrap();
    });
    let start=Instant::now();
    let imported=loop{
        host.poll_mut(&mut session);
        match rx.try_recv(){Ok(v)=>break v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(15));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}
    };worker.join().unwrap();
    assert_eq!(session.revision(),3);
    assert_eq!(session.history().actions.len(),1);
    assert_eq!(session.document().assets.len(),before.assets.len()+2);
    for (item,bytes) in imported.iter().zip([expected_a,expected_b]){
        let asset=session.document().assets.iter().find(|a|a.id==item["assetId"].as_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(asset.path.as_ref().unwrap()).unwrap(),bytes);
        assert_eq!(item["sha256"],aetherflow_headless::creative_knowledge::content_sha256(&bytes));
    }
    let saved=scratch.0.join("native-import.afp");
    storage::SaveTarget::new(saved.clone()).unwrap().save(session.document(),storage::Fault::None).unwrap();
    assert_eq!(storage::open(&saved).unwrap(),*session.document());
}

#[test]
fn enrollment_rejects_symlink_noncanonical_and_unsupported_without_authority(){
    let scratch=Scratch::new();let session=Session::new(editor::blank()).unwrap();let destination=scratch.dir("Media");let resources=scratch.dir("Resources");let a=scratch.png("ok.png",[1,2,3,255]);
    let text=scratch.0.join("bad.png");std::fs::write(&text,b"not an image").unwrap();
    let folder=scratch.dir("folder");
    let source=folder.join("../ok.png");
    let mut g=grant(&session,&resources);
    assert!(g.allow_host_image_imports(&session,&[source],&scratch.0.join("a"),&destination).is_err());
    assert!(g.allow_host_image_imports(&session,&[text],&scratch.0.join("b"),&destination).is_err());
    #[cfg(unix)]{
        let link=scratch.0.join("link.png");std::os::unix::fs::symlink(&a,&link).unwrap();
        assert!(g.allow_host_image_imports(&session,&[link],&scratch.0.join("c"),&destination).is_err());
    }
    let large=scratch.0.join("too-wide.png");image::RgbaImage::from_pixel(4097,1,image::Rgba([1,2,3,255])).save(&large).unwrap();
    assert!(g.allow_host_image_imports(&session,&[a.clone(),large],&scratch.0.join("rollback"),&destination).is_err(),"failed batch must roll back first prepared native file");
    assert_eq!(std::fs::read_dir(&destination).unwrap().count(),0);
    let mut no_grant=Grant::read_only(&session,&[session.document().composition().id.clone()]).unwrap();
    assert!(no_grant.allow_host_image_imports(&session,&[a],&scratch.0.join("d"),&destination).is_err());
    let mut h=aetherflow_headless::capabilities::control::Headless::new(session,no_grant).unwrap();
    let sid=h.call(&Request::Context,&AtomicBool::new(false)).unwrap().value["sessionId"].as_u64().unwrap();
    assert!(h.call(&Request::ImportAuthorized{session:sid,revision:0,ids:vec!["unapproved".into()]},&AtomicBool::new(false)).is_err());
}
