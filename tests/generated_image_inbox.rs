use aetherflow_headless::{capabilities::{dispatch::{Grant,publish_generated_image},ipc,live::{Host,Response}},creative,editor,mcp,session::{Session,Command},storage};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},time::{Duration,Instant},process::Command as Process};
struct Scratch(PathBuf);impl Scratch{
    fn new()->Self{let p=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-generated-inbox-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&p).unwrap();Self(p)}
    fn dir(&self,name:&str)->PathBuf{let p=self.0.join(name);std::fs::create_dir(&p).unwrap();p}
}
impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn grant(s:&Session,res:&Path,root:&Path,dest:&Path)->Grant{
    let c=s.document().composition().id.clone();let mut g=Grant::read_only(s,&[c.clone()]).unwrap();
    g.allow_creative(s,&[c],creative::Resources::new(res,Default::default()).unwrap(),false).unwrap();
    g.allow_task_commit(s).unwrap();g.allow_generated_image_inbox(s,root,dest).unwrap();g
}
fn rpc(server:&mut mcp::Server,id:u64,method:&str,params:Value)->Value{server.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap()).unwrap()}
fn call(server:&mut mcp::Server,id:u64,name:&str,arguments:Value)->Value{rpc(server,id,"tools/call",json!({"name":name,"arguments":arguments}))}
fn image_in(inbox:&Path,color:[u8;4])->(String,PathBuf,Vec<u8>){
    let id=uuid::Uuid::new_v4().to_string();let path=inbox.join(format!("{id}.png"));
    image::RgbaImage::from_pixel(24,24,image::Rgba(color)).save(&path).unwrap();
    (id,path.clone(),std::fs::read(path).unwrap())
}
fn wait<T>(host:&mut Host,session:&mut Session,rx:std::sync::mpsc::Receiver<T>)->T{
    let start=Instant::now();
    loop{host.poll_mut(session);match rx.try_recv(){Ok(v)=>return v,Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}}
}
#[test]
#[cfg(unix)]
fn actual_generator_cli_live_mcp_import_immutable_batch_and_scope(){
    let scratch=Scratch::new();let res=scratch.dir("Resources");let root=scratch.dir("Connection");let dest=scratch.dir("Media");
    let mut s=Session::new(editor::blank()).unwrap();let before=s.snapshot().document;let sid=s.session_id();
    let g=grant(&s,&res,&root,&dest);let inbox=root.join("GeneratedAssets");assert!(inbox.is_dir());
    let mut host=Host::default();let client=host.connect(&s,g).unwrap();let endpoint=root.join("connection.json");
    let server=ipc::Server::start(client,&endpoint,sid).unwrap();
    let (tx,rx)=std::sync::mpsc::channel();let inbox_worker=inbox.clone();let dest_worker=dest.clone();
    let cli=std::env::var("AF_GENERATED_PUBLISHER").expect("actual candidate afs-mcp publisher binary required");
    let worker=std::thread::spawn(move||{
        let mut m=mcp::Server::from_endpoint(Box::new(ipc::Remote::load(&endpoint).unwrap()),"liveEditor").unwrap();
        assert!(rpc(&mut m,1,"initialize",json!({"protocolVersion":mcp::PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"native-generator","version":"1"}}))["error"].is_null());
        assert!(m.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let ctx=call(&mut m,2,"aetherflow.session",json!({}));
        assert_eq!(ctx["result"]["structuredContent"]["generatedAssetInbox"]["directory"],inbox_worker.to_str().unwrap());
        let listed=rpc(&mut m,3,"tools/list",json!({}));
        assert!(listed["result"]["tools"].as_array().unwrap().iter().any(|x|x["name"]=="aetherflow.importGeneratedImages"));
        // Native/local generator writes new outputs AFTER same endpoint authorization.
        let (a,_a_path,a_bytes)=image_in(&inbox_worker,[10,20,30,255]);
        let (b,b_path,b_bytes)=image_in(&inbox_worker,[90,100,110,255]);
        let publish=|id:&str,name:&str|->Value{
            let output=Process::new(&cli).arg("--publish-generated-image").arg(&endpoint).arg(id).arg(name).arg("png").output().unwrap();
            assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
            serde_json::from_slice(&output.stdout).unwrap()
        };
        let pa=publish(&a,"native-flux-albedo.png");let pb=publish(&b,"native-flux-height.png");
        assert_eq!(pa["id"],a);assert_eq!(pb["id"],b);assert_eq!(pa["sha256"],aetherflow_headless::creative_knowledge::content_sha256(&a_bytes));
        let mut expected=vec![a_bytes,b_bytes.clone()];let mut all_ids=vec![a.clone(),b.clone()];
        if let Some(real)=std::env::var_os("AF_GENERATED_REAL_IMAGE"){
            let id=uuid::Uuid::new_v4().to_string();let target=inbox_worker.join(format!("{id}.png"));
            std::fs::copy(real,&target).unwrap();let bytes=std::fs::read(&target).unwrap();
            let published=publish(&id,"real-local-flux-texture.png");
            assert_eq!(published["sha256"],aetherflow_headless::creative_knowledge::content_sha256(&bytes));
            eprintln!("Actual prior local FLUX output published and imported: {} bytes",bytes.len());
            expected.push(bytes);all_ids.push(id);
        }

        let bad=call(&mut m,4,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":["../private.png"]}));
        assert_eq!(bad["result"]["isError"],true);
        let unknown=call(&mut m,5,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":[uuid::Uuid::new_v4().to_string()]}));
        assert_eq!(unknown["result"]["isError"],true);
        let path_arg=call(&mut m,6,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":[a],"path":"/etc/passwd"}));
        assert_eq!(path_arg["result"]["isError"],true);
        let manifest_path=inbox_worker.join(format!("{b}.json"));
        let original_manifest=std::fs::read(&manifest_path).unwrap();
        image::RgbaImage::from_pixel(24,24,image::Rgba([0,0,0,255])).save(&b_path).unwrap();
        // Even coordinated tampering with manifest + image cannot replace the
        // hash registered inside native owner's immutable grant.
        let modified=std::fs::read(&b_path).unwrap();
        let mut fake:Value=serde_json::from_slice(&original_manifest).unwrap();
        fake["sha256"]=json!(aetherflow_headless::creative_knowledge::content_sha256(&modified));fake["bytes"]=json!(modified.len());
        std::fs::write(&manifest_path,serde_json::to_vec(&fake).unwrap()).unwrap();
        let bad_batch=call(&mut m,7,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":[a,b]}));
        assert_eq!(bad_batch["result"]["isError"],true);
        assert_eq!(std::fs::read_dir(&dest_worker).unwrap().count(),0);
        std::fs::write(&b_path,&b_bytes).unwrap();
        std::fs::write(&manifest_path,&original_manifest).unwrap();
        let good=call(&mut m,8,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":0,"ids":all_ids}));
        assert_eq!(good["result"]["isError"],false,"{good}");
        let assets=good["result"]["structuredContent"]["imported"].as_array().unwrap().clone();
        assert_eq!(assets.len(),all_ids.len());for (asset,id) in assets.iter().zip(&all_ids){assert_eq!(asset["id"],*id);}
        let context=call(&mut m,9,"aetherflow.session",json!({}));
        assert_eq!(context["result"]["structuredContent"]["generatedAssetInbox"]["remainingImages"],16-all_ids.len());
        for asset in &assets{
            assert!(context["result"]["structuredContent"]["assets"].as_array().unwrap().iter().any(|x|x["id"]==asset["assetId"]));
        }
        let repeated=call(&mut m,10,"aetherflow.importGeneratedImages",json!({"sessionId":sid,"expectedRevision":1,"ids":[a]}));
        assert_eq!(repeated["result"]["isError"],true);
        let undo=call(&mut m,11,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":1,"action":"undo"}));
        assert_eq!(undo["result"]["isError"],false);
        let redo=call(&mut m,12,"aetherflow.transaction",json!({"sessionId":sid,"expectedRevision":2,"action":"redo"}));
        assert_eq!(redo["result"]["isError"],false);
        tx.send((assets,expected)).unwrap();
    });
    let (assets,expected)=wait(&mut host,&mut s,rx);worker.join().unwrap();
    assert_eq!(s.revision(),3);assert_eq!(s.history().actions.len(),1);assert_eq!(s.document().assets.len(),before.assets.len()+expected.len());
    for (record,bytes) in assets.iter().zip(expected){
        let asset=s.document().assets.iter().find(|a|a.id==record["assetId"].as_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(asset.path.as_ref().unwrap()).unwrap(),bytes);
        assert_eq!(record["sha256"],aetherflow_headless::creative_knowledge::content_sha256(&bytes));
    }
    let saved=scratch.0.join("generated-project.afp");storage::SaveTarget::new(saved.clone()).unwrap().save(s.document(),storage::Fault::None).unwrap();assert_eq!(storage::open(&saved).unwrap(),*s.document());
    let id=server.client_id();host.disconnect(id);drop(server);
    assert!(publish_generated_image(&inbox,&uuid::Uuid::new_v4().to_string(),"never.png","png").is_err(),"revocation removes inbox authority");
}
#[test]
#[cfg(unix)]
fn stale_owner_edit_and_revoke_cancel_async_generated_import_without_commit(){
    let scratch=Scratch::new();let res=scratch.dir("Resources");let root=scratch.dir("Connection");let dest=scratch.dir("Media");
    let mut s=Session::new(editor::blank()).unwrap();let before=s.snapshot().document;let sid=s.session_id();
    let g=grant(&s,&res,&root,&dest);let inbox=root.join("GeneratedAssets");
    let mut host=Host::default();let client=host.connect(&s,g).unwrap();
    let (id,_path,_bytes)=image_in(&inbox,[22,33,44,255]);let published=publish_generated_image(&inbox,&id,"late.png","png").unwrap();
    let reg=client.register_generated(sid,0,id.clone(),published["sha256"].as_str().unwrap().into()).unwrap();assert!(wait(&mut host,&mut s,reg).is_ok());
    let stale=client.import_generated(sid,0,vec![id]).unwrap();
    host.poll_mut(&mut s);assert_eq!(s.revision(),0,"first owner pump only schedules worker");
    let mut edited=before.clone();edited.composition_mut().name="Artist edit during import".into();s.apply_named(0,&[Command::ReplaceDocument{document:edited.clone()}],"Artist edit").unwrap();
    let result=wait(&mut host,&mut s,stale);assert_eq!(result.err().unwrap().code,"REVISION_CONFLICT");
    assert_eq!(s.document(),&edited);
    let (id,_path,_bytes)=image_in(&inbox,[1,2,3,255]);let published=publish_generated_image(&inbox,&id,"revoked.png","png").unwrap();
    let reg=client.register_generated(sid,1,id.clone(),published["sha256"].as_str().unwrap().into()).unwrap();assert!(wait(&mut host,&mut s,reg).is_ok());
    let _cancelled=client.import_generated(sid,1,vec![id]).unwrap();host.poll_mut(&mut s);
    host.disconnect(client.id());assert!(publish_generated_image(&inbox,&uuid::Uuid::new_v4().to_string(),"revoked.png","png").is_err());
    std::thread::sleep(Duration::from_millis(150));
    let start=Instant::now();
    while std::fs::read_dir(&dest).unwrap().count()!=0{assert!(start.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(20));}
    assert_eq!(s.document(),&edited);assert_eq!(s.revision(),1);
}
#[test]
#[cfg(unix)]
fn publication_denies_symlinks_traversal_and_immutable_manifest_overwrite(){
    let scratch=Scratch::new();let res=scratch.dir("Resources");let root=scratch.dir("Connection");let dest=scratch.dir("Media");
    let s=Session::new(editor::blank()).unwrap();let g=grant(&s,&res,&root,&dest);let inbox=root.join("GeneratedAssets");
    let (id,file,bytes)=image_in(&inbox,[9,8,7,255]);
    assert!(publish_generated_image(&inbox,&id,"../bad.png","png").is_err());
    assert!(publish_generated_image(&inbox,"../outside","photo.png","png").is_err());
    let outside=scratch.0.join("outside.png");std::fs::write(&outside,bytes).unwrap();
    let symlink=uuid::Uuid::new_v4().to_string();std::os::unix::fs::symlink(&outside,inbox.join(format!("{symlink}.png"))).unwrap();
    assert!(publish_generated_image(&inbox,&symlink,"link.png","png").is_err());
    let hardlink=uuid::Uuid::new_v4().to_string();std::fs::hard_link(&outside,inbox.join(format!("{hardlink}.png"))).unwrap();
    assert!(publish_generated_image(&inbox,&hardlink,"hardlink.png","png").is_err());
    publish_generated_image(&inbox,&id,"valid.png","png").unwrap();
    image::RgbaImage::from_pixel(24,24,image::Rgba([1,1,1,255])).save(&file).unwrap();
    assert!(publish_generated_image(&inbox,&id,"updated.png","png").is_err());
    let stale=scratch.0.join("GeneratedAssets");std::os::unix::fs::symlink(&inbox,stale).unwrap();
    assert!(publish_generated_image(&scratch.0.join("GeneratedAssets"),&id,"other.png","png").is_err());
    drop(g);
    assert!(!inbox.join(".aetherflow-generated-inbox-v1").exists());assert!(outside.exists());
    assert_eq!(std::fs::read_dir(dest).unwrap().count(),0);
}

#[test]
#[cfg(unix)]
fn native_grant_publication_count_quota_and_ungranted_connection(){
    let scratch=Scratch::new();let res=scratch.dir("Resources");let root=scratch.dir("Connection");let dest=scratch.dir("Media");
    let mut s=Session::new(editor::blank()).unwrap();let sid=s.session_id();let c=s.document().composition().id.clone();
    let no=Grant::read_only(&s,&[c]).unwrap();let mut host=Host::default();let ungranted=host.connect(&s,no).unwrap();
    let denied=ungranted.import_generated(sid,0,vec![uuid::Uuid::new_v4().to_string()]).unwrap();assert!(wait(&mut host,&mut s,denied).is_err());
    host.disconnect(ungranted.id());
    let g=grant(&s,&res,&root,&dest);let client=host.connect(&s,g).unwrap();let inbox=root.join("GeneratedAssets");
    for index in 0..17{
        let (id,_,_)=image_in(&inbox,[index,44,55,255]);let published=publish_generated_image(&inbox,&id,"quota.png","png").unwrap();
        let reply=client.register_generated(sid,0,id,published["sha256"].as_str().unwrap().into()).unwrap();
        let result=wait(&mut host,&mut s,reply);
        if index<16{assert!(result.is_ok());}else{assert!(result.is_err());}
    }
    let reply=client.context().unwrap();let Response::Inspected(c)=wait(&mut host,&mut s,reply).unwrap() else{panic!("expected context")};
    assert_eq!(c["generatedAssetInbox"]["remainingPublications"],0);assert_eq!(c["generatedAssetInbox"]["published"].as_array().unwrap().len(),16);
    assert_eq!(s.revision(),0);assert_eq!(std::fs::read_dir(dest).unwrap().count(),0);
}

#[test]
#[cfg(unix)]
fn actual_generated_exr_private_inbox_preserves_hdr_bytes_and_revocation(){
    let scratch=Scratch::new();let res=scratch.dir("Resources");let root=scratch.dir("Connection");let dest=scratch.dir("Media");
    let mut s=Session::new(editor::blank()).unwrap();let sid=s.session_id();let g=grant(&s,&res,&root,&dest);let mut host=Host::default();let client=host.connect(&s,g).unwrap();let inbox=root.join("GeneratedAssets");
    let id=uuid::Uuid::new_v4().to_string();let path=inbox.join(format!("{id}.exr"));
    image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_fn(32,16,|x,_|image::Rgb(if x<16{[4.,0.5,0.25]}else{[0.1,2.,0.25]}))).save_with_format(&path,image::ImageFormat::OpenExr).unwrap();
    let bytes=std::fs::read(&path).unwrap();
    let bad=uuid::Uuid::new_v4().to_string();std::fs::write(inbox.join(format!("{bad}.exr")),b"not EXR").unwrap();assert!(publish_generated_image(&inbox,&bad,"fake.exr","exr").is_err());
    let publication=publish_generated_image(&inbox,&id,"native-hdri.exr","exr").unwrap();
    assert_eq!(publication["sha256"],aetherflow_headless::creative_knowledge::content_sha256(&bytes));
    let r=client.register_generated(sid,0,id.clone(),publication["sha256"].as_str().unwrap().into()).unwrap();assert!(wait(&mut host,&mut s,r).is_ok());
    let r=client.import_generated(sid,0,vec![id]).unwrap();assert!(wait(&mut host,&mut s,r).is_ok());
    let item=s.document().assets.iter().find(|a|a.name=="native-hdri.exr"||a.path.as_deref().is_some_and(|p|p.ends_with(".exr"))).unwrap();assert_eq!(item.kind,"image");assert_eq!(std::fs::read(item.path.as_ref().unwrap()).unwrap(),bytes);
    let pixels=aetherflow_headless::media::raster(item,aetherflow_headless::document::Time::new(0,1).unwrap()).unwrap();assert!(pixels.linear.as_ref().unwrap().iter().any(|p|p[0]>3.9));assert!(pixels.linear.as_ref().unwrap().iter().any(|p|p[1]>1.9));
    let asset_id=item.id.clone();let snapshot=s.document().clone();s.undo(s.revision()).unwrap();assert!(!s.document().assets.iter().any(|a|a.id==asset_id));s.redo(s.revision()).unwrap();assert_eq!(s.document(),&snapshot);assert_eq!(aetherflow_headless::document::Document::parse(&s.document().serialize().unwrap()).unwrap(),snapshot);
    host.disconnect(client.id());assert!(publish_generated_image(&inbox,&uuid::Uuid::new_v4().to_string(),"revoked.exr","exr").is_err());
}
