use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,geometry_material as gm,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let v=wf::new_node(w,k);let id=v.id.clone();w.nodes.push(v);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn recovery()->(Document,std::path::PathBuf,Vec<u8>){let p=std::path::PathBuf::from(std::env::var_os("MAPPED_MATERIAL_RECOVERY").expect("Exact copied real FLUX map recovery"));let bytes=std::fs::read(&p).unwrap();(af::storage::open(&p).unwrap(),p,bytes)}
fn recovered()->(Document,wf::Workflow,String,String,String,String){
 let(mut d,p,bytes)=recovery();let original=d.clone();let mut w=read(&d);
 let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();let map=w.nodes.iter().find(|n|n.kind=="texture_maps").unwrap().id.clone();
 let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();let owner=n(&mut w,&instance).object_layer.clone().unwrap();let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 let old_item=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item.to_owned();
 // Real recovered Set Material after Smooth; direct cable to existing owner.
 edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w).unwrap();
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));assert_eq!(d.assets.len(),original.assets.len());assert_eq!(d.composition().layers.len(),original.composition().layers.len());
 assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,old_item);
 let id=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let surface=af::text3d::materials::get(&d,&id).unwrap().resolved(&d).unwrap();
 assert_eq!(surface.texture.as_deref(),Some("solid-11"));assert_eq!(surface.maps.recipes.len(),5);assert_eq!(surface.maps.displacement,0.);assert!(surface.maps.cavity_strength.is_some());
 // Same authored Material annotation in the middle, before recovered Bend.
 let bend=w.nodes.iter().find(|n|n.kind=="bend_geometry").unwrap().id.clone();
 edge(&d,&mut w,&bend,0,&set,"Geometry");edge(&d,&mut w,&instance,0,&bend,"Geometry");store(&mut d,&w).unwrap();
 assert_eq!(gm::instance_material_ids(&d,&owner).unwrap().0.as_deref(),Some(id.as_str()));assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));
 assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,old_item);
 let saved=d.clone();let mut invalid=w.clone();n(&mut invalid,&mat).material.as_mut().unwrap().maps.displacement=0.2;assert!(store(&mut d,&invalid).unwrap_err().contains("without Height displacement"));assert_eq!(d,saved);
 let mut projected=w.clone();{let s=n(&mut projected,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.cavity_strength=None;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;}store(&mut d,&projected).unwrap();
 assert!(d.required_features.iter().any(|f|f==gm::INSTANCE_TRIPLANAR_FEATURE));assert_eq!(layer(&d,&source),layer(&saved,&source));assert_eq!(layer(&d,&owner),layer(&saved,&owner));
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 // Return to the exact R66 UV branch for all inherited pixel witnesses.
 d=saved;
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);assert_eq!(std::fs::read(p).unwrap(),bytes);
 if let Some(path)=std::env::var_os("MAPPED_MATERIAL_PROOF"){let path=std::path::PathBuf::from(path);if !path.exists(){let b=af::storage::project_bytes(&d,&path).unwrap();af::storage::atomic_write_new(&path,&b).unwrap();assert_eq!(af::storage::open(&path).unwrap(),d);}}
 let mut s=Session::new(original.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 (d,w,owner,source,mat,map)
}
#[test]
fn actual_recovered_five_native_maps_direct_and_middle_on_same_controller(){let _=recovered();}
fn bounded(mut d:Document,owner:&str,source:&str)->Document{
 d.composition_mut().width=256;d.composition_mut().height=192;
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.visible=true;
 let stage=l.modifiers.iter_mut().find(|m|af::mograph::is_distribution(m)).unwrap();stage.copies=2;}
 d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap().visible=false;
 let p=af::mograph3d::plan(&d,owner,t(),af::parenting3d::IDENTITY).unwrap();let a=af::parenting3d::point(p.placements[0].world,[0.;3]);let b=af::parenting3d::point(p.placements[1].world,[0.;3]);
 let target=std::array::from_fn(|i|(a[i]+b[i])*0.5);println!("Disposable native crop camera target {target:?}");
 af::editor::feature(&mut d,"render-engine-properties.v1");
 let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.mapped_secondary=false;q.direct_shadows=false;
 af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target,yaw:30.,pitch:20.,distance:700.,focal:Some(300.),..Default::default()}).unwrap()
}
fn pixels(draw:&impl Fn(&Document)->af::render::Image){
 let(d,mut w,owner,source,mat,map)=recovered();let mut d=bounded(d,&owner,&source);let a=draw(&d);assert!(a.pixels.iter().any(|p|p[3]>0.8),"Actual recovered native instance must be visible");
 let original=n(&mut w,&mat).material.as_ref().unwrap().color;n(&mut w,&mat).material.as_mut().unwrap().color=[0.25,0.7,0.35];store(&mut d,&w).unwrap();let b=draw(&d);
 let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();assert!(delta>20,"actual mapped instance base changed {delta} pixels");
 n(&mut w,&mat).material.as_mut().unwrap().color=original;store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,a.pixels);
 let strength=n(&mut w,&map).maps.as_ref().unwrap().normal_strength;n(&mut w,&map).maps.as_mut().unwrap().normal_strength=0.25;store(&mut d,&w).unwrap();let c=draw(&d);let normal_delta=a.pixels.iter().zip(&c.pixels).filter(|(a,b)|a!=b).count();assert!(normal_delta>20,"actual recovered derived normal changed {normal_delta} pixels");
 n(&mut w,&map).maps.as_mut().unwrap().normal_strength=strength;store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,a.pixels);
 println!("Real recovered FLUX+all maps actual base {delta}, normal {normal_delta} changed pixels; two exact restores");
}
#[test]
fn actual_recovered_mapped_instance_cpu_reference(){pixels(&|d|af::render::at_time(d,t()).unwrap());}
#[test]
#[ignore="exclusive native Metal lease"]
fn actual_recovered_mapped_instance_gpu_native(){pixels(&|d|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im});}

#[test]
#[ignore="exclusive native Metal lease, mapped secondary proof"]
fn actual_independent_mapped_instance_offcamera_reflection_and_contact_shadow(){
 let (original,_,_)=recovery();let recovered_w=read(&original);let material=recovered_w.nodes.iter().find(|n|n.kind=="material").unwrap().material.clone();let maps=recovered_w.nodes.iter().find(|n|n.kind=="texture_maps").unwrap().maps.clone();
 let mut d=af::editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 d.assets.push(original.assets.iter().find(|a|a.id=="solid-11").unwrap().clone());
 for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1",af::scene_render_settings::MAPPED_SECONDARY_FEATURE]{af::editor::feature(&mut d,f);}
 let(d,mirror)=af::primitives::add(&d,"cube").unwrap();let(mut d,target)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale)in[(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=pos;p.rotation=[0.;3];p.scale=scale;}
 let ambient=af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()};af::lighting::set(&mut d,&mirror,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},ambient.clone()).unwrap();af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.22;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},ambient).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().visible=false;
 let mut w=wf::new_workflow("actual-mapped-secondary","Independent controller UV material");let mut v=wf::new_node(&w,"project_source");wf::bind(&d,&mut v,"solid-11").unwrap();let image=v.id.clone();w.nodes.push(v);let map=add(&mut w,"texture_maps");n(&mut w,&map).maps=maps;edge(&d,&mut w,&map,0,&image,"Image");
 let mat=add(&mut w,"material");n(&mut w,&mat).material=material;edge(&d,&mut w,&mat,0,&image,"Image");for(i,port)in["Normal","Roughness","Metallic","Occlusion","Height"].iter().enumerate(){edge(&d,&mut w,&mat,i+1,&map,port)}
 let mut v=wf::new_node(&w,"object_layer");wf::bind(&d,&mut v,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut v,Some(&target)).unwrap();let src=v.id.clone();w.nodes.push(v);
 let set=add(&mut w,"set_material");edge(&d,&mut w,&set,0,&src,"Geometry");edge(&d,&mut w,&set,1,&mat,"Material");let instance=add(&mut w,"instance_source");edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w).unwrap();let mut w=read(&d);let owner=n(&mut w,&instance).object_layer.clone().unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=1;
 {let q=&mut d.composition_mut().render_engine.final_render;q.environment_reflections=false;q.environment_diffuse=false;q.direct_shadows=false;q.direct_lights=false;q.diffuse_bounce=false;q.scene_reflections=true;q.mapped_secondary=true;}
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let a=draw(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;let off_a=draw(&off);
 let old=n(&mut w,&mat).material.as_ref().unwrap().color;n(&mut w,&mat).material.as_mut().unwrap().color=[0.1,0.1,0.1];store(&mut d,&w).unwrap();let b=draw(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
 let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();
 assert!(delta>20,"actual offcamera mapped Instance reflection changed {delta}");assert_eq!(draw(&off).pixels,off_a.pixels,"off camera material must not be directly visible");n(&mut w,&mat).material.as_mut().unwrap().color=old;store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,a.pixels);
 // Same actual mapped instance as caster, independent matte receiver.
 let p=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap();p.position=[128.,72.,45.];p.scale=[0.35;3];
 af::lighting::set(&mut d,&mirror,af::lighting::Surface{color:[0.7;3],model:af::lighting::Model::MetallicRoughness,roughness:0.75,..Default::default()},af::lighting::Light{ambient:0.1,intensity:0.,fill:None,..Default::default()}).unwrap();
 let(mut d,key)=af::scene_lights::create(&d,af::scene_lights::Kind::Directional).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();l.light.as_mut().unwrap().intensity=2.;l.light.as_mut().unwrap().shadows=true;l.object_transform.as_mut().unwrap().rotation=[0.,35.,0.];
 {let q=&mut d.composition_mut().render_engine.final_render;q.scene_reflections=false;q.direct_lights=true;q.direct_shadows=true;}
 let shadow=draw(&d);let mut legacy=d.clone();legacy.composition_mut().render_engine.final_render.mapped_secondary=false;let before=draw(&legacy);
 let dark=before.pixels.iter().zip(&shadow.pixels).filter(|(a,b)|(a[0]-a[1]).abs()<0.005&&(a[1]-a[2]).abs()<0.005&&a[0]>b[0]+0.025).count();
 assert!(dark>20,"real independent receiver darkened by mapped Instance {dark}");
 println!("Actual offcamera reflection delta {delta}, independent gray-wall shadow {dark}");
}
