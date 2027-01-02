use aetherflow_headless as af;
use af::{document::{Document,Layer,Time,Track,Key},rigging::{self,AimAxis,Channel,Constraint},session::{Command,Session}};
use serde_json::json;
fn t(n:i64)->Time{Time::new(n,1).unwrap()}
fn l<'a>(d:&'a Document,id:&str)->&'a Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn fixture()->(Document,String,String,String){
 let mut d=af::editor::blank();let c=d.composition_mut();c.width=240;c.height=160;c.duration=t(4);c.layers.clear();c.layer_order.clear();
 let(d,cube)=af::primitives::add(&d,"cube").unwrap();let comp=d.composition().id.clone();let mut s=Session::new(d).unwrap();
 for (id,asset) in [("rig-driver","driver-asset"),("rig-aim","aim-asset")]{s.apply(s.revision(),&[Command::CreateNativeNull{composition:comp.clone(),layer_id:id.into(),asset_id:asset.into(),name:id.into(),spatial:true}]).unwrap();}
 let mut d=s.document().clone();
 let base=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap().object_transform.as_mut().unwrap();base.position=[120.,80.,0.];base.scale=[0.38;3];
 let driver=d.composition_mut().layers.iter_mut().find(|l|l.id=="rig-driver").unwrap();driver.object_transform.as_mut().unwrap().position=[30.,80.,0.];
 driver.tracks=vec![Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:[30.,65.,100.].into_iter().enumerate().map(|(i,v)|Key{time:t(i as i64),value:json!(v),tangents:None}).collect()}];
 d.composition_mut().layers.iter_mut().find(|l|l.id=="rig-aim").unwrap().object_transform.as_mut().unwrap().position=[180.,60.,-300.];
 d.validate().unwrap();(d,cube,"rig-driver".into(),"rig-aim".into())
}
fn rows(driver:&str)->Vec<Constraint>{vec![Constraint::Driven{source:driver.into(),source_channel:Channel::PositionX,target_channel:Channel::PositionX,multiplier:1.5,offset:10.,limits:Some([0.,150.])}]}
fn pose(d:&Document,id:&str,i:i64)->af::document::ObjectTransform{rigging::evaluated_transform(d,l(d,id),t(i)).unwrap().unwrap()}
#[test]
fn native_driven_channels_look_at_cycles_scope_and_undo(){
 let(d,cube,driver,target)=fixture();let comp=d.composition().id.clone();let base=l(&d,&cube).clone();
 let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::SetRigging{composition:comp.clone(),layer:cube.clone(),constraints:rows(&driver)}]).unwrap();
 for (i,x) in [(0,55.),(1,107.5),(2,150.)]{assert_eq!(pose(s.document(),&cube,i).position[0],x);}
 assert_eq!(l(s.document(),&cube),&base,"preserve authored base pose and keys");
 let a=s.document().clone();let reopen=Document::parse(&a.serialize().unwrap()).unwrap();assert_eq!(reopen,a);assert_eq!(pose(&reopen,&cube,1),pose(&a,&cube,1));
 assert!(rigging::assign(&a,&comp,&driver,rows(&cube)).is_err(),"mutual cycle");
 assert!(rigging::assign(&a,&comp,&cube,rows(&cube)).is_err(),"self cycle");
 let mut bad=rows(&driver);bad.extend(rows(&driver));assert!(rigging::assign(&a,&comp,&cube,bad).is_err(),"duplicate destination");
 let parent_cycle=af::parenting3d::assign(&a,&driver,Some(&cube),t(0));assert!(parent_cycle.is_err(),"cross parenting/driver cycle");
 let mut combined=rows(&driver);combined.push(Constraint::LookAt{target:target.clone(),axis:AimAxis::PositiveZ,rotation_offset:[0.;3]});s.apply(s.revision(),&[Command::SetRigging{composition:comp.clone(),layer:cube.clone(),constraints:combined}]).unwrap();
 let aim=pose(s.document(),&cube,1);assert_ne!(aim.rotation,[0.;3]);let r=aim.rotation.map(|v|v.to_radians());let facing=[r[0].cos()*r[1].sin(),r[0].sin(),r[0].cos()*r[1].cos()];let dest=pose(s.document(),&target,1).position;let delta:[f64;3]=std::array::from_fn(|i|dest[i]-aim.position[i]);let len=delta.iter().map(|v|v*v).sum::<f64>().sqrt();assert!(facing.iter().zip(delta).map(|(a,b)|a*b/len).sum::<f64>()>0.99999,"native mesh Y reflection aim");
 let current=s.document().clone();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&a);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&current);
 s.apply(s.revision(),&[Command::SetRigging{composition:comp.clone(),layer:cube.clone(),constraints:vec![]}]).unwrap();assert_eq!(pose(s.document(),&cube,1).position[0],120.);assert_eq!(l(s.document(),&cube),&base);
 // Native camera -Z optical axis must place target on the actual center of its rendered image.
 let(mut camera_doc,cam)=af::scene3d::add_camera(&d).unwrap();camera_doc.composition_mut().layers.iter_mut().find(|l|l.id==cam).unwrap().object_transform.as_mut().unwrap().position=[120.,80.,500.];let camera_doc=rigging::assign(&camera_doc,&comp,&cam,vec![Constraint::LookAt{target:target.clone(),axis:AimAxis::NegativeZ,rotation_offset:[0.;3]}]).unwrap();
 let aim=pose(&camera_doc,&target,0).position;let projected=af::scene3d::project_point(&camera_doc,aim,t(0)).unwrap().unwrap();assert!((projected[0]-120.).abs()<1e-5&&(projected[1]-80.).abs()<1e-5,"actual optical native camera points to target: {projected:?}");
}
#[test]
fn actual_native_mcp_rigging_schema_prepare_and_scope_refusal(){
 use af::{capabilities::dispatch::Grant,mcp::Server};
 let(d,cube,driver,_)=fixture();let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();let root=std::env::temp_dir().canonicalize().unwrap();grant.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();let mut server=Server::with_grant(s,grant,"native rig").unwrap();
 let call=|server:&mut Server,method:&str,params:serde_json::Value|server.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()["result"].clone();
 call(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native rig","version":"1"},"capabilities":{}}));assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
 let ctx=call(&mut server,"tools/call",json!({"name":"aetherflow.session","arguments":{}}));let sid=ctx["structuredContent"]["sessionId"].as_u64().unwrap();
 let catalog=call(&mut server,"tools/call",json!({"name":"creative.operations","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"kinds":["rigging"]}}}));assert!(catalog.to_string().contains("rigging"),"{catalog}");
 let op=|source:&str|json!({"kind":"rigging","layer":cube,"constraints":[{"kind":"driven","source":source,"sourceChannel":"positionX","targetChannel":"positionX","multiplier":1.5,"offset":10,"limits":[0,150]}]});
 let invoke=|server:&mut Server,source:&str|call(server,"tools/call",json!({"name":"creative.edit","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":op(source)}}}));
 let refused=invoke(&mut server,"outside-comp");assert_eq!(refused["isError"],true);
 let valid=invoke(&mut server,&driver);assert_ne!(valid["isError"],true,"{valid}");
}
#[test]
#[ignore="exclusive actual native GPU scene with animated driven geometry"]
fn native_driven_mesh_actual_render_changes_and_exact_seek(){
 let(d,cube,driver,_)=fixture();let comp=d.composition().id.clone();let authored=rigging::assign(&d,&comp,&cube,rows(&driver)).unwrap();
 let draw=|d:&Document,i:i64|af::render::at_time_gpu_preview_cancelable(d,t(i),1,&||false).unwrap().readback_image().unwrap();
 let f:Vec<_>=(0..3).map(|i|draw(&authored,i)).collect();assert_ne!(f[0].pixels,f[1].pixels);assert_ne!(f[1].pixels,f[2].pixels);
 for i in [2,0,1,0]{assert_eq!(draw(&authored,i).pixels,f[i as usize].pixels);}
 assert_eq!(draw(&d,0).pixels,draw(&d,2).pixels);
 let reopen=Document::parse(&authored.serialize().unwrap()).unwrap();assert_eq!(draw(&reopen,2).pixels,f[2].pixels);
}
