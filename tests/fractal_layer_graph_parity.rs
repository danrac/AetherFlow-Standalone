//! Same registered stock effect, actual regular layer stack and graph Image
//! execution. Equal input pixels, layer-domain transform and sample time
//! must produce equal raw premultiplied RGBA. No baked inputs.
use aetherflow_headless as af;
use af::{document::{Document,Time},effects,workflows as wf,editor,node_graph as graph,session::{Session,Command}};
const ID:&str=effects::FRACTAL_NOISE_ID;
fn doc(opaque:bool)->Document{
 let mut d=editor::blank();af::precision::set(&mut d,32).unwrap();
 let c=d.composition_mut();c.width=65;c.height=37;
 let l=&mut c.layers[0];l.kind="solid".into();l.source=None;l.size=[65.,37.];l.position=[0.,0.];l.transform=Default::default();l.tracks.clear();l.effects.clear();
 if opaque{l.color_linear=[1.;4];l.opacity=1.;}else{l.color_linear=[0.26,0.41,0.62,0.83];l.opacity=0.77;l.transform.rotation=19.;l.transform.scale=[1.1,0.9];l.transform.anchor=[17.,8.];}
 editor::feature(&mut d,"transform-2d.v1");editor::feature(&mut d,"color-effects.v1");editor::feature(&mut d,"image-effects.v1");d
}
fn configure(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").expect("exact stock Fractal Noise v1.3 package"));
 af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([ID.to_owned()])).unwrap();
}
fn effect(mode:u32,tile:bool)->af::document::Effect{
 let mut e=effects::new_effect(ID);
 for(k,v)in[("fractal_type",f64::from(mode)),("tile_cells",if tile{5.}else{0.}),("seed",17.),("scale",40.),("rotation",15.),("evolution_rate",90.),("overflow",0.),("pit_density",70.),("marble_width",35.),("marble_direction",17.)]{e.params.insert(k.into(),v);}
 e
}
fn direct(mut d:Document,e:af::document::Effect)->Document{d.composition_mut().layers[0].effects=vec![e];d.validate().unwrap();d}
fn attached(mut d:Document,e:af::document::Effect)->Document{
 let lid=d.composition().layers[0].id.clone();let mut g=graph::Graph::default();let mut input=graph::new_node(&g,"layer_input");input.layer=Some(lid.clone());let input_id=input.id.clone();g.nodes.push(input);
 let mut n=graph::new_node(&g,"effect");n.source=Some(input_id);n.effect=Some(e);let eid=n.id.clone();g.nodes.push(n);
 let mut stack=graph::new_node(&g,"composition_stack");stack.layer_inputs.push(graph::LayerInputBinding{layer_id:lid,node_id:eid});let sid=stack.id.clone();g.nodes.push(stack);
 let mut output=graph::new_node(&g,"output");output.source=Some(sid);g.nodes.push(output);g.enabled=true;graph::store(&mut d,&g);d.validate().unwrap();d
}
#[test]fn direct_and_graph_effect_defaults_manifest_and_undo_are_canonical(){
 let d=doc(true);let mut w=wf::new_workflow("parity","Fractal parity");let n=wf::new_node(&w,&format!("effect:{ID}"));
 assert_eq!(n.effect,Some(effects::new_effect(ID)));let m=af::plugin_api::shipped_gpu_effect_manifest(ID).unwrap();assert_eq!(m.parameters.len(),46);assert_eq!(m.parameters[0].maximum.as_ref().unwrap().as_f64(),Some(14.));w.nodes.push(n);
 let mut s=Session::new(d.clone()).unwrap();let mut changed=direct(d.clone(),effect(14,true));editor::ensure_effect_ids(&mut changed.composition_mut().layers[0]);editor::feature(&mut changed,"effect-identities.v1");
 s.apply(s.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
#[test]
#[ignore="exclusive GPU actual layer and stock graph execution"]
fn all_native_fractal_families_regular_layer_vs_source_free_graph_raw_equal(){
 configure();let base=doc(true);let mut w=wf::new_workflow("fractal-parity","Same native Fractal Noise");w.width=65;w.height=37;w.fps=24;w.frames=96;
 let mut n=wf::new_node(&w,&format!("effect:{ID}"));let nid=n.id.clone();
 for mode in 0..15{for tile in [false,true]{let e=effect(mode,tile);n.effect=Some(e.clone());w.nodes=vec![n.clone()];let layer=direct(base.clone(),e);
  for t in [Time::new(0,1).unwrap(),Time::new(7,24).unwrap()]{
   let a=af::render::at_time_gpu_cancelable(&layer,t,&||false).unwrap().readback_image().unwrap();
   let b=wf::evaluate_image_branch_gpu_cancelable(&base,&w,&nid,"Image",t,&||false).unwrap().readback_image().unwrap();
   assert_eq!((a.width,a.height),(b.width,b.height));assert!(a.pixels.iter().all(|p|p[3]==1.));
   assert_eq!(a.pixels,b.pixels,"mode={mode} tile={tile}, time={t:?}");
  }
 }}
}
#[test]
#[ignore="exclusive GPU actual authored transformed/partial alpha layer-domain parity"]
fn selected_layer_attached_graph_and_regular_stack_preserve_alpha_and_transform(){
 configure();let base=doc(false);let t=Time::new(7,24).unwrap();let draw=|d:&Document|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
 for family in [0,13,14]{let mut e=effect(family,false);e.params.insert("opacity".into(),55.);e.params.insert("blend_mode".into(),3.);
  let a=draw(&direct(base.clone(),e.clone()));let b=draw(&attached(base.clone(),e));
  assert!(a.pixels.iter().any(|p|p[3]>0.&&p[3]<1.));assert_eq!(a.pixels,b.pixels,"transformed layer family {family}");
 }
}
