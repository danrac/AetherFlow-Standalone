use aetherflow_headless::{capabilities::{control::{Endpoint,Headless,Output,Request},dispatch::{Grant,Invocation}},creative,editor,scene3d,session::{Session,Command}};
use serde_json::{Value,json};
use std::sync::atomic::AtomicBool;
fn call(host:&mut Headless,request:Request)->aetherflow_headless::Result<Output>{host.call(&request,&AtomicBool::new(false))}
fn invoke(host:&mut Headless,ctx:&Value,preview:Option<u64>,cap:&str,args:Value)->aetherflow_headless::Result<Output>{
 call(host,Request::Invoke{invocation:Invocation{version:1,session_id:ctx["sessionId"].as_u64().unwrap(),expected_revision:ctx["revision"].as_u64().unwrap(),capability:cap.into(),arguments:args},preview})
}
#[test]
#[ignore="exclusive GPU lease for scoped commit validation"]
fn scoped_camera_method_discovery_and_native_command_boundary(){
 let dir=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-camera-method-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();
 let (mut d,id)=scene3d::create_camera(&editor::blank()).unwrap();
 editor::feature(&mut d,"render-engine-properties.v1");d.composition_mut().render_engine.final_render.lens.radius=12;
 let comp=d.composition().id.clone();let mut session=Session::new(d.clone()).unwrap();
 session.apply(session.revision(),&[Command::CreateComposition{id:"foreign-cam".into(),name:"Foreign".into(),width:320,height:180,fps:aetherflow_headless::document::Time{num:30,den:1},duration:aetherflow_headless::document::Time{num:2,den:1}}]).unwrap();
 let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
 grant.allow_creative(&session,&[comp.clone()],creative::Resources::new(&dir,creative::system_fonts()).unwrap(),false).unwrap();
 grant.allow_task_commit(&session).unwrap();
 let mut host=Headless::new(session,grant).unwrap();let ctx=call(&mut host,Request::Context).unwrap().value;
 let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["cameraDofMethod"]})).unwrap().value["operationSchema"].to_string();
 assert!(schema.contains("physicalAperture")&&schema.contains("hardwareDepthBlur"));
 let op=|host:&mut Headless,c:&str,layer:&str,method:&str|invoke(host,&ctx,None,"creative.edit",json!({"compositionId":c,"operation":{"kind":"cameraDofMethod","layer":layer,"method":method}}));
 assert_eq!(op(&mut host,"foreign-cam",&id,"hardwareDepthBlur").unwrap_err().code,"PERMISSION_DENIED");
 assert!(op(&mut host,&comp,"solid-blue","hardwareDepthBlur").is_err());
 assert!(op(&mut host,&comp,&id,"unknown").is_err());
 let p=op(&mut host,&comp,&id,"hardwareDepthBlur").unwrap().value["previewId"].as_u64().unwrap();
 let inspected=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
 assert_eq!(inspected["camera"]["depthOfField"]["method"],"hardwareDepthBlur");
 assert_eq!(inspected["camera"]["depthOfField"]["apertureRadius"],12.);
 let sid=ctx["sessionId"].as_u64().unwrap();let rev=ctx["revision"].as_u64().unwrap();
 assert_eq!(call(&mut host,Request::Render{session:sid,revision:rev,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
 assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
 call(&mut host,Request::Commit{session:sid,revision:rev,preview:p,label:"Camera Method".into()}).unwrap();
 let committed_ctx=call(&mut host,Request::Context).unwrap().value;
 let committed=invoke(&mut host,&committed_ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
 assert_eq!(committed["camera"]["depthOfField"]["method"],"hardwareDepthBlur");
 std::fs::remove_dir_all(dir).unwrap();
}
