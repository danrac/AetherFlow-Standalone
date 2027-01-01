use aetherflow_headless::{capabilities::dispatch::Grant,creative,editor,lighting,mcp::Server,primitives,session::Session,storage,workflows as wf};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},time::{Duration,Instant}};

struct Scratch(PathBuf);
impl Scratch {
    fn new()->Self {
        let p=std::env::temp_dir().canonicalize().unwrap().join(format!("mcp-native-material-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch { fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);} }
fn rpc(s:&mut Server,method:&str,params:Value)->Value {
    let v=s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap();
    assert!(v.get("error").is_none(),"{v}");
    v["result"].clone()
}
fn tool(s:&mut Server,name:&str,args:Value)->Value {
    let v=rpc(s,"tools/call",json!({"name":name,"arguments":args}));
    assert_eq!(v["isError"],false,"{v}");
    v["structuredContent"].clone()
}
fn transaction(s:&mut Server,sid:u64,rev:u64,action:&str,preview:Option<u64>)->Value {
    let mut args=json!({"sessionId":sid,"expectedRevision":rev,"action":action});
    if let Some(p)=preview{args["previewId"]=json!(p);args["label"]=json!("Native graph Material port qualification");}
    tool(s,"aetherflow.transaction",args)
}
fn ready(d:aetherflow_headless::document::Document,root:&Path)->(Server,String,u64) {
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut g=Grant::read_only(&session,&[comp.clone()]).unwrap();
    g.allow_asset_sources(&session,&session.document().assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>()).unwrap();
    g.allow_creative(&session,&[comp.clone()],creative::Resources::new(root,Default::default()).unwrap(),false).unwrap();
    g.allow_task_commit(&session).unwrap();
    g.allow_save_new(&session,root.join("project.afp")).unwrap();
    let mut server=Server::with_grant(session,g,"nativeGraphMaterialTest").unwrap();
    rpc(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native graph Material test","version":"1"},"capabilities":{}}));
    assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let ctx=tool(&mut server,"aetherflow.session",json!({}));
    (server,comp,ctx["sessionId"].as_u64().unwrap())
}
fn op(layer:&str,holdout:bool,channels:Value)->Value{
    json!({"kind":"graphMaterial","settings":{"materialId":"native-graph-port","name":"Native graph port certificate","layers":[layer],"resolution":[64,64],"color":[1.,1.,1.],"roughness":0.5,"metallic":0.1,"ior":1.5,"projection":"uv","channels":channels,"holdout":holdout}})
}
fn prepare(s:&mut Server,comp:&str,sid:u64,operation:Value)->u64{
    tool(s,"creative.edit",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":operation}}))["previewId"].as_u64().unwrap()
}
fn fixture()->(aetherflow_headless::document::Document,String) {
    let (mut d,id)=primitives::add(&editor::blank(),"cube").unwrap();
    let c=d.composition_mut();c.width=320;c.height=240;
    let t=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    t.position=[160.,120.,0.];t.scale=[0.5;3];t.rotation=[15.,35.,0.];
    (d,id)
}
#[test]
fn scoped_mcp_holdout_prepares_complete_native_material_without_gpu(){
    let scratch=Scratch::new();
    let (d,id)=fixture();let (mut s,comp,sid)=ready(d,&scratch.0);
    let p=prepare(&mut s,&comp,sid,op(&id,true,json!([])));
    assert!(p>0);
    let ctx=tool(&mut s,"aetherflow.session",json!({}));
    assert_eq!(ctx["revision"],0);
    transaction(&mut s,sid,0,"discard",Some(p));
    assert_eq!(tool(&mut s,"aetherflow.session",json!({}))["revision"],0);
}
#[test]
#[ignore="Exclusive native GPU lease: actual MCP mapped graph, render/commit/Undo/Redo/save/reopen"]
fn scoped_mcp_six_roles_native_material_sss_ports_undo_reopen(){
    let scratch=Scratch::new();
    let (mut d,id)=fixture();
    let path=scratch.0.join("source.png");
    image::RgbaImage::from_fn(32,32,|x,y|image::Rgba([(x*7)as u8,(y*7)as u8,90,255])).save(&path).unwrap();
    let media=scratch.0.join("Media");std::fs::create_dir(&media).unwrap();
    d.assets.push(aetherflow_headless::media::import(&path,&media,"source-color".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    d.validate().unwrap();
    let original=d.clone();
    let (mut s,comp,sid)=ready(d,&scratch.0);
    let leaf=json!({"kind":"asset","assetId":"source-color"});
    let map=json!({"kind":"deriveMap","input":leaf,"settings":{"normalStrength":0.4,"roughness":0.5,"variation":0.2,"height":0.3,"metallic":0.1,"occlusion":0.7,"invert":false}});
    // Deliberately scrambled authoring order; role names, not order or fixed
    // indexes, identify actual native sockets.
    let channels=json!([{"role":"height","source":map},{"role":"metallic","source":map},{"role":"albedo","source":leaf},{"role":"normal","source":map},{"role":"occlusion","source":map},{"role":"roughness","source":map}]);
    let preview=prepare(&mut s,&comp,sid,op(&id,false,channels));
    let job=tool(&mut s,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"compositionId":comp,"frames":[0],"divisor":1}))["jobId"].as_u64().unwrap();
    let start=Instant::now();
    loop {
        let status=tool(&mut s,"aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));
        if status["status"]=="complete"{break}
        assert_eq!(status["status"],"running");
        assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(tool(&mut s,"design.diagnostics",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"arguments":{"compositionId":comp,"frames":[0]}}))["validDocument"],true);
    assert_eq!(transaction(&mut s,sid,0,"commit",Some(preview))["revision"],1);
    transaction(&mut s,sid,1,"save",None);
    let save=scratch.0.join("project.afp");
    let actual=storage::open(&save).unwrap();
    let book=wf::read(&actual).unwrap();
    let w=book.workflows.last().unwrap();
    let n=w.nodes.iter().find(|n|n.kind=="material").unwrap();
    let ports=wf::inputs(n);
    assert_eq!(ports.len(),n.inputs.len());
    for (r,l) in ports.iter().zip(&n.inputs) {
        match *r {
            lighting::SSS_STRENGTH_ROLE|lighting::SSS_TINT_ROLE => assert!(l.is_none()),
            "Image" => assert_eq!(l.as_ref().unwrap().port,"Image"),
            "Normal"|"Roughness"|"Metallic"|"Occlusion"|"Height"=>{
                let link=l.as_ref().unwrap();assert_eq!(link.port,*r);
                assert_eq!(w.nodes.iter().find(|x|x.id==link.node).unwrap().kind,"texture_maps");
            }
            _=>panic!("Unexpected native socket: {r}")
        }
    }
    assert_eq!(actual.composition().layers.iter().find(|l|l.id==id).unwrap().material.as_deref(),Some("native-graph-port"));
    assert_eq!(actual.assets,original.assets);
    transaction(&mut s,sid,1,"undo",None);transaction(&mut s,sid,2,"save",None);
    assert_eq!(storage::open(&save).unwrap(),original);
    transaction(&mut s,sid,2,"redo",None);transaction(&mut s,sid,3,"save",None);
    assert_eq!(storage::open(&save).unwrap(),actual);
}
