use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},session::{Session,Command},workflows as wf};
use serde_json::{json,Value};
fn edit(actions:Vec<Value>,create:bool)->Edit{
 let mut v=json!({"workflowId":"actual-collection","actions":actions});
 if create {v["createName"]=json!("Actual native collection instances");}
 serde_json::from_value(v).unwrap()
}
fn add(id:&str,kind:&str)->Value{json!({"action":"addNode","nodeId":id,"nodeKind":kind,"position":[0,0]})}
fn bind(id:&str,layer:&str)->Value{json!({"action":"bindLayer","nodeId":id,"layerId":layer})}
fn wire(from:&str,port:&str,to:&str,input:&str)->Value{json!({"action":"connect","fromNode":from,"fromPort":port,"toNode":to,"toInput":input})}
fn actual_edit(a:&str,b:&str)->Edit{
 edit(vec![add("first","object_layer"),bind("first",a),add("second","object_layer"),bind("second",b),
 add("bucket","geometry_collection"),json!({"action":"configureCollection","nodeId":"bucket","socketCount":5}),
 wire("first","Geometry","bucket","Geometry A"),wire("second","Geometry","bucket","Geometry E"),
 add("inst","instance_source"),json!({"action":"configureInstanceCollections","nodeId":"inst","enabled":true,"seeds":{"geometry":19,"material":21,"geometrySelection":"sequential","materialSelection":"random"}}),
 wire("bucket","Geometry Collection","inst","Geometry Collection")],true)
}
#[test]
fn native_mcp_geometry_collection_creates_one_controller_and_preserves_sources(){
 let (d,a)=af::starter::default_cube().unwrap();
 let (d,b)=af::primitives::add(&d,"sphere").unwrap();
 let comp=d.composition().id.clone();
 let a_asset=d.composition().layers.iter().find(|l|l.id==a).unwrap().source.clone().unwrap();
 let b_asset=d.composition().layers.iter().find(|l|l.id==b).unwrap().source.clone().unwrap();
 let e=actual_edit(&a,&b);assert!(workflow::check_scope(&d,&comp,&e,&|id|id!=b_asset).is_err());
 let readable=|_:&str|true;
 workflow::check_scope(&d,&comp,&e,&readable).unwrap();
 let mut s=Session::new(d.clone()).unwrap();let rev=s.revision();
 s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 let created=s.document().clone();
 assert_eq!(created.composition().layers.len(),d.composition().layers.len()+1);
 for id in [&a,&b] {assert_eq!(created.composition().layers.iter().find(|l|l.id==*id),d.composition().layers.iter().find(|l|l.id==*id));}
 let book=wf::read(&created).unwrap();let w=book.workflows.iter().find(|w|w.id=="actual-collection").unwrap();
 let n=w.nodes.iter().find(|n|n.id=="inst").unwrap();assert!(af::mograph_instance_source::is_node(n));assert!(n.inputs[0].is_none());
 let owner=n.object_layer.clone().unwrap();let l=created.composition().layers.iter().find(|l|l.id==owner).unwrap();assert!(af::mograph3d::generator(l));
 let control=l.modifiers.iter().find(|m|af::mograph::is_distribution(m)).unwrap().id.clone();
 let matrix=edit(vec![json!({"action":"configureInstances","nodeId":"inst","distributionId":control,"distribution":{"kind":"matrix","rows":2,"spacing":[17,19,0]},"copies":3})],false);
 workflow::check_scope(&created,&comp,&matrix,&readable).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(matrix)}]).unwrap();
 let after=s.document().clone();assert_eq!(after.composition().layers.len(),created.composition().layers.len());
 let t=Time::new(0,1).unwrap();let p=af::mograph3d::plan(&after,&owner,t,af::parenting3d::IDENTITY).unwrap();let r=af::mograph_collections::owner(&after,&owner,t).unwrap().unwrap();
 assert_eq!(p.placements.len(),6);for (i,p) in p.placements.iter().enumerate(){assert_eq!(&r.source(&p.identity,p.ordinal).unwrap().id,if i%2==0{&a}else{&b});}
 let context=workflow::inspect(&after,&comp,&readable).unwrap();assert!(context.to_string().contains("collectionSeeds"));
 assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
 let bad=edit(vec![json!({"action":"configureCollection","nodeId":"bucket","socketCount":4})],false);
 let rev=s.revision();assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(bad)}]).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&after);
 let wrong=edit(vec![wire("bucket","Geometry Collection","inst","Geometry")],false);
 assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(wrong)}]).is_err());assert_eq!(s.document(),&after);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&created);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 assert!(d.assets.iter().any(|asset|asset.id==a_asset));
}

#[test]
#[ignore="exclusive native GPU lease, actual MCP geometry and material Collection"]
fn actual_native_mcp_geometry_material_collection_gpu(){
 let mut base=af::editor::blank();base.composition_mut().width=240;base.composition_mut().height=180;base.composition_mut().layers[0].visible=false;
 let (d,a)=af::primitives::add(&base,"cube").unwrap();let (mut d,b)=af::primitives::add(&d,"sphere").unwrap();
 for id in [&a,&b]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();l.visible=false;let p=l.object_transform.as_mut().unwrap();p.position=[45.,45.,0.];p.rotation=[15.,20.,0.];p.scale=[0.17;3];}
 let comp=d.composition().id.clone();let mut e=actual_edit(&a,&b);
 let actions=vec![add("materials","material_collection"),add("red","material"),add("green","material"),
  json!({"action":"configure","nodeId":"red","material":{"color":[0.95,0.04,0.02],"metallic":0,"roughness":0.7}}),
  json!({"action":"configure","nodeId":"green","material":{"color":[0.02,0.9,0.04],"metallic":0,"roughness":0.7}}),
  wire("red","Material","materials","Material A"),wire("green","Material","materials","Material B"),
  wire("materials","Material Collection","inst","Material Collection"),
  json!({"action":"configureInstanceCollections","nodeId":"inst","enabled":true,"seeds":{"geometry":19,"material":21,"geometrySelection":"sequential","materialSelection":"sequential"}})];
 e.actions.extend(serde_json::from_value::<Vec<workflow::Action>>(json!(actions)).unwrap());
 let readable=|_:&str|true;workflow::check_scope(&d,&comp,&e,&readable).unwrap();
 let mut s=Session::new(d).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 let created=s.document().clone();let book=wf::read(&created).unwrap();let owner=book.workflows.iter().find(|w|w.id=="actual-collection").unwrap().nodes.iter().find(|n|n.id=="inst").unwrap().object_layer.clone().unwrap();
 let l=created.composition().layers.iter().find(|l|l.id==owner).unwrap();let control=l.modifiers.iter().find(|m|af::mograph::is_distribution(m)).unwrap().id.clone();
 let e=edit(vec![json!({"action":"configureInstances","nodeId":"inst","distributionId":control,"distribution":{"kind":"matrix","rows":2,"spacing":[65,65,0]},"copies":3})],false);
 workflow::check_scope(&created,&comp,&e,&readable).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 let before=s.document().clone();let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let first=gpu(&before);let red=first.pixels.iter().filter(|p|p[3]>0.5&&p[0]>1.5*p[1]).count();let green=first.pixels.iter().filter(|p|p[3]>0.5&&p[1]>1.5*p[0]).count();assert!(red>20&&green>20,"native material collection red {red}, green {green}");
 let swap=edit(vec![json!({"action":"disconnect","toNode":"materials","toInput":"Material A"}),json!({"action":"disconnect","toNode":"materials","toInput":"Material B"}),wire("green","Material","materials","Material A"),wire("red","Material","materials","Material B")],false);
 workflow::check_scope(&before,&comp,&swap,&readable).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(swap)}]).unwrap();
 let second=gpu(s.document());assert_ne!(first.pixels,second.pixels);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);assert_eq!(gpu(s.document()).pixels,first.pixels);
 let swap_geo=edit(vec![json!({"action":"disconnect","toNode":"bucket","toInput":"Geometry A"}),json!({"action":"disconnect","toNode":"bucket","toInput":"Geometry E"}),wire("second","Geometry","bucket","Geometry A"),wire("first","Geometry","bucket","Geometry E")],false);
 workflow::check_scope(&before,&comp,&swap_geo,&readable).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(swap_geo)}]).unwrap();
 assert_ne!(gpu(s.document()).pixels,first.pixels);
 s.undo(s.revision()).unwrap();assert_eq!(gpu(s.document()).pixels,first.pixels);
 eprintln!("actual native MCP geometry and material swaps; red {red} green {green}, exact Undo restore");
}
