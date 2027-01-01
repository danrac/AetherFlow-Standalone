// Client-only envelope proof; actual native shared allowance is covered by
// persistent_preview_allowance.rs. No render/shader/GPU invoked here.
use aetherflow_headless::{capabilities::control::{Endpoint,Output,Request},mcp::Server};
use serde_json::{json,Value};
use std::sync::atomic::AtomicBool;
struct Probe{persistent:bool}
impl Endpoint for Probe{
 fn execute(&mut self,request:&Request,_:&AtomicBool)->aetherflow_headless::Result<Output>{
  Ok(Output::value(match request{
   Request::Context=>if self.persistent{json!({"sessionId":1,"revision":0,"renderRequestsBurstLimit":64,"renderRequestsRefillSeconds":1})}else{json!({"sessionId":1,"revision":0})},
   Request::Discover=>json!({"capabilities":[]}),
   _=>json!({})
  }))
 }
}
fn rpc(s:&mut Server,id:u64,method:&str,params:Value)->Value{
 s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap()).unwrap()
}
fn run(persistent:bool){
 let mut s=Server::from_endpoint(Box::new(Probe{persistent}),"liveEditor").unwrap();
 assert!(rpc(&mut s,1,"initialize",json!({"protocolVersion":aetherflow_headless::mcp::PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"probe","version":"1"}}))["error"].is_null());
 assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
 for batch in 0..9{
  let response=rpc(&mut s,2,"tools/call",json!({"name":"aetherflow.render","arguments":{"sessionId":1,"expectedRevision":0,"compositionId":"comp","frames":[0,1,2,3,4,5,6,7],"divisor":4}}));
  if batch==8&&!persistent{assert_eq!(response["result"]["isError"],true);return;}
  assert_ne!(response["result"]["isError"],true,"frame batch {batch}: {response}");
  let id=response["result"]["structuredContent"]["jobId"].as_u64().unwrap();let start=std::time::Instant::now();
  loop{
   let response=rpc(&mut s,3,"tools/call",json!({"name":"aetherflow.renderJob","arguments":{"jobId":id,"action":"poll"}}));
   assert_ne!(response["result"]["isError"],true,"{response}");
   if response["result"]["structuredContent"]["status"]=="complete"{break}
   assert!(start.elapsed()<std::time::Duration::from_secs(3));std::thread::sleep(std::time::Duration::from_millis(5));
  }
 }
}
#[test]fn client_persistent_connection_does_not_reimpose_lifetime_64(){run(true);run(false);}
