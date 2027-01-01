use aetherflow_headless as af;
use af::{capabilities::dispatch::Grant,creative::Resources,document::{Document,Time},editor,mcp::ReadOnlyServer,session::Session};
use serde_json::{json,Value};
fn rpc(s:&mut ReadOnlyServer,m:&str,p:Value)->Value{
    s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})).unwrap()).unwrap()
}
fn call(s:&mut ReadOnlyServer,n:&str,a:Value)->Value{
    let r=rpc(s,"tools/call",json!({"name":n,"arguments":a}));
    assert_eq!(r["result"]["isError"],false,"{r}");r["result"]["structuredContent"].clone()
}
fn init(mut s:ReadOnlyServer)->ReadOnlyServer{
    assert_eq!(rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"identity-page-native","version":"1"},"capabilities":{}}))["result"]["protocolVersion"],"2025-11-25");
    assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());s
}
fn invoke(s:&mut ReadOnlyServer,n:&str,args:Value,preview:Option<u64>)->Value{
    let c=call(s,"aetherflow.session",json!({}));let mut a=json!({"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":args});
    if let Some(p)=preview{a["previewId"]=json!(p);}
    call(s,n,a)
}
fn edit(s:&mut ReadOnlyServer,comp:&str,op:Value,preview:Option<u64>)->Value{
    invoke(s,"creative.edit",json!({"compositionId":comp,"operation":op}),preview)
}
fn fixture()->(ReadOnlyServer,String){
    let mut d=editor::blank();
    for i in 0..40{
        let (next,_,_)=af::shape_contents::create_item_layer_at(&d,false,[i as f64,0.],[10.,10.]).unwrap();d=next;
    }
    let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();
    let media=std::env::temp_dir().join(format!("mcp-identity-page-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&media).unwrap();
    grant.allow_creative(&s,&[comp.clone()],Resources::new(&media,Default::default()).unwrap(),false).unwrap();
    (init(ReadOnlyServer::with_grant(s,grant,"headlessCreative").unwrap()),comp)
}
#[test]
fn native_generated_light_identity_is_exact_beyond_truncated_summary_and_pages_are_complete(){
    let(mut server,comp)=fixture();
    let r=edit(&mut server,&comp,json!({"kind":"light","lightKind":"directional"}),None);let p=r["previewId"].as_u64().unwrap();
    assert_eq!(r["createdLayerCount"],1);assert_eq!(r["changedLayerCount"],0);
    let id=r["layerId"].as_str().unwrap().to_owned();assert!(!id.is_empty());assert_eq!(r["createdLayers"][0]["layerId"],id);assert_eq!(r["createdLayers"][0]["kind"],"light");
    assert!(r["compositionState"]["omittedLayerCount"].as_u64().unwrap()>0);
    assert!(!r["compositionState"]["layerOrder"].as_array().unwrap().iter().any(|x|x==&id));
    let native=invoke(&mut server,"layer.inspect",json!({"compositionId":comp,"layerId":id}),Some(p));assert_eq!(native["lightSettings"]["kind"],"directional");
    let updated=edit(&mut server,&comp,json!({"kind":"lightSettings","layer":id,"settings":{"intensity":2.}}),Some(p));let p=updated["previewId"].as_u64().unwrap();
    assert_eq!(updated["createdLayerCount"],0);assert_eq!(updated["changedLayerCount"],1);assert_eq!(updated["layerId"],id);
    let all=invoke(&mut server,"composition.inspect",json!({"compositionId":comp}),Some(p));
    let want=all["layerOrder"].as_array().unwrap().clone();let mut ids=vec![];let mut offset=0;
    loop{
        let r=invoke(&mut server,"composition.inspect",json!({"compositionId":comp,"includeLayerContext":true,"layerContextOffset":offset,"layerContextLimit":7}),Some(p));
        let page=&r["layerContext"];assert_eq!(page["offset"],offset);assert_eq!(page["totalLayerCount"],want.len());
        let rows=page["layers"].as_array().unwrap();assert!(!rows.is_empty());assert!(rows.len()<=7);
        ids.extend(rows.iter().map(|r|r["id"].clone()));
        if page["nextOffset"].is_null(){break;}let next=page["nextOffset"].as_u64().unwrap();assert!(next>offset);offset=next;
    }
    assert_eq!(ids,want);assert_eq!(ids.last().unwrap(),&id);
}
#[test]
fn actual_workflow_create_identity_and_scope_filtered_pages(){
    let(mut server,comp)=fixture();let mut p=None;let mut owners=vec![];
    for i in 0..3{
        let w=format!("page-graph-{i}");
        let r=edit(&mut server,&comp,json!({"kind":"workflowEdit","edit":{"workflowId":w,"createName":format!("Native graph {i}"),"actions":[
            {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
            {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[300,0]},
            {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
            {"action":"createOutput","nodeId":"out"}]}}),p);
        p=r["previewId"].as_u64();assert_eq!(r["createdLayerCount"],1);assert_eq!(r["createdLayers"][0]["layerId"],r["layerId"]);
        owners.push((w,r["layerId"].clone(),r["createdLayers"][0]["sourceId"].clone()));
    }
    for (i,(w,l,a)) in owners.iter().enumerate(){
        let r=invoke(&mut server,"composition.inspect",json!({"compositionId":comp,"includeWorkflowContext":true,"workflowContextOffset":i,"workflowContextLimit":1}),p);
        let page=&r["workflowContextPage"];assert_eq!(page["totalWorkflowCount"],3);assert_eq!(page["returnedCount"],1);assert_eq!(r["nativeWorkflows"][0]["id"],w.as_str());
        let output=r["nativeWorkflows"][0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]=="out").unwrap();
        assert_eq!(&output["nativeOutput"]["layer"],l);assert_eq!(&output["nativeOutput"]["asset"],a);
        assert_eq!(page["nextOffset"],if i<2{json!(i+1)}else{Value::Null});
    }
}
