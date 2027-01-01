use aetherflow_headless as af;
use af::{capabilities::dispatch::Grant,creative::Resources,mcp::ReadOnlyServer,session::Session};
use serde_json::{json,Value};
fn rpc(s:&mut ReadOnlyServer,m:&str,p:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})).unwrap()).unwrap()}
fn call(s:&mut ReadOnlyServer,n:&str,a:Value,err:bool)->Value{let r=rpc(s,"tools/call",json!({"name":n,"arguments":a}));assert_eq!(r["result"]["isError"].as_bool().unwrap_or(false),err,"{r}");r["result"]["structuredContent"].clone()}
fn invoke(s:&mut ReadOnlyServer,n:&str,args:Value,p:Option<u64>,err:bool)->Value{let c=call(s,"aetherflow.session",json!({}),false);let mut a=json!({"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":args});if let Some(p)=p{a["previewId"]=json!(p);}call(s,n,a,err)}
#[test]
fn actual_mcp_matrix_depth_spacing_context_and_bounded_refusal(){
 let root=std::env::temp_dir().join(format!("mcp-matrix3d-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 let(mut d,source)=af::starter::default_cube().unwrap();d.composition_mut().width=320;d.composition_mut().height=240;
 let(d,owner)=af::mograph3d::create(&d,&source).unwrap();let comp=d.composition().id.clone();let resolution=[d.composition().width,d.composition().height];
 let s=Session::new(d).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],Resources::new(&root,Default::default()).unwrap(),false).unwrap();let mut x=ReadOnlyServer::with_grant(s,g,"headlessCreative").unwrap();rpc(&mut x,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"matrix3d","version":"1"},"capabilities":{}}));x.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
 let schema=invoke(&mut x,"creative.operations",json!({"kinds":["workflowEdit"]}),None,false);assert!(schema["operationSchema"].to_string().contains("depthLayers"));
 let make=json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"matrix-native","createName":"Native 3D Matrix","resolution":resolution,"actions":[
 {"action":"addNode","nodeId":"controller","nodeKind":"object_layer","position":[400,0]},{"action":"bindLayer","nodeId":"controller","layerId":owner},
 {"action":"configureInstances","nodeId":"controller","distributionId":"array-1","distribution":{"kind":"matrix","rows":2,"depthLayers":3,"spacing":[12,34,56]},"copies":3}
 ]}}});
 let r=invoke(&mut x,"creative.edit",make,None,false);let p=r["previewId"].as_u64().unwrap();
 let inspect=|x:&mut ReadOnlyServer,p|invoke(x,"composition.inspect",json!({"compositionId":comp,"includeWorkflowContext":true}),Some(p),false);
 let state=inspect(&mut x,p);let n=state["nativeWorkflows"][0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="controller").unwrap();
 assert_eq!(n["objectLayer"],owner);let m=&n["instanceControls"][0];assert_eq!(m["matrix"]["columns"],3);assert_eq!(m["matrix"]["rows"],2);assert_eq!(m["matrix"]["depthLayers"],3);assert_eq!(m["matrix"]["count"],18);assert_eq!(m["matrix"]["spacing"],json!([12.,34.,56.]));
 let edit=|x:&mut ReadOnlyServer,actions:Value,p,err|invoke(x,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"matrix-native","actions":actions}}}),Some(p),err);
 edit(&mut x,json!([{"action":"configureInstances","nodeId":"controller","distributionId":"array-1","distribution":{"kind":"matrix","rows":64,"depthLayers":64},"copies":64}]),p,true);
 assert_eq!(inspect(&mut x,p),state);
 let r=edit(&mut x,json!([{"action":"configureInstances","nodeId":"controller","distributionId":"array-1","distribution":{"kind":"matrix","rows":2},"copies":4}]),p,false);let p=r["previewId"].as_u64().unwrap();
 let state=inspect(&mut x,p);let m=&state["nativeWorkflows"][0]["nodes"][0]["instanceControls"][0];assert_eq!(m["matrix"]["count"],24);assert_eq!(m["matrix"]["depthLayers"],3);assert_eq!(m["matrix"]["spacing"],json!([12.,34.,56.]));
 drop(x);std::fs::remove_dir_all(root).unwrap();
}
