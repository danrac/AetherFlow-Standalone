use aetherflow_headless as af;
use af::{document::{Document,Time},lighting,geometry_material as gm,session::{Session,Command},workflows as wf,text3d::materials};
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str)->Result<(),String>{wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()}))}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn fixture() -> (Document,wf::Workflow,String,String,String){
 let mut d=af::editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=96;c.height=96;
 let(mut d,id)=af::primitives::add(&d,"cube").unwrap();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let t=l.object_transform.as_mut().unwrap();
 t.position=[48.,48.,0.];t.scale=[0.25,0.25,20./(0.64*l.size[0])];t.rotation=[0.;3];
 lighting::set(&mut d,&id,lighting::Surface{color:[1.;3],specular:0.,..Default::default()},lighting::Light{ambient:0.,intensity:1.,direction:[0.,0.,-1.],color:[1.;3],fill:None,..Default::default()}).unwrap();
 let mut w=wf::new_workflow("native-optics","Native graph optics");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&id)).unwrap();let source=n.id.clone();w.nodes.push(n);
 let mat=add(&mut w,"material");*node(&mut w,&mat).material.as_mut().unwrap()=lighting::Surface{color:[1.;3],specular:0.,..Default::default()};
 let set=add(&mut w,"set_material");edge(&d,&mut w,&set,0,&source,"Geometry").unwrap();edge(&d,&mut w,&set,1,&mat,"Material").unwrap();
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&set,"Geometry").unwrap();
 store(&mut d,&w).unwrap();let d=gm::apply_direct(&d,&w.id,&out).unwrap();w=wf::read(&d).unwrap().workflows.remove(0);
 (d,w,id,mat,out)
}
#[test]
fn native_full_surface_set_material_provenance_scatter_and_transmission(){
 let(mut d,mut w,id,mat,out)=fixture();let original=d.clone();let material=d.composition().layers[0].material.clone().unwrap();
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.65;s.scatter_radius=[20.,10.,5.];store(&mut d,&w).unwrap();
 let baked=lighting::surface(&d,&id).unwrap();assert_eq!(baked.subsurface,0.65);assert_eq!(baked.scatter_radius,[20.,10.,5.]);assert_eq!(materials::graph_bindings(&d,&w.id,&mat),vec![material.clone()]);
 assert!(d.required_features.iter().any(|f|f=="subsurface.v1"));assert_eq!(d.composition().layers[0].source,original.composition().layers[0].source);
 let scatter=d.clone();let mut bad=w.clone();node(&mut bad,&mat).material.as_mut().unwrap().emission=0.25;assert!(store(&mut d.clone(),&bad).is_err());
 let mut bad=w.clone();let n=add(&mut bad,"smooth_subdivision");let src=bad.nodes[0].id.clone();edge(&d,&mut bad,&n,0,&src,"Geometry").unwrap();let set=bad.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();edge(&d,&mut bad,&set,0,&n,"Geometry").unwrap();let mut modeled=d.clone();store(&mut modeled,&bad).unwrap();assert!(af::modeling_nodes::apply_object_layer_geometry(&modeled,&bad.id,&out).is_err());
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.;s.model=lighting::Model::MetallicRoughness;s.ior=1.65;s.transmission=0.8;s.transmission_roughness=0.25;store(&mut d,&w).unwrap();
 let glass=lighting::surface(&d,&id).unwrap();assert_eq!([glass.ior,glass.transmission,glass.transmission_roughness],[1.65,0.8,0.25]);assert_eq!(d.composition().layers[0].material.as_ref(),Some(&material));
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);let mut s=Session::new(scatter.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&scatter);
 assert!(gm::direct_applied(&d,&w.id,&out));
 // Independent Instance is an actual opaque renderer path, not an optical control promise.
 let mut independent=w.clone();independent.nodes.retain(|n|n.id!=out);let inst=add(&mut independent,"instance_source");let set=independent.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();
 let detached=gm::detach_direct(&d,&w.id,&out).unwrap();let mut next=detached.clone();
 let refused=edge(&detached,&mut independent,&inst,0,&set,"Geometry").and_then(|_|store(&mut next,&independent));assert!(refused.is_err());
}
#[test]#[ignore="native GPU exact graph-linked material optics"]
fn native_graph_backlit_sss_pixels_match_existing_direct_surface(){
 let(mut d,mut w,id,mat,_)=fixture();let t=Time::new(0,1).unwrap();let gpu=|x:&Document|af::render::at_time_gpu_cancelable(x,t,&||false).unwrap().readback_image().unwrap();
 let baseline=gpu(&d);let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=1.;s.scatter_radius=[20.,10.,5.];store(&mut d,&w).unwrap();let scatter=gpu(&d);
 assert_ne!(baseline.pixels,scatter.pixels);let c=scatter.pixels[48*96+48];assert_eq!(c[3],1.);for (k,r) in [20.,10.,5.].into_iter().enumerate(){let tau:f64=20./r;let expected=tau*(-tau).exp()/(4.*std::f64::consts::PI);assert!((c[k]as f64-expected).abs()<0.00012,"{c:?} expected {expected}");}
 assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,scatter.pixels);
 node(&mut w,&mat).material.as_mut().unwrap().subsurface=0.;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,baseline.pixels);assert_eq!(lighting::surface(&d,&id).unwrap().subsurface,0.);
}

fn glass_graph()->(Document,Document,wf::Workflow,String,String){
 let mut d=af::editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=128;c.height=96;
 let(d,panel)=af::primitives::add(&d,"cube").unwrap();let(mut d,glass)=af::primitives::add(&d,"cube").unwrap();
 for(id,x,z,scale)in[(&panel,100.,-50.,[0.35,0.8,0.02]),(&glass,64.,30.,[0.55,0.5,0.09])]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[x,48.,z];t.rotation=[0.;3];t.scale=scale;}
 let light=lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()};
 lighting::set(&mut d,&panel,lighting::Surface{emission:1.,color:[1.,0.,0.],..Default::default()},light.clone()).unwrap();
 let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,transmission:1.,transmission_roughness:0.6,..Default::default()};
 lighting::set(&mut d,&glass,surface.clone(),light).unwrap();
 af::editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine;q.final_render.scene_refraction=true;q.final_render.transport_samples=16;q.preview.scene_refraction=false;
 let local=d.clone();let mut w=wf::new_workflow("native-optics-glass","Native graph rough entry");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&glass)).unwrap();let src=n.id.clone();w.nodes.push(n);
 let mat=add(&mut w,"material");*node(&mut w,&mat).material.as_mut().unwrap()=surface;
 let set=add(&mut w,"set_material");edge(&d,&mut w,&set,0,&src,"Geometry").unwrap();edge(&d,&mut w,&set,1,&mat,"Material").unwrap();
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&out,0,&set,"Geometry").unwrap();
 store(&mut d,&w).unwrap();d=gm::apply_direct(&d,&w.id,&out).unwrap();w=wf::read(&d).unwrap().workflows.remove(0);
 (d,local,w,glass,mat)
}
#[test]#[ignore="native GPU exact graph-linked rough entry"]
fn native_graph_rough_entry_matches_direct_surface_and_live_control(){
 let(mut d,local,mut w,glass,mat)=glass_graph();
 let t=Time::new(0,1).unwrap();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
 let rough=gpu(&d);assert_eq!(rough.pixels,gpu(&local).pixels,"same native graph and direct material renderer");
 node(&mut w,&mat).material.as_mut().unwrap().transmission_roughness=0.;store(&mut d,&w).unwrap();
 let clear=gpu(&d);assert_ne!(clear.pixels,rough.pixels);let fr=((1.5f32-1.)/(1.5+1.)).powi(2);let expected=(1.-fr).powi(2)*(1.+fr*fr);
 assert!((clear.pixels[48*128+64][0]-expected).abs()<0.0001);
 node(&mut w,&mat).material.as_mut().unwrap().transmission_roughness=0.6;store(&mut d,&w).unwrap();
 assert_eq!(gpu(&d).pixels,rough.pixels);assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,rough.pixels);assert_eq!(lighting::surface(&d,&glass).unwrap().transmission_roughness,0.6);
}

fn mapped_fixture()->(Document,wf::Workflow,String,String,String,String){
 let(mut d,mut w,id,mat,out)=fixture();
 let file=std::env::temp_dir().join(format!("mapped-scatter-white-{}.png",std::process::id()));
 // Exact 8×8 RGB opaque white PNG, no authored alpha channel.
 std::fs::write(&file,[137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,8,0,0,0,8,8,2,0,0,0,75,109,41,220,0,0,0,15,73,68,65,84,120,156,99,248,143,3,48,12,45,9,0,186,30,191,65,48,147,10,252,0,0,0,0,73,69,78,68,174,66,96,130]).unwrap();
 d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(file.to_string_lossy().into_owned()),duration:None,id:"scatter-white".into(),name:"Opaque base".into(),kind:"image".into(),size:[8.;2],color_linear:[1.;4]});
 for f in ["project-items.v1","media-sources.v1","primitive-textures.v1"]{af::editor::feature(&mut d,f);}
 let mut src=wf::new_node(&w,"project_source");wf::bind(&d,&mut src,"scatter-white").unwrap();let sid=src.id.clone();w.nodes.push(src);
 edge(&d,&mut w,&mat,0,&sid,"Image").unwrap();node(&mut w,&mat).material.as_mut().unwrap().model=lighting::Model::MetallicRoughness;
 store(&mut d,&w).unwrap();(d,w,id,mat,out,sid)
}
#[test]
fn mapped_scatter_whole_graph_actual_map_ports_and_undo(){
 let(mut d,mut w,id,mat,out,sid)=mapped_fixture();
 let maps=add(&mut w,"texture_maps");edge(&d,&mut w,&maps,0,&sid,"Image").unwrap();
 for(i,port)in[(1,"Normal"),(2,"Roughness"),(3,"Metallic"),(4,"Occlusion"),(5,"Height")]{edge(&d,&mut w,&mat,i,&maps,port).unwrap();}
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.8;s.scatter_radius=[20.,10.,5.];
 store(&mut d,&w).unwrap();let s=lighting::surface(&d,&id).unwrap();assert_eq!(s.subsurface,0.8);assert!(s.texture.is_some()&&s.maps.roughness.is_some()&&s.maps.normal.is_some()&&s.maps.occlusion.is_some()&&s.maps.metallic.is_some());
 assert!(d.required_features.iter().any(|f|f==lighting::MAPPED_SUBSURFACE_FEATURE));assert!(d.required_features.iter().any(|f|f==lighting::CLOSED_SUBSURFACE_FEATURE));
 assert!(gm::direct_applied(&d,&w.id,&out));assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let good=d.clone();let mut bad=w.clone();node(&mut bad,&mat).material.as_mut().unwrap().transmission=0.2;assert!(store(&mut d.clone(),&bad).is_err());
 let mut bad=w.clone();node(&mut bad,&mat).material.as_mut().unwrap().maps.displacement=1.;assert!(store(&mut d.clone(),&bad).is_err());
 let mut bad=d.clone();bad.required_features.retain(|f|f!=lighting::MAPPED_SUBSURFACE_FEATURE);assert!(bad.validate().is_err());
 wf::connect_in_document(&d,&mut w,&mat,4,None).unwrap();store(&mut d,&w).unwrap();assert_eq!(lighting::surface(&d,&id).unwrap().subsurface,0.8);
 let mut s=Session::new(good.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&good);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
#[test]
fn actual_recovered_processed_instance_all_maps_scatter_authoring(){
 let path=std::env::var_os("AF_R70_SCATTER_RECOVERY").expect("read-only actual R69 recovery copy");let mut d=af::storage::open(std::path::Path::new(&path)).unwrap();let before=d.clone();
 let mut w=wf::read(&d).unwrap().workflows.remove(0);let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();let owner=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().object_layer.clone().unwrap();let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.8;s.scatter_radius=[20.,10.,5.];store(&mut d,&w).unwrap();
 let linked=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let s=materials::get(&d,&linked).unwrap().resolved(&d).unwrap();assert_eq!(s.subsurface,0.8);assert!(s.mapping.triplanar());assert!(s.maps.metallic.is_some()||s.maps.workflow.contains_key("Metallic"));assert!(s.maps.occlusion.is_some()||s.maps.workflow.contains_key("Occlusion"));
 assert_eq!(d.composition().layers.iter().find(|l|l.id==source),before.composition().layers.iter().find(|l|l.id==source));assert_eq!(d.composition().layers.iter().find(|l|l.id==owner),before.composition().layers.iter().find(|l|l.id==owner));assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let good=d.clone();let ao=node(&mut w,&mat).inputs[4].clone().unwrap();
 wf::connect_in_document(&d,&mut w,&mat,4,None).unwrap();store(&mut d,&w).unwrap();
 let s=materials::get(&d,&linked).unwrap().resolved(&d).unwrap();assert_eq!(s.subsurface,0.8);assert!(s.maps.occlusion.is_none()&&!s.maps.workflow.contains_key("Occlusion"));
 wf::connect_in_document(&d,&mut w,&mat,4,Some(ao)).unwrap();store(&mut d,&w).unwrap();assert_eq!(d,good);

}
#[test]#[ignore="exclusive native GPU"]
fn actual_mapped_white_scatter_known_answer_and_metallic_fraction(){
 for tri in [false,true]{
  let(mut d,mut w,id,mat,_,sid)=mapped_fixture();if tri{node(&mut w,&mat).material.as_mut().unwrap().mapping.projection=af::mesh_texture::Projection::Triplanar;store(&mut d,&w).unwrap();}
  let t=Time::new(0,1).unwrap();let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
  let before=gpu(&d);let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=1.;s.scatter_radius=[20.,10.,5.];store(&mut d,&w).unwrap();let scatter=gpu(&d);
  assert_ne!(before.pixels,scatter.pixels);let c=scatter.pixels[48*96+48];for (k,r) in [20.,10.,5.].into_iter().enumerate(){let tau:f64=20./r;let expected=tau*(-tau).exp()/(4.*std::f64::consts::PI);assert!((c[k]as f64-expected).abs()<0.00012,"{c:?} expected {expected}");}
  let maps=add(&mut w,"texture_maps");edge(&d,&mut w,&maps,0,&sid,"Image").unwrap();edge(&d,&mut w,&mat,4,&maps,"Occlusion").unwrap();edge(&d,&mut w,&mat,2,&maps,"Roughness").unwrap();edge(&d,&mut w,&mat,1,&maps,"Normal").unwrap();store(&mut d,&w).unwrap();let mapped=gpu(&d);assert!(mapped.pixels.iter().any(|p|p[0]>0.001));assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,mapped.pixels);
  edge(&d,&mut w,&mat,3,&sid,"Image").unwrap();store(&mut d,&w).unwrap();let metal=gpu(&d);node(&mut w,&mat).material.as_mut().unwrap().subsurface=0.;store(&mut d,&w).unwrap();let off=gpu(&d);
  assert_eq!(metal.pixels,off.pixels,"fully metallic white mask must not scatter, UV/Triplanar {tri}");
  assert_eq!(lighting::surface(&d,&id).unwrap().subsurface,0.);
 }
}
#[test]#[ignore="exclusive native GPU actual R69 recovery"]
fn actual_recovered_processed_instance_mapped_subsurface_and_occlusion_pixels(){
 let path=std::env::var_os("AF_R70_SCATTER_RECOVERY").expect("read-only actual R69 recovery copy");let mut d=af::storage::open(std::path::Path::new(&path)).unwrap();
 let mut w=wf::read(&d).unwrap().workflows.remove(0);let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();let owner=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().object_layer.clone().unwrap();let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 d.composition_mut().width=320;d.composition_mut().height=240;
 let controller=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();controller.visible=true;controller.modifiers.iter_mut().find(|m|af::mograph::is_distribution(m)).unwrap().copies=2;
 d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap().visible=false;
 let t=Time::new(0,1).unwrap();let plan=af::mograph3d::plan(&d,&owner,t,af::parenting3d::IDENTITY).unwrap();let a=af::parenting3d::point(plan.placements[0].world,[0.;3]);let b=af::parenting3d::point(plan.placements[1].world,[0.;3]);let target=std::array::from_fn(|i|(a[i]+b[i])*0.5);
 af::editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.mapped_secondary=false;q.direct_shadows=false;q.transport_samples=9;
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target,yaw:30.,pitch:20.,distance:700.,focal:Some(300.),..Default::default()}).unwrap();
 let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let before=gpu(&d);assert!(before.pixels.iter().any(|p|p[3]>0.5));
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.8;s.scatter_radius=[60.,30.,15.];store(&mut d,&w).unwrap();
 let scatter=gpu(&d);let delta=before.pixels.iter().zip(&scatter.pixels).filter(|(a,b)|a!=b).count();assert!(delta>20,"actual recovered SSS pixel delta {delta}");
 let ao=node(&mut w,&mat).inputs[4].clone().unwrap();wf::connect_in_document(&d,&mut w,&mat,4,None).unwrap();store(&mut d,&w).unwrap();let no_ao=gpu(&d);let ao_delta=no_ao.pixels.iter().zip(&scatter.pixels).filter(|(a,b)|a!=b).count();assert!(ao_delta>0,"actual mapped occlusion contributes");
 wf::connect_in_document(&d,&mut w,&mat,4,Some(ao)).unwrap();store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,scatter.pixels);assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,scatter.pixels);
 node(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=Some(0.);store(&mut d,&w).unwrap();let cavity0=gpu(&d);
 let cavity_delta=cavity0.pixels.iter().zip(&scatter.pixels).filter(|(a,b)|a!=b).count();assert!(cavity_delta>0,"actual SSS with Local Cavity strength changes pixels");
 node(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=Some(1.);store(&mut d,&w).unwrap();let full=gpu(&d);
 assert!(full.pixels.iter().zip(&scatter.pixels).all(|(a,b)|a.iter().zip(b).all(|(x,y)|(x-y).abs()<=1e-6)),"uniform broad AO disabled, full local cavity equals old baked map within arithmetic witness");
 node(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=None;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,scatter.pixels);
 println!("Actual same SSS artist graph with triplanar Local Cavity strength changed {cavity_delta} native GPU pixels; restored.");

 node(&mut w,&mat).material.as_mut().unwrap().subsurface=0.;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,before.pixels);
 println!("Actual recovered mapped closed Instance SSS changed {delta} pixels, AO changed {ao_delta}; exact rewire/restore/reopen.");
 if let Some(dir)=std::env::var_os("AF_R70_SCATTER_IMAGES"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("without-sss",&before),("mapped-sss",&scatter),("mapped-sss-no-ao",&no_ao)]{std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
}

#[test]
fn actual_recovered_triplanar_cavity_checkbox_with_sss(){
 let path=std::env::var_os("AF_R70_SCATTER_RECOVERY").expect("read-only user recovery");let mut d=af::storage::open(std::path::Path::new(&path)).unwrap();let mut w=wf::read(&d).unwrap().workflows.remove(0);let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();let owner=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().object_layer.clone().unwrap();
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.subsurface=0.8;s.maps.cavity_strength=Some(0.65);store(&mut d,&w).unwrap();
 let id=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let s=materials::get(&d,&id).unwrap().resolved(&d).unwrap();assert_eq!(s.subsurface,0.8);assert_eq!(s.maps.cavity_strength,Some(0.65));assert!(s.mapping.triplanar());assert!(d.required_features.iter().any(|f|f==lighting::TRIPLANAR_CAVITY_FEATURE));
 let good=d.clone();let mut missing=d.clone();missing.required_features.retain(|f|f!=lighting::TRIPLANAR_CAVITY_FEATURE);assert!(missing.validate().is_err());
 node(&mut w,&mat).material.as_mut().unwrap().maps.cavity_strength=Some(0.);store(&mut d,&w).unwrap();assert_eq!(materials::get(&d,&id).unwrap().resolved(&d).unwrap().maps.cavity_strength,Some(0.));
 let mut session=Session::new(good.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&good);assert_eq!(Document::parse(&good.serialize().unwrap()).unwrap(),good);
}
#[test]#[ignore="exclusive native GPU actual opacity proof"]
fn mapped_subsurface_refuses_actual_transparent_base_pixels(){
 let(mut d,mut w,_,mat,_,_)=mapped_fixture();let f=std::env::temp_dir().join(format!("mapped-scatter-alpha-{}.png",std::process::id()));let img=af::render::Image{role:af::render::ImageRole::Color,width:8,height:8,time:Time::new(0,1).unwrap(),pixels:vec![[0.1,0.1,0.1,0.5];64]};
 std::fs::write(&f,af::export::image_bytes(&img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();d.assets.iter_mut().find(|a|a.id=="scatter-white").unwrap().path=Some(f.to_string_lossy().into_owned());
 node(&mut w,&mat).material.as_mut().unwrap().subsurface=0.8;store(&mut d,&w).unwrap();let r=af::render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false);let err=match r{Ok(_)=>panic!("transparent base must not be admitted to a closed medium"),Err(e)=>e};assert!(err.message.contains("opaque base pixels")||err.message.contains("opaque"),"{err:?}");
}

#[test]
fn native_subsurface_image_map_wires_distinct_disconnect_and_undo() {
 let(mut d,mut w,id,mat,out,sid)=mapped_fixture();
 let original=d.clone();
 let surface=node(&mut w,&mat).material.as_mut().unwrap();surface.subsurface=0.65;
 edge(&d,&mut w,&mat,6,&sid,"Image").unwrap();
 edge(&d,&mut w,&mat,7,&sid,"Image").unwrap();
 store(&mut d,&w).unwrap();
 let linked=lighting::surface(&d,&id).unwrap();
 assert_eq!(linked.subsurface,0.65);
 assert!(linked.maps.workflow.contains_key(lighting::SSS_STRENGTH_ROLE));
 assert!(linked.maps.workflow.contains_key(lighting::SSS_TINT_ROLE));
 assert_eq!(d.composition().layers[0].source,original.composition().layers[0].source);
 assert!(gm::direct_applied(&d,&w.id,&out));
 assert!(d.required_features.iter().any(|f|f=="subsurface-image-maps.v1"));
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let both=d.clone();wf::connect_in_document(&d,&mut w,&mat,6,None).unwrap();store(&mut d,&w).unwrap();
 let linked=lighting::surface(&d,&id).unwrap();assert!(!linked.maps.workflow.contains_key(lighting::SSS_STRENGTH_ROLE));assert!(linked.maps.workflow.contains_key(lighting::SSS_TINT_ROLE));
 let mut session=Session::new(both.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&both);
 session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}
#[test]#[ignore="exclusive native GPU optical image roles"]
fn native_sss_strength_and_rgb_tint_uv_triplanar_known_answer(){
 for tri in [false,true]{
  let(mut d,mut w,_,mat,_,white)=mapped_fixture();let t=Time::new(0,1).unwrap();
  if tri{node(&mut w,&mat).material.as_mut().unwrap().mapping.projection=af::mesh_texture::Projection::Triplanar;}
  let mut source=|d:&mut Document,w:&mut wf::Workflow,id:&str,pixels:[f32;4]|{
    let path=std::env::temp_dir().join(format!("sss-{id}-{}-{tri}.png",std::process::id()));
    let im=af::render::Image{role:af::render::ImageRole::Color,width:8,height:8,time:t,pixels:vec![pixels;64]};
    std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
    d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:id.into(),name:id.into(),kind:"image".into(),size:[8.;2],color_linear:[1.;4]});
    let mut n=wf::new_node(w,"project_source");wf::bind(d,&mut n,id).unwrap();let nid=n.id.clone();w.nodes.push(n);nid
  };
  let black=source(&mut d,&mut w,"scatter-black",[0.,0.,0.,1.]);let red=source(&mut d,&mut w,"scatter-red",[1.,0.,0.,1.]);
  store(&mut d,&w).unwrap();let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
  let off=gpu(&d);node(&mut w,&mat).material.as_mut().unwrap().subsurface=1.;store(&mut d,&w).unwrap();let on=gpu(&d);
  assert_ne!(off.pixels,on.pixels);let p=on.pixels[48*96+48];assert!(p[0]>0.001&&p[1]>0.001&&p[2]>0.001);
  edge(&d,&mut w,&mat,6,&white,"Image").unwrap();edge(&d,&mut w,&mat,7,&white,"Image").unwrap();store(&mut d,&w).unwrap();let white_on=gpu(&d);
  assert!(white_on.pixels==on.pixels,"white map defaults UV/tri {tri}; center {:?} vs {:?}; delta {}",white_on.pixels[48*96+48],on.pixels[48*96+48],white_on.pixels.iter().zip(&on.pixels).filter(|(a,b)|a!=b).count());
  edge(&d,&mut w,&mat,6,&black,"Image").unwrap();store(&mut d,&w).unwrap();let black_off=gpu(&d);assert!(black_off.pixels==off.pixels,"black strength mask disables scatter UV/tri {tri}; center {:?} vs {:?}",black_off.pixels[48*96+48],off.pixels[48*96+48]);
  edge(&d,&mut w,&mat,6,&white,"Image").unwrap();edge(&d,&mut w,&mat,7,&red,"Image").unwrap();store(&mut d,&w).unwrap();let red_on=gpu(&d);let r=red_on.pixels[48*96+48];
  assert!((r[0]-p[0]).abs()<1e-6&&r[1].abs()<1e-6&&r[2].abs()<1e-6,"RGB tint changed only scatter radiance {r:?} vs {p:?}");
  assert_eq!(gpu(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,red_on.pixels);
  wf::connect_in_document(&d,&mut w,&mat,7,None).unwrap();wf::connect_in_document(&d,&mut w,&mat,6,None).unwrap();store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,on.pixels);
 }
}
#[test]#[ignore="exclusive native reflected optical map proof"]
fn native_independent_instance_sss_map_reflected_offcamera_restore(){
 let(mut d,mut w,target,mat,out,sid)=mapped_fixture();d=gm::detach_direct(&d,&w.id,&out).unwrap();w=wf::read(&d).unwrap().workflows.remove(0);w.nodes.retain(|n|n.id!=out);
 d.composition_mut().width=256;d.composition_mut().height=144;
 let(mut d,mirror)=af::primitives::add(&d,"cube").unwrap();
 for(id,pos,scale)in[(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=pos;p.rotation=[0.;3];p.scale=scale;}
 let light=lighting::Light{ambient:0.55,intensity:1.,direction:[0.,0.,1.],color:[1.;3],fill:None,..Default::default()};
 lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
 lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[0.22;3],model:lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},light).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().visible=false;
 let s=node(&mut w,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.subsurface=0.8;s.scatter_radius=[30.,20.,10.];
 let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let instance=add(&mut w,"instance_source");edge(&d,&mut w,&instance,0,&set,"Geometry").unwrap();store(&mut d,&w).unwrap();w=wf::read(&d).unwrap().workflows.remove(0);let owner=node(&mut w,&instance).object_layer.clone().unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=1;
 let t=Time::new(0,1).unwrap();let path=std::env::temp_dir().join(format!("sss-reflected-black-{}.png",std::process::id()));let im=af::render::Image{role:af::render::ImageRole::Color,width:8,height:8,time:t,pixels:vec![[0.,0.,0.,1.];64]};std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
 d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"sss-reflected-black".into(),name:"Black optical mask".into(),kind:"image".into(),size:[8.;2],color_linear:[1.;4]});let mut v=wf::new_node(&w,"project_source");wf::bind(&d,&mut v,"sss-reflected-black").unwrap();let black=v.id.clone();w.nodes.push(v);store(&mut d,&w).unwrap();
 af::editor::feature(&mut d,"render-engine-properties.v1");af::editor::feature(&mut d,af::scene_render_settings::MAPPED_SECONDARY_FEATURE);
 {let q=&mut d.composition_mut().render_engine.final_render;q.environment_reflections=false;q.environment_diffuse=false;q.direct_shadows=false;q.direct_lights=false;q.diffuse_bounce=false;q.scene_reflections=true;q.mapped_secondary=true;}
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let a=draw(&d);let mut no_reflect=d.clone();no_reflect.composition_mut().render_engine.final_render.scene_reflections=false;let off=draw(&no_reflect);
 edge(&d,&mut w,&mat,6,&black,"Image").unwrap();store(&mut d,&w).unwrap();let b=draw(&d);
 let difference=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();assert!(difference>20,"secondary actual reflected optical strength map {difference}");
 let mut no_reflect=d.clone();no_reflect.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(draw(&no_reflect).pixels,off.pixels);
 edge(&d,&mut w,&mat,6,&sid,"Image").unwrap();store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,a.pixels);assert_eq!(draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,a.pixels);
 println!("Actual off-camera secondary optical map changes {difference} reflected pixels; exact restore.");
}
#[test]
fn optical_still_native_extent_differs_from_viewer_canvas(){
 let(d,mut w,_,_,_,sid)=mapped_fixture();let sink=add(&mut w,"image_output");edge(&d,&mut w,&sink,0,&sid,"Image").unwrap();
 let(built,comp_id)=wf::build_preview(&d,&w,&sink).unwrap();let c=built.compositions.iter().find(|c|c.id==comp_id).unwrap();
 let asset=d.assets.iter().find(|a|a.id=="scatter-white").unwrap();assert_eq!(asset.size,[8.;2]);assert!(c.width>8&&c.height>8);
 let source=c.layers.iter().find(|l|l.source.as_deref()==Some("scatter-white")).unwrap();assert_eq!(source.size,[8.;2]);
 println!("Native still is 8x8, Viewer compiler places source into {}x{} canvas; material source must not sample Viewer padding.",c.width,c.height);
}
#[test]
fn optional_sss_socket_storage_preserves_legacy_six_and_marks_connected(){
 let(mut d,mut w,_,mat,_,sid)=mapped_fixture();let count=|d:&Document|d.extensions[wf::EXT]["workflows"][0]["nodes"].as_array().unwrap().iter().find(|n|n["id"]==mat).unwrap()["inputs"].as_array().unwrap().len();
 assert_eq!(count(&d),6);assert_eq!(node(&mut w,&mat).inputs.len(),9);assert!(!d.required_features.iter().any(|f|f==lighting::SUBSURFACE_IMAGE_MAPS_FEATURE));
 edge(&d,&mut w,&mat,6,&sid,"Image").unwrap();store(&mut d,&w).unwrap();assert_eq!(count(&d),8);assert!(d.required_features.iter().any(|f|f==lighting::SUBSURFACE_IMAGE_MAPS_FEATURE));
 let mut missing=d.clone();missing.required_features.retain(|f|f!=lighting::SUBSURFACE_IMAGE_MAPS_FEATURE);assert!(missing.validate().is_err());
 wf::connect_in_document(&d,&mut w,&mat,6,None).unwrap();store(&mut d,&w).unwrap();assert_eq!(count(&d),6);assert_eq!(node(&mut wf::read(&d).unwrap().workflows[0],&mat).inputs.len(),9);
}
#[test]#[ignore="exclusive native spatial SSS map coordinates"]
fn native_sss_spatial_mask_real_uv_triplanar_pattern_and_mapping(){
 for tri in [false,true]{
  let(mut d,mut w,_,mat,_,_)=mapped_fixture();let t=Time::new(0,1).unwrap();
  let path=std::env::temp_dir().join(format!("sss-spatial-mask-{}-{tri}.png",std::process::id()));
  let pixels=(0..64).map(|i|if i%8<4{[0.,0.,0.,1.]}else{[1.;4]}).collect();let im=af::render::Image{role:af::render::ImageRole::Color,width:8,height:8,time:t,pixels};
  std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
  d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"sss-split".into(),name:"Asymmetric SSS mask".into(),kind:"image".into(),size:[8.;2],color_linear:[1.;4]});let mut v=wf::new_node(&w,"project_source");wf::bind(&d,&mut v,"sss-split").unwrap();let src=v.id.clone();w.nodes.push(v);
  let s=node(&mut w,&mat).material.as_mut().unwrap();if tri{s.mapping.projection=af::mesh_texture::Projection::Triplanar;}s.subsurface=1.;store(&mut d,&w).unwrap();
  let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
  let on=gpu(&d);edge(&d,&mut w,&mat,6,&src,"Image").unwrap();store(&mut d,&w).unwrap();let mixed=gpu(&d);
  let mut dark=0;let mut preserved=0;for(a,b)in on.pixels.iter().zip(&mixed.pixels){if a[0]>0.001{if b[0]<a[0]*0.05{dark+=1;}if (a[0]-b[0]).abs()<1e-6{preserved+=1;}}}assert!(dark>20&&preserved>20,"actual spatial pattern {tri}: dark {dark}, preserved {preserved}");
  let old=node(&mut w,&mat).material.as_ref().unwrap().mapping.clone();node(&mut w,&mat).material.as_mut().unwrap().mapping.offset[0]+=0.25;store(&mut d,&w).unwrap();assert_ne!(gpu(&d).pixels,mixed.pixels);
  node(&mut w,&mat).material.as_mut().unwrap().mapping=old;store(&mut d,&w).unwrap();assert!(gpu(&d).pixels==mixed.pixels);
  println!("SSS spatial UV/tri={tri}: dark={dark}, unchanged={preserved}; actual authored mapping offset changed and restored pixels.");
 }
}
#[test]
fn optional_sss_map_workflow_preset_legacy_import_and_new_independent_wires(){
 let mut d=af::editor::blank();let mut w=wf::new_workflow("optical-preset","Optical preset");let mat=add(&mut w,"material");let source=add(&mut w,"canvas");
 let bytes=wf::preset(&w).unwrap();let text=String::from_utf8(bytes.clone()).unwrap();assert!(!text.contains("Subsurface Strength"));
 let mut reopened=wf::import(&bytes,&d).unwrap();assert_eq!(node(&mut reopened,&mat).inputs.len(),9);assert_eq!(reopened,w);
 edge(&d,&mut w,&mat,6,&source,"Image").unwrap();edge(&d,&mut w,&mat,7,&source,"Image").unwrap();let reopened=wf::import(&wf::preset(&w).unwrap(),&d).unwrap();assert_eq!(reopened,w);
 store(&mut d,&reopened).unwrap();assert!(d.required_features.iter().any(|f|f==lighting::SUBSURFACE_IMAGE_MAPS_FEATURE));
}

fn emission_fixture(tri:bool)->(Document,wf::Workflow,String,String,String){
    let(mut d,mut w,id,mat,_,_)=mapped_fixture();let t=Time::new(0,1).unwrap();
    let path=std::env::temp_dir().join(format!("native-window-mask-{}-{tri}.png",std::process::id()));
    let pixels=(0..64).map(|i|if i%8<4{[0.,0.,0.,1.]}else{[1.;4]}).collect();let im=af::render::Image{role:af::render::ImageRole::Color,width:8,height:8,time:t,pixels};
    std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
    d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"window-emission-mask".into(),name:"Asymmetric native window mask".into(),kind:"image".into(),size:[8.;2],color_linear:[1.;4]});
    let mut src=wf::new_node(&w,"project_source");wf::bind(&d,&mut src,"window-emission-mask").unwrap();let source=src.id.clone();w.nodes.push(src);
    // Connect while intensity is zero, then author independent tint/strength.
    edge(&d,&mut w,&mat,8,&source,"Image").unwrap();
    let surf=node(&mut w,&mat).material.as_mut().unwrap();surf.model=lighting::Model::MetallicRoughness;surf.color=[0.;3];surf.specular=0.;surf.roughness=1.;surf.metallic=0.;surf.emission=2.;surf.emission_color=[1.,0.2,0.05];
    if tri{surf.mapping.projection=af::mesh_texture::Projection::Triplanar;}
    af::editor::feature(&mut d,"emission-color.v1");
    store(&mut d,&w).unwrap();(d,w,id,mat,source)
}
#[test]
fn native_emission_mask_socket_saved_and_incompatible_height_refused(){
    let(d,w,id,mat,source)=emission_fixture(false);let s=lighting::surface(&d,&id).unwrap();assert_eq!(wf::inputs(w.nodes.iter().find(|n|n.id==mat).unwrap())[8],lighting::EMISSION_MASK_ROLE);
    assert!(s.maps.workflow.contains_key(lighting::EMISSION_MASK_ROLE));assert!(d.required_features.iter().any(|f|f==lighting::EMISSION_MASK_FEATURE));
    assert!(af::creative::workflow::catalog().as_array().unwrap().iter().any(|v|v["kind"]=="material"&&v["inputs"].as_array().unwrap().iter().any(|p|p==lighting::EMISSION_MASK_ROLE)));
    let mut missing=d.clone();missing.required_features.retain(|f|f!=lighting::EMISSION_MASK_FEATURE);assert!(missing.validate().is_err());assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    let mut invalid=w.clone();assert!(edge(&d,&mut invalid,&mat,5,&source,"Image").and_then(|_|store(&mut d.clone(),&invalid)).is_err());
    let mut invalid=w.clone();node(&mut invalid,&mat).material.as_mut().unwrap().transmission=0.5;assert!(store(&mut d.clone(),&invalid).is_err());
    let mut invalid=w.clone();node(&mut invalid,&mat).material.as_mut().unwrap().subsurface=0.5;assert!(store(&mut d.clone(),&invalid).is_err());
    let mut session=Session::new(d.clone()).unwrap();let mut detached=d.clone();let mut w=w;node(&mut w,&mat).material.as_mut().unwrap().emission=0.;wf::connect_in_document(&d,&mut w,&mat,8,None).unwrap();store(&mut detached,&w).unwrap();
    assert!(!lighting::surface(&detached,&id).unwrap().maps.workflow.contains_key(lighting::EMISSION_MASK_ROLE));session.apply(0,&[Command::ReplaceDocument{document:detached.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&detached);
}
#[test]#[ignore="exclusive native Metal actual primary UV/triplanar masked emission, color/coverage and mapping"]
fn actual_emission_mask_primary_uv_triplanar(){
    for tri in [false,true]{
        let(mut d,mut w,_,mat,_)=emission_fixture(tri);let t=Time::new(0,1).unwrap();
        let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
        let on=gpu(&d);node(&mut w,&mat).material.as_mut().unwrap().emission=0.;store(&mut d,&w).unwrap();let off=gpu(&d);
        let mut lit=0;let mut dark=0;for(a,b)in on.pixels.iter().zip(&off.pixels){assert_eq!(a[3],b[3]);if a[3]>0.99{let v=a[0]-b[0];if v>1.8{lit+=1;assert!((a[1]-b[1]-0.4).abs()<0.06);}else if v.abs()<1e-5{dark+=1;}}}eprintln!("native emission spatial {tri}: {lit} lit, {dark} dark opaque pixels");assert!(lit>20&&dark>20);
        node(&mut w,&mat).material.as_mut().unwrap().emission=2.;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,on.pixels);
        node(&mut w,&mat).material.as_mut().unwrap().mapping.offset[0]+=0.25;store(&mut d,&w).unwrap();assert_ne!(gpu(&d).pixels,on.pixels);
    }
}
#[test]#[ignore="exclusive native Metal real offscreen emissive texture reaches reflection and diffuse ray receiver"]
fn actual_emission_mask_secondary_uv_triplanar(){
    for tri in [false,true]{
        let(mut d,mut w,id,mat,_)=emission_fixture(tri);let c=d.composition_mut();c.width=256;c.height=144;
        let tr=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[305.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.42,0.35,0.22];
        let(mut d,receiver)=af::primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
        let light=lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()};af::lighting::set(&mut d,&receiver,lighting::Surface{color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.08,..Default::default()},light.clone()).unwrap();
        af::editor::feature(&mut d,"render-engine-properties.v1");let p=&mut d.composition_mut().render_engine.final_render;p.environment_diffuse=false;p.environment_reflections=false;p.direct_lights=false;p.direct_shadows=false;p.scene_reflections=true;p.diffuse_bounce=false;p.transport_samples=16;
        d.validate().unwrap();let t=Time::new(0,1).unwrap();let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
        let reflected=gpu(&d);let mut off=d.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;let direct=gpu(&off);
        let n=reflected.pixels.iter().zip(&direct.pixels).filter(|(a,b)|a[0]>b[0]+0.005).count();assert!(n>20,"native offscreen emission reflection {tri}: {n}");
        lighting::set(&mut off,&receiver,lighting::Surface{color:[0.75;3],model:lighting::Model::MetallicRoughness,roughness:0.7,..Default::default()},light).unwrap();
        let gi_off=gpu(&off);off.composition_mut().render_engine.final_render.diffuse_bounce=true;let gi_on=gpu(&off);let n=gi_on.pixels.iter().zip(&gi_off.pixels).filter(|(a,b)|a[0]>b[0]+0.002).count();assert!(n>20,"native offscreen emission GI {tri}: {n}");
        // Keep geometry/source/shadow coverage, extinguish only the authored mask emitter.
        node(&mut w,&mat).material.as_mut().unwrap().emission=0.;store(&mut off,&w).unwrap();let unlit=gpu(&off);assert!(gi_on.pixels.iter().zip(&unlit.pixels).filter(|(a,b)|a[0]>b[0]+0.002).count()>20);
    }
}
