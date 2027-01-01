use aetherflow_headless as af;
use af::{document::{Document,ProjectItem,Time},texture_displace::{Settings,Projection},geometry::{self,Geometry},mesh_modifiers::{Stack,Operation},workflows as wf,session::{Session,Command}};
fn at()->Time{Time::new(0,1).unwrap()}
fn source(d:&Document)->String{d.composition().layers.iter().find(|l|l.scene_3d&&l.source.is_some()&&l.light.is_none()).unwrap().source.clone().unwrap()}
fn add_image(d:&mut Document,id:&str,flip:bool)->std::path::PathBuf{
 let path=std::env::temp_dir().join(format!("native-texture-displace-{}-{id}.png",std::process::id()));
 let mut pixels=Vec::new();for y in 0..32{for x in 0..32{let v=if flip{(31-x)*8+y/8}else{x*8+y/8};pixels.extend_from_slice(&[v as u8,v as u8,v as u8,255]);}}
 image::save_buffer(&path,&pixels,32,32,image::ColorType::Rgba8).unwrap();
 af::editor::feature(d,"project-items.v1");af::editor::feature(d,"media-sources.v1");
 d.assets.push(ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});path
}
#[test]
fn native_still_texture_geometry_graph_same_owner_raw_pixels_and_undo(){
 let(mut d,layer)=af::starter::default_cube().unwrap();let raw=source(&d);let c=d.composition().id.clone();let file=add_image(&mut d,"height-fixture",false);
 let mut w=wf::new_workflow("texture-displace","Texture Displace");let mut base=wf::new_node(&w,"object_layer");wf::bind(&d,&mut base,&c).unwrap();wf::bind_object_layer(&d,&mut base,Some(&layer)).unwrap();let oid=base.id.clone();w.nodes.push(base);
 let mut image=wf::new_node(&w,"project_source");wf::bind(&d,&mut image,"height-fixture").unwrap();let image_id=image.id.clone();w.nodes.push(image);
 let mut n=wf::new_node(&w,"texture_displace");let id=n.id.clone();assert_eq!(wf::inputs(&n),vec!["Geometry","Image"]);assert_eq!(wf::outputs(&n),vec!["Geometry"]);
 n.modeling=Some(af::modeling_nodes::Settings::TextureDisplace{settings:Settings{amount:1.25,..Default::default()}});w.nodes.push(n);let out=wf::new_node(&w,"geometry_output");let sid=out.id.clone();w.nodes.push(out);
 let noise=wf::new_node(&w,"effect:voronoi");let noise_id=noise.id.clone();w.nodes.push(noise);
 assert!(wf::connect_in_document(&d,&mut w,&id,1,Some(wf::Link{node:noise_id.clone(),port:"Image".into()})).is_err());
 w.nodes.retain(|n|n.id!=noise_id);
 for(to,i,from,port)in [(&id,0,&oid,"Geometry"),(&id,1,&image_id,"Layer"),(&sid,0,&id,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert!(d.required_features.iter().any(|f|f==af::texture_displace::FEATURE));
 let applied=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&sid).unwrap();let owner=source(&applied);assert_ne!(raw,owner);
 let mesh=|d:&Document|af::primitives::source_geometry_at(d,d.assets.iter().find(|a|a.id==owner).unwrap(),at()).unwrap();let a=mesh(&applied);
 let mut changed=applied.clone();let mut book=wf::read(&changed).unwrap();let n=book.workflows[0].nodes.iter_mut().find(|n|n.id==id).unwrap();let Some(af::modeling_nodes::Settings::TextureDisplace{settings})=&mut n.modeling else{panic!()};settings.amount=2.5;
 wf::store(&mut changed,&book).unwrap();assert_eq!(source(&changed),owner);let b=mesh(&changed);assert_eq!(a.1,b.1);assert_ne!(a.0,b.0);
 let reopen=Document::parse(&changed.serialize().unwrap()).unwrap();assert_eq!(mesh(&reopen),b);
 let mut session=Session::new(applied.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();session.undo(1).unwrap();assert_eq!(session.document(),&applied);
 assert_eq!(source(&af::modeling_nodes::detach_object_layer_geometry(&changed,&w.id,&sid).unwrap()),raw);
 let _=std::fs::remove_file(file);
}
#[test]
fn native_still_source_replacement_invalidates_actual_geometry_sample_cache(){
 let(mut d,_)=af::starter::default_cube().unwrap();let raw=source(&d);let path=add_image(&mut d,"height-a",false);let other=add_image(&mut d,"height-b",true);
 let base=Geometry::Cube{source:raw,steps:vec![]};let settings=Settings{asset:"height-a".into(),projection:Projection::XY,amount:2.,..Default::default()};
 let recipe=Stack::append(base.clone(),Operation::TextureDisplace{settings:settings.clone()}).unwrap();let a=geometry::evaluate(&d,&recipe,at()).unwrap();
 let edit=Stack::append(base,Operation::TextureDisplace{settings:Settings{amount:3.,..settings}}).unwrap();
 let p=af::profile_capture::begin();let changed=geometry::evaluate(&d,&edit,at()).unwrap();let report=p.finish_report();assert_ne!(a.mesh.0,changed.mesh.0);
 assert!(report.counters.iter().any(|c|c.label=="3D Texture Displace scalar sample cache hit"&&c.sum>0));
 assert!(!report.counters.iter().any(|c|c.label=="3D Texture Displace still decode request"&&c.sum>0));
 // Existing retained native source asset changes on disk; replace by atomic
 // rename so file identity and native raster cache change, not only a UI id.
 std::fs::rename(&other,&path).unwrap();let b=geometry::evaluate(&d,&recipe,at()).unwrap();assert_ne!(a.mesh.0,b.mesh.0);assert_eq!(a.mesh.1,b.mesh.1);assert_eq!(a.uvs,b.uvs);assert_eq!(a.regions,b.regions);assert_eq!(a.lineage,b.lineage);
 let _=std::fs::remove_file(path);
}
#[test]
fn actual_mcp_still_displace_requires_authorized_image_on_create_and_reconfigure(){
 use af::creative::workflow::{self,Edit};use serde_json::json;
 let mut d=af::editor::blank();let c=d.composition().id.clone();let file=add_image(&mut d,"scope-height",false);
 let settings=Settings{amount:1.25,..Default::default()};
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-texture-mcp","createName":"Texture Displace","actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"addNode","nodeKind":"project_source","nodeId":"image","position":[0,200]},
 {"action":"bindItem","nodeId":"image","assetId":"scope-height"},
 {"action":"addNode","nodeKind":"texture_displace","nodeId":"deform","position":[200,0]},
 {"action":"configure","nodeId":"deform","modeling":af::modeling_nodes::Settings::TextureDisplace{settings:settings.clone()}},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"deform","toInput":"Geometry"},
 {"action":"connect","fromNode":"image","fromPort":"Layer","toNode":"deform","toInput":"Image"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"deform","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}]})).unwrap();
 assert!(workflow::check_scope(&d,&c,&e,&|_|false).is_err());
 workflow::check_scope(&d,&c,&e,&|x|x=="scope-height").unwrap();
 let mut session=Session::new(d).unwrap();session.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let before=session.document().clone();let owner=af::live_geometry_output::owner(&before,"native-texture-mcp","out").unwrap();
 let mesh=|d:&Document|geometry::evaluate(d,geometry::recipe(d.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap(),at()).unwrap();
 let a=mesh(&before);assert_eq!(a.mesh.1.len(),192);
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-texture-mcp","actions":[{"action":"configure","nodeId":"deform","modeling":af::modeling_nodes::Settings::TextureDisplace{settings:Settings{amount:2.5,..settings}}}]})).unwrap();
 assert!(workflow::check_scope(&before,&c,&e,&|_|false).is_err(),"reconfigure must not bypass source grant");
 workflow::check_scope(&before,&c,&e,&|x|x=="scope-height").unwrap();
 session.apply(session.revision(),&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(e)}]).unwrap();
 let after=session.document();assert_eq!(af::live_geometry_output::owner(after,"native-texture-mcp","out"),Some(owner.clone()));
 let b=mesh(after);assert_eq!(a.mesh.1,b.mesh.1);assert_ne!(a.mesh.0,b.mesh.0);assert_eq!(a.uvs,b.uvs);assert_eq!(a.regions,b.regions);assert_eq!(a.lineage,b.lineage);
 session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);let _=std::fs::remove_file(file);
}
#[test]
#[ignore="actual Metal native render requires exclusive lease"]
fn native_texture_displace_geometry_visible_without_material_height_or_map_atlas(){
 let(mut d,layer)=af::starter::default_cube().unwrap();let source_id=source(&d);let file=add_image(&mut d,"render-height",false);

 let base=Geometry::Cube{source:source_id,steps:vec![]};
 let make=|amount:f64|{
  let rec=Stack::append(base.clone(),Operation::TextureDisplace{settings:Settings{asset:"render-height".into(),amount,subdivisions:3,..Default::default()}}).unwrap();
  let (mut x,new)=geometry::add_recipe(&d,rec).unwrap();let old=d.composition().layers.iter().find(|l|l.id==layer).unwrap();x.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap().visible=false;
  let owner=x.composition_mut().layers.iter_mut().find(|l|l.id==new).unwrap();owner.object_transform=old.object_transform.clone();owner.transform=old.transform.clone();owner.size=old.size;
  assert!(af::lighting::surface(&x,&new).is_none_or(|s|s.maps.height.is_none()&&s.maps.workflow.is_empty()));
  x.validate().unwrap();x
 };
 let draw=|d:&Document|{af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(d,at(),4,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());let report=p.finish_report();(im.pixels,report)};
 let base=make(0.);let active=make(10.);let(a,_)=draw(&base);let(b,report)=draw(&active);let changed=a.iter().zip(&b).filter(|(a,b)|a.iter().zip(b.iter()).any(|(x,y)|(x-y).abs()>0.005)).count();let visible=a.iter().filter(|p|p[3]>0.1).count();assert!(visible>30&&changed>30,"visible pixels {visible}, displaced changes {changed}");assert!(draw(&active).0==b,"repeat differs");
 eprintln!("native still Texture Displace true visible subdivided geometry, no Material Height graph, {} changed pixels, {} native counters",a.iter().zip(&b).filter(|(a,b)|a!=b).count(),report.counters.len());let _=std::fs::remove_file(file);
}
