use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,geometry_material as gm,modeling_nodes as mn,session::{Session,Command}};
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn fixture()->(Document,wf::Workflow,String,String,String,String){
 let path=std::env::var_os("AF_R68_SHARED_RECOVERY").expect("exact read-only recovered review68 graph");
 let d=af::storage::open(std::path::Path::new(&path)).unwrap();let w=wf::read(&d).unwrap().workflows.remove(0);
 let inst=w.nodes.iter().find(|n|af::mograph_instance_source::is_node(n)).unwrap();let owner=inst.object_layer.clone().unwrap();let instance=inst.id.clone();
 let set=inst.inputs[0].as_ref().unwrap().node.clone();assert_eq!(w.nodes.iter().find(|n|n.id==set).unwrap().kind,"set_material");
 let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();assert_eq!(w.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().mode,"customBevelProfile");
 assert!(!w.nodes.iter().any(|n|n.kind=="geometry_output"));
 (d,w,owner,instance,set,source)
}
fn native_rewire(mut d:Document,mut w:wf::Workflow,owner:String,instance:String,set:String,source:String)->(Document,Document,Document,wf::Workflow,String){
 let original=d.clone();let raw=layer(&d,&source).source.clone();let material=gm::instance_material_ids(&d,&owner).unwrap().0.unwrap();let cache=af::mograph_geometry::override_item(&d,&owner).unwrap().to_owned();
 let n=wf::new_node(&w,"geometry_output");let output=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&output,0,Some(wf::Link{node:set.clone(),port:"Geometry".into()})).unwrap();
 store(&mut d,&w).expect("Unapplied 3D Output must not block independent material-bearing Instance");
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));
 assert_eq!(af::mograph_geometry::override_item(&d,&owner),Some(cache.as_str()));assert_eq!(gm::instance_material_ids(&d,&owner).unwrap().0,Some(material.clone()));assert_eq!(d.assets,original.assets);assert_eq!(d.composition().layers,original.composition().layers);
 let exact=Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(exact,d);
 let mut session=Session::new(original.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&original);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 assert!(!mn::object_geometry_applied(&d,&w.id,&output));
 let preview=d.clone();
 // Rewire the real user's existing Edge Bevel→Set Material branch while
 // both Instance and preview 3D Output are connected. The material/mesh
 // resource identity remains stable and no mandatory Apply is introduced.
 let mut rewire=w.clone();let bevel=rewire.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().id.clone();
 let n=wf::new_node(&rewire,"smooth_subdivision");let smooth=n.id.clone();rewire.nodes.push(n);
 wf::connect_in_document(&d,&mut rewire,&smooth,0,Some(wf::Link{node:bevel.clone(),port:"Geometry".into()})).unwrap();
 wf::connect_in_document(&d,&mut rewire,&set,0,Some(wf::Link{node:smooth.clone(),port:"Geometry".into()})).unwrap();
 let mut rewired=d.clone();store(&mut rewired,&rewire).unwrap();
 assert_eq!(layer(&rewired,&source),layer(&original,&source));assert_eq!(layer(&rewired,&owner),layer(&original,&owner));
 assert_eq!(af::mograph_geometry::override_item(&rewired,&owner),Some(cache.as_str()));assert_eq!(gm::instance_material_ids(&rewired,&owner).unwrap().0,Some(material.clone()));
 let a=d.assets.iter().find(|a|a.id==cache).unwrap();let b=rewired.assets.iter().find(|a|a.id==cache).unwrap();assert_ne!(af::geometry::recipe(a),af::geometry::recipe(b));
 assert_eq!(Document::parse(&rewired.serialize().unwrap()).unwrap(),rewired);
 let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:rewired}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 // A deliberate Apply can later use the one shared actual native source.
 let applied=mn::apply_object_layer_geometry(&d,&w.id,&output).unwrap();
 assert!(mn::object_geometry_applied(&applied,&w.id,&output));assert_eq!(layer(&applied,&owner),layer(&d,&owner));
 assert!(af::mograph_geometry::override_item(&applied,&owner).is_none());assert!(gm::instance_material_ids(&applied,&owner).is_none());
 assert_eq!(layer(&applied,&source).material,Some(material.clone()));assert_ne!(layer(&applied,&source).source,raw);
 assert_eq!(applied.composition().layers.len(),d.composition().layers.len());
 let plan=af::mograph3d::plan(&applied,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.source_item,layer(&applied,&source).source.clone().unwrap());assert_eq!(plan.source_layer.material,Some(material.clone()));
 assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
 let mut invalid=w.clone();let provider=invalid.nodes.iter_mut().find(|n|n.kind=="material").unwrap();let surf=provider.material.as_mut().unwrap();
 assert_eq!(surf.maps.displacement,0.);assert!(surf.mapping.triplanar());surf.maps.displacement=0.02;
 let mut refused=applied.clone();assert!(store(&mut refused,&invalid).unwrap_err().contains("Closed normal displacement"));
 assert_eq!(Document::parse(&applied.serialize().unwrap()).unwrap(),applied);
 let detached=mn::detach_object_layer_geometry(&applied,&w.id,&output).unwrap();
 assert_eq!(layer(&detached,&source),layer(&original,&source));assert_eq!(layer(&detached,&owner),layer(&original,&owner));
 assert_eq!(af::mograph_geometry::override_item(&detached,&owner),Some(cache.as_str()));assert_eq!(gm::instance_material_ids(&detached,&owner).unwrap().0,Some(material));
 assert_eq!(detached.composition().layers.len(),original.composition().layers.len());
 assert_eq!(Document::parse(&detached.serialize().unwrap()).unwrap(),detached);assert!(wf::read(&detached).unwrap().workflows[0].nodes.iter().any(|n|n.id==instance));
 (original,preview,applied,w,output)
}
#[test]
fn actual_recovered_independent_mapped_instance_accepts_unapplied_3d_output_and_exact_owner_transition(){
 let(d,w,owner,inst,set,source)=fixture();native_rewire(d,w,owner,inst,set,source);
}
#[test]
fn actual_recovered_unapplied_preview_and_direct_rewire_no_mandatory_apply(){
 let(mut d,mut w,owner,_inst,set,source)=fixture();let original=d.clone();
 let private=af::mograph_geometry::override_item(&d,&owner).unwrap().to_owned();let material=gm::instance_material_ids(&d,&owner);
 let n=wf::new_node(&w,"geometry_output");let output=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&output,0,Some(wf::Link{node:set.clone(),port:"Geometry".into()})).unwrap();store(&mut d,&w).unwrap();
 assert_eq!(d.composition().layers,original.composition().layers);assert_eq!(d.assets,original.assets);
 let before=d.clone();let bevel=w.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().id.clone();let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&smooth,0,Some(wf::Link{node:bevel,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&set,0,Some(wf::Link{node:smooth,port:"Geometry".into()})).unwrap();store(&mut d,&w).unwrap();
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));
 assert_eq!(af::mograph_geometry::override_item(&d,&owner),Some(private.as_str()));assert_eq!(gm::instance_material_ids(&d,&owner),material);
 assert_ne!(af::geometry::recipe(d.assets.iter().find(|a|a.id==private).unwrap()),af::geometry::recipe(before.assets.iter().find(|a|a.id==private).unwrap()));
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut session=Session::new(before.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}
#[test]#[ignore="exclusive native Metal graph transition"]
fn actual_recovered_mapped_instance_unbound_bound_detach_native_pixels_exact(){
 let(d,w,owner,inst,set,source)=fixture();let(original,preview,applied,w,out)=native_rewire(d,w,owner,inst,set,source.clone());
 let parked=mn::detach_object_layer_geometry(&applied,&w.id,&out).unwrap();
 // Original saved material workflow is 1920×1080; its graph maps
 // alone trip the existing 1 GiB transient guard even at Quarter.
 // Match the same actual authored graph at bounded 480×270 map extent,
 // retaining source mesh, material controls, camera and all placements.
 let gpu=|d:&Document|{let mut d=d.clone();let mut w=wf::read(&d).unwrap().workflows.remove(0);w.width=480;w.height=270;d.composition_mut().width=480;d.composition_mut().height=270;store(&mut d,&w).unwrap();
 af::render::at_time_gpu_preview_cancelable(&d,Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap()};
 let a=gpu(&original);assert!(a.pixels.iter().any(|p|p[3]>0.));
 assert_eq!(a.pixels,gpu(&preview).pixels);assert_eq!(a.pixels,gpu(&applied).pixels);assert_eq!(a.pixels,gpu(&parked).pixels);
}

// Integrated R69 resource admission gate: no reduced map/composition extent,
// no texture cap substitution, no fixture authoring changes before rendering.
#[test]#[ignore="exclusive full native resource/ownership integration qualification"]
fn actual_recovered_mapped_instance_original_extent_full_transition_exact(){
 let(d,w,owner,inst,set,source)=fixture();assert_eq!((d.composition().width,d.composition().height),(1920,1080));
 let(original,preview,applied,w,out)=native_rewire(d,w,owner,inst,set,source);
 let restored=mn::detach_object_layer_geometry(&applied,&w.id,&out).unwrap();
 for is_preview in [true,false]{
  let gpu=|d:&Document|{let t=Time::new(0,1).unwrap();let frame=if is_preview{af::render::at_time_gpu_preview_cancelable(d,t,1,&||false)}else{af::render::at_time_gpu_cancelable(d,t,&||false)}.unwrap();let img=frame.readback_image().unwrap();assert_eq!((img.width,img.height),(1920,1080));img};
  let a=gpu(&original);assert!(a.pixels.iter().any(|p|p[3]>0.));assert_eq!(a.pixels,gpu(&preview).pixels);assert_eq!(a.pixels,gpu(&applied).pixels);assert_eq!(a.pixels,gpu(&restored).pixels);println!("Actual original 1920x1080 extent {} direct/unbound/shared/detached raw exact",if is_preview{"Preview"}else{"Final"});
 }
}
