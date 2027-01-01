use aetherflow_headless as af;
use af::{document::{Document,Time},editor,fractal_deform::{Direction,Family,Settings},geometry::{self,Geometry},mesh_modifiers::{Operation,Stack},workflows as wf,session::{Command,Session}};
fn at()->Time{Time::new(0,1).unwrap()}
fn source(doc:&Document)->String{doc.composition().layers.iter().find(|l|l.scene_3d&&l.source.is_some()&&l.light.is_none()).unwrap().source.clone().unwrap()}
fn base_cube(d:&Document)->Geometry{Geometry::Cube{source:source(d),steps:vec![]}}
fn fractal(base:Geometry,s:Settings)->Geometry{Stack::append(base,Operation::Fractal{settings:s}).unwrap()}
#[test]
fn native_fractal_welded_cube_bevel_geometry_preserves_uv_lineage_and_seed_variation(){
 let(d,_)=af::starter::default_cube().unwrap();let raw=base_cube(&d);
 let bevel=if let Geometry::Cube{source,..}=raw.clone(){Geometry::Cube{source,steps:vec![af::quad_model::Step{id:"bevel".into(),op:af::quad_model::Operation::Bevel{width:3.}}]}}else{unreachable!()};
 for recipe in [raw,bevel]{
  let base=geometry::evaluate(&d,&recipe,at()).unwrap();
  let s=Settings{amount:1.2,frequency:1.5,subdivisions:2,octaves:3,..Default::default()};
  let cleared=geometry::evaluate(&d,&fractal(recipe.clone(),Settings{amount:0.,..s.clone()}),at()).unwrap();
  assert_eq!(cleared.mesh.as_ref(),base.mesh.as_ref());assert_eq!(cleared.uvs,base.uvs);
  let g=geometry::evaluate(&d,&fractal(recipe.clone(),s.clone()),at()).unwrap();assert_eq!(g.mesh.1.len(),base.mesh.1.len()*16);
  assert_eq!(g.uvs.len(),g.mesh.1.len());assert_eq!(g.regions.len(),g.mesh.1.len());assert_eq!(g.lineage.len(),base.lineage.len()*16);
  assert_ne!(&g.mesh.0[..base.mesh.0.len()],&base.mesh.0);
  let repeat=geometry::evaluate(&d,&fractal(recipe.clone(),s.clone()),at()).unwrap();assert_eq!(g.mesh.as_ref(),repeat.mesh.as_ref());
  let varied=geometry::evaluate(&d,&fractal(recipe.clone(),Settings{seed:24,..s.clone()}),at()).unwrap();assert_eq!(varied.mesh.1,g.mesh.1);assert_ne!(varied.mesh.0,g.mesh.0);assert_eq!(varied.uvs,g.uvs);assert_eq!(varied.regions,g.regions);assert_eq!(varied.lineage,g.lineage);
  for mode in [Family::Regular,Family::Ridged,Family::Billow]{
   let a=geometry::evaluate(&d,&fractal(recipe.clone(),Settings{family:mode,direction:Direction::Z,amount:0.4,..s.clone()}),at()).unwrap();assert_ne!(a.mesh.0,g.mesh.0);assert_eq!(a.mesh.1,g.mesh.1);
  }
  eprintln!("actual native source {}→{} triangles, {} welded vertices; UV/lineage/region exact across seed",base.mesh.1.len(),g.mesh.1.len(),g.mesh.0.len());
 }
 let invalid=Settings{frequency:16.,lacunarity:3.,octaves:6,..Default::default()};assert!(invalid.validate().is_err());
}
#[test]
fn actual_fractal_node_geometry_live_owner_change_undo_reopen(){
 let(mut d,layer)=af::starter::default_cube().unwrap();let c=d.composition().id.clone();let raw=source(&d);
 let mut w=wf::new_workflow("native-fractal","Native fractal test");let mut base=wf::new_node(&w,"object_layer");wf::bind(&d,&mut base,&c).unwrap();wf::bind_object_layer(&d,&mut base,Some(&layer)).unwrap();let oid=base.id.clone();w.nodes.push(base);
 let mut n=wf::new_node(&w,"fractal_deform");let id=n.id.clone();assert_eq!(wf::inputs(&n),vec!["Geometry"]);assert_eq!(wf::outputs(&n),vec!["Geometry"]);
 n.modeling=Some(af::modeling_nodes::Settings::FractalDeform{settings:Settings{amount:1.2,frequency:1.5,..Default::default()}});w.nodes.push(n);
 let out=wf::new_node(&w,"geometry_output");let sid=out.id.clone();w.nodes.push(out);
 wf::connect_in_document(&d,&mut w,&id,0,Some(wf::Link{node:oid,port:"Geometry".into()})).unwrap();
 wf::connect_in_document(&d,&mut w,&sid,0,Some(wf::Link{node:id.clone(),port:"Geometry".into()})).unwrap();
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert!(d.required_features.iter().any(|f|f==af::fractal_deform::FEATURE));
 let applied=af::modeling_nodes::apply_object_layer_geometry(&d,&w.id,&sid).unwrap();let derived=source(&applied);assert_ne!(raw,derived);
 let mesh=|d:&Document|{let item=d.assets.iter().find(|a|a.id==derived).unwrap();af::primitives::source_geometry_at(d,item,at()).unwrap()};
 let old=mesh(&applied);assert_eq!(old.1.len(),192);let mut updated=applied.clone();let mut b=wf::read(&updated).unwrap();
 let n=b.workflows[0].nodes.iter_mut().find(|n|n.id==id).unwrap();let Some(af::modeling_nodes::Settings::FractalDeform{settings})=&mut n.modeling else{panic!()};settings.seed=98;
 wf::store(&mut updated,&b).unwrap();assert_eq!(source(&updated),derived);let changed=mesh(&updated);assert_ne!(changed.0,old.0);assert_eq!(changed.1,old.1);
 let reopened=Document::parse(&updated.serialize().unwrap()).unwrap();assert_eq!(mesh(&reopened),changed);
 let mut s=Session::new(applied.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:updated.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&applied);
 assert_eq!(source(&af::modeling_nodes::detach_object_layer_geometry(&updated,&w.id,&sid).unwrap()),raw);
 assert_eq!(d.assets.iter().find(|a|a.id==raw),updated.assets.iter().find(|a|a.id==raw));
 assert_eq!(d.assets.iter().filter(|a|a.path.is_some()).count(),updated.assets.iter().filter(|a|a.path.is_some()).count());
}
#[test]
fn actual_curved_stone_chip_and_bevel_terminal_texture_free_fractal(){
 use af::stone_modifiers::{Source,Stack as StoneStack,Step};
 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
 let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
 path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();path.points[1]=[0.,15.];path.points[2]=[10.,1.];d.validate().unwrap();
 let base=Geometry::StoneModifiers(StoneStack{source:Source::Profile{shape:shape.clone(),depth:45.},steps:vec![Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}]});
 let g=geometry::evaluate(&d,&base,at()).unwrap();let s=Settings{amount:0.6,frequency:1.25,subdivisions:1,octaves:2,..Default::default()};
 let recipe=fractal(base.clone(),s.clone());let f=geometry::evaluate(&d,&recipe,at()).unwrap();assert_eq!(f.mesh.1.len(),g.mesh.1.len()*4);assert_ne!(&f.mesh.0[..g.mesh.0.len()],&g.mesh.0);assert_eq!(f.center,g.center);
 let variant=geometry::evaluate(&d,&fractal(base,Settings{seed:432,..s}),at()).unwrap();assert_ne!(variant.mesh.0,f.mesh.0);assert_eq!(variant.uvs,f.uvs);assert_eq!(variant.regions,f.regions);
 let (built,_)=geometry::add_recipe(&d,recipe).unwrap();assert!(built.required_features.iter().any(|f|f==af::fractal_deform::FEATURE));assert_eq!(built.assets.iter().filter(|a|a.path.is_some()).count(),0);
 let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(built,reopened);
 eprintln!("Actual curved chipped bevel stone {}→{} faces, true welded fractal field and no image assets",g.mesh.1.len(),f.mesh.1.len());
}
#[test]
fn actual_mcp_fractal_deform_create_output_and_change_seed_without_texture_assets(){
 use af::creative::workflow::{self,Edit};use serde_json::json;
 let d=editor::blank();let c=d.composition().id.clone();let s=Settings{amount:1.2,frequency:1.5,..Default::default()};
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-fractal-mcp","createName":"Fractal Deform","actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"addNode","nodeKind":"fractal_deform","nodeId":"fractal","position":[200,0]},
 {"action":"configure","nodeId":"fractal","modeling":af::modeling_nodes::Settings::FractalDeform{settings:s.clone()}},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"fractal","toInput":"Geometry"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"fractal","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}]})).unwrap();
 workflow::check_scope(&d,&c,&e,&|_|false).unwrap();let mut sess=Session::new(d.clone()).unwrap();sess.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let before=sess.document().clone();let owner=af::live_geometry_output::owner(&before,"native-fractal-mcp","out").unwrap();let asset=before.assets.iter().find(|a|a.id==owner.asset).unwrap();let g=geometry::evaluate(&before,geometry::recipe(asset).unwrap(),at()).unwrap();assert_eq!(g.mesh.1.len(),192);
 let e:Edit=serde_json::from_value(json!({"workflowId":"native-fractal-mcp","actions":[{"action":"configure","nodeId":"fractal","modeling":af::modeling_nodes::Settings::FractalDeform{settings:Settings{seed:99,..s}}}]})).unwrap();
 workflow::check_scope(&before,&c,&e,&|_|false).unwrap();sess.apply(sess.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let after=sess.document();assert_eq!(af::live_geometry_output::owner(after,"native-fractal-mcp","out"),Some(owner.clone()));
 let f=geometry::evaluate(after,geometry::recipe(after.assets.iter().find(|a|a.id==owner.asset).unwrap()).unwrap(),at()).unwrap();assert_ne!(f.mesh.0,g.mesh.0);assert_eq!(f.uvs,g.uvs);assert_eq!(after.assets.iter().filter(|a|a.path.is_some()).count(),0);assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),*after);
 sess.undo(sess.revision()).unwrap();assert_eq!(sess.document(),&before);
}
#[test]
#[ignore="native Metal render gate; exclusive GPU only"]
fn native_gpu_fractal_material_free_geometry_changes_pixels_and_seed(){
 let (d,_)=af::starter::default_cube().unwrap();let g=base_cube(&d);
 let s=Settings{amount:4.,frequency:1.25,subdivisions:3,octaves:2,..Default::default()};
 let make=|settings:Settings|{let mut x=d.clone();let source=source(&x);let rec=fractal(g.clone(),settings);let (mut x2,new)=geometry::add_recipe(&x,rec).unwrap();
    let old=x.composition().layers.iter().find(|l|l.source.as_deref()==Some(source.as_str())).unwrap();
    let old_idx=x2.composition().layers.iter().position(|l|l.id==old.id).unwrap();
    x2.composition_mut().layers[old_idx].visible=false;
    let layer=x2.composition_mut().layers.iter_mut().find(|l|l.id==new).unwrap();layer.object_transform=old.object_transform.clone();layer.size=old.size;layer.transform=old.transform.clone();x2.validate().unwrap();x2};
 let draw=|d:&Document|{af::gpu_scene::take_used();let capture=af::profile_capture::begin();let img=af::render::at_time_gpu_preview_cancelable(d,at(),4,&||false).unwrap().readback_image().unwrap();let p=capture.finish_report();assert!(af::gpu_scene::take_used());assert!(!p.counters.iter().any(|c|c.label.contains("resident material-map")&&c.sum>0));img.pixels};
 let zero=make(Settings{amount:0.,..s.clone()});let a=make(s.clone());let b=make(Settings{seed:98,..s});let original=draw(&zero);let f=draw(&a);let seed=draw(&b);let changed=original.iter().zip(&f).filter(|(x,y)|x.iter().zip(y.iter()).any(|(a,b)|(a-b).abs()>0.005)).count();let varied=f.iter().zip(&seed).filter(|(x,y)|x.iter().zip(y.iter()).any(|(a,b)|(a-b).abs()>0.005)).count();
 assert!(changed>30&&varied>30,"native geometric visible changes {changed}/{varied}");assert_eq!(draw(&a),f);eprintln!("Actual native Fractal Deform visible pixel deltas zero→active {changed}, seed change {varied}, repeated exact.");
}


#[test]
fn dense_curved_stone_true_subdivision_count_and_bounded_refusal(){
 use af::stone_modifiers::{Source,Stack as StoneStack,Step};
 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
 let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
 path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();path.points[1]=[0.,15.];path.points[2]=[10.,1.];d.validate().unwrap();
 let base=Geometry::StoneModifiers(StoneStack{source:Source::Profile{shape:shape.clone(),depth:45.},steps:vec![Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}]});
 let src=geometry::evaluate(&d,&base,at()).unwrap();let s=Settings{amount:0.4,frequency:2.,subdivisions:3,octaves:4,high_detail:true,..Default::default()};
 let started=std::time::Instant::now();let result=geometry::evaluate(&d,&fractal(base.clone(),s.clone()),at()).unwrap();assert_eq!(result.mesh.1.len(),src.mesh.1.len()*64);assert_eq!(result.mesh.1.len(),18432);assert_eq!(result.uvs.len(),result.mesh.1.len());
 assert!(geometry::evaluate(&d,&fractal(base.clone(),Settings{high_detail:false,..s.clone()}),at()).is_err(),"warm dense cache must not bypass previous budget");
 let (published,_)=geometry::add_recipe(&d,fractal(base.clone(),s.clone())).unwrap();assert!(published.required_features.iter().any(|f|f==af::fractal_deform::HIGH_DETAIL_FEATURE));let mut bad=published.clone();bad.required_features.retain(|f|f!=af::fractal_deform::HIGH_DETAIL_FEATURE);assert!(bad.validate().is_err());assert_eq!(Document::parse(&published.serialize().unwrap()).unwrap(),published);
 assert!(geometry::evaluate(&d,&fractal(base,Settings{subdivisions:4,..s}),at()).is_err());eprintln!("Actual dense stone {} triangle records, {} welded vertices, CPU geometry {:.3}s",result.mesh.1.len(),result.mesh.0.len(),started.elapsed().as_secs_f64());
}
