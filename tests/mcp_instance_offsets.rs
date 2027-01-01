use aetherflow_headless as af;
use af::{document::{Document,Time,Track,Key},mograph::{Node,SurfaceMode,SurfacePlacement},modifiers::{self,Modifier,InstanceTransformSpace},session::{Session,Command},creative::workflow::{self,Edit}};
use serde_json::{json,Value};
fn l<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn fixture()->(Document,String,String,String){
 let(d,source)=af::starter::default_cube().unwrap();let(d,target)=af::primitives::add(&d,"cube").unwrap();let(mut d,owner)=af::mograph3d::create(&d,&source).unwrap();
 af::editor::feature(&mut d,af::mograph::UNIFIED_INSTANCE_FEATURE);af::editor::feature(&mut d,af::mograph::SURFACE_PLACEMENT_FEATURE);
 d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().rotation=[25.,32.,11.];
 let c=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
 c.modifiers[1].kind="surface".into();c.modifiers[1].node=Some(Node::Surface{layer:target.clone()});c.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:Some(vec![0,2,5])});
 let mut transform=Modifier::new("transform","move".into());transform.tracks.push(Track{property:"opacity".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:json!(1.),tangents:None}]});
 // An existing animated offset is an explicit conflict, not silently replaced.
 let mut blocked=Modifier::new("transform","animated".into());blocked.tracks.push(Track{property:"x".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:json!(0.),tangents:None}]});
 let mut random=Modifier::new("randomize","scatter".into());random.node=Some(Node::Randomize);
 let mut group=Modifier::new("transform","group".into());group.per_instance=false;
 c.modifiers.extend([transform,random,blocked,group]);d.validate().unwrap();(d,owner,source,target)
}
fn edit(v:Value)->Edit{serde_json::from_value(v).unwrap()}
fn command(comp:&str,e:Edit)->Command{Command::CreativeWorkflowEdit{composition:comp.into(),edit:Box::new(e)}}
fn frames(d:&Document,owner:&str)->Vec<(String,af::parenting3d::Matrix,f64)>{af::mograph3d::plan(d,owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements.into_iter().map(|p|(p.identity,p.world,p.opacity)).collect()}
#[test]fn scoped_native_offsets_same_stage_masks_and_tracks_undo_reopen(){
 let(d,owner,source,target)=fixture();let comp=d.composition().id.clone();let grants=|id:&str|d.assets.iter().any(|a|a.id==id);
 let before=frames(&d,&owner);let mut s=Session::new(d.clone()).unwrap();
 let make=edit(json!({"workflowId":"offsets","createName":"Native offsets","actions":[{"action":"addNode","nodeId":"ctrl","nodeKind":"object_layer","position":[0,0]},{"action":"bindLayer","nodeId":"ctrl","layerId":owner}]}));workflow::check_scope(&d,&comp,&make,&grants).unwrap();s.apply(s.revision(),&[command(&comp,make)]).unwrap();
 let make=|mut a:Value|{a["action"]=json!("configureInstanceOffset");a["nodeId"]=json!("ctrl");edit(json!({"workflowId":"offsets","actions":[a]}))};
 let local=make(json!({"modifierId":"move","space":"local","translation":[0,0,8],"rotationDegrees":[0,0,90],"axisScale":[2,0.6,1.25]}));
 workflow::check_scope(s.document(),&comp,&local,&grants).unwrap();s.apply(s.revision(),&[command(&comp,local)]).unwrap();let changed=s.document().clone();let got=frames(&changed,&owner);
 assert_eq!(got.len(),6);assert_eq!(got.iter().map(|p|(&p.0,p.2)).collect::<Vec<_>>(),before.iter().map(|p|(&p.0,p.2)).collect::<Vec<_>>());assert_ne!(got,before);
 assert_eq!(l(&changed,&source),l(&d,&source));assert_eq!(l(&changed,&target),l(&d,&target));let mods=&l(&changed,&owner).modifiers;assert_eq!(mods[2].id,"move");assert_eq!(mods[2].instance_transform_space,Some(InstanceTransformSpace::Local));assert_eq!(mods[2].tracks,l(&d,&owner).modifiers[2].tracks);assert_eq!(mods[1],l(&d,&owner).modifiers[1]);
 let v=workflow::inspect(&changed,&comp,&grants).unwrap();let rows=v[0]["nodes"][0]["instanceControls"].as_array().unwrap();let m=rows.iter().find(|m|m["id"]=="move").unwrap();assert_eq!(m["instanceOffset"]["space"],"local");assert_eq!(m["instanceOffset"]["axisScale"],json!([2.,0.6,1.25]));assert_eq!(m["instanceOffset"]["animatedChannels"],json!(["opacity"]));
 for a in [json!({"modifierId":"animated","translation":[1,0,0]}),json!({"modifierId":"group","space":"local"}),json!({"modifierId":"array-1","space":"local"}),json!({"modifierId":"move","randomScale":[0.2,0.1,0.1]}),json!({"modifierId":"scatter","axisScale":[2,1,1]}),json!({"modifierId":"scatter","randomScale":[1,0,0]})]{let rev=s.revision();assert!(s.apply(rev,&[command(&comp,make(a))]).is_err());assert_eq!(s.document(),&changed);assert_eq!(s.revision(),rev);}
 let random=make(json!({"modifierId":"scatter","space":"local","translation":[2,3,4],"rotationDegrees":[3,8,15],"randomScale":[0.4,0.3,0.2]}));workflow::check_scope(&changed,&comp,&random,&grants).unwrap();s.apply(s.revision(),&[command(&comp,random)]).unwrap();let scattered=s.document().clone();assert_ne!(frames(&scattered,&owner),got);assert_eq!(frames(&scattered,&owner),frames(&scattered,&owner));assert_eq!(l(&scattered,&owner).modifiers[3].seed,l(&d,&owner).modifiers[3].seed);
 assert!(scattered.required_features.iter().any(|f|f==modifiers::INSTANCE_TRANSFORM_FEATURE));
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&changed);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&scattered);assert_eq!(Document::parse(&scattered.serialize().unwrap()).unwrap(),scattered);
}
#[test]fn actual_mcp_dispatch_existing_stage_offset_and_animated_refusal(){
 use af::{capabilities::dispatch::Grant,creative::Resources,mcp::ReadOnlyServer};
 fn rpc(s:&mut ReadOnlyServer,m:&str,p:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})).unwrap()).unwrap()}
 fn call(s:&mut ReadOnlyServer,n:&str,a:Value,err:bool)->Value{let r=rpc(s,"tools/call",json!({"name":n,"arguments":a}));assert_eq!(r["result"]["isError"].as_bool().unwrap_or(false),err,"{r}");r["result"]["structuredContent"].clone()}
 fn invoke(s:&mut ReadOnlyServer,n:&str,args:Value,p:Option<u64>,err:bool)->Value{let c=call(s,"aetherflow.session",json!({}),false);let mut a=json!({"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":args});if let Some(p)=p{a["previewId"]=json!(p);}call(s,n,a,err)}
 let(d,owner,_,_)=fixture();let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();let root=std::env::temp_dir().join(format!("mcp-offset-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();g.allow_creative(&s,&[comp.clone()],Resources::new(&root,Default::default()).unwrap(),false).unwrap();
 let mut x=ReadOnlyServer::with_grant(s,g,"headlessCreative").unwrap();rpc(&mut x,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native-offset","version":"1"},"capabilities":{}}));x.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
 let catalog=invoke(&mut x,"creative.operations",json!({"kinds":["workflowEdit"]}),None,false);assert!(catalog["operationSchema"].to_string().contains("configureInstanceOffset"));
 let args=json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"offset-rpc","createName":"Native controlled offsets","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"ctrl","position":[0,0]},{"action":"bindLayer","nodeId":"ctrl","layerId":owner},{"action":"configureInstanceOffset","nodeId":"ctrl","modifierId":"move","space":"local","translation":[0,0,4],"rotationDegrees":[0,0,30],"axisScale":[2,1,0.8]}]}}});
 let r=invoke(&mut x,"creative.edit",args,None,false);let p=r["previewId"].as_u64().unwrap();
 let inspect=invoke(&mut x,"composition.inspect",json!({"compositionId":comp,"includeWorkflowContext":true}),Some(p),false);let control=inspect["nativeWorkflows"][0]["nodes"][0]["instanceControls"].as_array().unwrap().iter().find(|m|m["id"]=="move").unwrap();assert_eq!(control["instanceOffset"]["space"],"local");assert_eq!(control["instanceOffset"]["axisScale"],json!([2.,1.,0.8]));
 let bad=json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"offset-rpc","actions":[{"action":"configureInstanceOffset","nodeId":"ctrl","modifierId":"animated","translation":[1,0,0]}]}}});invoke(&mut x,"creative.edit",bad,Some(p),true);
 drop(x);std::fs::remove_dir_all(root).unwrap();
}
