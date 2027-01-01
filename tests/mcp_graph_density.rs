use aetherflow_headless as af;
use af::{capabilities::dispatch::Grant,creative::Resources,mcp::ReadOnlyServer,session::Session};
use serde_json::{json,Value};
fn rpc(s:&mut ReadOnlyServer,m:&str,p:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})).unwrap()).unwrap()}
fn call(s:&mut ReadOnlyServer,n:&str,a:Value,err:bool)->Value{let r=rpc(s,"tools/call",json!({"name":n,"arguments":a}));assert_eq!(r["result"]["isError"].as_bool().unwrap_or(false),err,"{r}");r["result"]["structuredContent"].clone()}
fn invoke(s:&mut ReadOnlyServer,n:&str,args:Value,p:Option<u64>,err:bool)->Value{let c=call(s,"aetherflow.session",json!({}),false);let mut a=json!({"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":args});if let Some(p)=p{a["previewId"]=json!(p);}call(s,n,a,err)}
#[test]fn actual_public_mcp_density_socket_stock_image_disconnect_and_refusal(){
 let root=std::env::temp_dir().join(format!("mcp-live-density-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 let stock=root.join("Stock");for(name,manifest,shader_name,shader)in[
 ("voronoi",include_bytes!("../examples/plugins/external-builtin-voronoi/aetherflow-effect.json").as_slice(),"voronoi.wgsl",include_bytes!("../examples/plugins/external-builtin-voronoi/voronoi.wgsl").as_slice()),
 ("turbulence",include_bytes!("../examples/plugins/external-builtin-turbulence/aetherflow-effect.json").as_slice(),"turbulence_noise.wgsl",include_bytes!("../examples/plugins/external-builtin-turbulence/turbulence_noise.wgsl").as_slice()),
 ("gradient",include_bytes!("../examples/plugins/external-builtin-gradient/aetherflow-effect.json").as_slice(),"gradient.wgsl",include_bytes!("../examples/plugins/external-builtin-gradient/gradient.wgsl").as_slice())
 ]{let p=stock.join(name);std::fs::create_dir_all(&p).unwrap();std::fs::write(p.join("aetherflow-effect.json"),manifest).unwrap();std::fs::write(p.join(shader_name),shader).unwrap();}
 af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into(),"com.aetherflow.builtin.turbulence-noise".into(),"com.aetherflow.builtin.gradient".into()])).unwrap();
 let(mut d,source)=af::starter::default_cube().unwrap();d.composition_mut().width=320;d.composition_mut().height=240;let(d,target)=af::primitives::add(&d,"cube").unwrap();let(d,owner)=af::mograph3d::create(&d,&source).unwrap();let comp=d.composition().id.clone();let resolution=[d.composition().width,d.composition().height];
 let s=Session::new(d).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],Resources::new(&root,Default::default()).unwrap(),false).unwrap();let mut x=ReadOnlyServer::with_grant(s,g,"headlessCreative").unwrap();rpc(&mut x,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"graph-density","version":"1"},"capabilities":{}}));x.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
 let schema=invoke(&mut x,"creative.operations",json!({"kinds":["workflowEdit"]}),None,false);assert!(schema["operationSchema"].to_string().contains("configureDensitySocket"));
 let make=json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"native-density","createName":"Live stock Density","resolution":resolution,"actions":[
 {"action":"addNode","nodeId":"controller","nodeKind":"object_layer","position":[400,0]},{"action":"bindLayer","nodeId":"controller","layerId":owner},
 {"action":"configureInstances","nodeId":"controller","distributionId":"array-1","distribution":{"kind":"surface","targetLayerId":target},"copies":64},
 {"action":"configureDensitySocket","nodeId":"controller","target":{"action":"set","distributionId":"array-1"}},
 {"action":"addNode","nodeId":"noise","nodeKind":"effect:com.aetherflow.builtin.voronoi-noise","position":[0,0]},
 {"action":"configure","nodeId":"noise","effectParameters":{"scale":32,"seed":15,"speed":0}},
 {"action":"connect","fromNode":"noise","fromPort":"Image","toNode":"controller","toInput":"Density"}
 ]}}});
 let r=invoke(&mut x,"creative.edit",make,None,false);let p=r["previewId"].as_u64().unwrap();
 let inspect=|x:&mut ReadOnlyServer,p|invoke(x,"composition.inspect",json!({"compositionId":comp,"includeWorkflowContext":true}),Some(p),false);
 let state=inspect(&mut x,p);let n=state["nativeWorkflows"][0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="controller").unwrap();
 assert_eq!(n["objectLayer"],owner);assert_eq!(n["densityTarget"],"array-1");assert!(n["inputs"].as_array().unwrap().iter().any(|v|v=="Density"));assert_eq!(n["instanceControls"][0]["surfaceDensityWorkflow"],af::workflows::image_reference("native-density","noise","Image"));
 let edit=|x:&mut ReadOnlyServer,actions:Value,p,err|invoke(x,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"native-density","actions":actions}}}),Some(p),err);
 edit(&mut x,json!([{"action":"configureDensitySocket","nodeId":"controller","target":{"action":"clear"}}]),p,true);
 edit(&mut x,json!([{"action":"configureInstances","nodeId":"controller","distributionId":"array-1","distribution":{"kind":"surface","targetLayerId":target,"placement":{"mode":"vertices"}}}]),p,true);
 edit(&mut x,json!([{"action":"addNode","nodeId":"gradient","nodeKind":"effect:com.aetherflow.builtin.gradient","position":[0,0]},{"action":"connect","fromNode":"gradient","fromPort":"Image","toNode":"controller","toInput":"Density"}]),p,true);
 edit(&mut x,json!([{"action":"setMuted","nodeId":"noise","muted":true}]),p,true);
 let r=edit(&mut x,json!([{"action":"configure","nodeId":"noise","effectParameters":{"seed":19}}]),p,false);let p=r["previewId"].as_u64().unwrap();let changed=inspect(&mut x,p);assert_eq!(changed["layerOrder"],state["layerOrder"]);
 let r=edit(&mut x,json!([{"action":"disconnect","toNode":"controller","toInput":"Density"},{"action":"configureDensitySocket","nodeId":"controller","target":{"action":"clear"}}]),p,false);let p=r["previewId"].as_u64().unwrap();let clean=inspect(&mut x,p);let n=clean["nativeWorkflows"][0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="controller").unwrap();assert!(n["densityTarget"].is_null());assert!(n["instanceControls"][0]["surfaceDensityWorkflow"].is_null());assert_eq!(n["objectLayer"],owner);
 drop(x);std::fs::remove_dir_all(root).unwrap();
}
