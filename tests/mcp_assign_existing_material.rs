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

fn material_fixture(root:&Path)->(aetherflow_headless::document::Document,String,String,String){
    let(d,original)=fixture();let(mut d,target)=primitives::add(&d,"cube").unwrap();let(mut d,other)=primitives::add(&d,"cube").unwrap();
    let path=root.join("source.png");image::RgbaImage::from_fn(16,16,|x,y|image::Rgba([(x*11)as u8,(y*9)as u8,90,255])).save(&path).unwrap();
    let media=root.join("Media");std::fs::create_dir(&media).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&media,"approved-shader-source".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let comp=d.composition().id.clone();
    for (mat,layer,wid) in [("exact-provider",original.as_str(),"exact-provider-workflow"),("same-name-provider",other.as_str(),"other-provider-workflow")]{
        let settings:creative::graph_material::Settings=serde_json::from_value(json!({"materialId":mat,"name":"Duplicate material name","layers":[layer],"resolution":[64,64],"color":[1.,1.,1.],"roughness":0.5,"metallic":0.1,"ior":1.5,"projection":"uv","channels":[{"role":"albedo","source":{"kind":"asset","assetId":"approved-shader-source"}}]})).unwrap();
        d=creative::graph_material::apply(&d,&comp,&settings,wid).unwrap();
    }
    (d,original,target,other)
}
#[test]
#[ignore="exclusive native GPU preview and diagnostics required before scoped MCP commit"]
fn actual_mcp_existing_graph_provider_exact_id_commit_undo_reopen_without_new_geometry(){
    let scratch=Scratch::new();let(d,original,target,other)=material_fixture(&scratch.0);let initial=d.clone();
    let(mut s,comp,sid)=ready(d,&scratch.0);
    let preview=prepare(&mut s,&comp,sid,json!({"kind":"assignExistingMaterial","materialId":"exact-provider","layers":[target]}));
    let job=tool(&mut s,"aetherflow.render",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"compositionId":comp,"frames":[0],"divisor":1}))["jobId"].as_u64().unwrap();
    let started=Instant::now();loop{
        let result=tool(&mut s,"aetherflow.renderJob",json!({"jobId":job,"action":"poll"}));
        if result["status"]=="complete"{break;}
        assert_eq!(result["status"],"running");assert!(started.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(tool(&mut s,"design.diagnostics",json!({"sessionId":sid,"expectedRevision":0,"previewId":preview,"arguments":{"compositionId":comp,"frames":[0]}}))["validDocument"],true);
    assert_eq!(transaction(&mut s,sid,0,"commit",Some(preview))["revision"],1);
    transaction(&mut s,sid,1,"save",None);let saved=scratch.0.join("project.afp");let actual=storage::open(&saved).unwrap();
    assert_eq!(actual.assets,initial.assets);assert_eq!(wf::read(&actual).unwrap(),wf::read(&initial).unwrap());
    assert_eq!(aetherflow_headless::text3d::materials::list(&actual),aetherflow_headless::text3d::materials::list(&initial));
    for l in &initial.composition().layers{
        let mut expected=l.clone();if l.id==target{expected.material=Some("exact-provider".into());}
        assert_eq!(actual.composition().layers.iter().find(|a|a.id==l.id).unwrap(),&expected);
    }
    assert_eq!(actual.composition().layers.iter().find(|a|a.id==other).unwrap().material.as_deref(),Some("same-name-provider"));
    assert_eq!(actual.composition().layers.iter().find(|a|a.id==original).unwrap().material.as_deref(),Some("exact-provider"));
    transaction(&mut s,sid,1,"undo",None);transaction(&mut s,sid,2,"save",None);assert_eq!(storage::open(&saved).unwrap(),initial);
    transaction(&mut s,sid,2,"redo",None);transaction(&mut s,sid,3,"save",None);assert_eq!(storage::open(&saved).unwrap(),actual);
}
#[test]
fn actual_mcp_rejects_ungranted_shader_image_duplicate_targets_and_unknown_id(){
    let scratch=Scratch::new();let(d,_,target,_)=material_fixture(&scratch.0);let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    // Existing meshes are in the comp's read scope; the graph's image is
    // not a timeline layer and receives no separate asset authorization.
    grant.allow_creative(&session,&[comp.clone()],creative::Resources::new(&scratch.0,Default::default()).unwrap(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();let mut s=Server::with_grant(session,grant,"nativeAssignMaterialTest").unwrap();
    rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native assign material test","version":"1"},"capabilities":{}}));
    assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let sid=tool(&mut s,"aetherflow.session",json!({}))["sessionId"].as_u64().unwrap();
    for (mat,ids) in [("exact-provider",vec![target.clone()]),("exact-provider",vec![target.clone(),target.clone()]),("Duplicate material name",vec![target.clone()])]{
        let r=rpc(&mut s,"tools/call",json!({"name":"creative.edit","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":{"kind":"assignExistingMaterial","materialId":mat,"layers":ids}}}}));
        assert_eq!(r["isError"],true,"{r}");
    }
    assert_eq!(tool(&mut s,"aetherflow.session",json!({}))["revision"],0);
}

#[test]
fn actual_mcp_prepare_discard_and_native_command_exact_material_binding(){
    let scratch=Scratch::new();let(d,_,target,_)=material_fixture(&scratch.0);let initial=d.clone();let comp=d.composition().id.clone();
    let (mut server,_,sid)=ready(d.clone(),&scratch.0);
    let op=json!({"kind":"assignExistingMaterial","materialId":"exact-provider","layers":[target]});
    let p=prepare(&mut server,&comp,sid,op.clone());
    assert_eq!(tool(&mut server,"aetherflow.session",json!({}))["revision"],0);
    transaction(&mut server,sid,0,"discard",Some(p));assert_eq!(tool(&mut server,"aetherflow.session",json!({}))["revision"],0);
    let resources=creative::Resources::new(&scratch.0,Default::default()).unwrap();
    let commands=creative::commands(&d,&comp,serde_json::from_value(op).unwrap(),&resources).unwrap();assert_eq!(commands.len(),1);
    let mut session=Session::new(d).unwrap();session.apply(0,&commands).unwrap();
    let actual=session.document();
    assert_eq!(actual.assets,initial.assets);assert_eq!(wf::read(actual).unwrap(),wf::read(&initial).unwrap());
    assert_eq!(aetherflow_headless::text3d::materials::list(actual),aetherflow_headless::text3d::materials::list(&initial));
    for l in &initial.composition().layers{
        let mut expected=l.clone();if l.id==target{expected.material=Some("exact-provider".into());}
        assert_eq!(actual.composition().layers.iter().find(|a|a.id==l.id).unwrap(),&expected);
    }
}
