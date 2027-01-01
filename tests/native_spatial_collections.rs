use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,editor,primitives,mograph_collections::{self as collection,Selection,Seeds},session::{Session,Command}};
use std::collections::BTreeSet;
fn t(s:i64)->Time{Time::new(s,1).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn lm<'a>(d:&'a mut Document,id:&str)->&'a mut af::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn obj(d:&Document,w:&mut wf::Workflow,id:&str)->String{
    let mut n=wf::new_node(w,"object_layer");wf::bind(d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(d,&mut n,Some(id)).unwrap();let id=n.id.clone();w.nodes.push(n);id
}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn fixture()->(Document,Vec<String>){
    let mut base=editor::blank();base.composition_mut().width=320;base.composition_mut().height=240;base.composition_mut().layers[0].visible=false;
    let(d,a)=primitives::add(&base,"cube").unwrap();let(mut d,b)=primitives::add(&d,"sphere").unwrap();
    for id in [&a,&b]{let l=lm(&mut d,id);l.visible=false;let v=l.object_transform.as_mut().unwrap();v.position=[40.,80.,0.];v.scale=[0.09;3];v.rotation=[0.;3];}
    let mut w=wf::new_workflow("actual-collections","Native Instancing");
    let sa=obj(&d,&mut w,&a);let sb=obj(&d,&mut w,&b);
    let geo=add(&mut w,"geometry_collection");let mat=add(&mut w,"material_collection");
    for (i,s) in [sa,sb].iter().enumerate(){
        edge(&d,&mut w,&geo,i,s,"Geometry");
        let m=add(&mut w,"material");let surf=node(&mut w,&m).material.as_mut().unwrap();surf.enabled=true;surf.color=if i==0{[1.,0.,0.]}else{[0.,1.,0.]};
        edge(&d,&mut w,&mat,i,&m,"Material");
    }
    let mut instances=vec![];
    for seed in [123,456]{
        let inst=add(&mut w,"instance_source");collection::expose(node(&mut w,&inst),true).unwrap();
        node(&mut w,&inst).collection_seeds=Some(Seeds{geometry:seed,material:seed+1,..Default::default()});
        let i=wf::inputs(node(&mut w,&inst)).iter().position(|p|*p=="Geometry Collection").unwrap();
        edge(&d,&mut w,&inst,i,&geo,"Geometry Collection");edge(&d,&mut w,&inst,i+1,&mat,"Material Collection");instances.push(inst);
    }
    store(&mut d,&w);let w=wf::read(&d).unwrap().workflows.remove(0);
    let owners=instances.iter().map(|id|w.nodes.iter().find(|n|n.id==*id).unwrap().object_layer.clone().unwrap()).collect::<Vec<_>>();
    for (i,id) in owners.iter().enumerate(){let l=lm(&mut d,id);l.modifiers[1].copies=8;l.modifiers[1].values.insert("x".into(),32.);l.object_transform.as_mut().unwrap().position=[0.,i as f64*85.,0.];}
    d.validate().unwrap();(d,owners)
}
fn choices(d:&Document,owner:&str,time:Time)->Vec<(String,String,[f64;3])>{
    let c=collection::owner(d,owner,time).unwrap().unwrap();
    let p=af::mograph3d::plan(d,owner,time,af::parenting3d::IDENTITY).unwrap();
    p.placements.iter().map(|p|(p.identity.clone(),c.source(&p.identity,p.ordinal).unwrap().id.clone(),c.material(&p.identity,p.ordinal).unwrap().color)).collect()
}
#[test]
fn native_two_reusable_collections_random_sequence_anchor_reopen(){
    let(d,owners)=fixture();let a=choices(&d,&owners[0],t(0));let b=choices(&d,&owners[1],t(0));
    assert_eq!(a.len(),8);assert_eq!(a.iter().map(|r|&r.1).collect::<BTreeSet<_>>().len(),2);
    assert_ne!(a.iter().map(|r|&r.1).collect::<Vec<_>>(),b.iter().map(|r|&r.1).collect::<Vec<_>>());
    assert_eq!(a,choices(&d,&owners[0],t(1)));
    let mut reorder=d.clone();let mut w=wf::read(&reorder).unwrap().workflows.remove(0);for n in &mut w.nodes{if collection::collection(n){n.inputs.swap(0,1);}}
    store(&mut reorder,&w);assert_eq!(a,choices(&reorder,&owners[0],t(0)));
    assert_eq!(af::mograph::source(layer(&d,&owners[0])),af::mograph::source(layer(&reorder,&owners[0])));
    for n in &mut w.nodes{if let Some(seeds)=n.collection_seeds.as_mut(){seeds.geometry_selection=Selection::Sequential;seeds.material_selection=Selection::Sequential;}}
    store(&mut reorder,&w);let seq=choices(&reorder,&owners[0],t(0));
    for (i,item) in seq.iter().enumerate(){assert_eq!(&item.1,&seq[i%2].1);assert_eq!(item.2,seq[i%2].2);}
    assert_ne!(seq[0].1,seq[1].1);assert_ne!(seq[0].2,seq[1].2);assert_eq!(d.composition().layers.len(),reorder.composition().layers.len());
    assert_eq!(Document::parse(&reorder.serialize().unwrap()).unwrap(),reorder);
    let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:reorder}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}
#[test]
fn native_group_motion_changes_actual_selection_geometry_without_reroll(){
    let(mut d,owners)=fixture();let mut w=wf::read(&d).unwrap().workflows.remove(0);
    let geo=w.nodes.iter().find(|n|n.kind=="geometry_collection").unwrap().id.clone();
    let group=add(&mut w,af::mograph_collection_transform::THREE);edge(&d,&mut w,&group,0,&geo,"Geometry Collection");
    let motion=add(&mut w,"animation_linear");let m=node(&mut w,&motion).motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=30.;edge(&d,&mut w,&group,1,&motion,"Motion");
    let settings=node(&mut w,&group).collection_spatial_transform.as_mut().unwrap();settings.scale=[2.,1.,1.];
    let consumers=w.nodes.iter().filter(|n|n.collection_seeds.is_some()).map(|n|n.id.clone()).collect::<Vec<_>>();
    for id in consumers{let i=wf::inputs(node(&mut w,&id)).iter().position(|p|*p=="Geometry Collection").unwrap();edge(&d,&mut w,&id,i,&group,"Geometry Collection");}
    store(&mut d,&w);
    for owner in owners{
        let a=choices(&d,&owner,t(0));assert_eq!(a,choices(&d,&owner,t(1)));
        let l=layer(&d,&owner);let (p,e,_)=af::scene3d::selection_geometry(&d,l,t(0)).unwrap();let(q,f,_)=af::scene3d::selection_geometry(&d,l,t(1)).unwrap();
        assert_eq!(e,f);assert!(!p.is_empty());assert_eq!(p.len(),q.len());
        for (p,q) in p.iter().zip(q){assert!((q[0]-p[0]-30.).abs()<1e-8);assert!((q[1]-p[1]).abs()<1e-8);assert!((q[2]-p[2]).abs()<1e-8);}
    }
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
fn native_2d_collection_expands_real_artwork_without_hidden_authored_layers(){
    let mut d=editor::demo();
    let colors=d.composition().layers.iter().map(|l|(l.id.clone(),l.color_linear)).collect::<std::collections::BTreeMap<_,_>>();
    let mut w=wf::new_workflow("actual-2d-collections","Native 2D Object Collection");
    let a=obj(&d,&mut w,"solid-blue");let b=obj(&d,&mut w,"solid-red");let bucket=add(&mut w,"object_collection");
    edge(&d,&mut w,&bucket,0,&a,"Layer");edge(&d,&mut w,&bucket,1,&b,"Layer");
    let inst=add(&mut w,"instance_source");af::mograph_instance_2d::set_domain(node(&mut w,&inst),false).unwrap();
    collection::expose(node(&mut w,&inst),true).unwrap();node(&mut w,&inst).collection_seeds.as_mut().unwrap().geometry_selection=Selection::Sequential;
    edge(&d,&mut w,&inst,1,&bucket,"Object Collection");store(&mut d,&w);
    let w=wf::read(&d).unwrap().workflows.remove(0);let owner=w.nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
    lm(&mut d,&owner).modifiers[1].copies=6;d.validate().unwrap();
    let expanded=af::modifiers::expand(&d,t(0)).unwrap();let c=expanded.composition();let i=c.layer_order.iter().position(|id|id==&owner).unwrap();
    for(n,id) in c.layer_order[i..i+6].iter().enumerate(){assert_eq!(layer(&expanded,id).color_linear,colors[if n%2==0{"solid-blue"}else{"solid-red"}]);}
    assert_eq!(d.composition().layers.len(),3);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
#[ignore="Native GPU lease required"]
fn native_gpu_two_collection_actual_geometry_material_and_motion(){
    let(mut d,owners)=fixture();let mut w=wf::read(&d).unwrap().workflows.remove(0);
    for n in &mut w.nodes{if let Some(s)=n.collection_seeds.as_mut(){s.geometry_selection=Selection::Sequential;s.material_selection=Selection::Sequential;}}
    store(&mut d,&w);let gpu=|d:&Document,time:Time|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
    let a=gpu(&d,t(0));let reds=a.pixels.iter().filter(|p|p[3]>0.5&&p[0]>p[1]*1.3).count();let greens=a.pixels.iter().filter(|p|p[3]>0.5&&p[1]>p[0]*1.3).count();assert!(reds>20&&greens>20,"reds {reds}, greens {greens}");
    let original=d.clone();let geo=w.nodes.iter().find(|n|n.kind=="geometry_collection").unwrap().id.clone();let group=add(&mut w,af::mograph_collection_transform::THREE);
    edge(&d,&mut w,&group,0,&geo,"Geometry Collection");let motion=add(&mut w,"animation_linear");let m=node(&mut w,&motion).motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=18.;edge(&d,&mut w,&group,2,&motion,"Motion");
    let ids=w.nodes.iter().filter(|n|n.collection_seeds.is_some()).map(|n|n.id.clone()).collect::<Vec<_>>();
    for id in ids{let i=wf::inputs(node(&mut w,&id)).iter().position(|p|*p=="Geometry Collection").unwrap();edge(&d,&mut w,&id,i,&group,"Geometry Collection");}
    store(&mut d,&w);let b=gpu(&d,t(0));let c=gpu(&d,t(1));assert_eq!(a.pixels,b.pixels);assert_ne!(b.pixels,c.pixels);
    for id in owners{assert_eq!(choices(&d,&id,t(0)),choices(&d,&id,t(1)));}
    assert_eq!(gpu(&original,t(0)).pixels,a.pixels);eprintln!("actual collection native pixels red={reds}, green={greens}; animated group changes pixels with stable choices");
}

// Integration witness: collection choice uses the same native 2D radial placement
// ordinals, not a duplicate scene or the source's old array transforms.
#[test]
fn native_2d_radial_collection_keeps_sequential_artwork_and_ring_placement(){
    use af::mograph::{Node,RadialAxis};
    let mut d=editor::demo();
    let colors=d.composition().layers.iter().map(|l|(l.id.clone(),l.color_linear)).collect::<std::collections::BTreeMap<_,_>>();
    let mut w=wf::new_workflow("actual-2d-radial-collections","Native 2D Radial Collection");
    let a=obj(&d,&mut w,"solid-blue");let b=obj(&d,&mut w,"solid-red");let bucket=add(&mut w,"object_collection");
    edge(&d,&mut w,&bucket,0,&a,"Layer");edge(&d,&mut w,&bucket,1,&b,"Layer");
    let inst=add(&mut w,"instance_source");af::mograph_instance_2d::set_domain(node(&mut w,&inst),false).unwrap();
    collection::expose(node(&mut w,&inst),true).unwrap();node(&mut w,&inst).collection_seeds.as_mut().unwrap().geometry_selection=Selection::Sequential;
    edge(&d,&mut w,&inst,1,&bucket,"Object Collection");store(&mut d,&w);
    let w=wf::read(&d).unwrap().workflows.remove(0);let owner=w.nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
    editor::feature(&mut d,af::mograph::RADIAL_INSTANCE_FEATURE);editor::feature(&mut d,af::mograph::UNIFIED_INSTANCE_FEATURE);
    let m=&mut lm(&mut d,&owner).modifiers[1];m.kind="radial".into();m.node=Some(Node::Radial{axis:RadialAxis::Z,orient:false});m.copies=4;
    m.values.insert("radialRadius".into(),50.);m.values.insert("radialArc".into(),360.);m.values.insert("radialOffset".into(),0.);
    d.validate().unwrap();let l=layer(&d,&owner);
    let placements=af::modifiers::instances_in(Some(&d),l,t(0),[100.,100.]).unwrap();
    assert_eq!(placements.len(),4);
    for ((m,_),q) in placements.iter().zip([[150.,100.],[100.,150.],[50.,100.],[100.,50.]]){
       let p=af::parenting::point(*m,[100.,100.]);assert!(p.iter().zip(q).all(|(a,b)|(a-b).abs()<1e-8));
    }
    let expanded=af::modifiers::expand(&d,t(0)).unwrap();let c=expanded.composition();let i=c.layer_order.iter().position(|id|id==&owner).unwrap();
    for(n,id) in c.layer_order[i..i+4].iter().enumerate(){assert_eq!(layer(&expanded,id).color_linear,colors[if n%2==0{"solid-blue"}else{"solid-red"}]);}
    assert_eq!(d.composition().layers.len(),3);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
