use aetherflow_headless as af;
use af::{document::{Document,Layer,Time},mograph::{self,Field,InstanceChain,InstanceEdge,InstanceTarget,Node,Source},modifiers::{self,Modifier},editor,session::{Command,Session},parenting3d as mat};
fn time()->Time{Time::new(1,2).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn layer_mut<'a>(d:&'a mut Document,id:&str)->&'a mut Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn fixture()->(Document,String){
 let mut d=editor::blank();let c=d.composition_mut();c.width=160;c.height=96;
 let src=&mut c.layers[0];src.visible=false;src.size=[12.,10.];src.position=[30.,25.];src.color_linear=[1.,0.25,0.1,1.];
 let source=src.id.clone();let owner=mograph::create(&mut d,Source::Layer(source)).unwrap();let l=layer_mut(&mut d,&owner);l.modifiers[1].values.insert("x".into(),25.);
 let mut transform=Modifier::new("transform","turn".into());transform.values.insert("rotation".into(),30.);transform.values.insert("scale".into(),1.2);
 let mut drift=Modifier::new("drift","drift".into());drift.values.insert("x".into(),14.);drift.values.insert("y".into(),8.);
 let mut field=Modifier::new("field","sphere".into());field.node=Some(Node::Field(Field::Spherical));field.values.insert("x".into(),80.);field.values.insert("y".into(),20.);field.values.insert("extent".into(),80.);
 transform.field_id=Some("sphere".into());l.modifiers.extend([transform,drift,field]);d.validate().unwrap();(d,owner)
}
fn store(d:&mut Document,id:&str,chain:InstanceChain){layer_mut(d,id).modifiers[0].instance_chain=Some(chain);editor::feature(d,mograph::INSTANCE_CHAIN_FEATURE);}
fn chain(d:&Document,id:&str)->InstanceChain{mograph::explicit_chain(layer(d,id)).cloned().unwrap_or_else(||InstanceChain::legacy(&layer(d,id).modifiers).unwrap())}
fn edge(from:&str,to:&str)->InstanceEdge{InstanceEdge{from:from.into(),target:if to=="output"{InstanceTarget::Output}else{InstanceTarget::Stage(to.into())}}}
fn names(d:&Document,id:&str)->Option<Vec<String>>{mograph::execution_stages(layer(d,id)).unwrap().map(|m|m.iter().map(|x|x.id.clone()).collect())}
#[test]
fn legacy_migration_exact_native_matrices_pixels_names_and_reopen(){
 let(d,id)=fixture();let legacy=d.serialize().unwrap();assert!(!String::from_utf8_lossy(&legacy).contains("instanceChain"));
 let mut e=d.clone();let c=chain(&d,&id);store(&mut e,&id,c);e.validate().unwrap();
 assert_eq!(names(&e,&id),names(&d,&id));assert_eq!(modifiers::instances(layer(&d,&id),time(),[30.,25.]).unwrap(),modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap());
 let a=modifiers::expand(&d,time()).unwrap();let b=modifiers::expand(&e,time()).unwrap();assert_eq!(a.composition(),b.composition(),"exact generated identities and transforms");
 assert_eq!(af::render::at_time(&d,time()).unwrap().pixels,af::render::at_time(&e,time()).unwrap().pixels);assert_eq!(d.serialize().unwrap(),legacy);
 let path=std::env::temp_dir().join(format!("mograph-instance-chain-{}.afp",uuid::Uuid::new_v4()));
 af::storage::SaveTarget::new(path.clone()).unwrap().save(&e,af::storage::Fault::None).unwrap();assert_eq!(af::storage::open(&path).unwrap(),e);std::fs::remove_file(path).unwrap();
 let mut missing=e.clone();missing.required_features.retain(|f|f!=mograph::INSTANCE_CHAIN_FEATURE);assert!(missing.validate().is_err());
}
#[test]
fn disconnect_retains_stages_zero_output_reconnect_insert_reorder_undo(){
 let(d,id)=fixture();let mut e=d.clone();let original_stack=layer(&d,&id).modifiers.clone();let mut c=chain(&e,&id);
 c.disconnect(&edge("array-1","turn")).unwrap();store(&mut e,&id,c.clone());e.validate().unwrap();
 assert_eq!(names(&e,&id),None);assert!(modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap().is_empty());
 let expanded=modifiers::expand(&e,time()).unwrap();assert!(!expanded.composition().layers.iter().any(|l|l.id==id));
 assert_eq!(layer(&e,&id).modifiers[1..],original_stack[1..]);
 c.connect(&layer(&e,&id).modifiers,"input",InstanceTarget::Output).unwrap();store(&mut e,&id,c.clone());e.validate().unwrap();
 assert_eq!(names(&e,&id),Some(vec![]));assert_eq!(modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap().len(),1);
 c.insert(&layer(&e,&id).modifiers,"array-1",&edge("input","output")).unwrap();
 c.insert(&layer(&e,&id).modifiers,"turn",&edge("array-1","output")).unwrap();
 c.insert(&layer(&e,&id).modifiers,"drift",&edge("turn","output")).unwrap();store(&mut e,&id,c.clone());e.validate().unwrap();
 let baseline=modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap();assert_eq!(names(&e,&id),Some(vec!["array-1".into(),"turn".into(),"drift".into()]));
 c.insert(&layer(&e,&id).modifiers,"drift",&edge("input","array-1")).unwrap();store(&mut e,&id,c);e.validate().unwrap();
 assert_eq!(names(&e,&id),Some(vec!["drift".into(),"array-1".into(),"turn".into()]));assert_ne!(baseline,modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap());assert_eq!(layer(&e,&id).modifiers[1..],original_stack[1..]);
 let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:e.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.snapshot().document,d);s.redo(s.revision()).unwrap();assert_eq!(s.snapshot().document,e);
}
#[test]
fn detached_cycle_wrong_type_and_budget_guard_refuse(){
 let(d,id)=fixture();let stack=&layer(&d,&id).modifiers;let mut c=chain(&d,&id);
 let before=c.clone();assert!(c.connect(stack,"sphere",InstanceTarget::Stage("turn".into())).is_err());assert_eq!(c,before);
 assert!(c.connect(stack,"turn",InstanceTarget::Stage("input".into())).is_err());assert_eq!(c,before);
 let mut cycle=InstanceChain::default();cycle.links.insert("turn".into(),"drift".into());cycle.links.insert("drift".into(),"turn".into());assert!(cycle.validate(stack).is_err());
 let mut e=d.clone();let mut c=chain(&e,&id);c.disconnect(&edge("drift","output")).unwrap();store(&mut e,&id,c.clone());
 {let l=layer_mut(&mut e,&id);l.modifiers[1].copies=64;let mut a=Modifier::new("array","large".into());a.copies=64;l.modifiers.push(a);}
 e.validate().unwrap();assert!(modifiers::instances(layer(&e,&id),time(),[30.,25.]).unwrap().is_empty());
 c.connect(&layer(&e,&id).modifiers,"drift",InstanceTarget::Stage("large".into())).unwrap();c.connect(&layer(&e,&id).modifiers,"large",InstanceTarget::Output).unwrap();store(&mut e,&id,c);assert!(e.validate().is_err());
}
#[test]
fn native_3d_zero_output_and_exact_reconnect_preserves_renderer_placements(){
 let(d,cube)=af::starter::default_cube().unwrap();let(mut d,id)=af::mograph3d::create(&d,&cube).unwrap();
 let mut m=Modifier::new("transform","move".into());m.values.insert("x".into(),30.);m.values.insert("z".into(),25.);layer_mut(&mut d,&id).modifiers.push(m);d.validate().unwrap();
 let legacy=af::mograph3d::plan(&d,&id,time(),mat::IDENTITY).unwrap();let legacy_world=legacy.placements.iter().map(|p|(p.world,p.identity.clone())).collect::<Vec<_>>();
 let mut e=d.clone();let mut c=chain(&d,&id);store(&mut e,&id,c.clone());e.validate().unwrap();
 let exact=af::mograph3d::plan(&e,&id,time(),mat::IDENTITY).unwrap();assert_eq!(exact.placements.iter().map(|p|(p.world,p.identity.clone())).collect::<Vec<_>>(),legacy_world);
 c.disconnect(&edge("move","output")).unwrap();store(&mut e,&id,c.clone());e.validate().unwrap();assert!(af::mograph3d::plan(&e,&id,time(),mat::IDENTITY).unwrap().placements.is_empty());
 c.connect(&layer(&e,&id).modifiers,"move",InstanceTarget::Output).unwrap();store(&mut e,&id,c);e.validate().unwrap();
 let again=af::mograph3d::plan(&e,&id,time(),mat::IDENTITY).unwrap();assert_eq!(again.placements.iter().map(|p|(p.world,p.identity.clone())).collect::<Vec<_>>(),legacy_world);
}
