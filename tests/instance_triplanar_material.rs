use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,geometry_material as gm,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let v=wf::new_node(w,k);let id=v.id.clone();w.nodes.push(v);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn actual_recovered()->(Document,wf::Workflow,String,String,String,String){
 let p=std::path::PathBuf::from(std::env::var_os("MAPPED_MATERIAL_RECOVERY").expect("Exact copied R65 artist FLUX recovery"));let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let original=d.clone();let mut w=read(&d);
 let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();let map=w.nodes.iter().find(|n|n.kind=="texture_maps").unwrap().id.clone();
 let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();let owner=n(&mut w,&instance).object_layer.clone().unwrap();let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 let original_item=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item.to_owned();
 {let s=n(&mut w,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.cavity_strength=None;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;}
 edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w).unwrap();
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));assert_eq!(d.assets.len(),original.assets.len());
 assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,original_item);
 let id=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let surface=af::text3d::materials::get(&d,&id).unwrap().resolved(&d).unwrap();assert!(surface.mapping.triplanar());assert_eq!(surface.maps.recipes.len(),5);assert_eq!(surface.texture.as_deref(),Some("solid-11"));
 assert!(d.required_features.iter().any(|f|f==gm::INSTANCE_TRIPLANAR_FEATURE));let mut stale=d.clone();stale.required_features.retain(|f|f!=gm::INSTANCE_TRIPLANAR_FEATURE);assert!(stale.validate().is_err());
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);assert_eq!(std::fs::read(p).unwrap(),bytes);
 let mut s=Session::new(original.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 (d,w,owner,source,mat,map)
}
fn bounded(mut d:Document,owner:&str,source:&str)->Document{
 d.composition_mut().width=256;d.composition_mut().height=192;
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.visible=true;l.modifiers.iter_mut().find(|m|af::mograph::is_distribution(m)).unwrap().copies=2;}
 d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap().visible=false;
 let p=af::mograph3d::plan(&d,owner,t(),af::parenting3d::IDENTITY).unwrap();let a=af::parenting3d::point(p.placements[0].world,[0.;3]);let b=af::parenting3d::point(p.placements[1].world,[0.;3]);let target=std::array::from_fn(|i|(a[i]+b[i])*0.5);
 af::editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.mapped_secondary=false;q.direct_shadows=false;
 af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target,yaw:30.,pitch:20.,distance:700.,focal:Some(300.),..Default::default()}).unwrap()
}
fn actual_still_pixels(draw:&impl Fn(&Document,Time)->af::render::Image){
 let(d,mut w,owner,source,mat,map)=actual_recovered();let mut d=bounded(d,&owner,&source);let a=draw(&d,t());assert!(a.pixels.iter().any(|p|p[3]>0.8),"visible native triplanar placements");
 {let s=n(&mut w,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Uv;s.maps.displacement_direction=af::lighting::DisplacementDirection::WorldZ;}store(&mut d,&w).unwrap();let uv=draw(&d,t());assert_ne!(a.pixels,uv.pixels,"triplanar must really use local projected material, not UV substitute");
 {let s=n(&mut w,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.cavity_strength=None;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;}store(&mut d,&w).unwrap();assert_eq!(draw(&d,t()).pixels,a.pixels);
 let strength=n(&mut w,&map).maps.as_ref().unwrap().normal_strength;n(&mut w,&map).maps.as_mut().unwrap().normal_strength=0.25;store(&mut d,&w).unwrap();let c=draw(&d,t());let count=a.pixels.iter().zip(&c.pixels).filter(|(a,b)|a!=b).count();assert!(count>20,"triplanar normal map affects real pixels: {count}");
 n(&mut w,&map).maps.as_mut().unwrap().normal_strength=strength;store(&mut d,&w).unwrap();assert_eq!(draw(&d,t()).pixels,a.pixels);
 println!("Actual recovered projected FLUX and five maps, UV differs, normal changed {count}, exact restoration");
}
#[test]fn recovered_real_triplanar_native_cpu(){actual_still_pixels(&|d,t|af::render::at_time(d,t).unwrap());}
#[test]#[ignore="Exclusive Metal"]fn recovered_real_triplanar_native_gpu(){actual_still_pixels(&gpu);}
fn gpu(d:&Document,t:Time)->af::render::Image{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im}
fn source_graph(d:&Document,w:&mut wf::Workflow,mat:&str,map:&str)->String{
 let noise=add(w,"effect:voronoi");{
 let e=n(w,&noise).effect.as_mut().unwrap();e.params.insert("seed".into(),15.);e.params.insert("speed".into(),0.72);e.params.insert("scale".into(),45.);}
 edge(d,w,mat,0,&noise,"Image");edge(d,w,map,0,&noise,"Image");noise
}
#[test]#[ignore="Exclusive Metal"]fn dynamic_projected_graph_actual_frame_and_normal(){
 let effects=std::path::PathBuf::from(std::env::var_os("AFS_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&effects,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
 let(d,mut w,owner,source,mat,map)=actual_recovered();let mut d=bounded(d,&owner,&source);w.width=128;w.height=128;let noise=source_graph(&d,&mut w,&mat,&map);store(&mut d,&w).unwrap();
 let m=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let s=af::text3d::materials::get(&d,&m).unwrap().resolved(&d).unwrap();assert!(s.texture.is_none()&&s.maps.workflow.contains_key("Image")&&s.maps.workflow.contains_key("Normal"));
 let a=gpu(&d,t());assert!(a.pixels.iter().any(|p|p[3]>0.8));let current=Time::new(1,2).unwrap();let b=gpu(&d,current);
 let matrices=af::mograph3d::plan(&d,&owner,current,af::parenting3d::IDENTITY).unwrap().placements.iter().map(|p|p.world).collect::<Vec<_>>();
 // Same actual authored time and pose, only procedural speed changes.
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("speed".into(),0.);store(&mut d,&w).unwrap();let static_at_current=gpu(&d,current);assert_ne!(b.pixels,static_at_current.pixels,"authored procedural time changes real projected pixels at identical pose");
 assert_eq!(af::mograph3d::plan(&d,&owner,current,af::parenting3d::IDENTITY).unwrap().placements.iter().map(|p|p.world).collect::<Vec<_>>(),matrices);
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("speed".into(),0.72);store(&mut d,&w).unwrap();assert_eq!(gpu(&d,current).pixels,b.pixels);assert_eq!(gpu(&d,t()).pixels,a.pixels);
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("seed".into(),19.);store(&mut d,&w).unwrap();let c=gpu(&d,t());assert_ne!(a.pixels,c.pixels);
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("seed".into(),15.);store(&mut d,&w).unwrap();assert_eq!(gpu(&d,t()).pixels,a.pixels);
 println!("Real stock Voronoi Image and all native map branches remain live with temporal frame and seed edits; exact restore");
}

#[test]
#[ignore="exclusive native Metal lease, mapped secondary proof"]
fn actual_projected_instance_offcamera_reflection_and_shadow(){
 let original=af::storage::open(std::path::Path::new(&std::env::var_os("MAPPED_MATERIAL_RECOVERY").unwrap())).unwrap();let recovered_w=read(&original);let mut material=recovered_w.nodes.iter().find(|n|n.kind=="material").unwrap().material.clone();{let s=material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.cavity_strength=None;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;}let maps=recovered_w.nodes.iter().find(|n|n.kind=="texture_maps").unwrap().maps.clone();
 let mut d=af::editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 d.assets.push(original.assets.iter().find(|a|a.id=="solid-11").unwrap().clone());
 for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1",af::scene_render_settings::MAPPED_SECONDARY_FEATURE]{af::editor::feature(&mut d,f);}
 let(d,mirror)=af::primitives::add(&d,"cube").unwrap();let(mut d,target)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale)in[(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=pos;p.rotation=[0.;3];p.scale=scale;}
 let ambient=af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()};af::lighting::set(&mut d,&mirror,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},ambient.clone()).unwrap();af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.22;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},ambient).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().visible=false;
 let mut w=wf::new_workflow("actual-mapped-secondary","Independent controller projected material");let mut v=wf::new_node(&w,"project_source");wf::bind(&d,&mut v,"solid-11").unwrap();let image=v.id.clone();w.nodes.push(v);let map=add(&mut w,"texture_maps");n(&mut w,&map).maps=maps;edge(&d,&mut w,&map,0,&image,"Image");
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
 let shadow=draw(&d);let mut legacy=d.clone();legacy.composition_mut().render_engine.final_render.direct_shadows=false;let before=draw(&legacy);
 let dark=before.pixels.iter().zip(&shadow.pixels).filter(|(a,b)|(a[0]-a[1]).abs()<0.005&&(a[1]-a[2]).abs()<0.005&&a[0]>b[0]+0.025).count();
 assert!(dark>20,"real independent receiver darkened by mapped Instance {dark}");
 println!("Actual offcamera reflection delta {delta}, independent gray-wall shadow {dark}");
}
#[test]
fn real_graph_alpha_proof_fails_closed_on_actual_transparent_image(){
 let(d,mut w,owner,source,mat,_map)=actual_recovered();let mut d=bounded(d,&owner,&source);
 w.width=64;w.height=64;let mut c=af::editor::blank().composition().clone();c.id="r67-surface-input".into();c.name="Opaque live image branch".into();c.width=64;c.height=64;
 let l=&mut c.layers[0];l.id="r67-image-plane".into();l.size=[64.,64.];l.position=[0.,0.];l.color_linear=[0.35,0.75,0.2,1.];l.tracks.clear();c.layer_order=vec![l.id.clone()];d.compositions.push(c);
 af::editor::feature(&mut d,"composition-instances.v1");
 let mut node=wf::new_node(&w,"composition");wf::bind(&d,&mut node,"r67-surface-input").unwrap();let base=node.id.clone();w.nodes.push(node);
 edge(&d,&mut w,&mat,0,&base,"Layer");for i in 1..6{wf::connect_in_document(&d,&mut w,&mat,i,None).unwrap();}n(&mut w,&mat).material.as_mut().unwrap().maps.displacement_direction=af::lighting::DisplacementDirection::WorldZ;
 store(&mut d,&w).unwrap();let branch=wf::evaluate_image_branch(&d,&w,&base,"Image",t()).unwrap();assert!(branch.pixels.iter().all(|p|p[3]==1.),"opaque source graph actual {}x{} nonopaque {}",branch.width,branch.height,branch.pixels.iter().filter(|p|p[3]!=1.).count());let a=af::render::at_time(&d,t()).unwrap();assert!(a.pixels.iter().any(|p|p[3]>0.8));
 d.compositions.iter_mut().find(|c|c.id=="r67-surface-input").unwrap().layers[0].color_linear=[0.8,0.2,0.1,1.];
 let b=af::render::at_time(&d,t()).unwrap();assert_ne!(a.pixels,b.pixels,"live graph branch source edit changes native projected material");
 d.compositions.iter_mut().find(|c|c.id=="r67-surface-input").unwrap().layers[0].color_linear=[0.8,0.2,0.1,0.5];
 assert!(af::render::at_time(&d,t()).unwrap_err().code=="UNSUPPORTED_MATERIAL","actual transparent graph source must fail closed");
}

#[test]
#[ignore="exclusive native Metal lease, mapped secondary proof"]
fn actual_projected_local_cavity_offcamera_reflection_changes_live_pixels(){
 let original=af::storage::open(std::path::Path::new(&std::env::var_os("MAPPED_MATERIAL_RECOVERY").unwrap())).unwrap();let recovered_w=read(&original);let mut material=recovered_w.nodes.iter().find(|n|n.kind=="material").unwrap().material.clone();{let s=material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.cavity_strength=None;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;}let maps=recovered_w.nodes.iter().find(|n|n.kind=="texture_maps").unwrap().maps.clone();
 let mut d=af::editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
 d.assets.push(original.assets.iter().find(|a|a.id=="solid-11").unwrap().clone());
 for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1",af::scene_render_settings::MAPPED_SECONDARY_FEATURE]{af::editor::feature(&mut d,f);}
 let(d,mirror)=af::primitives::add(&d,"cube").unwrap();let(mut d,target)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale)in[(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=pos;p.rotation=[0.;3];p.scale=scale;}
 let ambient=af::lighting::Light{ambient:0.55,intensity:0.,..Default::default()};af::lighting::set(&mut d,&mirror,af::lighting::Surface{enabled:true,color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},ambient.clone()).unwrap();af::lighting::set(&mut d,&target,af::lighting::Surface{enabled:true,color:[0.22;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},ambient).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().visible=false;
 let mut w=wf::new_workflow("actual-mapped-secondary","Independent controller projected material");let mut v=wf::new_node(&w,"project_source");wf::bind(&d,&mut v,"solid-11").unwrap();let image=v.id.clone();w.nodes.push(v);let map=add(&mut w,"texture_maps");n(&mut w,&map).maps=maps;edge(&d,&mut w,&map,0,&image,"Image");
 let mat=add(&mut w,"material");n(&mut w,&mat).material=material;edge(&d,&mut w,&mat,0,&image,"Image");for(i,port)in["Normal","Roughness","Metallic","Occlusion","Height"].iter().enumerate(){edge(&d,&mut w,&mat,i+1,&map,port)}
 let mut v=wf::new_node(&w,"object_layer");wf::bind(&d,&mut v,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut v,Some(&target)).unwrap();let src=v.id.clone();w.nodes.push(v);
 let set=add(&mut w,"set_material");edge(&d,&mut w,&set,0,&src,"Geometry");edge(&d,&mut w,&set,1,&mat,"Material");let instance=add(&mut w,"instance_source");edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w).unwrap();let mut w=read(&d);let owner=n(&mut w,&instance).object_layer.clone().unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=1;
 {let q=&mut d.composition_mut().render_engine.final_render;q.environment_reflections=false;q.environment_diffuse=false;q.direct_shadows=false;q.direct_lights=false;q.diffuse_bounce=false;q.scene_reflections=true;q.mapped_secondary=true;}
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let a=draw(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;let off_a=draw(&off);
 let old=n(&mut w,&mat).material.as_ref().unwrap().maps.cavity_strength;n(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=Some(0.);store(&mut d,&w).unwrap();let b=draw(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
 let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();
 assert!(delta>20,"actual offcamera mapped Instance reflection changed {delta}");assert_eq!(draw(&off).pixels,off_a.pixels,"off camera material must not be directly visible");n(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=old;store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,a.pixels);
 assert_eq!(draw(&af::document::Document::parse(&d.serialize().unwrap()).unwrap()).pixels,a.pixels);
 println!("Actual projected Local Cavity offcamera reflected pixels changed {delta}, exact restore/reopen; no direct visibility changes.");
}
