use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},workflows as wf,session::{Session,Command}};
use serde_json::{json,Value};
fn add(id:&str,kind:&str)->Value{json!({"action":"addNode","nodeId":id,"nodeKind":kind,"position":[0,0]})}
fn wire(from:&str,port:&str,to:&str,input:&str)->Value{json!({"action":"connect","fromNode":from,"fromPort":port,"toNode":to,"toInput":input})}
fn bind(id:&str,layer:&str)->Value{json!({"action":"bindLayer","nodeId":id,"layerId":layer})}
fn edit(actions:Vec<Value>,extent:Option<[u32;2]>,create:bool)->Edit{let mut v=json!({"workflowId":"mixed-facade","actions":actions});if create{v["createName"]=json!("City Collection");}if let Some(e)=extent{v["textureResolution"]=json!(e);}serde_json::from_value(v).unwrap()}
struct Scratch(std::path::PathBuf);impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn fixture()->(Document,Edit,Scratch){
 let mut base=af::editor::blank();base.composition_mut().width=1920;base.composition_mut().height=1080;base.composition_mut().layers[0].visible=false;
 let(d,a)=af::primitives::add(&base,"cube").unwrap();let(mut d,b)=af::primitives::add(&d,"cube").unwrap();
 for(id,x)in [(&a,280.),(&b,280.)]{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==*id).unwrap();l.visible=false;let p=l.object_transform.as_mut().unwrap();p.position=[x,350.,0.];p.rotation=[0.,12.,0.];p.scale=[0.8,1.5,0.6];}
 let root=Scratch(std::env::temp_dir().join(format!("af-r87-city-material-{}",std::process::id())));std::fs::create_dir_all(&root.0).unwrap();let t=Time::new(0,1).unwrap();
 for (id,mask) in [("facade",false),("windows",true)]{
  let path=root.0.join(format!("{id}.png"));let image=af::render::Image{role:af::render::ImageRole::Color,width:512,height:768,time:t,pixels:(0..512*768).map(|i|{let x=i%512;let y=i/512;let lit=x%64>=10&&x%64<52&&y%96>=15&&y%96<70;if mask{if lit{[1.;4]}else{[0.,0.,0.,1.]}}else if lit{[0.25,0.1,0.035,1.]}else{[0.08,0.1,0.13,1.]}}).collect()};
  std::fs::write(&path,af::export::image_bytes(&image,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
  d.assets.push(af::document::ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[512.,768.],color_linear:[1.;4],path:Some(path.to_string_lossy().into_owned()),duration:None,path_geometry:None,shape:None,primitive:None});
 }
 for f in ["project-items.v1","media-sources.v1","primitive-textures.v1"]{af::editor::feature(&mut d,f);}
 let actions=vec![add("first","object_layer"),bind("first",&a),add("second","object_layer"),bind("second",&b),add("extrude","extrude_face"),wire("second","Geometry","extrude","Geometry"),add("geometry","geometry_collection"),wire("first","Geometry","geometry","Geometry A"),wire("extrude","Geometry","geometry","Geometry B"),add("inst","instance_source"),json!({"action":"configureInstanceCollections","nodeId":"inst","enabled":true,"seeds":{"geometry":19,"material":21,"geometrySelection":"sequential","materialSelection":"sequential"}}),wire("geometry","Geometry Collection","inst","Geometry Collection"),
 add("facade-image","project_source"),json!({"action":"bindItem","nodeId":"facade-image","assetId":"facade"}),add("mask-image","project_source"),json!({"action":"bindItem","nodeId":"mask-image","assetId":"windows"}),add("derive","composite"),json!({"action":"connect","fromNode":"facade-image","fromPort":"Layer","toNode":"derive","toInput":"Image","toInputIndex":0}),json!({"action":"connect","fromNode":"mask-image","fromPort":"Layer","toNode":"derive","toInput":"Image","toInputIndex":1}),add("maps","texture_maps"),wire("derive","Image","maps","Image"),add("facade-material","material"),wire("facade-image","Layer","facade-material","Image"),wire("maps","Roughness","facade-material","Roughness"),wire("mask-image","Layer","facade-material","Emission Mask"),json!({"action":"configure","nodeId":"facade-material","material":{"color":[1,1,1],"metallic":0,"roughness":0.7,"emission":3}}),add("plain-material","material"),json!({"action":"configure","nodeId":"plain-material","material":{"color":[0.03,0.06,0.2],"metallic":0,"roughness":0.8}}),add("materials","material_collection"),wire("facade-material","Material","materials","Material A"),wire("plain-material","Material","materials","Material B"),wire("materials","Material Collection","inst","Material Collection")];
 (d,edit(actions,Some([512,768]),true),root)
}
fn built()->(Session,String,String,Scratch){
 let(d,e,root)=fixture();let comp=d.composition().id.clone();let mut denied=e.clone();denied.texture_resolution=None;assert!(workflow::apply(&d,&comp,&denied).is_err(),"missing bounded texture extent must refuse mixed full canvas");
 assert!(workflow::check_scope(&d,&comp,&e,&|id|id!="windows").is_err());
 workflow::check_scope(&d,&comp,&e,&|_|true).unwrap();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 let next=s.document();assert_eq!(next.composition().layers.len(),d.composition().layers.len()+1);
 let book=wf::read(next).unwrap();let w=book.workflows.into_iter().find(|w|w.id=="mixed-facade").unwrap();assert_eq!([w.width,w.height],[1920,1080]);assert_eq!(w.texture_resolution,Some([512,768]));
 let owner=w.nodes.iter().find(|n|n.id=="inst").unwrap().object_layer.clone().unwrap();
 let l=next.composition().layers.iter().find(|l|l.id==owner).unwrap();let distribution=l.modifiers.iter().find(|m|af::mograph::is_distribution(m)).unwrap().id.clone();
 let e=edit(vec![json!({"action":"configureInstances","nodeId":"inst","distributionId":distribution,"distribution":{"kind":"matrix","rows":1,"spacing":[400,0,0]},"copies":3})],None,false);
 workflow::check_scope(next,&comp,&e,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 (s,comp,owner,root)
}
#[test]
fn mixed_collection_texture_extent_scope_and_modeled_cache_edit(){
 let(mut s,comp,owner,_root)=built();let before=s.document().clone();
 assert!(before.required_features.iter().any(|f|f==wf::MATERIAL_TEXTURE_EXTENT_FEATURE));
 assert!(before.required_features.iter().any(|f|f==af::mograph_collections::EMISSION_COLLECTION_FEATURE));
 let r=af::mograph_collections::owner(&before,&owner,Time::new(0,1).unwrap()).unwrap().unwrap();assert_eq!(r.geometry.len(),2);assert_eq!(r.materials.len(),2);
 let surface=&r.materials[0].1;assert!(surface.maps.workflow.contains_key(af::lighting::EMISSION_MASK_ROLE));assert!(surface.maps.workflow.contains_key("Roughness"));
 let bad=edit(vec![json!({"action":"configure","nodeId":"facade-material","name":"Invalid extent"})],Some([1920,1080]),false);let rev=s.revision();assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(bad)}]).is_err());assert_eq!(s.document(),&before);
 let changed=edit(vec![json!({"action":"configure","nodeId":"facade-material","material":{"color":[0.8,0.7,1],"metallic":0,"roughness":0.7,"emission":3}})],None,false);
 workflow::check_scope(&before,&comp,&changed,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(changed)}]).unwrap();assert_eq!(s.document().composition().layers,before.composition().layers);
 assert_eq!(Document::parse(&s.document().serialize().unwrap()).unwrap(),*s.document());s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);
 let mut missing=before.clone();missing.required_features.retain(|f|f!=wf::MATERIAL_TEXTURE_EXTENT_FEATURE);assert!(missing.validate().is_err());
 let mut missing=before.clone();missing.required_features.retain(|f|f!=af::mograph_collections::EMISSION_COLLECTION_FEATURE);assert!(missing.validate().is_err());
}
#[test]
#[ignore="exclusive GPU, 1920x1080 city mixed collection with actual 512x768 map"]
fn actual_city_collection_texture_extent_and_emission_render(){
 let(mut s,comp,_owner,_root)=built();let before=s.document().clone();let t=Time::new(0,1).unwrap();let w=wf::read(&before).unwrap().workflows.into_iter().find(|w|w.id=="mixed-facade").unwrap();
 let tex=wf::evaluate_image_branch_gpu_cancelable(&before,&w,"maps","Roughness",t,&||false).unwrap();assert_eq!([tex.width(),tex.height()],[512,768]);drop(tex);
 let gpu=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let on=gpu(&before);assert_eq!([on.width,on.height],[1920,1080]);
 let off=edit(vec![json!({"action":"configure","nodeId":"facade-material","material":{"color":[1,1,1],"metallic":0,"roughness":0.7,"emission":0}})],None,false);
 workflow::check_scope(&before,&comp,&off,&|_|true).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(off)}]).unwrap();let dark=gpu(s.document());
 let mut lit=0;let mut unchanged=0;for(a,b)in on.pixels.iter().zip(&dark.pixels){assert_eq!(a[3],b[3]);if a[0]-b[0]>1.{lit+=1;}else if a==b{unchanged+=1;}}assert!(lit>100&&unchanged>1000,"lit {lit}, unchanged {unchanged}");
 s.undo(s.revision()).unwrap();assert_eq!(gpu(s.document()).pixels,on.pixels);
 eprintln!("actual 1920x1080 mixed native Collection: 512x768 evaluated roughness; {lit} lit mask pixels, {unchanged} exact unaffected, Undo raw exact");
}
