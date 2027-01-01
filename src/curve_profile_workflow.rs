//! Node-authoritative local cubic Bezier profile. One graph-owned native Shape
//! item is the stable evaluator input; no timeline guide or baked mesh.
use crate::{document::{Document,PathGeometryV1,ProjectItem},editor,workflows::{self as wf,Book,Node}};
use serde::{Serialize,Deserialize};
use std::collections::BTreeMap;
pub const FEATURE:&str="curve-profile-workflow-source.v1";
const CENTER:f64=2048.;
pub const MAX_KNOTS:usize=64;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Knot{pub anchor:[f64;2],pub incoming:[f64;2],pub outgoing:[f64;2]}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Spec{pub closed:bool,pub knots:Vec<Knot>}
impl Default for Spec{
 fn default()->Self{let r=100.;let k=r*0.5522847498307936;Self{closed:true,knots:vec![
 Knot{anchor:[r,0.],incoming:[0.,-k],outgoing:[0.,k]},
 Knot{anchor:[0.,r],incoming:[k,0.],outgoing:[-k,0.]},
 Knot{anchor:[-r,0.],incoming:[0.,k],outgoing:[0.,-k]},
 Knot{anchor:[0.,-r],incoming:[-k,0.],outgoing:[k,0.]}]}}
}
impl Spec{
 pub fn path(&self)->PathGeometryV1{
  let point=|p:[f64;2]|[CENTER+p[0],CENTER-p[1]];
  let mut points=vec![];
  for k in &self.knots{points.push(point(k.anchor));points.push(point(std::array::from_fn(|i|k.anchor[i]+k.incoming[i])));points.push(point(std::array::from_fn(|i|k.anchor[i]+k.outgoing[i])));}
  PathGeometryV1{version:1,closed:self.closed,points,geometry_modifiers:vec![]}
 }
 pub fn check(&self)->Result<(),String>{
  if !(if self.closed{3}else{2}..=MAX_KNOTS).contains(&self.knots.len())||self.knots.iter().any(|k|(0..2).any(|i|[k.anchor[i],k.anchor[i]+k.incoming[i],k.anchor[i]+k.outgoing[i]].into_iter().any(|x|!x.is_finite()||x.abs()>2000.))){
   return Err("Use 2–64 open or 3–64 closed local knots; anchor and independent tangent endpoints must stay within ±2000 scene pixels".into());
  }
  if self.closed{let p=self.path().as_path().map_err(|e|format!("Invalid profile: {e:?}"))?;crate::procedural_geometry::simple_contour(&p,0.1).map_err(|e|format!("Closed Profile must be simple and non-self-intersecting: {e:?}"))?;}
  Ok(())
 }
 pub fn asset(&self,id:&str)->Result<ProjectItem,String>{
  self.check()?;Ok(ProjectItem{id:id.into(),name:"2D Curve Profile".into(),kind:"shape".into(),size:[CENTER*2.;2],color_linear:[1.;4],primitive:None,path:None,path_geometry:Some(self.path()),shape:None,duration:None})
 }
 /// Split the authored segment exactly with De Casteljau, preserving cubic
 /// shape and independent neighboring handles. Useful for adding a knot.
 pub fn split(&mut self,i:usize,t:f64)->bool{
  let len=self.knots.len();if len>=MAX_KNOTS||i>=len||(!self.closed&&i+1>=len)||!(0.01..=0.99).contains(&t){return false;}
  let j=(i+1)%len;let a=self.knots[i].clone();let b=self.knots[j].clone();
  let add=|a:[f64;2],b:[f64;2]|std::array::from_fn(|i|a[i]+b[i]);let sub=|a:[f64;2],b:[f64;2]|std::array::from_fn(|i|a[i]-b[i]);
  let lerp=|a:[f64;2],b:[f64;2]|std::array::from_fn(|i|a[i]+(b[i]-a[i])*t);
  let p0=a.anchor;let p1=add(a.anchor,a.outgoing);let p2=add(b.anchor,b.incoming);let p3=b.anchor;
  let q0=lerp(p0,p1);let q1=lerp(p1,p2);let q2=lerp(p2,p3);let r0=lerp(q0,q1);let r1=lerp(q1,q2);let m=lerp(r0,r1);
  self.knots[i].outgoing=sub(q0,p0);self.knots[j].incoming=sub(q2,p3);self.knots.insert(i+1,Knot{anchor:m,incoming:sub(r0,m),outgoing:sub(r1,m)});true
 }
}
pub fn fresh_id()->String{format!("curve-profile-source-{}",uuid::Uuid::new_v4())}
pub fn init(n:&mut Node){n.curve_profile=Some(Spec::default());n.item=Some(fresh_id());n.item_kind="shape".into();n.item_name="2D Curve Profile".into();n.name="2D Curve Profile".into();}
pub fn check_node(n:&Node)->Result<(),String>{
 if let Some(s)=&n.curve_profile{s.check()?;if n.kind!="curve_profile_2d"||n.item_kind!="shape"||n.item.as_ref().is_none_or(|id|!id.starts_with("curve-profile-source-"))||n.object_layer.is_some()||n.object_geometry||n.object_instances||n.primitive_source.is_some()||!n.inputs.is_empty(){return Err("Invalid graph-owned 2D Curve Profile".into());}}
 else if n.kind=="curve_profile_2d"{return Err("Missing graph-owned 2D Curve Profile settings".into())}Ok(())
}
fn owners(book:&Book)->Result<BTreeMap<String,(String,String)>,String>{
 let mut out=BTreeMap::new();for w in &book.workflows{for n in &w.nodes{check_node(n)?;if n.curve_profile.is_some(){let id=n.item.clone().unwrap();if out.insert(id,(w.id.clone(),n.id.clone())).is_some(){return Err("Duplicate graph-owned 2D Curve Profile source".into());}
  if !n.curve_profile.as_ref().unwrap().closed && w.nodes.iter().any(|target|target.inputs.iter().enumerate().any(|(i,l)|l.as_ref().is_some_and(|l|l.node==n.id&&l.port=="Profile")&&!(i==1&&crate::modeling_nodes::custom_bevel_socket(target)))){return Err("Disconnect closed Profile consumers before opening this Curve Profile".into());}
 }}}Ok(out)
}
pub fn sync(doc:&mut Document,book:&Book)->Result<(),String>{
 let next=owners(book)?;if next.is_empty(){return Ok(())}let previous=owners(&wf::read(doc)?)?;
 for f in [FEATURE,"project-items.v1","path-strokes.v1",crate::shape_contents::FEATURE]{editor::feature(doc,f);}
 for w in &book.workflows{for n in &w.nodes{let Some(spec)=&n.curve_profile else{continue};let id=n.item.as_deref().unwrap();
  let fresh=previous.get(id).is_none();if previous.get(id).is_some_and(|p|Some(p)!=next.get(id)){return Err("2D Curve Profile ownership cannot be reassigned".into());}
  let wanted=spec.asset(id)?;
  if let Some(index)=doc.assets.iter().position(|a|a.id==id){
   if fresh{return Err("2D Curve Profile source collides with existing asset".into());}
   let a=&mut doc.assets[index];if a.kind!="shape"||a.primitive.is_some()||a.path.is_some()||a.shape.is_some(){return Err("Native Curve Profile source type changed".into());}
   a.path_geometry=wanted.path_geometry;a.size=wanted.size;
  }else{if !fresh||doc.compositions.iter().any(|c|c.id==id||c.layers.iter().any(|l|l.id==id)){return Err("Missing or collided native Curve Profile source".into());}doc.assets.push(wanted);}
 }}Ok(())
}
pub fn validate(doc:&Document,book:&Book)->Result<(),String>{
 let map=owners(book)?;if map.is_empty(){return Ok(())}if !doc.required_features.iter().any(|f|f==FEATURE){return Err("Graph-owned 2D Curve Profile feature missing".into());}
 for n in book.workflows.iter().flat_map(|w|&w.nodes){let Some(s)=&n.curve_profile else{continue};let id=n.item.as_deref().unwrap();let wanted=s.asset(id)?;let a=doc.assets.iter().find(|a|a.id==id).ok_or("Missing native Curve Profile source")?;
  if a.kind!="shape"||a.size!=wanted.size||a.path_geometry!=wanted.path_geometry||a.path.is_some()||a.primitive.is_some()||a.shape.is_some(){return Err("Edit the graph-owned profile through its Curve Profile node; native source must match".into());}
 }Ok(())
}
