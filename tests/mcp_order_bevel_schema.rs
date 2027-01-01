use aetherflow_headless::{capabilities::dispatch::Grant,creative,editor,mcp::Server,session::Session};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf}};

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
    if let Some(p)=preview{args["previewId"]=json!(p);args["label"]=json!("Native order and bevel schema qualification");}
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
fn schema(s:&mut Server,sid:u64,kinds:Value)->Value{
    tool(s,"creative.operations",json!({"sessionId":sid,"expectedRevision":0,"arguments":{"kinds":kinds}}))
}
fn native_operation_schema<'a>(s:&'a Value,kind:&str)->&'a Value{
    s["operationSchema"]["oneOf"].as_array().unwrap().iter().find(|x|x["properties"]["kind"]["const"]==kind).unwrap()
}
fn edit_result(s:&mut Server,comp:&str,sid:u64,operation:Value)->Value{
    rpc(s,"tools/call",json!({"name":"creative.edit","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":operation}}}))
}
fn prepared(s:&mut Server,comp:&str,sid:u64,operation:Value)->u64{
    let v=edit_result(s,comp,sid,operation);assert_eq!(v["isError"],false,"{v}");v["structuredContent"]["previewId"].as_u64().unwrap()
}
fn inspect(s:&mut Server,comp:&str,sid:u64,p:Option<u64>,workflows:bool)->Value{
    let mut args=json!({"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"includeWorkflowContext":workflows}});
    if let Some(p)=p{args["previewId"]=json!(p);}
    tool(s,"composition.inspect",args)
}
#[test]
fn scoped_mcp_order_schema_full_native_permutation_and_no_partial_mutations(){
    let scratch=Scratch::new();let mut d=editor::blank();
    let template=d.composition().layers[0].clone();
    let c=d.composition_mut();
    c.layers=(0..96).map(|i|{let mut l=template.clone();l.id=format!("native-layer-{i:03}");l.name=l.id.clone();l}).collect();
    c.layer_order=c.layers.iter().map(|l|l.id.clone()).collect();
    let order=c.layer_order.clone();
    let mut reversed=order.clone();reversed.reverse();
    d.validate().unwrap();
    let (mut s,comp,sid)=ready(d,&scratch.0);
    let schema=schema(&mut s,sid,json!(["order","distribute"]));
    let rows=native_operation_schema(&schema,"order");
    assert_eq!(rows["properties"]["layers"]["maxItems"],aetherflow_headless::document::MAX_LAYERS);
    assert_eq!(rows["properties"]["layers"]["uniqueItems"],true);
    assert_eq!(native_operation_schema(&schema,"distribute")["properties"]["layers"]["maxItems"],64);
    let mut bad=reversed.clone();bad[0]=bad[1].clone();
    assert_eq!(edit_result(&mut s,&comp,sid,json!({"kind":"order","layers":bad}))["isError"],true);
    assert_eq!(edit_result(&mut s,&comp,sid,json!({"kind":"order","layers":&reversed[..95]}))["isError"],true);
    let p=prepared(&mut s,&comp,sid,json!({"kind":"order","layers":reversed}));
    assert_eq!(inspect(&mut s,&comp,sid,Some(p),false)["layerOrder"],json!(reversed));
    // The scratch edit never overwrites the active live project until commit.
    assert_eq!(tool(&mut s,"aetherflow.session",json!({}))["revision"],0);
    transaction(&mut s,sid,0,"discard",Some(p));
    assert_eq!(inspect(&mut s,&comp,sid,None,false)["layerOrder"],json!(order));
}
#[test]
fn scoped_mcp_bevel_catalog_and_exact_native_segments(){
    let scratch=Scratch::new();let (mut s,comp,sid)=ready(editor::blank(),&scratch.0);
    let sc=schema(&mut s,sid,json!(["editStoneModifiers"]));
    let steps=native_operation_schema(&sc,"editStoneModifiers")["properties"]["steps"]["items"]["oneOf"].as_array().unwrap();
    let bevel=steps.iter().find(|x|x["properties"]["kind"]["const"]=="edgeBevel").unwrap();
    assert_eq!(bevel["properties"]["segments"]["minimum"],1);
    assert_eq!(bevel["properties"]["segments"]["maximum"],12);
    assert!(!bevel["required"].as_array().unwrap().contains(&json!("segments")));
    let sc=schema(&mut s,sid,json!(["workflowEdit"]));
    let item=sc["workflowNodeCatalog"].as_array().unwrap().iter().find(|x|x["kind"]=="edge_bevel").unwrap();
    assert_eq!(item["modelingDefaults"]["step"]["segments"],1);
    assert_eq!(item["modelingControls"]["segments"]["maximum"],12);
    let actions=json!([
      {"action":"addNode","nodeId":"cube","nodeKind":"primitive_source","position":[0,0]},
      {"action":"addNode","nodeId":"bevel","nodeKind":"edge_bevel","position":[200,0]},
      {"action":"configure","nodeId":"bevel","modeling":{"kind":"stoneModifier","step":{"id":"bevel","kind":"edgeBevel","width":2.0,"segments":3}}},
      {"action":"addNode","nodeId":"out","nodeKind":"geometry_output","position":[400,0]},
      {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"bevel","toInput":"Geometry"},
      {"action":"connect","fromNode":"bevel","fromPort":"Geometry","toNode":"out","toInput":"Geometry"}
    ]);
    let op=|actions:Value|json!({"kind":"workflowEdit","edit":{"workflowId":"native-bevel-segments","createName":"Native Bevel","actions":actions}});
    let mut bad=actions.clone();bad[2]["modeling"]["step"]["segments"]=json!(13);
    assert_eq!(edit_result(&mut s,&comp,sid,op(bad))["isError"],true);
    let p=prepared(&mut s,&comp,sid,op(actions));
    let graph=inspect(&mut s,&comp,sid,Some(p),true);
    let w=graph["nativeWorkflows"].as_array().unwrap().iter().find(|x|x["id"]=="native-bevel-segments").unwrap();
    let n=w["nodes"].as_array().unwrap().iter().find(|x|x["id"]=="bevel").unwrap();
    assert_eq!(n["modeling"]["step"]["width"],2.);
    assert_eq!(n["modeling"]["step"]["segments"],3);
    transaction(&mut s,sid,0,"discard",Some(p));
    let graph=inspect(&mut s,&comp,sid,None,true);
    assert!(graph["nativeWorkflows"].as_array().unwrap().iter().all(|x|x["id"]!="native-bevel-segments"));
    // Omitted resolution remains the actual native legacy one-segment shape.
    let legacy:aetherflow_headless::stone_modifiers::Step=serde_json::from_value(json!({"id":"bevel","kind":"edgeBevel","width":2.0})).unwrap();
    assert!(!legacy.segmented_bevel());
    assert!(serde_json::to_value(legacy).unwrap().get("segments").is_none());
}
