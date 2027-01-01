//! Merge gate only: requires the independently combined native Boolean and
//! Remesh commits; not linked against the Remesh-only artifact.
use aetherflow_headless as af;
use af::{boolean_geometry::{self as bg,Operation,Operand},document::{Document,Time},geometry::{self,Geometry},modeling_nodes as m,primitives,remesh_geometry as rm,session::{Session,Command},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn volume(e:&geometry::Evaluated)->f64{e.mesh.1.iter().map(|f|{let[a,b,c]=f.map(|i|e.mesh.0[i].map(f64::from));(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.}).sum()}
#[test]fn actual_connected_boolean_then_remesh_native_graph_reopen(){
 let(d,l1)=primitives::add(&af::editor::blank(),"cube").unwrap();let(mut d,l2)=primitives::add(&d,"cube").unwrap();let source=|id:&str|d.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();let(a,b)=(source(&l1),source(&l2));let h=d.assets.iter().find(|i|i.id==a).unwrap().size[0].min(d.assets.iter().find(|i|i.id==a).unwrap().size[1])*0.32;let mut settings=bg::Settings::default();settings.operation=Operation::Union;settings.b.translation=[h/2.,h/4.,0.];
 let original=Geometry::Boolean(bg::Recipe{a:Operand::Asset(a.clone()),b:Operand::Asset(b.clone()),settings:settings.clone(),extras:vec![]});let csg=geometry::evaluate(&d,&original,t()).unwrap();let rebuilt=geometry::evaluate(&d,&Geometry::Remesh(rm::Recipe{source:Box::new(original.clone()),resolution:16}),t()).unwrap();assert_ne!(*rebuilt.mesh,*csg.mesh);assert!((volume(&rebuilt)/volume(&csg)-1.).abs()<0.2);
 let mut w=wf::new_workflow("boolean-then-remesh","Native Boolean then Remesh");w.width=256;w.height=256;let mut nodes=vec![];for asset in [&a,&b]{let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,asset).unwrap();nodes.push(n.id.clone());w.nodes.push(n);}let mut n=wf::new_node(&w,"boolean_geometry");n.modeling=Some(m::Settings::Boolean{settings});let bid=n.id.clone();w.nodes.push(n);for(i,source)in nodes.into_iter().enumerate(){wf::connect_in_document(&d,&mut w,&bid,i,Some(wf::Link{node:source,port:"Geometry".into()})).unwrap();}
 let mut n=wf::new_node(&w,"remesh");n.modeling=Some(m::Settings::Remesh{resolution:16});let rid=n.id.clone();w.nodes.push(n);wf::connect_in_document(&d,&mut w,&rid,0,Some(wf::Link{node:bid,port:"Geometry".into()})).unwrap();let mut n=wf::new_node(&w,"material");n.material.as_mut().unwrap().color=[0.2,0.7,0.1];let mid=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"set_material");let sid=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:rid.clone(),port:"Geometry".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&sid,1,Some(wf::Link{node:mid.clone(),port:"Material".into()})).unwrap();
 let n=wf::new_node(&w,"geometry_output");let oid=n.id.clone();w.nodes.push(n);wf::connect_in_document(&d,&mut w,&oid,0,Some(wf::Link{node:sid.clone(),port:"Geometry".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.clone();let(built,_)=wf::build(&d,&w,&oid).unwrap();assert_eq!(d,before);assert!(built.required_features.contains(&bg::FEATURE.to_owned()));assert!(built.required_features.contains(&rm::FEATURE.to_owned()));let asset=built.assets.iter().find(|a|matches!(geometry::recipe(a),Some(Geometry::Remesh(_)))).unwrap();let g=geometry::recipe(asset).unwrap();assert!(matches!(g,Geometry::Remesh(r) if matches!(&*r.source,Geometry::Boolean(_))));assert_eq!(*primitives::source_geometry_at(&built,asset,t()).unwrap(),*rebuilt.mesh);let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(reopened,built);let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:built.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 // Integrated R60 owner route must create one actual live mesh in the current composition.
 let (mut same,owner)=af::live_geometry_output::create(&d,&w.id,&oid).unwrap();
 assert_eq!(same.compositions.len(),d.compositions.len());
 let shader=same.composition().layers.iter().find(|l|l.id==owner.layer).unwrap().material.clone().unwrap();
 assert_eq!(af::lighting::surface(&same,&owner.layer).unwrap().color,[0.2,0.7,0.1]);
 assert!(same.required_features.contains(&af::geometry_material::FEATURE.to_owned()));

 assert_eq!(same.composition().layers.len(),d.composition().layers.len()+1);
 assert_eq!(af::live_geometry_output::create(&same,&w.id,&oid).unwrap().0,same);
 let live_asset=same.assets.iter().find(|a|a.id==owner.asset).unwrap();assert_eq!(*primitives::source_geometry_at(&same,live_asset,t()).unwrap(),*rebuilt.mesh);
 let mut changed=w.clone();changed.nodes.iter_mut().find(|n|n.id==rid).unwrap().modeling=Some(m::Settings::Remesh{resolution:20});
 let mut book=wf::read(&same).unwrap();book.workflows[0]=changed;wf::store(&mut same,&book).unwrap();
 assert_eq!(af::live_geometry_output::owner(&same,&w.id,&oid),Some(owner.clone()));
 assert_ne!(*primitives::source_geometry_at(&same,same.assets.iter().find(|a|a.id==owner.asset).unwrap(),t()).unwrap(),*rebuilt.mesh);
 let mut book=wf::read(&same).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().color=[0.8,0.2,0.1];wf::store(&mut same,&book).unwrap();
 assert_eq!(same.composition().layers.iter().find(|l|l.id==owner.layer).unwrap().material.as_ref(),Some(&shader));
 assert_eq!(af::lighting::surface(&same,&owner.layer).unwrap().color,[0.8,0.2,0.1]);
 let (instanced,controller)=af::mograph3d::create(&same,&owner.layer).unwrap();
 assert_eq!(af::mograph3d::plan(&instanced,&controller,t(),af::parenting3d::IDENTITY).unwrap().source_item,owner.asset);
 assert_eq!(af::mograph3d::plan(&instanced,&controller,t(),af::parenting3d::IDENTITY).unwrap().source_layer.material.as_ref(),Some(&shader));

 assert_eq!(Document::parse(&instanced.serialize().unwrap()).unwrap(),instanced);
 let mut disconnect=original;if let Geometry::Boolean(r)=&mut disconnect{r.settings.b.translation=[3.*h,0.,0.];}assert!(geometry::evaluate(&d,&Geometry::Remesh(rm::Recipe{source:Box::new(disconnect),resolution:16}),t()).is_err(),"first Remesh release explicitly refuses disconnected CSG shell");
}
