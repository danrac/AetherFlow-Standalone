use aetherflow_headless as af;
use af::{workflows as wf,document::Time,mograph_collections as collection};
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
#[test]
fn native_2d_collection_viewer_uses_original_composition_and_exact_pixels(){
 let mut d=af::editor::demo();d.composition_mut().width=320;d.composition_mut().height=240;
 let mut w=wf::new_workflow("direct-2d-preview","Native 2D Collection Viewer");
 let mut sources=vec![];
 for id in ["solid-blue","solid-red"]{let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(id)).unwrap();sources.push(n.id.clone());w.nodes.push(n);}
 let bucket=add(&mut w,"object_collection");let instance=add(&mut w,"instance_source");let out=add(&mut w,"mograph_layer");let sink=add(&mut w,"image_output");
 let n=w.nodes.iter_mut().find(|n|n.id==instance).unwrap();af::mograph_instance_2d::set_domain(n,false).unwrap();collection::expose(n,true).unwrap();
 n.collection_seeds.as_mut().unwrap().geometry_selection=collection::Selection::Sequential;
 for(to,i,from,port) in [(&bucket,0,&sources[0],"Layer"),(&bucket,1,&sources[1],"Layer"),(&instance,1,&bucket,"Object Collection"),(&out,0,&instance,"Instances"),(&sink,0,&out,"Layer")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();let w=wf::read(&d).unwrap().workflows.remove(0);d.validate().unwrap();
 let t=Time::new(0,1).unwrap();let raw=af::render::at_time(&d,t).unwrap();
 let(next,cid)=wf::build_preview(&d,&w,&sink).unwrap();assert_eq!(cid,d.composition().id);assert_eq!(next.compositions.len(),d.compositions.len());assert_eq!(next.composition().layers,d.composition().layers);
 assert_eq!(af::render::at_time(&next,t).unwrap().pixels,raw.pixels);
}
