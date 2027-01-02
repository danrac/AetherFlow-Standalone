use aetherflow_headless as af;
use af::{document::{Document,Time,ProjectItem},workflows as wf,editor,primitives,mograph_collections::{self as collection,Selection},session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn lm<'a>(d:&'a mut Document,id:&str)->&'a mut af::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn obj(d:&Document,w:&mut wf::Workflow,id:&str)->String{let mut node=wf::new_node(w,"object_layer");wf::bind(d,&mut node,&d.composition().id).unwrap();wf::bind_object_layer(d,&mut node,Some(id)).unwrap();let out=node.id.clone();w.nodes.push(node);out}
fn map(d:&mut Document,w:&mut wf::Workflow,id:&str,kind:usize)->String{
 let dir=std::env::temp_dir().join(format!("actual-mapped-collections-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join(format!("{id}.png"));
 let image=image::ImageBuffer::<image::Rgb<u8>,_>::from_fn(32,32,|x,y|{
    let v=if ((x/4+y/4)&1)==0{255}else{165};
    image::Rgb(match kind{0=>[v,15,15],1=>[15,v,15],2=>[128,128,255],3=>[182,128,239],4=>[55;3],_=>[220;3]})
 });image.save(&path).unwrap();
 d.assets.push(ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[32.,32.],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
 for f in ["project-items.v1","media-sources.v1"]{editor::feature(d,f);}
 let mut node=wf::new_node(w,"project_source");wf::bind(d,&mut node,id).unwrap();let out=node.id.clone();w.nodes.push(node);out
}
fn fixture(reflection:bool)->(Document,wf::Workflow,String,Vec<String>,String){
 let mut d=editor::blank();{let c=d.composition_mut();c.width=256;c.height=144;c.layers.clear();c.layer_order.clear();}
 for f in ["render-engine-properties.v1",af::scene_render_settings::MAPPED_SECONDARY_FEATURE]{editor::feature(&mut d,f);}
 let mirror=if reflection{let(next,id)=primitives::add(&d,"cube").unwrap();d=next;let p=lm(&mut d,&id).object_transform.as_mut().unwrap();p.position=[128.,72.,0.];p.rotation=[0.;3];p.scale=[3.,3.,0.01];
    af::lighting::set(&mut d,&id,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()}).unwrap();Some(id)}else{None};
 let(d2,a)=primitives::add(&d,"cube").unwrap();let(mut d,b)=primitives::add(&d2,"sphere").unwrap();
 let position=if reflection{[245.,65.,200.]}else{[50.,72.,0.]};
 for id in [&a,&b]{let l=lm(&mut d,id);l.visible=false;let p=l.object_transform.as_mut().unwrap();p.position=position;p.rotation=[0.;3];p.scale=[0.25;3];}
 let mut w=wf::new_workflow("actual-mapped-collections","Actual distinct native mapped providers");
 let sa=obj(&d,&mut w,&a);let sb=obj(&d,&mut w,&b);let geo=add(&mut w,"geometry_collection");let bucket=add(&mut w,"material_collection");
 edge(&d,&mut w,&geo,0,&sa,"Geometry");edge(&d,&mut w,&geo,1,&sb,"Geometry");
 let mut materials=vec![];
 for i in 0..2{
    let id=add(&mut w,"material");let s=n(&mut w,&id).material.as_mut().unwrap();s.enabled=true;s.color=[1.;3];s.model=af::lighting::Model::MetallicRoughness;s.roughness=0.6;s.metallic=0.;
    if i==1{s.mapping.projection=af::mesh_texture::Projection::Triplanar;}
    let image=map(&mut d,&mut w,&format!("base-{i}"),i);
    let normal=map(&mut d,&mut w,&format!("normal-{i}"),i+2);
    let rough=map(&mut d,&mut w,&format!("rough-{i}"),i+4);
    edge(&d,&mut w,&id,0,&image,"Layer");edge(&d,&mut w,&id,1,&normal,"Layer");edge(&d,&mut w,&id,2,&rough,"Layer");
    edge(&d,&mut w,&bucket,i,&id,"Material");materials.push(id);
 }
 let instance=add(&mut w,"instance_source");collection::expose(n(&mut w,&instance),true).unwrap();let s=n(&mut w,&instance).collection_seeds.as_mut().unwrap();s.geometry_selection=Selection::Sequential;s.material_selection=Selection::Sequential;
 let i=wf::inputs(n(&mut w,&instance)).iter().position(|p|*p=="Geometry Collection").unwrap();edge(&d,&mut w,&instance,i,&geo,"Geometry Collection");edge(&d,&mut w,&instance,i+1,&bucket,"Material Collection");
 store(&mut d,&w).unwrap();let mut w=wf::read(&d).unwrap().workflows.remove(0);let owner=n(&mut w,&instance).object_layer.clone().unwrap();
 {let l=lm(&mut d,&owner);l.modifiers[1].copies=2;l.modifiers[1].values.insert("x".into(),if reflection{0.}else{140.});l.modifiers[1].values.insert("y".into(),if reflection{30.}else{0.});}
 {let q=&mut d.composition_mut().render_engine.final_render;q.environment_reflections=false;q.environment_diffuse=false;q.direct_shadows=false;q.direct_lights=false;q.diffuse_bounce=false;q.scene_reflections=reflection;q.mapped_secondary=true;}
 assert_eq!(d.composition().layers.len(),if mirror.is_some(){4}else{3});d.validate().unwrap();(d,w,owner,materials,bucket)
}
fn validate_choices(d:&Document,owner:&str){
 let c=collection::owner(d,owner,t()).unwrap().unwrap();let p=af::mograph3d::plan(d,owner,t(),af::parenting3d::IDENTITY).unwrap();
 let a=c.material_choice(&p.placements[0].identity,p.placements[0].ordinal).unwrap();let b=c.material_choice(&p.placements[1].identity,p.placements[1].ordinal).unwrap();
 assert_ne!(a.0,b.0);assert_eq!(a.1.texture.as_deref(),Some("base-0"));assert_eq!(b.1.texture.as_deref(),Some("base-1"));
 assert_eq!(a.1.maps.normal.as_deref(),Some("normal-0"));assert_eq!(b.1.maps.normal.as_deref(),Some("normal-1"));assert_eq!(a.1.maps.roughness.as_deref(),Some("rough-0"));assert_eq!(b.1.maps.roughness.as_deref(),Some("rough-1"));assert!(!a.1.mapping.triplanar()&&b.1.mapping.triplanar());
}
#[test]
fn native_mapped_collection_distinct_provider_undo_reopen_and_optical_refusal(){
 let(d,mut w,owner,materials,_)=fixture(false);
 if let Some(path)=std::env::var_os("MAPPED_COLLECTION_UI_FIXTURE"){let path=std::path::PathBuf::from(path);if !path.exists(){af::storage::atomic_write_new(&path,&d.serialize().unwrap()).unwrap();}}
 assert!(d.required_features.iter().any(|f|f==collection::MAPPED_FEATURE));validate_choices(&d,&owner);
 let mut next=d.clone();n(&mut w,&materials[1]).material.as_mut().unwrap().color=[0.7,0.8,0.9];store(&mut next,&w).unwrap();validate_choices(&next,&owner);
 assert_eq!(layer(&d,&owner).modifiers,layer(&next,&owner).modifiers);assert_eq!(Document::parse(&next.serialize().unwrap()).unwrap(),next);
 let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:next.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 let mut missing=next.clone();missing.required_features.retain(|f|f!=collection::MAPPED_FEATURE);assert!(missing.validate().is_err());
 let s=n(&mut w,&materials[1]).material.as_mut().unwrap();s.subsurface=0.3;let mut bad=next.clone();assert!(store(&mut bad,&w).is_err());
}
fn gpu(d:&Document)->af::render::Image{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im}
#[test]
#[ignore="Native GPU lease"]
fn native_mapped_collection_distinct_atlas_and_tint_restore(){
 let(mut d,mut w,owner,materials,bucket)=fixture(false);validate_choices(&d,&owner);
 let a=gpu(&d);let red=a.pixels.iter().filter(|p|p[3]>0.5&&p[0]>1.5*p[1]).count();let green=a.pixels.iter().filter(|p|p[3]>0.5&&p[1]>1.5*p[0]).count();assert!(red>20&&green>20,"red {red} green {green}");
 let original=d.clone();n(&mut w,&bucket).inputs.swap(0,1);store(&mut d,&w).unwrap();let swapped=gpu(&d);assert_ne!(a.pixels,swapped.pixels);
 n(&mut w,&bucket).inputs.swap(0,1);store(&mut d,&w).unwrap();assert_eq!(a.pixels,gpu(&d).pixels);
 n(&mut w,&materials[1]).material.as_mut().unwrap().color=[0.05;3];store(&mut d,&w).unwrap();let tint=gpu(&d);assert_ne!(a.pixels,tint.pixels);
 let same_red=a.pixels.iter().zip(&tint.pixels).filter(|(a,b)|a[3]>0.5&&a[0]>1.5*a[1]&&a==b).count();assert!(same_red>20,"unchanged red provider pixels {same_red}");
 assert_eq!(gpu(&original).pixels,a.pixels);eprintln!("actual mapped collection distinct atlas red {red}, green {green}; swap and provider tint independent");
}
#[test]
#[ignore="Native GPU lease"]
fn native_mapped_collection_offcamera_reflection_changes_only_secondary(){
 let(mut d,mut w,_,materials,_)=fixture(true);let a=gpu(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;let off_a=gpu(&off);
 n(&mut w,&materials[0]).material.as_mut().unwrap().color=[0.05;3];store(&mut d,&w).unwrap();let b=gpu(&d);let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();
 assert!(delta>10,"actual reflected mapped material delta {delta}");
 let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(gpu(&off).pixels,off_a.pixels,"only reflected provider changed, not camera-visible source");
 n(&mut w,&materials[0]).material.as_mut().unwrap().color=[1.;3];store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,a.pixels);eprintln!("actual offcamera collection reflection delta {delta}");
}

#[test]
#[ignore="exclusive GPU actual offcamera Collection Emission Mask through UV and triplanar providers"]
fn actual_collection_emission_mask_offcamera_secondary(){
 for tri in [false,true]{
  let(mut d,mut w,_,materials,_)=fixture(true);
  // Pick one actual provider domain at a time; the other remains non-emissive.
  let provider=&materials[if tri{1}else{0}];
  let m=map(&mut d,&mut w,"collection-emission-actual-mask",0);
  edge(&d,&mut w,provider,8,&m,"Image");
  let s=n(&mut w,provider).material.as_mut().unwrap();s.color=[0.;3];s.emission=4.;s.emission_color=[1.;3];
  store(&mut d,&w).unwrap();
  let on=gpu(&d);let mut no_reflections=d.clone();no_reflections.composition_mut().render_engine.final_render.scene_reflections=false;let direct_on=gpu(&no_reflections);
  n(&mut w,provider).material.as_mut().unwrap().emission=0.;store(&mut d,&w).unwrap();let off=gpu(&d);
  no_reflections=d.clone();no_reflections.composition_mut().render_engine.final_render.scene_reflections=false;let direct_off=gpu(&no_reflections);
  assert_eq!(direct_on.pixels,direct_off.pixels,"offscreen provider should not alter camera-visible pixels with reflections disabled");
  let changed=on.pixels.iter().zip(&off.pixels).filter(|(a,b)|a[0]>b[0]+0.005).count();assert!(changed>10,"collection emission reflection actual {tri}: {changed}");
  n(&mut w,provider).material.as_mut().unwrap().emission=4.;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,on.pixels);
  eprintln!("collection Emission Mask secondary triplanar={tri} visible reflection changed pixels {changed}; no direct change and raw restore exact");
 }
}
