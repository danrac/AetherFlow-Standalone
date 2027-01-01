use aetherflow_headless as af;
use af::{boolean_geometry::{self as bg,Operation,Operand,Recipe,Settings,Transform},document::{Document,Time},geometry::{self,Geometry,Evaluated},workflows as wf,session::{Session,Command}};
use serde_json::{json,Value};
fn t()->Time{Time::new(0,1).unwrap()}
fn cube()->(Document,String){let (d,l)=af::primitives::add(&af::editor::blank(),"cube").unwrap();let id=d.composition().layers.iter().find(|v|v.id==l).unwrap().source.clone().unwrap();(d,id)}
fn bx(lo:[f64;3],hi:[f64;3])->Transform{Transform{translation:std::array::from_fn(|i|(lo[i]+hi[i])*0.5),scale:std::array::from_fn(|i|(hi[i]-lo[i])/204.8),rotation:[0.;3]}}
fn diff(id:&str,a:Operand,at:Transform,cuts:&[Transform])->Recipe{
 Recipe{a,b:Operand::Asset(id.into()),settings:Settings{operation:Operation::Difference,a:at,b:cuts[0].clone(),manifold:true,rectilinear:false,extra_transforms:cuts[1..].to_vec()},extras:cuts[1..].iter().map(|_|Operand::Asset(id.into())).collect()}
}
fn check(e:&Evaluated)->f64{
 use std::collections::BTreeMap;
 let(mut edges,mut vol)=(BTreeMap::<(usize,usize),[usize;2]>::new(),0.);
 for (i,f) in e.mesh.1.iter().enumerate(){
  let [[x,y,z],[a,b,c],[u,v,w]]=f.map(|i|e.mesh.0[i].map(f64::from));vol+=(x*(b*w-c*v)-y*(a*w-c*u)+z*(a*v-b*u))/6.;
  for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{edges.entry((a.min(b),a.max(b))).or_default()[usize::from(a<b)]+=1;}
  assert!(e.uvs[i].unwrap().iter().flatten().all(|v|v.is_finite()&&(-1e-6..=1.000001).contains(v)));
  assert!(e.normals[i].iter().all(|n|(n.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-7));
 }
 assert!(edges.values().all(|n|*n==[1,1]));assert!(vol>0.);vol
}
fn bend(g:Geometry,angle:f64)->Geometry{
 let mut step=af::deformation::Step::new(af::deformation::Kind::Bend);step.id="bend".into();step.angle=angle;step.lower=-140.;step.upper=140.;step.subdivisions=1;
 Geometry::Deform(af::deformation::Stack{source:af::deformation::Source::Recipe{geometry:Box::new(g)},steps:vec![step]})
}
fn chipped(id:&str)->Geometry{
 Geometry::StoneModifiers(af::stone_modifiers::Stack{source:af::stone_modifiers::Source::Cube{source:id.into()},steps:vec![af::stone_modifiers::Step::FractureChip{id:"chip".into(),seed:17,count:1,depth:8.,scale:1.5,irregularity:0.65,front_only:true,focus:Some([1.,-1.]),bypass:false}]})
}
const TOP:[(f64,f64);5]=[(131.64540337711068,160.08067542213882),(187.72607879924954,416.78799249530954),(468.1294559099437,533.688555347092),(618.2045028142588,694.8217636022514),(741.4240150093808,829.0994371482175)];
const LOWER:[(f64,f64);9]=[(187.72607879924954,216.9512195121951),(246.96622889305814,275.4015009380863),(306.99624765478427,334.6416510318949),(388.3527204502814,483.92682926829264),(534.4784240150093,563.7035647279549),(592.138836772983,637.951219512195),(669.545966228893,769.0694183864915),(799.874296435272,829.0994371482175),(867.0131332082551,895.4484052532832)];
fn trace()->(Transform,Vec<Transform>){
 let x0=104.78986866791746;let x1=946.;let center=(x0+x1)*0.5;let yc=101.5;
 let base=bx([x0-center,yc-228.,-80.],[x1-center,yc+25.,7.]);
 let mut cuts=vec![];
 for (rows,y0,y1) in [(&TOP[..],92.56472795497186,121.),(&LOWER[..],121.,148.6454033771107)]{
  for &(a,b) in rows{cuts.push(bx([a-center,yc-y1,-68.],[b-center,yc-y0,12.]));}
 }
 (base,cuts)
}
fn full_trace(id:&str,source:Operand)->Geometry{
 let(base,cuts)=trace();
 let r=diff(id,source,base,&cuts[..7]);
 Geometry::Boolean(diff(id,Operand::Recipe(Box::new(Geometry::Boolean(r))),Transform::default(),&cuts[7..]))
}
#[test]
fn robust_rotated_and_deformed_native_solids_all_operations(){
 let(d,id)=cube();let a=bend(Geometry::Cube{source:id.clone(),steps:vec![]},12.);
 let mut b=bx([-30.,-40.,-40.],[40.,40.,140.]);b.rotation=[0.,15.,13.];
 let mut r=diff(&id,Operand::Recipe(Box::new(a)),Transform::default(),&[b]);
 let mut values=vec![];
 for op in Operation::ALL{r.settings.operation=op;let e=bg::evaluate(&d,&r,t()).unwrap();values.push(check(&e));assert!(e.mesh.1.len()>12);if op==Operation::Difference{assert!(e.regions.contains(&af::procedural_geometry::Region::Side));}}
 assert!(values[0]>values[1]);assert!(values[1]>values[2]);
 let default=serde_json::to_value(Settings::default()).unwrap();assert!(default.get("manifold").is_none());
 r.settings.rectilinear=true;assert!(r.validate().is_err());
}
#[test]
fn actual_trace14_chipped_then_boolean_and_boolean_then_bend(){
 let(d,id)=cube();let pre=full_trace(&id,Operand::Recipe(Box::new(chipped(&id))));
 let clean=full_trace(&id,Operand::Asset(id.clone()));
 let post=bend(clean.clone(),4.);
 let a=geometry::evaluate(&d,&pre,t()).unwrap();let b=geometry::evaluate(&d,&clean,t()).unwrap();let c=geometry::evaluate(&d,&post,t()).unwrap();
 assert!(check(&a)<check(&b));check(&c);assert_ne!(a.mesh,b.mesh);assert_ne!(b.mesh,c.mesh);
 assert!(a.mesh.0.iter().any(|v|v[2]>-69.&&v[2]< -67.),"real glyph recess floor");
 eprintln!("actual trace14: chip-first {} triangles; Boolean-first {} triangles; post Bend {} triangles",a.mesh.1.len(),b.mesh.1.len(),c.mesh.1.len());
 let (built,_)=geometry::add_recipe(&d,pre).unwrap();
 assert!(built.required_features.contains(&bg::MANIFOLD_FEATURE.to_owned()));
 let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(reopened,built);
 let actual=geometry::evaluate(&reopened,reopened.assets.iter().find_map(geometry::recipe).unwrap(),t()).unwrap();assert_eq!(a.mesh,actual.mesh);assert_eq!(a.uvs,actual.uvs);assert_eq!(a.normals,actual.normals);
 let lip=af::mesh_modifiers::Stack::append(clean,af::mesh_modifiers::Operation::Bevel{step:af::stone_modifiers::Step::EdgeBevel{id:"lip".into(),width:0.3,segments:3,profile:None,bypass:false}});
 assert!(lip.is_err(),"general rounded lip is not yet supported; exact Rectilinear route remains");
}
fn add(id:&str,kind:&str,x:i32)->Value{json!({"action":"addNode","nodeId":id,"nodeKind":kind,"position":[x,0]})}
fn wire(src:&str,dst:&str,port:&str)->Value{json!({"action":"connect","fromNode":src,"fromPort":"Geometry","toNode":dst,"toInput":port})}
#[test]
fn typed_mcp_robust_mode_edit_and_restore_actual_graph(){
 let d=af::editor::blank();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let (base,cuts)=trace();let cfg=|id:&str,a:Transform,cuts:&[Transform]|json!({"action":"configure","nodeId":id,"modeling":{"kind":"boolean","settings":{"operation":"difference","a":a,"b":cuts[0],"rectilinear":false,"manifold":true,"extraTransforms":cuts[1..]}}});
 let ports=["Geometry A","Geometry B","Geometry C","Geometry D","Geometry E","Geometry F","Geometry G","Geometry H"];
 let mut actions=vec![add("cube","primitive_source",0),json!({"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[204.8,204.8,204.8],"segments":32,"color":[0.3,0.3,0.3]}}),add("chip","fracture_chip",120),json!({"action":"configure","nodeId":"chip","modeling":{"kind":"stoneModifier","step":{"kind":"fractureChip","id":"chip","seed":17,"count":1,"depth":8.,"scale":1.5,"irregularity":0.65,"frontOnly":true,"focus":[1.,-1.],"bypass":false}}}),wire("cube","chip","Geometry"),add("first","boolean_geometry",300),cfg("first",base,&cuts[..7]),add("second","boolean_geometry",500),cfg("second",Transform::default(),&cuts[7..]),add("out","geometry_output",750)];
 for(i,p)in ports.iter().enumerate(){actions.push(wire(if i==0{"chip"}else{"cube"},"first",p));actions.push(wire(if i==0{"first"}else{"cube"},"second",p))}
 actions.extend([wire("second","out","Geometry"),json!({"action":"createOutput","nodeId":"out"})]);
 let edit:af::creative::workflow::Edit=serde_json::from_value(json!({"workflowId":"manifold-native","createName":"Manifold Trace14","actions":actions})).unwrap();
 af::creative::workflow::check_scope(&d,&comp,&edit,&|_|false).unwrap();
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(edit)}]).unwrap();
 let built=s.document().clone();assert!(built.required_features.contains(&bg::MANIFOLD_FEATURE.to_owned()));
 let owner=af::live_geometry_output::owner(&built,"manifold-native","out").unwrap();
 let item=built.assets.iter().find(|a|a.id==owner.asset).unwrap();check(&geometry::evaluate(&built,geometry::recipe(item).unwrap(),t()).unwrap());
 let book=wf::read(&built).unwrap();assert_eq!(book.workflows.iter().find(|w|w.id=="manifold-native").unwrap().nodes.iter().find(|n|n.id=="first").unwrap().inputs.len(),8);
 assert_eq!(Document::parse(&built.serialize().unwrap()).unwrap(),built);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&built);
}

#[test]
#[ignore="Exclusive Metal GPU lease; actual trace14 pixels and reopen"]
fn actual_native_manifold_trace14_pre_chip_and_post_bend(){
 use std::io::Write;
 let(d,id)=cube();let out=std::env::var_os("AF_MANIFOLD_PROOF").map(std::path::PathBuf::from);
 if let Some(p)=&out{std::fs::create_dir_all(p).unwrap();}
 let scene=|g:Geometry|{
  let mut d=d.clone();d.composition_mut().width=960;d.composition_mut().height=540;
  let (mut d,id)=geometry::add_recipe(&d,g).unwrap();
  for l in &mut d.composition_mut().layers{l.visible=l.id==id;}
  let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
  let x=l.object_transform.as_mut().unwrap();x.position=[480.,270.,0.];x.rotation=[8.,-5.,0.];x.scale=[1.;3];
  af::lighting::set(&mut d,&id,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,color:[0.37,0.30,0.24],roughness:0.5,metallic:0.0,smooth:false,..Default::default()},af::lighting::Light{ambient:0.15,intensity:1.4,direction:[0.7,0.4,0.25],..Default::default()}).unwrap();
  d.validate().unwrap();d
 };
 let render=|name:&str,d:&Document|{
  af::gpu_scene::take_used();
  let start=std::time::Instant::now();
  let image=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
  assert!(af::gpu_scene::take_used(),"actual native GPU required");
  assert!(image.pixels.iter().filter(|p|p[3]>0.5).count()>1000);
  if let Some(dir)=&out{
   std::fs::write(dir.join(format!("{name}.afp")),d.serialize().unwrap()).unwrap();
   let mut raw=std::fs::File::create(dir.join(format!("{name}.raw"))).unwrap();
   for p in &image.pixels{for v in p{raw.write_all(&v.to_le_bytes()).unwrap()}}
   std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(&image,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
  }
  println!("{name}: actual native {}x{} {:.3}s",image.width,image.height,start.elapsed().as_secs_f64());image
 };
 let clean=full_trace(&id,Operand::Asset(id.clone()));
 let a=scene(full_trace(&id,Operand::Recipe(Box::new(chipped(&id)))));let b=scene(clean.clone());let c=scene(bend(clean,4.));
 let ia=render("pre-chip",&a);let ib=render("sharp",&b);let ic=render("post-bend",&c);
 assert_ne!(ia.pixels,ib.pixels);assert_ne!(ib.pixels,ic.pixels);
 let reopened=Document::parse(&a.serialize().unwrap()).unwrap();
 assert_eq!(render("pre-chip-reopened",&reopened).pixels,ia.pixels);
}
