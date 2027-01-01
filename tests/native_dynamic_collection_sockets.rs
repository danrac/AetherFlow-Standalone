use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,mograph_collections::{self as c,Selection},session::{Session,Command}};
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn chosen(d:&Document,owner:&str)->Vec<(String,String,[f64;3])>{
 let t=Time::new(0,1).unwrap();let r=c::owner(d,owner,t).unwrap().unwrap();let p=af::mograph3d::plan(d,owner,t,af::parenting3d::IDENTITY).unwrap();
 p.placements.iter().map(|p|{let(id,s)=r.material_choice(&p.identity,p.ordinal).unwrap();(p.identity.clone(),id.into(),s.color)}).collect()
}
#[test]
fn five_materials_actual_native_sequential_order_random_empty_expansion_and_atomic_shrink(){
 let(mut d,source)=af::primitives::add(&af::editor::blank(),"cube").unwrap();
 let mut w=wf::new_workflow("five-materials-native","Five actual Material providers");
 let mut node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut node,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut node,Some(&source)).unwrap();let source=node.id.clone();w.nodes.push(node);
 let bucket=add(&mut w,"material_collection");c::resize(n(&mut w,&bucket),5).unwrap();
 let colors=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.],[1.,1.,0.],[1.,0.,1.]];
 let mut materials=vec![];
 for(i,label)in ["Z first","A second","C third","B fourth","F fifth"].into_iter().enumerate(){
    let id=add(&mut w,"material");let node=n(&mut w,&id);node.name=label.into();let s=node.material.as_mut().unwrap();s.enabled=true;s.color=colors[i];
    edge(&d,&mut w,&bucket,i,&id,"Material");materials.push(id);
 }
 assert_eq!(wf::inputs(n(&mut w,&bucket))[4],"Material E");
 let inst=add(&mut w,"instance_source");edge(&d,&mut w,&inst,0,&source,"Geometry");c::expose(n(&mut w,&inst),true).unwrap();n(&mut w,&inst).collection_seeds.as_mut().unwrap().material_selection=Selection::Sequential;
 let i=wf::inputs(n(&mut w,&inst)).iter().position(|p|*p=="Material Collection").unwrap();edge(&d,&mut w,&inst,i,&bucket,"Material Collection");store(&mut d,&w);
 let mut w=wf::read(&d).unwrap().workflows.remove(0);let owner=n(&mut w,&inst).object_layer.clone().unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=12;d.validate().unwrap();
 assert!(d.required_features.iter().any(|f|f==c::EXPANDED_FEATURE));let seq=chosen(&d,&owner);assert_eq!(seq.len(),12);
 for(i,(_,_,s)) in seq.iter().enumerate(){assert_eq!(*s,colors[i%5]);}
 n(&mut w,&materials[0]).name="A renamed".into();n(&mut w,&materials[1]).name="Z renamed".into();store(&mut d,&w);assert_eq!(seq,chosen(&d,&owner));
 let before=n(&mut w,&bucket).clone();assert!(c::resize(n(&mut w,&bucket),4).is_err());assert_eq!(*n(&mut w,&bucket),before);
 n(&mut w,&inst).collection_seeds.as_mut().unwrap().material_selection=Selection::Random;n(&mut w,&inst).collection_seeds.as_mut().unwrap().material=321;
 store(&mut d,&w);let random=chosen(&d,&owner);let initial=d.clone();c::resize(n(&mut w,&bucket),8).unwrap();assert_eq!(wf::inputs(n(&mut w,&bucket))[7],"Material H");store(&mut d,&w);assert_eq!(random,chosen(&d,&owner));assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut missing=d.clone();missing.required_features.retain(|f|f!=c::EXPANDED_FEATURE);assert!(missing.validate().is_err());
 let mut session=Session::new(initial.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&initial);
}
