use aetherflow_headless as af;
use af::{workflows as wf,document::{Document,Time},geometry_material as gm,lighting,session::{Command,Session}};
fn at()->Time{Time::new(0,1).unwrap()}
fn fixture()->(Document,String,String,String){
 let(mut d,l)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();let mut w=wf::new_workflow("scalar-base-height","Native scalar base Height");
 let mut g=wf::new_node(&w,"object_layer");wf::bind(&d,&mut g,&comp).unwrap();wf::bind_object_layer(&d,&mut g,Some(&l)).unwrap();let gid=g.id.clone();w.nodes.push(g);
 let mut h=wf::new_node(&w,"effect:com.aetherflow.builtin.voronoi-noise");let hid=h.id.clone();let p=&mut h.effect.as_mut().unwrap().params;for(k,v)in[("mode",1.),("scale",24.),("seed",17.),("edge_width",2.),("edge_feather",3.),("speed",0.)]{p.insert(k.into(),v);}w.nodes.push(h);
 let mut m=wf::new_node(&w,"material");let mid=m.id.clone();let s=m.material.as_mut().unwrap();s.color=[0.27,0.46,0.32];s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=0.03;w.nodes.push(m);
 let set=wf::new_node(&w,"set_material");let sid=set.id.clone();w.nodes.push(set);let out=wf::new_node(&w,"geometry_output");let oid=out.id.clone();w.nodes.push(out);
 for(to,i,from,port)in[(&mid,5,&hid,"Image"),(&sid,0,&gid,"Geometry"),(&sid,1,&mid,"Material"),(&oid,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let d=gm::apply_direct(&d,&w.id,&oid).unwrap();(d,l,mid,hid)
}
fn init(){let p=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(p,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();}
#[test]
fn scalar_base_procedural_height_native_owner_marker_disconnect_undo(){
 init();let(d,l,m,_)=fixture();let s=lighting::surface(&d,&l).unwrap();assert_eq!(s.color,[0.27,0.46,0.32]);assert!(s.texture.is_none());assert_eq!(s.maps.workflow.keys().collect::<Vec<_>>(),vec![&"Height".to_string()]);assert!(s.maps.has_height_displacement());assert!(d.required_features.iter().any(|f|f==lighting::SCALAR_TRIPLANAR_HEIGHT_FEATURE));
 let mut bad=d.clone();bad.required_features.retain(|f|f!=lighting::SCALAR_TRIPLANAR_HEIGHT_FEATURE);assert!(bad.validate().is_err());
 let mut changed=d.clone();let mut book=wf::read(&changed).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==m).unwrap().inputs[5]=None;wf::store(&mut changed,&book).unwrap();
 let neutral=lighting::surface(&changed,&l).unwrap();assert!(!neutral.maps.has_height_displacement());assert_eq!(neutral.color,s.color);let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();session.undo(1).unwrap();assert_eq!(session.document(),&d);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
#[ignore="Exclusive actual native Metal"]
fn actual_scalar_base_projected_height_no_fake_color_map_native_render(){
 init();let(d,l,m,_)=fixture();let draw=|doc:&Document|{af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(doc,at(),4,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());(im,p.finish_report())};
 let(a,r)=draw(&d);assert!(r.counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));assert_eq!(draw(&d).0.pixels,a.pixels);
 let mut zero=d.clone();let mut book=wf::read(&zero).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==m).unwrap().material.as_mut().unwrap().maps.displacement=0.;wf::store(&mut zero,&book).unwrap();let(b,_)=draw(&zero);assert_ne!(a.pixels,b.pixels);
 assert!(lighting::surface(&d,&l).unwrap().texture.is_none());assert_eq!(d.assets,zero.assets);
}
