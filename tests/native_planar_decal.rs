use aetherflow_headless::{capabilities::{control::{Endpoint,Headless,Output,Request},dispatch::{Grant,Invocation}},creative,editor,session::Session};
use serde_json::{json,Value};
use std::{path::PathBuf,sync::atomic::AtomicBool};
struct Scratch{root:PathBuf}
impl Scratch{fn new()->Self{let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-native-plane-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();Self{root}}}
impl Drop for Scratch {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
fn setup(s:&Scratch,_commit:bool)->Headless{let session=Session::new(editor::blank()).unwrap();let ids=session.document().compositions.iter().map(|c|c.id.clone()).collect::<Vec<_>>();let mut grant=Grant::read_only(&session,&ids).unwrap();grant.allow_creative(&session,&ids,creative::Resources::new(&s.root,creative::system_fonts()).unwrap(),false).unwrap();grant.allow_task_commit(&session).unwrap();Headless::new(session,grant).unwrap()}
fn call(host:&mut Headless,request:Request)->aetherflow_headless::Result<Output>{host.call(&request,&AtomicBool::new(false))}
fn context(host:&mut Headless)->Value{call(host,Request::Context).unwrap().value}
fn invoke(host:&mut Headless,ctx:&Value,preview:Option<u64>,cap:&str,args:Value)->aetherflow_headless::Result<Output>{call(host,Request::Invoke{invocation:Invocation{version:1,session_id:ctx["sessionId"].as_u64().unwrap(),expected_revision:ctx["revision"].as_u64().unwrap(),capability:cap.into(),arguments:args},preview})}

#[test]
fn scoped_native_planar_object_dimensions_are_xy_with_zero_z_and_no_geometry_hack() {
    let scratch=Scratch::new();let mut host=setup(&scratch,true);let ctx=context(&mut host);
    let comp=ctx["activeCompositionId"].as_str().unwrap_or("comp-001").to_owned();
    let op=|kind:&str,dims:[f64;3]|json!({"kind":"object3d","object":{"id":"moss-plane","assetId":"moss-mesh","name":"Editable native moss decal","geometry":{"kind":"primitive","primitive":kind},"position":[320.,240.,0.625],"rotation":[0,0,0],"dimensions":dims,"surface":{"color":[1.,1.,1.],"roughness":0.92,"metallic":0.}}});
    for bad in [op("plane",[120.,42.,1.]),op("plane",[120.,0.,0.]),op("cube",[120.,42.,0.])]{assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).is_err());}
    let preview=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op("plane",[120.,42.,0.])})).unwrap().value["previewId"].as_u64().unwrap();
    let i=invoke(&mut host,&ctx,Some(preview),"layer.inspect",json!({"compositionId":comp,"layerId":"moss-plane"})).unwrap().value;
    assert_eq!(i["nativePrimitive"]["kind"],"plane");
    let dims=i["nativeObjectDimensions"]["localAxesDimensionsBeforeRotation"].as_array().unwrap();for (v,expected) in dims.iter().zip([120.,42.,0.]){assert!((v.as_f64().unwrap()-expected).abs()<1e-8);}
    assert_eq!(context(&mut host)["revision"],0);
    call(&mut host,Request::Discard).unwrap();
    assert_eq!(context(&mut host)["revision"],0);
}
