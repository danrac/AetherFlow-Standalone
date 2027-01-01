use aetherflow_headless::{document::{Document,Time},editor,node_graph,render,workflows as wf,session::{Session,Command}};
fn chain(doc:&Document,count:usize)->(wf::Workflow,String){
 let mut w=wf::new_workflow("large-shader","Large shader");w.width=16;w.height=16;
 let mut src=wf::new_node(&w,"object");wf::bind(doc,&mut src,&doc.assets[0].id).unwrap();
 let mut prev=src.id.clone();w.nodes.push(src);
 for j in 0..count{let mut n=wf::new_node(&w,"effect:invert");n.inputs[0]=Some(wf::Link{node:prev,port:if j==0{"Layer"}else{"Image"}.into()});prev=n.id.clone();w.nodes.push(n);}
 (w,prev)
}
fn fixture()->Document{let mut d=editor::blank();d.composition_mut().width=16;d.composition_mut().height=16;let l=&mut d.composition_mut().layers[0];l.size=[16.;2];l.color_linear=[0.2,0.4,0.6,1.];l.tracks.clear();editor::materialize_sources(&mut d).unwrap();d}
fn authored(doc:&mut Document,w:&wf::Workflow){wf::store(doc,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();}
#[test]
fn expanded_compiled_image_branch_80_effects_actual_cpu_parity_marker_undo_and_reopen(){
 let base=fixture();let (small,small_end)=chain(&base,2);let (w,end)=chain(&base,80);
 let ref_pixels=wf::evaluate_image_branch(&base,&small,&small_end,"Image",Time::new(0,1).unwrap()).unwrap();
 let mut d=base.clone();authored(&mut d,&w);d.validate().unwrap();assert!(d.required_features.iter().any(|f|f==node_graph::EXPANDED_GRAPH_FEATURE));
 let mut bad=d.clone();bad.required_features.retain(|f|f!=node_graph::EXPANDED_GRAPH_FEATURE);assert!(bad.validate().is_err());
 let got=wf::evaluate_image_branch(&d,&w,&end,"Image",Time::new(0,1).unwrap()).unwrap();assert_eq!(render::rgba8(&ref_pixels),render::rgba8(&got));
 let mut built=w.clone();let mut output=wf::new_node(&built,"image_output");output.inputs[0]=Some(wf::Link{node:end,port:"Image".into()});let id=output.id.clone();built.nodes.push(output);
 let (compiled,comp)=wf::build(&d,&built,&id).unwrap();let graph=node_graph::get_for_composition(&compiled,&comp).unwrap();assert_eq!(graph.nodes.len(),82);compiled.validate().unwrap();
 let mut old=d.clone();authored(&mut old,&small);let mut session=Session::new(old.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&old);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let (too_many,_)=chain(&base,128);assert!(wf::check(&wf::Book{version:1,workflows:vec![too_many]}).is_err());
}
#[test]
#[ignore="exclusive native Metal"]
fn expanded_image_branch_80_effects_actual_gpu_parity(){
 init();for depth in [8,16,32]{
  let mut base=fixture();aetherflow_headless::precision::set(&mut base,depth).unwrap();
  let (zero,z)=chain(&base,0);let (small,a)=chain(&base,3);let (large,b)=chain(&base,81);let mut d=base.clone();authored(&mut d,&large);
  let time=Time::new(0,1).unwrap();let raw=wf::evaluate_image_branch_gpu_cancelable(&base,&zero,&z,"Layer",time,&||false).unwrap().readback_image().unwrap();
  let x=wf::evaluate_image_branch_gpu_cancelable(&base,&small,&a,"Image",time,&||false).unwrap().readback_image().unwrap();
  let capture=aetherflow_headless::profile_capture::begin();let y=wf::evaluate_image_branch_gpu_cancelable(&d,&large,&b,"Image",time,&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();
  assert!(x.pixels.iter().any(|p|p[3]>0.1)&&x.pixels!=raw.pixels,"non-vacuous actual invert pixels at {depth}bpc");
  assert!(x.pixels==y.pixels,"long effect chain changes actual precision {depth}bpc");
  assert!(report.counters.iter().any(|c|c.label=="GPU expanded graph effect chunks"&&c.sum==2));eprintln!("81 native effect passes (2 bounded chunks), {depth}bpc odd-invert exact");
 }
}

fn material_chain(effects:usize)->(Document,String,String){
 use aetherflow_headless::{geometry_material as gm,lighting,mesh_texture};
 let(mut d,l)=aetherflow_headless::starter::default_cube().unwrap();let comp=d.composition().id.clone();let mut w=wf::new_workflow("big-height-material","Expanded Height shader");w.width=64;w.height=64;
 let mut g=wf::new_node(&w,"object_layer");wf::bind(&d,&mut g,&comp).unwrap();wf::bind_object_layer(&d,&mut g,Some(&l)).unwrap();let gid=g.id.clone();w.nodes.push(g);
 let mut h=wf::new_node(&w,"effect:com.aetherflow.builtin.voronoi-noise");let mut prev=h.id.clone();let p=&mut h.effect.as_mut().unwrap().params;for(k,v)in[("mode",1.),("scale",24.),("seed",17.),("edge_width",2.),("edge_feather",3.),("speed",0.)]{p.insert(k.into(),v);}w.nodes.push(h);
 for _ in 0..effects{let mut n=wf::new_node(&w,"effect:invert");n.inputs[0]=Some(wf::Link{node:prev,port:"Image".into()});prev=n.id.clone();w.nodes.push(n);}
 let mut m=wf::new_node(&w,"material");let mid=m.id.clone();let s=m.material.as_mut().unwrap();s.color=[0.27,0.46,0.32];s.mapping.projection=mesh_texture::Projection::Triplanar;s.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=0.03;w.nodes.push(m);
 let set=wf::new_node(&w,"set_material");let sid=set.id.clone();w.nodes.push(set);let out=wf::new_node(&w,"geometry_output");let oid=out.id.clone();w.nodes.push(out);
 for(to,i,from,port)in[(&mid,5,&prev,"Image"),(&sid,0,&gid,"Geometry"),(&sid,1,&mid,"Material"),(&oid,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 authored(&mut d,&w);let d=gm::apply_direct(&d,&w.id,&oid).unwrap();(d,l,mid)
}
fn init(){let p=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());aetherflow_headless::plugin_api::configure_external_effects(p,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into(),"studio.aetherflow.invert".into()])).unwrap();}
#[test]
fn expanded_real_material_native_owned_height_without_extra_composition(){
 init();let(d,l,_)=material_chain(80);assert!(d.required_features.iter().any(|f|f==node_graph::EXPANDED_GRAPH_FEATURE));assert_eq!(d.compositions.len(),1);assert!(aetherflow_headless::lighting::surface(&d,&l).unwrap().maps.has_height_displacement());d.validate().unwrap();assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
#[ignore="exclusive actual native Metal"]
fn expanded_real_material_80_effect_height_native_render(){
 init();let(a,_,_)=material_chain(2);let(b,l,m)=material_chain(80);let t=Time::new(0,1).unwrap();
 let draw=|d:&Document|{aetherflow_headless::gpu_scene::take_used();let p=aetherflow_headless::profile_capture::begin();let im=render::at_time_gpu_preview_cancelable(d,t,4,&||false).unwrap().readback_image().unwrap();assert!(aetherflow_headless::gpu_scene::take_used());let r=p.finish_report();(im,r)};
 let(x,_)=draw(&a);let(y,r)=draw(&b);assert!(r.counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));assert!(r.counters.iter().any(|c|c.label=="GPU expanded graph effect chunks"&&c.sum>=2));assert!(x.pixels==y.pixels,"expanded same mathematically authored Height differs");assert!(draw(&b).0.pixels==y.pixels);
 let mut neutral=b.clone();let mut book=wf::read(&neutral).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==m).unwrap().material.as_mut().unwrap().maps.displacement=0.;wf::store(&mut neutral,&book).unwrap();assert!(draw(&neutral).0.pixels!=y.pixels);assert!(aetherflow_headless::lighting::surface(&b,&l).unwrap().texture.is_none());
}

#[test]
fn forty_independent_scoped_material_providers_native_authoring_undo_reopen(){
 use aetherflow_headless::creative::workflow::{self,Edit};
 use serde_json::json;
 let d=fixture();let comp=d.composition().id.clone();let mut session=Session::new(d).unwrap();
 let edit=|v:serde_json::Value|serde_json::from_value::<Edit>(v).unwrap();
 for i in 0..40{
   let id=format!("provider-{i}");let e=edit(json!({"workflowId":id,"createName":format!("Native material {i}"),"resolution":[16,16],"actions":[{"action":"addNode","nodeKind":"material","nodeId":"surface","position":[0,0]},{"action":"configure","nodeId":"surface","material":{"color":[i as f64/40.,0.25,0.6],"metallic":0,"roughness":0.5}}]}));
   workflow::check_scope(session.document(),&comp,&e,&|_|false).unwrap();session.apply(session.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
 }
 let before=session.document().clone();let book=wf::read(&before).unwrap();assert!(book.workflows.len()>=40);assert!(before.required_features.iter().any(|f|f==node_graph::EXPANDED_GRAPH_FEATURE));
 let old_first=book.workflows.iter().find(|w|w.id=="provider-0").unwrap().clone();
 let e=edit(json!({"workflowId":"provider-39","actions":[{"action":"configureMaterialProjectionScale","nodeId":"surface","scale":[2,3]}]}));
 assert!(workflow::check_scope(&before,"different-composition",&e,&|_|false).is_err());workflow::check_scope(&before,&comp,&e,&|_|false).unwrap();
 session.apply(session.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(e)}]).unwrap();
 let after=session.document().clone();let book=wf::read(&after).unwrap();assert_eq!(book.workflows.iter().find(|w|w.id=="provider-0").unwrap(),&old_first);let last=book.workflows.iter().find(|w|w.id=="provider-39").unwrap();assert_eq!(last.nodes[0].material.as_ref().unwrap().mapping.scale,[2.,3.]);
 assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
 let mut denied=before.clone();denied.required_features.retain(|f|f!=node_graph::EXPANDED_GRAPH_FEATURE);assert!(denied.validate().is_err());
}
#[test]
fn aggregate_workflow_book_budget_refuses_before_native_evaluation(){
 let mut book=wf::Book{version:1,workflows:vec![]};
 // Deliberately minimal malformed payload; aggregate check must run first.
 for k in 0..33{let mut w=wf::new_workflow(&format!("w-{k}"),"Bounded");for _ in 0..128{w.nodes.push(wf::new_node(&w,"image_output"));}book.workflows.push(w);}
 assert!(wf::check(&book).unwrap_err().contains("4096 authored nodes"));
}
