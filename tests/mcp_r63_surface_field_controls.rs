use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},session::{Session,Command},mograph::{self,Node,Field},modifiers::Modifier};
use serde_json::{json,Value};
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn inspect(d:&Document,comp:&str,read:&dyn Fn(&str)->bool)->Value{workflow::inspect(d,comp,read).unwrap()}
fn e(v:Value)->Edit{serde_json::from_value(v).unwrap()}
fn op(comp:&str,e:Edit)->Command{Command::CreativeWorkflowEdit{composition:comp.into(),edit:Box::new(e)}}
fn step(s:&mut Session,comp:&str,e:Edit,read:&dyn Fn(&str)->bool){workflow::check_scope(s.document(),comp,&e,read).unwrap();s.apply(s.revision(),&[op(comp,e)]).unwrap();}
fn placements(d:&Document,owner:&str)->Vec<(String,af::parenting3d::Matrix,f64)>{af::mograph3d::plan(d,owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap().placements.into_iter().map(|p|(p.identity,p.world,p.opacity)).collect()}
#[test]fn actual_typed_surface_modes_density_separate_grants_and_weighted_stack(){
 let(d,source)=af::starter::default_cube().unwrap();let(d,target)=af::primitives::add(&d,"cube").unwrap();let(mut d,owner)=af::mograph3d::create(&d,&source).unwrap();
 let comp=d.composition().id.clone();let src=layer(&d,&source).source.clone().unwrap();let own=layer(&d,&owner).source.clone().unwrap();let mesh=layer(&d,&target).source.clone().unwrap();let stage=layer(&d,&owner).modifiers[1].id.clone();
 let root=std::env::temp_dir().join(format!("mcp-r63-density-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();
 for(id,value)in[("white-mask",255),("black-mask",0)]{let path=root.join(format!("{id}.png"));image::GrayImage::from_pixel(16,16,image::Luma([value])).save(&path).unwrap();let item=af::media::import(&path,&root,id.into()).unwrap();d.assets.push(item);}
 af::editor::feature(&mut d,"project-items.v1");af::editor::feature(&mut d,"media-sources.v1");
 let ctrl=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
 for(id,x,extent)in[("outside",-900.,1.),("inside",80.,1000.)]{let mut f=Modifier::new("field",id.into());f.node=Some(Node::Field(Field::Spherical));f.values.insert("x".into(),x);f.values.insert("extent".into(),extent);ctrl.modifiers.push(f);}
 d.validate().unwrap();let mut s=Session::new(d.clone()).unwrap();
 let grants=|id:&str|id==src||id==own||id==mesh||matches!(id,"white-mask"|"black-mask");
 let direct=|id:&str|id==src||id==own||id==mesh;
 let map_only=|id:&str|id==src||id==own||id=="white-mask";
 let make=e(json!({"workflowId":"native-r63","createName":"Typed native placement","actions":[{"action":"addNode","nodeKind":"object_layer","nodeId":"ctrl","position":[0,0]},{"action":"bindLayer","nodeId":"ctrl","layerId":owner}]}));step(&mut s,&comp,make,&grants);
 let distribution=|v:Value|e(json!({"workflowId":"native-r63","actions":[{"action":"configureInstances","nodeId":"ctrl","distributionId":stage,"distribution":v,"copies":48}]}));
 let faces=distribution(json!({"kind":"surface","targetLayerId":target,"placement":{"mode":"faceCenters","alignNormal":true,"faces":[0,2,5]},"densityMap":{"action":"set","assetId":"white-mask"}}));
 assert!(workflow::check_scope(s.document(),&comp,&faces,&direct).is_err());assert!(workflow::check_scope(s.document(),&comp,&faces,&map_only).is_err());
 step(&mut s,&comp,faces,&grants);let mask=s.document().clone();let initial=placements(&mask,&owner);assert_eq!(initial.len(),6);assert_eq!(initial.iter().filter(|p|p.2>0.).count(),3);
 assert_eq!(layer(&mask,&source),layer(&d,&source));assert_eq!(layer(&mask,&target),layer(&d,&target));assert_eq!(layer(&mask,&owner).modifiers[1].id,stage);
 assert!(inspect(&mask,&comp,&direct).as_array().unwrap().is_empty(),"density asset read denial withheld entire graph");
 let ctrl=inspect(&mask,&comp,&grants)[0]["nodes"][0]["instanceControls"].as_array().unwrap().clone();assert_eq!(ctrl[0]["surfacePlacement"]["mode"],"faceCenters");assert_eq!(ctrl[0]["surfaceDensityMap"],"white-mask");
 let invalid=distribution(json!({"kind":"surface","targetLayerId":target,"placement":{"mode":"vertices"}}));let rev=s.revision();assert!(s.apply(rev,&[op(&comp,invalid)]).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&mask);
 let black=distribution(json!({"kind":"surface","targetLayerId":target,"densityMap":{"action":"set","assetId":"black-mask"}}));step(&mut s,&comp,black,&grants);let masked=placements(s.document(),&owner);assert!(masked.iter().all(|p|p.2==0.));for(a,b)in initial.iter().zip(&masked){assert_eq!((&a.0,a.1),(&b.0,b.1));}
 step(&mut s,&comp,distribution(json!({"kind":"surface","targetLayerId":target,"densityMap":{"action":"clear"}})),&grants);assert_eq!(placements(s.document(),&owner),initial);
 step(&mut s,&comp,distribution(json!({"kind":"surface","targetLayerId":target,"placement":{"mode":"vertices","alignNormal":true}})),&grants);assert_eq!(placements(s.document(),&owner).len(),8);
 step(&mut s,&comp,distribution(json!({"kind":"surface","targetLayerId":target,"placement":{"mode":"area"}})),&grants);let area=placements(s.document(),&owner);assert_eq!(area.len(),48);
 let fields=|ids:Value,params:Option<Value>|{let mut a=json!({"action":"configureFieldStack","nodeId":"ctrl","distributionId":stage,"stackId":"stack","fieldIds":ids,"blend":"multiply"});if let Some(p)=params{a["fieldLayers"]=p;}e(json!({"workflowId":"native-r63","actions":[a]}))};
 step(&mut s,&comp,fields(json!(["outside","inside"]),Some(json!({"outside":{"weight":0.0,"inverted":false},"inside":{"weight":0.0,"inverted":true}}))),&grants);
 let weighted=s.document().clone();assert_eq!(placements(&weighted,&owner),area);
 let rows=inspect(&weighted,&comp,&grants)[0]["nodes"][0]["instanceControls"].as_array().unwrap().clone();assert_eq!(rows.iter().find(|m|m["id"]=="stack").unwrap()["fieldLayers"]["outside"]["weight"],0.);
 let bad=fields(json!(["outside","inside"]),Some(json!({"fake":{"weight":0.5,"inverted":true}})));let rev=s.revision();assert!(s.apply(rev,&[op(&comp,bad)]).is_err());assert_eq!(s.document(),&weighted);assert_eq!(s.revision(),rev);
 step(&mut s,&comp,fields(json!(["inside","outside"]),None),&grants);let stacked=s.document().clone();assert_eq!(placements(&stacked,&owner),area);
 assert_eq!(layer(&stacked,&owner).modifiers.last().unwrap().field_layers,layer(&weighted,&owner).modifiers.last().unwrap().field_layers);
 step(&mut s,&comp,fields(json!(["inside"]),Some(json!({"inside":{"weight":1.0,"inverted":false}}))),&grants);
 let cleared=s.document().clone();assert!(layer(&cleared,&owner).modifiers.last().unwrap().field_layers.is_empty());assert!(layer(&cleared,&owner).modifiers.iter().any(|m|m.id=="outside"));
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&stacked);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&cleared);
 assert_eq!(Document::parse(&cleared.serialize().unwrap()).unwrap(),cleared);
 assert!(cleared.required_features.iter().any(|f|f==mograph::FIELD_LAYER_FEATURE));
 std::fs::remove_dir_all(root).unwrap();
}

/// The actual public MCP dispatcher with a host Grant, not a synthetic
/// closure: graph-owned Profile items have no Timeline layer, so one may be
/// hidden even when the actual live target mesh in this composition is readable.
#[test]fn actual_published_target_and_png_permissions_at_mcp_entrypoint(){
 use af::{capabilities::dispatch::Grant,creative::Resources,mcp::ReadOnlyServer,workflows as wf};
 fn rpc(s:&mut ReadOnlyServer,m:&str,p:Value)->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})).unwrap()).unwrap()}
 fn call(s:&mut ReadOnlyServer,n:&str,a:Value,err:bool)->Value{let r=rpc(s,"tools/call",json!({"name":n,"arguments":a}));assert_eq!(r["result"]["isError"].as_bool().unwrap_or(false),err,"{r}");r["result"]["structuredContent"].clone()}
 fn server(d:&Document,comp:&str,grants:&[String],root:&std::path::Path)->ReadOnlyServer{
   let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.into()]).unwrap();g.allow_asset_sources(&s,grants).unwrap();g.allow_creative(&s,&[comp.into()],Resources::new(root,Default::default()).unwrap(),false).unwrap();
   let mut x=ReadOnlyServer::with_grant(s,g,"headlessCreative").unwrap();rpc(&mut x,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"r63-placement-scope","version":"1"},"capabilities":{}}));x.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);x
 }
 fn invoke(s:&mut ReadOnlyServer,n:&str,args:Value,p:Option<u64>,err:bool)->Value{let c=call(s,"aetherflow.session",json!({}),false);let mut a=json!({"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":args});if let Some(p)=p{a["previewId"]=json!(p);}call(s,n,a,err)}
 let(d,src)=af::starter::default_cube().unwrap();let mut d=d;let comp=d.composition().id.clone();
 let mut w=wf::new_workflow("native-target","Actual separate live target");
 let n=wf::new_node(&w,"curve_profile_2d");let profile=n.id.clone();let profile_asset=n.item.clone().unwrap();w.nodes.push(n);
 let n=wf::new_node(&w,"fill_profile");let fill=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&fill,0,Some(wf::Link{node:profile,port:"Profile".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:fill,port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(d,target)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();let(mut d,owner)=af::mograph3d::create(&d,&src).unwrap();
 let stage=layer(&d,&owner).modifiers[1].id.clone();assert!(!d.composition().layers.iter().any(|l|l.source.as_deref()==Some(&profile_asset)));
 let root=std::env::temp_dir().join(format!("mcp-host-scope-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();let path=root.join("density.png");image::GrayImage::from_pixel(16,16,image::Luma([255])).save(&path).unwrap();
 d.assets.push(af::media::import(&path,&root,"host-density".into()).unwrap());af::editor::feature(&mut d,"project-items.v1");af::editor::feature(&mut d,"media-sources.v1");d.validate().unwrap();
 let actions=json!([{"action":"addNode","nodeKind":"object_layer","nodeId":"ctrl","position":[0,0]},{"action":"bindLayer","nodeId":"ctrl","layerId":owner},{"action":"configureInstances","nodeId":"ctrl","distributionId":stage,"distribution":{"kind":"surface","targetLayerId":target.layer,"placement":{"mode":"area","alignNormal":true},"densityMap":{"action":"set","assetId":"host-density"}},"copies":24}]);
 let operation=json!({"compositionId":comp,"operation":{"kind":"workflowEdit","edit":{"workflowId":"scope-test","createName":"Native scope test","actions":actions}}});
 for grants in [vec![],vec![profile_asset.clone()],vec!["host-density".into()]]{
   let mut x=server(&d,&comp,&grants,&root);invoke(&mut x,"creative.edit",operation.clone(),None,true);
 }
 let mut allowed=server(&d,&comp,&[profile_asset.clone(),"host-density".into()],&root);
 let r=invoke(&mut allowed,"creative.edit",operation,None,false);let p=r["previewId"].as_u64().unwrap();
 let graph=invoke(&mut allowed,"composition.inspect",json!({"compositionId":comp,"includeWorkflowContext":true}),Some(p),false);
 let w=graph["nativeWorkflows"].as_array().unwrap().iter().find(|w|w["id"]=="scope-test").unwrap();assert_eq!(w["nodes"][0]["objectLayer"],owner);assert_eq!(w["nodes"][0]["instanceControls"][0]["surfaceDensityMap"],"host-density");
 drop(allowed);std::fs::remove_dir_all(root).unwrap();
}
