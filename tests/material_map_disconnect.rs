use aetherflow_headless as af;
use af::{document::Document,workflows as wf,lighting,geometry_material as gm,session::{Session,Command}};
fn fixture(tri:bool,cavity:bool)->(Document,String,String,String,String){
    let(mut d,cube)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("map-disconnect","Native material disconnect");
    let mut source=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut source,Some(&cube)).unwrap();let geo=source.id.clone();w.nodes.push(source);
    let mut flux=wf::new_node(&w,"image_generate");flux.generation.as_mut().unwrap().image_workflow=Some(af::generation::ImageWorkflow::Flux2Klein);let image=flux.id.clone();w.nodes.push(flux);
    let n=wf::new_node(&w,"texture_maps");let maps=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"material");let mat=n.id.clone();let s=n.material.as_mut().unwrap();
    if tri{s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.displacement=0.003;s.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;}
    if cavity{s.maps.cavity_strength=Some(0.7);}
    w.nodes.push(n);
    let n=wf::new_node(&w,"set_material");let set=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,i,from,port)in[(&maps,0,&image,"Image"),(&set,0,&geo,"Geometry"),(&set,1,&mat,"Material"),(&out,0,&set,"Geometry")]{
        wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();
    }
    let ports=if cavity{vec![(4,"Occlusion")]}else{vec![(0,"Image"),(1,"Normal"),(2,"Roughness"),(3,"Metallic"),(4,"Occlusion"),(5,"Height")]};
    for(i,port)in ports{wf::connect_in_document(&d,&mut w,&mat,i,Some(wf::Link{node:if i==0{image.clone()}else{maps.clone()},port:port.into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    d=gm::apply_direct(&d,&w.id,&out).unwrap();d.validate().unwrap();(d,cube,mat,maps,image)
}
fn wire(d:&Document,mat:&str,index:usize,link:Option<wf::Link>)->Result<Document,String>{
 let mut next=d.clone();let mut b=wf::read(d)?;wf::connect_in_document(d,&mut b.workflows[0],mat,index,link)?;wf::store(&mut next,&b)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
fn node(d:&Document,mat:&str)->wf::Node{wf::read(d).unwrap().workflows[0].nodes.iter().find(|n|n.id==mat).unwrap().clone()}
#[test]
fn disconnect_each_native_map_preserves_authored_controls_and_other_wires(){
 let(d,cube,mat,maps,image)=fixture(true,false);let old=d.clone();let original=node(&old,&mat);let assigned=d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.clone().unwrap();
 let mut s=Session::new(d).unwrap();
 // Height can be disconnected first despite authored nonzero relief.
 for i in [5,1,2,3,4,0]{
  let before=s.snapshot();let previous=node(&before.document,&mat);let next=wire(&before.document,&mat,i,None).unwrap();
  let after=node(&next,&mat);assert_eq!(after.material,original.material);
  for (j,(a,b)) in previous.inputs.iter().zip(&after.inputs).enumerate(){if j==i{assert!(a.is_some()&&b.is_none())}else{assert_eq!(a,b);}}
  assert_eq!(next.composition().layers.iter().find(|l|l.id==cube).unwrap().material.as_ref(),Some(&assigned));
  let surface=lighting::surface(&next,&cube).unwrap();assert!(!surface.maps.has_height_source());assert_eq!(surface.maps.displacement,0.);assert!(surface.maps.displacement_direction.is_default());
  s.apply(s.revision(),&[Command::ReplaceDocument{document:next.clone()}]).unwrap();assert_eq!(s.revision(),before.revision+1);
  assert_eq!(Document::parse(&s.document().serialize().unwrap()).unwrap(),next);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before.document);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&next);
 }
 assert!(!lighting::surface(s.document(),&cube).unwrap().mapping.triplanar());assert!(node(s.document(),&mat).material.unwrap().mapping.triplanar());
 let a=wire(s.document(),&mat,0,Some(wf::Link{node:image,port:"Image".into()})).unwrap();let b=wire(&a,&mat,5,Some(wf::Link{node:maps,port:"Height".into()})).unwrap();
 let surface=lighting::surface(&b,&cube).unwrap();assert_eq!(surface.maps.displacement,0.003);assert!(surface.maps.has_height_displacement());assert_eq!(surface.maps.displacement_direction,lighting::DisplacementDirection::ClosedSurfaceNormal);
 // Base Image is not reinterpreted while other triplanar data maps remain.
 assert!(wire(&old,&mat,0,None).is_err());
}
#[test]
fn last_occlusion_disconnect_is_dormant_cavity_and_reconnect_restores(){
 let(d,cube,mat,maps,_)=fixture(false,true);let initial=lighting::surface(&d,&cube).unwrap();assert_eq!(initial.maps.cavity_strength,Some(0.7));
 let n=wire(&d,&mat,4,None).unwrap();assert_eq!(node(&n,&mat).material.unwrap().maps.cavity_strength,Some(0.7));let effective=lighting::surface(&n,&cube).unwrap();assert_eq!(effective.maps.cavity_strength,None);assert!(!effective.maps.has_occlusion_source());
 let restored=wire(&n,&mat,4,Some(wf::Link{node:maps,port:"Occlusion".into()})).unwrap();assert_eq!(lighting::surface(&restored,&cube).unwrap(),initial);
}
