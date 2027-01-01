use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,editor,primitives,mograph_collections as collection,modeling_nodes::Settings,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn lm<'a>(d:&'a mut Document,id:&str)->&'a mut af::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn obj(d:&Document,w:&mut wf::Workflow,id:&str)->String{let mut node=wf::new_node(w,"object_layer");wf::bind(d,&mut node,&d.composition().id).unwrap();wf::bind_object_layer(d,&mut node,Some(id)).unwrap();let out=node.id.clone();w.nodes.push(node);out}
fn fixture()->(Document,wf::Workflow,Vec<String>,String,String){
 let mut base=editor::blank();base.composition_mut().width=320;base.composition_mut().height=240;base.composition_mut().layers[0].visible=false;
 let(d,a)=primitives::add(&base,"cube").unwrap();let(mut d,b)=primitives::add(&d,"cube").unwrap();
 for id in [&a,&b]{let l=lm(&mut d,id);l.visible=false;let p=l.object_transform.as_mut().unwrap();p.position=[40.,65.,0.];p.rotation=[15.,20.,0.];p.scale=[0.15;3];}
 let mut w=wf::new_workflow("actual-modeled-collection","Native editable modeled provider");
 let raw=obj(&d,&mut w,&a);let root=obj(&d,&mut w,&b);let ext=add(&mut w,"extrude_face");let smooth=add(&mut w,"smooth_subdivision");
 edge(&d,&mut w,&ext,0,&root,"Geometry");edge(&d,&mut w,&smooth,0,&ext,"Geometry");
 let bucket=add(&mut w,"geometry_collection");edge(&d,&mut w,&bucket,0,&raw,"Geometry");edge(&d,&mut w,&bucket,1,&smooth,"Geometry");
 let mut ids=vec![];
 for _ in 0..2{let inst=add(&mut w,"instance_source");collection::expose(n(&mut w,&inst),true).unwrap();n(&mut w,&inst).collection_seeds.as_mut().unwrap().geometry_selection=collection::Selection::Sequential;
    let i=wf::inputs(n(&mut w,&inst)).iter().position(|p|*p=="Geometry Collection").unwrap();edge(&d,&mut w,&inst,i,&bucket,"Geometry Collection");ids.push(inst);
 }
 store(&mut d,&w).unwrap();let mut w=wf::read(&d).unwrap().workflows.remove(0);
 let owners=ids.iter().map(|id|n(&mut w,id).object_layer.clone().unwrap()).collect::<Vec<_>>();
 for(i,id)in owners.iter().enumerate(){let l=lm(&mut d,id);l.modifiers[1].copies=4;l.modifiers[1].values.insert("x".into(),66.);l.object_transform.as_mut().unwrap().position=[0.,i as f64*95.,0.];}
 d.validate().unwrap();(d,w,owners,ext,smooth)
}
fn asset<'a>(d:&'a Document,owner:&str)->Option<String>{
 let c=collection::owner(d,owner,t()).unwrap().unwrap();let p=af::mograph3d::plan(d,owner,t(),af::parenting3d::IDENTITY).unwrap();
 assert!(c.geometry_choice(&p.placements[0].identity,p.placements[0].ordinal).unwrap().1.is_none());
 c.geometry_choice(&p.placements[1].identity,p.placements[1].ordinal).unwrap().1.map(str::to_owned)
}
fn change(w:&mut wf::Workflow,ext:&str){
 match n(w,ext).modeling.as_mut().unwrap(){
  Settings::ExtrudeFace{amount,..}|Settings::ExtrudeCaps{amount,..}=>*amount+=22.,
  _=>panic!("expected native Extrude Face"),
 }
}
#[test]
fn native_modeled_provider_shares_one_actual_mesh_cache_live_and_undo(){
 let(d,mut w,owners,ext,smooth)=fixture();let id=asset(&d,&owners[0]).unwrap();assert_eq!(asset(&d,&owners[1]),Some(id.clone()));
 let source=d.assets.iter().find(|a|a.id==id).unwrap();let recipe=af::geometry::recipe(source).unwrap();let eval=af::geometry::evaluate(&d,recipe,t()).unwrap();
 let raw=af::primitives::source_geometry_at(&d,source,t()).unwrap();assert_eq!(raw.1.len(),320);
 assert_eq!(eval.uvs.len(),raw.1.len());assert!(eval.uvs.iter().all(Option::is_some));
 assert_eq!(eval.normals.len(),raw.1.len());assert!(eval.normals.iter().flatten().flatten().all(|v|v.is_finite()));
 assert_eq!(d.assets.iter().filter(|a|a.name.ends_with("Collection Geometry")).count(),1);
 let mut next=d.clone();change(&mut w,&ext);store(&mut next,&w).unwrap();assert_eq!(asset(&next,&owners[0]),Some(id.clone()));assert_eq!(asset(&next,&owners[1]),Some(id.clone()));
 let new=af::primitives::source_geometry_at(&next,next.assets.iter().find(|a|a.id==id).unwrap(),t()).unwrap();assert_ne!(raw,new);assert_eq!(d.composition().layers,next.composition().layers);assert_eq!(d.assets.len(),next.assets.len());
 let before=d.clone();let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:next.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
 assert_eq!(Document::parse(&next.serialize().unwrap()).unwrap(),next);
 let mut bypass=next.clone();n(&mut w,&ext).muted=true;n(&mut w,&smooth).muted=true;store(&mut bypass,&w).unwrap();assert_eq!(asset(&bypass,&owners[0]),None);
 n(&mut w,&ext).muted=false;n(&mut w,&smooth).muted=false;store(&mut bypass,&w).unwrap();assert_eq!(asset(&bypass,&owners[0]),Some(id.clone()));
 let bucket=w.nodes.iter().find(|n|n.kind=="geometry_collection").unwrap().id.clone();
 let count=bypass.assets.len();wf::connect_in_document(&bypass,&mut w,&bucket,1,None).unwrap();store(&mut bypass,&w).unwrap();assert_eq!(bypass.assets.len(),count);
 edge(&bypass,&mut w,&bucket,1,&smooth,"Geometry");store(&mut bypass,&w).unwrap();assert_eq!(asset(&bypass,&owners[0]),Some(id));assert_eq!(bypass.assets.len(),count,"disconnect/reconnect retains one native provider cache");
}
fn gpu(d:&Document)->af::render::Image{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im}
#[test]
#[ignore="Native GPU lease"]
fn native_modeled_collection_actual_geometry_change_and_restore(){
 let(mut d,mut w,owners,ext,_)=fixture();let original=d.clone();let a=gpu(&d);let id=asset(&d,&owners[0]).unwrap();change(&mut w,&ext);store(&mut d,&w).unwrap();let b=gpu(&d);assert_eq!(asset(&d,&owners[0]),Some(id));let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();assert!(delta>20,"actual modeled provider render delta {delta}");assert_eq!(gpu(&original).pixels,a.pixels);eprintln!("actual modeled provider geometry change {delta} native pixels, raw restore exact");
}
#[test]
fn authored_slot_order_not_name_sort_and_seed_stable_on_moving_native_surface(){
 let(mut d,mut w,owners,_,smooth)=fixture();
 let bucket=w.nodes.iter().find(|n|n.kind=="geometry_collection").unwrap().clone();
 let raw=bucket.inputs[0].as_ref().unwrap().node.clone();
 n(&mut w,&raw).name="Z first".into();n(&mut w,&smooth).name="A second".into();store(&mut d,&w).unwrap();
 let chosen=|d:&Document,owner:&str|{let c=collection::owner(d,owner,t()).unwrap().unwrap();let p=af::mograph3d::plan(d,owner,t(),af::parenting3d::IDENTITY).unwrap();p.placements.iter().map(|p|{let (l,a)=c.geometry_choice(&p.identity,p.ordinal).unwrap();(p.identity.clone(),l.id.clone(),a.map(str::to_owned),af::parenting3d::point(p.world,[0.;3]))}).collect::<Vec<_>>()};
 let zaza=chosen(&d,&owners[0]);assert_eq!(zaza.len(),4);assert!(zaza[0].2.is_none()&&zaza[1].2.is_some());assert_eq!(zaza[0].1,zaza[2].1);assert_eq!(zaza[1].1,zaza[3].1);
 n(&mut w,&raw).name="A renamed first".into();n(&mut w,&smooth).name="Z renamed second".into();store(&mut d,&w).unwrap();assert_eq!(zaza,chosen(&d,&owners[0]));
 let(mut d,target)=primitives::add(&d,"cube").unwrap();let l=lm(&mut d,&target);l.visible=false;l.object_transform.as_mut().unwrap().position=[160.,120.,50.];l.object_transform.as_mut().unwrap().scale=[1.3,0.8,0.4];
 for n in &mut w.nodes{if let Some(seeds)=n.collection_seeds.as_mut(){seeds.geometry_selection=collection::Selection::Random;seeds.geometry=12345;}}
 store(&mut d,&w).unwrap();
 editor::feature(&mut d,af::mograph::UNIFIED_INSTANCE_FEATURE);editor::feature(&mut d,af::mograph::SURFACE_PLACEMENT_FEATURE);
 let m=&mut lm(&mut d,&owners[0]).modifiers[1];m.kind="surface".into();m.node=Some(af::mograph::Node::Surface{layer:target.clone()});m.copies=24;m.surface_placement=Some(af::mograph::SurfacePlacement{align_normal:true,..Default::default()});
 d.validate().unwrap();
 let before=chosen(&d,&owners[0]);assert!(before.iter().any(|p|p.2.is_some())&&before.iter().any(|p|p.2.is_none()));
 lm(&mut d,&target).object_transform.as_mut().unwrap().position[0]+=35.;d.validate().unwrap();let after=chosen(&d,&owners[0]);
 for(a,b)in before.iter().zip(&after){assert_eq!((&a.0,&a.1,&a.2),(&b.0,&b.1,&b.2));assert!((b.3[0]-a.3[0]-35.).abs()<1e-8);}
 let reopened=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(after,chosen(&reopened,&owners[0]));
}
#[test]
#[ignore="Native GPU lease, actual mapped modeled asset chart"]
fn native_modeled_provider_mapped_uv_chart_uses_actual_evaluated_asset(){
 let(mut d,mut w,owners,ext,_)=fixture();
 let dir=std::env::temp_dir().join(format!("modeled-collection-uv-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("checker.png");
 let im=image::ImageBuffer::<image::Rgb<u8>,_>::from_fn(32,32,|x,y|image::Rgb(if (x/4+y/4)%2==0{[230,40,15]}else{[15,70,230]}));im.save(&path).unwrap();
 d.assets.push(af::document::ProjectItem{id:"modeled-uv-checker".into(),name:"UV Checker".into(),kind:"image".into(),size:[32.,32.],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
 for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
 let mut image=wf::new_node(&w,"project_source");wf::bind(&d,&mut image,"modeled-uv-checker").unwrap();let tex=image.id.clone();w.nodes.push(image);
 let mat=add(&mut w,"material");let s=n(&mut w,&mat).material.as_mut().unwrap();s.enabled=true;s.color=[1.;3];s.model=af::lighting::Model::MetallicRoughness;
 edge(&d,&mut w,&mat,0,&tex,"Layer");
 let bucket=add(&mut w,"material_collection");edge(&d,&mut w,&bucket,0,&mat,"Material");
 let consumers=w.nodes.iter().filter(|n|n.collection_seeds.is_some()).map(|n|n.id.clone()).collect::<Vec<_>>();
 for id in consumers{let i=wf::inputs(n(&mut w,&id)).iter().position(|p|*p=="Material Collection").unwrap();edge(&d,&mut w,&id,i,&bucket,"Material Collection");}
 store(&mut d,&w).unwrap();let original=d.clone();let id=asset(&d,&owners[0]).unwrap();
 let a=gpu(&d);let warm=a.pixels.iter().filter(|p|p[3]>0.5&&p[0]>p[2]*1.3).count();let cool=a.pixels.iter().filter(|p|p[3]>0.5&&p[2]>p[0]*1.3).count();assert!(warm>20&&cool>20,"actual UV map warm {warm} cool {cool}");
 change(&mut w,&ext);store(&mut d,&w).unwrap();let b=gpu(&d);assert_eq!(asset(&d,&owners[0]),Some(id));assert_ne!(a.pixels,b.pixels);assert_eq!(gpu(&original).pixels,a.pixels);
 eprintln!("actual mapped native chart uses warm {warm} cool {cool}, modeled asset edits change actual mapped render");
}
#[test]
fn actual_2d_collection_group_motion_keeps_source_identity_and_native_pose(){
 let mut d=editor::demo();let mut w=wf::new_workflow("actual-2d-group-motion","Native Object Collection group motion");
 let a=obj(&d,&mut w,"solid-blue");let b=obj(&d,&mut w,"solid-red");let bucket=add(&mut w,"object_collection");
 edge(&d,&mut w,&bucket,0,&a,"Layer");edge(&d,&mut w,&bucket,1,&b,"Layer");
 let group=add(&mut w,af::mograph_collection_transform::TWO);edge(&d,&mut w,&group,0,&bucket,"Object Collection");
 let motion=add(&mut w,"animation_linear");let m=n(&mut w,&motion).motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=30.;edge(&d,&mut w,&group,2,&motion,"Motion");
 n(&mut w,&group).collection_spatial_transform.as_mut().unwrap().scale=[1.2,0.8,1.];
 let inst=add(&mut w,"instance_source");af::mograph_instance_2d::set_domain(n(&mut w,&inst),false).unwrap();collection::expose(n(&mut w,&inst),true).unwrap();n(&mut w,&inst).collection_seeds.as_mut().unwrap().geometry_selection=collection::Selection::Sequential;
 edge(&d,&mut w,&inst,1,&group,"Object Collection");store(&mut d,&w).unwrap();let w=wf::read(&d).unwrap().workflows.remove(0);let owner=w.nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
 lm(&mut d,&owner).modifiers[1].copies=4;d.validate().unwrap();
 let observe=|t:Time|{let ex=af::modifiers::expand(&d,t).unwrap();let i=ex.composition().layer_order.iter().position(|id|id==&owner).unwrap();
    ex.composition().layer_order[i..i+4].iter().map(|id|{let l=ex.composition().layers.iter().find(|l|l.id==*id).unwrap();(id.clone(),l.color_linear,af::parenting::world(&ex,l,t).unwrap(),l.opacity)}).collect::<Vec<_>>()
 };
 let a=observe(t());let b=observe(Time::new(1,1).unwrap());
 for(i,(a,b))in a.iter().zip(&b).enumerate(){assert_eq!((&a.0,a.1),(&b.0,b.1));assert!((b.2[5]-a.2[5]-30.).abs()<1e-8);
    // Native demo red source has its own authored X and opacity keys;
    // the shared local group scale 1.2 must carry that motion, not erase it.
    let dx=if i%2==0{0.}else{(400.-60.)/3.*1.2};
    assert!((b.2[4]-a.2[4]-dx).abs()<1e-8,"source key delta {} expected {dx}",b.2[4]-a.2[4]);
    if i%2==1{assert!(b.3>a.3);}
 }
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
