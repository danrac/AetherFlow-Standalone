use aetherflow_headless as af;
use af::{boolean_geometry::{self as bg,Operation,Operand,Recipe,Settings,Transform},document::{Document,Time},geometry::{self,Geometry,Evaluated},workflows as wf,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn cube()->(Document,String,f64){
 let (d,layer)=af::primitives::add(&af::editor::blank(),"cube").unwrap();
 let id=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
 let item=d.assets.iter().find(|a|a.id==id).unwrap();let size=item.size[0].min(item.size[1])*0.64;(d,id,size)
}
fn boxed(lo:[f64;3],hi:[f64;3],size:f64)->Transform{
 Transform{translation:std::array::from_fn(|i|(lo[i]+hi[i])*0.5),scale:std::array::from_fn(|i|(hi[i]-lo[i])/size),rotation:[0.;3]}
}
fn volume(e:&Evaluated)->f64{volume_with_chip_uv(e,None)}
fn volume_with_chip_uv(e:&Evaluated,chip:Option<&str>)->f64{
 let (p,faces)=e.mesh.as_ref();let mut edges=std::collections::BTreeMap::new();let mut v=0.;
 for(i,f)in faces.iter().enumerate(){
  let [[x,y,z],[a,b,c],[u,w,k]]=f.map(|i|p[i].map(f64::from));
  v+=(x*(b*k-c*w)-y*(a*k-c*u)+z*(a*w-b*u))/6.;
  for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{edges.entry((a.min(b),a.max(b))).or_insert([0,0])[usize::from(a<b)]+=1}
  let cap=chip.is_some_and(|chip|e.lineage[i].generated.as_ref().is_some_and(|(id,_)|id==chip));
  assert!(e.uvs[i].unwrap().iter().flatten().all(|x|if cap{(-1.00001..=1.00001).contains(x)}else{(0.0..=1.).contains(x)}));
  assert!(e.normals[i].iter().all(|n|(n.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-7));
 }
 assert!(edges.values().all(|p|*p==[1,1]));assert_eq!(e.lineage.len(),faces.len());v
}
fn diff(id:&str,a:Operand,at:Transform,cuts:&[Transform])->Recipe{
 assert!(!cuts.is_empty()&&cuts.len()<=7);
 Recipe{a,b:Operand::Asset(id.into()),settings:Settings{operation:Operation::Difference,a:at,b:cuts[0].clone(),rectilinear:true,manifold:false,extra_transforms:cuts[1..].to_vec()},extras:cuts[1..].iter().map(|_|Operand::Asset(id.into())).collect()}
}
#[test]
fn exact_connected_l_cutter_union_not_double_subtracted(){
 let(d,id,size)=cube();let base=boxed([-10.,-10.,-4.],[10.,10.,0.],size);
 let cuts=[boxed([-3.,-6.,-2.],[0.,6.,1.],size),boxed([-3.,3.,-2.],[6.,6.,1.],size)];
 let r=diff(&id,Operand::Asset(id.clone()),base,&cuts);
 let e=bg::evaluate(&d,&r,t()).unwrap();
 let expected=20.*20.*4.-(3.*12.+9.*3.-3.*3.)*2.;
 assert!((volume(&e)-expected).abs()<0.01);
 assert!(e.regions.iter().any(|r|*r==af::procedural_geometry::Region::Front));
 assert!(e.regions.iter().any(|r|*r==af::procedural_geometry::Region::Back));
 assert!(e.regions.iter().any(|r|*r==af::procedural_geometry::Region::Side));
 let next=bg::evaluate(&d,&r,t()).unwrap();assert!(std::sync::Arc::ptr_eq(&e,&next));
 let mut bad=r.clone();bad.settings.b.rotation=[0.,0.,13.];assert!(bg::evaluate(&d,&bad,t()).is_err());
 let mut bad=r.clone();bad.settings.extra_transforms.clear();assert!(bad.validate().is_err());
}
/// Actual R75 WAYOBIKAL frieze complement bounds from native layer transforms.
/// World Y down converted to native local Y up. Recess floor chosen at -68
/// and rear slab at -80 to make a closed backing, not the old separate boxes.
const TOP:[(f64,f64);5]=[(131.64540337711068,160.08067542213882),(187.72607879924954,416.78799249530954),(468.1294559099437,533.688555347092),(618.2045028142588,694.8217636022514),(741.4240150093808,829.0994371482175)];
const LOWER:[(f64,f64);9]=[(187.72607879924954,216.9512195121951),(246.96622889305814,275.4015009380863),(306.99624765478427,334.6416510318949),(388.3527204502814,483.92682926829264),(534.4784240150093,563.7035647279549),(592.138836772983,637.951219512195),(669.545966228893,769.0694183864915),(799.874296435272,829.0994371482175),(867.0131332082551,895.4484052532832)];
fn traced(size:f64)->(Transform,Vec<Transform>,f64){
 let x0=104.78986866791746;let x1=946.;let center=(x0+x1)*0.5;let yc=101.5;
 let base=boxed([x0-center,yc-228.,-80.],[x1-center,yc+25.,7.],size);
 let mut cuts=vec![];let mut area=0.;
 for (rows,y0,y1) in [(&TOP[..],92.56472795497186,121.),(&LOWER[..],121.,148.6454033771107)]{
  for &(a,b) in rows{cuts.push(boxed([a-center,yc-y1,-68.],[b-center,yc-y0,12.],size));area+=(b-a)*(y1-y0);}
 }
 (base,cuts,(x1-x0)*253.*87.-area*75.)
}
#[test]
fn actual_wayobikal_fourteen_rectangles_nested_exact_recess_boundary(){
 let(d,id,size)=cube();let(base,cuts,expected)=traced(size);
 let child=diff(&id,Operand::Asset(id.clone()),base,&cuts[..7]);
 let r=diff(&id,Operand::Recipe(Box::new(Geometry::Boolean(child))),Transform::default(),&cuts[7..]);
 let mesh=bg::evaluate(&d,&r,t()).unwrap();let actual=volume(&mesh);
 assert!((actual-expected).abs()/expected<2e-5,"expected {expected} actual {actual}");
 assert!(mesh.mesh.0.iter().any(|v|(v[2]+68.).abs()<1e-4));
 eprintln!("actual traced fourteen cutters: {} vertices {} triangles closed volume={actual:.3}",mesh.mesh.0.len(),mesh.mesh.1.len());
 // Authored source remains a native cube; no baked substitute.
 assert!(d.assets.iter().find(|a|a.id==id).unwrap().primitive.as_ref().unwrap().geometry.is_none());
}
#[test]
fn real_typed_three_cutter_graph_build_undo_reopen_no_legacy_field_pollution(){
 let(d,id,size)=cube();let mut w=wf::new_workflow("rectilinear-native","Exact rectilinear cut");let mut source=wf::new_node(&w,"project_source");wf::bind(&d,&mut source,&id).unwrap();let src=source.id.clone();w.nodes.push(source);
 let mut node=wf::new_node(&w,"boolean_geometry");let dst=node.id.clone();
 let r=diff(&id,Operand::Asset(id.clone()),boxed([-10.,-10.,-4.],[10.,10.,0.],size),&[
 boxed([-3.,-6.,-2.],[0.,6.,1.],size),boxed([-3.,3.,-2.],[6.,6.,1.],size)]);
 let mut settings=r.settings.clone();settings.extra_transforms.resize(6,Transform::default());node.modeling=Some(af::modeling_nodes::Settings::Boolean{settings});node.inputs.resize(8,None);w.nodes.push(node);
 for i in 0..3{wf::connect_in_document(&d,&mut w,&dst,i,Some(wf::Link{node:src.clone(),port:"Geometry".into()})).unwrap();}
 let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
 wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:dst,port:"Geometry".into()})).unwrap();
 let (built,_)=wf::build(&d,&w,&out).unwrap();
 assert!(built.required_features.iter().any(|f|f==bg::RECTILINEAR_FEATURE));
 let g=built.assets.iter().find_map(geometry::recipe).unwrap();
 assert!(matches!(g,Geometry::Boolean(x) if x.settings.rectilinear&&x.extras.len()==1));
 let native=geometry::evaluate(&built,g,t()).unwrap();assert!((volume(&native)-1492.).abs()<0.01);
 let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(reopened,built);
 let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:built.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 let legacy=serde_json::to_value(Settings::default()).unwrap();assert!(legacy.get("rectilinear").is_none()&&legacy.get("extraTransforms").is_none());
}
fn bevel(d:&Document,r:Recipe,width:f64,segments:u8)->af::Result<std::sync::Arc<Evaluated>>{
 let g=af::mesh_modifiers::Stack::append(Geometry::Boolean(r),af::mesh_modifiers::Operation::Bevel{step:af::stone_modifiers::Step::EdgeBevel{id:"lip".into(),width,segments,profile:None,bypass:false}})?;
 geometry::evaluate(d,&g,t())
}
#[test]
fn real_connected_recess_cut_lip_is_closed_grazing_geometry(){
 let(d,id,size)=cube();
 let r=diff(&id,Operand::Asset(id.clone()),boxed([-10.,-10.,-4.],[10.,10.,0.],size),&[
 boxed([-3.,-6.,-2.],[0.,6.,1.],size),boxed([-3.,3.,-2.],[6.,6.,1.],size)]);
 let old=bg::evaluate(&d,&r,t()).unwrap();
 let lip=bevel(&d,r.clone(),0.5,3).unwrap();
 assert!(volume(&lip)<volume(&old));
 assert!(lip.mesh.1.len()>old.mesh.1.len());
 assert!(lip.normals.iter().flatten().any(|n|n[2]>0.1&&n[2]<0.99));
 assert!(bevel(&d,r,3.,3).is_err());
}
#[test]
fn actual_traced_cut_lips_preserve_glyph_topology_or_refuse_width(){
 let(d,id,size)=cube();let(base,cuts,_)=traced(size);
 let child=diff(&id,Operand::Asset(id.clone()),base,&cuts[..7]);
 let r=diff(&id,Operand::Recipe(Box::new(Geometry::Boolean(child))),Transform::default(),&cuts[7..]);
 let old=bg::evaluate(&d,&r,t()).unwrap();
 let lip=bevel(&d,r.clone(),0.3,3).unwrap();
 assert!(volume(&lip)<volume(&old));
 assert!(lip.normals.iter().flatten().any(|n|n[2]>0.1&&n[2]<0.99));
 assert!(bevel(&d,r,0.5,3).is_err());
 eprintln!("actual traced lip: {} vertices, {} triangles",lip.mesh.0.len(),lip.mesh.1.len());
}
#[test]
fn actual_boolean_edge_bevel_graph_build_reopen_and_invalid_width(){
 let(d,id,size)=cube();let mut w=wf::new_workflow("rectilinear-lip-native","Cut lip");
 let mut source=wf::new_node(&w,"project_source");wf::bind(&d,&mut source,&id).unwrap();let src=source.id.clone();w.nodes.push(source);
 let mut node=wf::new_node(&w,"boolean_geometry");let dst=node.id.clone();
 let r=diff(&id,Operand::Asset(id.clone()),boxed([-10.,-10.,-4.],[10.,10.,0.],size),&[
 boxed([-3.,-6.,-2.],[0.,6.,1.],size),boxed([-3.,3.,-2.],[6.,6.,1.],size)]);
 let mut settings=r.settings.clone();settings.extra_transforms.resize(6,Transform::default());node.modeling=Some(af::modeling_nodes::Settings::Boolean{settings});node.inputs.resize(8,None);w.nodes.push(node);
 for i in 0..3{wf::connect_in_document(&d,&mut w,&dst,i,Some(wf::Link{node:src.clone(),port:"Geometry".into()})).unwrap();}
 let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();
 bevel.modeling=Some(af::modeling_nodes::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:bid.clone(),width:0.5,segments:3,profile:None,bypass:false}});w.nodes.push(bevel);
 wf::connect_in_document(&d,&mut w,&bid,0,Some(wf::Link{node:dst,port:"Geometry".into()})).unwrap();
 let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
 wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:bid.clone(),port:"Geometry".into()})).unwrap();
 let (built,_)=wf::build(&d,&w,&out).unwrap();
 let g=built.assets.iter().find_map(geometry::recipe).unwrap();
 assert!(matches!(g,Geometry::MeshModifiers(_)));
 let native=geometry::evaluate(&built,g,t()).unwrap();assert!(volume(&native)<1492.);
 let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(reopened,built);
 let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:built.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 let beveled=w.nodes.iter_mut().find(|n|n.id==bid).unwrap();
 if let Some(af::modeling_nodes::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{width,..}})=&mut beveled.modeling{*width=3.;}
 assert!(wf::build(&d,&w,&out).is_err());
}
#[test]
fn traced14_cut_lip_then_exterior_chip_and_protected_fractal_actual_mesh(){
 use af::mesh_modifiers::{Stack,Operation};use af::stone_modifiers::Step;use af::fractal_deform::{Settings as Fractal,Direction};
 let(d,id,size)=cube();let(base,cuts,_)=traced(size);
 let child=diff(&id,Operand::Asset(id.clone()),base,&cuts[..7]);let r=diff(&id,Operand::Recipe(Box::new(Geometry::Boolean(child))),Transform::default(),&cuts[7..]);
 let native=Stack::append(Geometry::Boolean(r),Operation::Bevel{step:Step::EdgeBevel{id:"lip".into(),width:0.3,segments:3,profile:None,bypass:false}}).unwrap();
 let lip=geometry::evaluate(&d,&native,t()).unwrap();
 let chip=Stack::append(native.clone(),Operation::Chip{step:Step::FractureChip{id:"outer-chip".into(),seed:17,count:1,depth:3.,scale:1.,irregularity:0.,front_only:true,focus:Some([1.,1.]),bypass:false}}).unwrap();
 let chipped=geometry::evaluate(&d,&chip,t()).unwrap();assert!(volume_with_chip_uv(&chipped,Some("outer-chip"))<volume(&lip));
 let recipe=Stack::append(chip.clone(),Operation::Fractal{settings:Fractal{amount:0.2,direction:Direction::Z,subdivisions:0,frequency:0.5,octaves:1,..Default::default()}}).unwrap();
 let shaped=geometry::evaluate(&d,&recipe,t()).unwrap();assert_ne!(shaped.mesh.0,chipped.mesh.0);assert_eq!(shaped.mesh.1,chipped.mesh.1);assert_eq!(shaped.regions,chipped.regions);assert_eq!(shaped.lineage,chipped.lineage);assert_eq!(shaped.uvs,chipped.uvs);
 // Recessed lip vertices remain present at their exact original f32 positions.
 for (i,ancestry) in lip.lineage.iter().enumerate(){if ancestry.generated.as_ref().is_some_and(|(id,_)|id=="lip"){for &v in &lip.mesh.1[i]{assert!(shaped.mesh.0.contains(&lip.mesh.0[v]));}}}
 let(mut added,_)=geometry::add_recipe(&d,recipe).unwrap();added.validate().unwrap();assert!(added.required_features.iter().any(|f|f==af::mesh_modifiers::CUT_LIP_POST_FEATURE));assert_eq!(Document::parse(&added.serialize().unwrap()).unwrap(),added);
 added.required_features.retain(|f|f!=af::mesh_modifiers::CUT_LIP_POST_FEATURE);assert!(added.validate().is_err());
}
#[test]
fn native_boolean_lip_chip_fractal_graph_publishes_same_recipe(){
 use af::stone_modifiers::Step;use af::modeling_nodes::Settings as S;use af::fractal_deform::{Settings as Fractal,Direction};
 let(d,id,size)=cube();let mut w=wf::new_workflow("cut-lip-weathering","Protected cut-lip weathering");
 let mut source=wf::new_node(&w,"project_source");wf::bind(&d,&mut source,&id).unwrap();let src=source.id.clone();w.nodes.push(source);
 let mut node=wf::new_node(&w,"boolean_geometry");let dst=node.id.clone();
 let r=diff(&id,Operand::Asset(id.clone()),boxed([-10.,-10.,-4.],[10.,10.,0.],size),&[boxed([-3.,-6.,-2.],[0.,6.,1.],size),boxed([-3.,3.,-2.],[6.,6.,1.],size)]);
 let mut settings=r.settings.clone();settings.extra_transforms.resize(6,Transform::default());node.modeling=Some(S::Boolean{settings});node.inputs.resize(8,None);w.nodes.push(node);
 for i in 0..3{wf::connect_in_document(&d,&mut w,&dst,i,Some(wf::Link{node:src.clone(),port:"Geometry".into()})).unwrap();}
 let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(S::StoneModifier{step:Step::EdgeBevel{id:bid.clone(),width:0.5,segments:3,profile:None,bypass:false}});w.nodes.push(bevel);
 let mut chip=wf::new_node(&w,"fracture_chip");let cid=chip.id.clone();chip.modeling=Some(S::StoneModifier{step:Step::FractureChip{id:cid.clone(),seed:17,count:1,depth:0.3,scale:1.,irregularity:0.,front_only:true,focus:Some([1.,1.]),bypass:false}});w.nodes.push(chip);
 let mut f=wf::new_node(&w,"fractal_deform");let fid=f.id.clone();f.modeling=Some(S::FractalDeform{settings:Fractal{amount:0.01,frequency:0.5,octaves:1,subdivisions:0,direction:Direction::Z,..Default::default()}});w.nodes.push(f);
 let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
 for (to,from) in [(&bid,&dst),(&cid,&bid),(&fid,&cid),(&out,&fid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
 let (built,_)=wf::build(&d,&w,&out).unwrap();built.validate().unwrap();let g=built.assets.iter().find_map(geometry::recipe).unwrap();let Geometry::MeshModifiers(stack)=g else{panic!("expected ordered native stack")};assert_eq!(stack.steps.len(),3);
 let real=geometry::evaluate(&built,g,t()).unwrap();assert!(volume_with_chip_uv(&real,Some(&cid))>0.);assert!(built.required_features.iter().any(|f|f==af::mesh_modifiers::CUT_LIP_POST_FEATURE));assert_eq!(Document::parse(&built.serialize().unwrap()).unwrap(),built);
}
#[test]
#[ignore="exclusive actual Metal"]
fn actual_protected_cut_lip_post_stack_native_render(){
 use af::mesh_modifiers::{Stack,Operation};use af::stone_modifiers::Step;use af::fractal_deform::{Settings as Fractal,Direction};
 let(d,old_layer)=af::starter::default_cube().unwrap();let old=d.composition().layers.iter().find(|l|l.id==old_layer).unwrap();let id=old.source.clone().unwrap();let item=d.assets.iter().find(|a|a.id==id).unwrap();let size=item.size[0].min(item.size[1])*0.64;
 let(base,cuts,_)=traced(size);let child=diff(&id,Operand::Asset(id.clone()),base,&cuts[..7]);let r=diff(&id,Operand::Recipe(Box::new(Geometry::Boolean(child))),Transform::default(),&cuts[7..]);
 let lip=Stack::append(Geometry::Boolean(r),Operation::Bevel{step:Step::EdgeBevel{id:"lip".into(),width:0.3,segments:3,profile:None,bypass:false}}).unwrap();
 let chip=Stack::append(lip.clone(),Operation::Chip{step:Step::FractureChip{id:"outer-chip".into(),seed:17,count:1,depth:3.,scale:1.,irregularity:0.,front_only:true,focus:Some([1.,1.]),bypass:false}}).unwrap();
 let weather=Stack::append(chip,Operation::Fractal{settings:Fractal{amount:0.2,direction:Direction::Z,frequency:0.5,octaves:1,subdivisions:0,..Default::default()}}).unwrap();
 let make=|g:Geometry|{let(mut x,id)=geometry::add_recipe(&d,g).unwrap();x.composition_mut().layers.iter_mut().find(|l|l.id==old_layer).unwrap().visible=false;let l=x.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.object_transform=old.object_transform.clone();l.size=old.size;l.transform=old.transform.clone();x.validate().unwrap();x};
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_preview_cancelable(d,t(),2,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im.pixels};
 let baseline=draw(&make(lip));let active=make(weather);let changed=draw(&active);let n=baseline.iter().zip(&changed).filter(|(a,b)|a.iter().zip(b.iter()).any(|(x,y)|(x-y).abs()>0.001)).count();assert!(n>5,"real protected poststack native pixel differences {n}");assert!(draw(&active)==changed);eprintln!("Actual protected trace14 poststack native changed {n} pixels, repeat exact");
}
