use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,geometry::{self,Geometry},modeling_nodes as mn,stone_modifiers::Step,quad_model::{Face,CapTransform}};
fn t()->Time{Time::new(0,1).unwrap()}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn chain()->(Document,wf::Workflow,String,String,String,String,String){
 let p=std::path::PathBuf::from(std::env::var_os("MAPPED_MATERIAL_RECOVERY").expect("Exact copied user mapped R65 artist recovery"));let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let original=d.clone();let mut w=wf::read(&d).unwrap().workflows[0].clone();
 let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();let ext=w.nodes.iter().find(|n|n.kind=="extrude_face").unwrap().id.clone();let smooth=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
 let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();
 let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();let owner=n(&mut w,&instance).object_layer.clone().unwrap();
 // Actual recovered adjacent tapered cap values from the separately
 // qualified artist graph. The original current mapped source remains
 // untouched; this scratch graph owns the one controller geometry override.
 n(&mut w,&ext).modeling=Some(mn::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
 let chip=add(&mut w,"fracture_chip");n(&mut w,&chip).modeling=Some(mn::Settings::StoneModifier{step:Step::FractureChip{id:chip.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});
 let bevel=add(&mut w,"edge_bevel");n(&mut w,&bevel).modeling=Some(mn::Settings::StoneModifier{step:Step::EdgeBevel{id:bevel.clone(),width:1.5,segments:4,profile:None,bypass:false}});
 edge(&d,&mut w,&chip,0,&ext,"Geometry");edge(&d,&mut w,&bevel,0,&chip,"Geometry");n(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});edge(&d,&mut w,&smooth,0,&bevel,"Geometry");
 // Explicitly turn off incompatible Local Cavity; all five authored map
 // links survive. Use actual object-local triplanar projection, no fake UV.
 let surface=n(&mut w,&mat).material.as_mut().unwrap();surface.maps.cavity_strength=None;surface.mapping.projection=af::mesh_texture::Projection::Triplanar;surface.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;
 edge(&d,&mut w,&set,0,&smooth,"Geometry");edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w);
 let asset=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item.to_owned();let recipe=geometry::recipe(d.assets.iter().find(|a|a.id==asset).unwrap()).unwrap();let mesh=geometry::evaluate(&d,recipe,t()).unwrap();
 assert!(matches!(recipe,Geometry::MeshModifiers(_)));assert!(mesh.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id==&bevel)));assert!(mesh.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id==&chip)));
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));
 let bound=af::geometry_material::instance_material_ids(&d,&owner).unwrap().0.unwrap();let surface=af::text3d::materials::get(&d,&bound).unwrap().resolved(&d).unwrap();assert!(surface.mapping.triplanar());assert_eq!(surface.maps.recipes.len(),5);assert_eq!(surface.maps.displacement,0.);
 assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut s=af::session::Session::new(original.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 println!("Actual recovered mapped adjacent taper→Chip→Bevel→Smooth→projected Material→Instance: {} triangles",mesh.mesh.1.len());
 (d,w,owner,source,instance,bevel,asset)
}
#[test]fn actual_r67_recovered_chip_bevel_smooth_projected_material_existing_instance(){let _=chain();}
#[test]#[ignore="Exclusive native Metal merged R67 chain"]fn actual_r67_recovered_chip_bevel_projected_material_gpu_mute_restore(){
 let(mut d,mut w,owner,source,_,bevel,asset)=chain();let center=layer(&d,&source).object_transform.as_ref().unwrap().position;
 d.composition_mut().width=384;d.composition_mut().height=256;
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();l.visible=false;l.object_transform.as_mut().unwrap().scale=[0.13;3];}
 d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=2;
 let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.mapped_secondary=false;q.direct_shadows=false;af::editor::feature(&mut d,"render-engine-properties.v1");
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[center[0]-125.,center[1],center[2]],yaw:30.,pitch:20.,distance:700.,focal:Some(310.),..Default::default()}).unwrap();
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let before=draw(&d);assert!(before.pixels.iter().any(|p|p[3]>0.8));
 n(&mut w,&bevel).muted=true;store(&mut d,&w);let changed=draw(&d);assert_ne!(changed.pixels,before.pixels);assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,asset);
 n(&mut w,&bevel).muted=false;store(&mut d,&w);assert_eq!(draw(&d).pixels,before.pixels);assert_eq!(draw(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,before.pixels);
 println!("Actual projected post-Chip bevel→Smooth→existing Instance mute changed pixels, exact restoration and reopened same material/owner");
}
