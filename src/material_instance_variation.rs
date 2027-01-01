//! Immutable shared Material graph and per-native-owner overrides. A rendered
//! reference is ephemeral; no master shader or project map asset is copied.
use crate::{document::Document,error,Result,lighting,workflows as wf};
use serde::{Deserialize,Serialize};
use std::{borrow::Cow,collections::{BTreeMap,BTreeSet}};
pub const EXT:&str="org.aetherflow.material-instance-variation";
pub const FEATURE:&str="native-material-instance-variation.v1";
const PREFIX:&str="workflow:v3:";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Variation{
 pub master:String,
 #[serde(default,skip_serializing_if="Option::is_none")]pub projection_scale:Option<[f64;2]>,
 #[serde(default,skip_serializing_if="BTreeMap::is_empty")]pub parameters:BTreeMap<String,BTreeMap<String,f64>>,
}
fn fail(s:&str)->crate::Error{error("INVALID_MATERIAL_VARIATION",EXT,s)}
fn rows(doc:&Document)->Result<BTreeMap<String,Variation>>{doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|_|fail("Invalid material instance ledger"))).unwrap_or_else(||Ok(BTreeMap::new()))}
fn row(doc:&Document,owner:&str)->Option<Variation>{serde_json::from_value(doc.extensions.get(EXT)?.get(owner)?.clone()).ok()}
pub fn get(doc:&Document,owner:&str)->Option<Variation>{row(doc,owner)}
pub fn is_reference(r:&str)->bool{r.starts_with(PREFIX)}
pub(crate) fn reference_parts(r:&str)->Option<[String;4]>{serde_json::from_str(r.strip_prefix(PREFIX)?).ok()}
fn reachable(w:&wf::Workflow,start:&str)->BTreeSet<String>{
 let mut seen=BTreeSet::new();let mut pending=vec![start.to_owned()];while let Some(id)=pending.pop(){if seen.insert(id.clone()){if let Some(n)=w.nodes.iter().find(|n|n.id==id){pending.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));}}}seen
}
fn params(effect:&mut crate::document::Effect,values:&BTreeMap<String,f64>)->Result<()>{
 if !matches!(effect.kind.as_str(),"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.fractal-noise")||!effect.animation.is_empty()||!effect.expressions.is_empty(){return Err(fail("Variation requires an exact static stock noise provider"))}
 let manifest=crate::plugin_api::shipped_gpu_effect_manifest(&effect.kind).ok_or_else(||fail("Missing stock parameter contract"))?;
 for (key,value) in values{
   if !matches!(key.as_str(),"seed"|"scale"|"gain"|"edge_width"|"edge_feather"|"edge_warp"|"edge_raggedness"){return Err(fail("Parameter is not admitted for native seed/wear variation"))}
   let p=manifest.parameters.iter().find(|p|&p.id==key).ok_or_else(||fail("Unknown stock noise variation parameter"))?;
   let lo=p.minimum.as_ref().and_then(serde_json::Value::as_f64).ok_or_else(||fail("Parameter needs bounded numeric contract"))?;
   let hi=p.maximum.as_ref().and_then(serde_json::Value::as_f64).ok_or_else(||fail("Parameter needs bounded numeric contract"))?;
   if !value.is_finite()||*value<lo||*value>hi||!matches!(p.value_type.as_str(),"number"|"integer")||p.value_type=="integer"&&value.fract()!=0.{return Err(fail("Out-of-range stock seed/wear variation parameter"))}
   effect.params.insert(key.clone(),*value);
 }
 Ok(())
}
fn validate_row(doc:&Document,owner:&str,v:&Variation)->Result<()>{
 let l=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==owner).ok_or_else(||fail("Native Material Instance owner missing"))?;
 if l.material.as_deref()!=Some(&v.master)||!l.scene_3d||l.extrusion.is_some()||l.opacity!=1.||!l.modifiers.is_empty()||!l.masks.is_empty()||l.matte.is_some()||l.effects.iter().any(|e|e.enabled)||!l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="mesh"))||!crate::face_materials::slots(doc,owner).is_empty()||!crate::face_materials::profile_slots(doc,owner).is_empty(){return Err(fail("Variation needs the same independent whole opaque native mesh/master Material"))}
 let master=crate::text3d::materials::get(doc,&v.master).ok_or_else(||fail("Master Material missing"))?;
 let g=master.graph.as_ref().ok_or_else(||fail("Choose an editable graph Material master"))?;
 let s=master.resolved(doc)?;
 if !s.enabled||s.model!=lighting::Model::MetallicRoughness||s.transmission!=0.||s.subsurface!=0.||s.maps.bump.is_some_and(|b|b.enabled)||s.object_field.is_some()||s.maps.workflow.keys().any(|role|matches!(role.as_str(),lighting::SSS_STRENGTH_ROLE|lighting::SSS_TINT_ROLE)){return Err(fail("Variation requires a whole opaque non-optical master without active Bump"))}
 if v.projection_scale.is_none()&&v.parameters.is_empty(){return Err(fail("Choose a projection scale or at least one seed/wear override"))}
 if let Some(scale)=v.projection_scale{let mut mapping=s.mapping.clone();mapping.scale=scale;mapping.validate()?;}
 if v.parameters.len()>8||v.parameters.values().map(BTreeMap::len).sum::<usize>()>32||v.parameters.values().any(BTreeMap::is_empty){return Err(fail("Variation budget: at most 8 stock nodes and 32 parameters"))}
 let book=wf::read_material_book(doc).map_err(|e|fail(&e))?;let w=book.workflows.iter().find(|w|w.id==g.workflow).ok_or_else(||fail("Master workflow missing"))?;
 let deps=reachable(w,&g.node);
 for (id,values) in &v.parameters{
  if !deps.contains(id){return Err(fail("Variation node is not upstream of the bound master Material"))}
  let mut e=w.nodes.iter().find(|n|n.id==*id&&!n.muted).and_then(|n|n.effect.clone()).ok_or_else(||fail("Variation requires active stock effect node"))?;params(&mut e,values)?;
 }
 Ok(())
}
pub fn validate(doc:&Document)->Result<()>{
 let entries=rows(doc)?;if entries.len()>256{return Err(fail("Material Instance owner budget is 256"))}
 if !entries.is_empty()&&!doc.required_features.iter().any(|f|f==FEATURE){return Err(fail("Material Instance feature required"))}
 for (owner,v) in &entries{validate_row(doc,owner,v)?;}Ok(())
}
pub fn set(doc:&Document,owner:&str,value:Option<Variation>)->Result<Document>{
 let mut next=doc.clone();let mut entries=rows(doc)?;
 if !doc.composition().layers.iter().any(|l|l.id==owner){return Err(fail("Material Instance owner not in active composition"))}
 if let Some(v)=value{validate_row(doc,owner,&v)?;entries.insert(owner.into(),v);crate::editor::feature(&mut next,FEATURE);}else{entries.remove(owner);}
 if entries.is_empty(){next.extensions.remove(EXT);}else{next.extensions.insert(EXT.into(),serde_json::to_value(entries).map_err(|_|fail("Material Instance could not serialize"))?);}
 next.validate()?;Ok(next)
}
pub(crate) fn remove(doc:&mut Document,owner:&str){if let Some(v)=doc.extensions.get_mut(EXT).and_then(serde_json::Value::as_object_mut){v.remove(owner);if v.is_empty(){doc.extensions.remove(EXT);}}}
pub(crate) fn resolved_surface(doc:&Document,owner:&str,master:&str,mut surface:lighting::Surface)->Option<lighting::Surface>{
 let Some(v)=row(doc,owner)else{return Some(surface)};if v.master!=master{return None}
 if let Some(scale)=v.projection_scale{surface.mapping.scale=scale;}
 if !v.parameters.is_empty(){
  let book=wf::read_material_book(doc).ok()?;
  for reference in surface.maps.workflow.values_mut(){let(w,n,port)=wf::resolve_image_reference(&book,reference).ok()?;*reference=format!("{PREFIX}{}",serde_json::json!([w.id,n.id,port,owner]));}
 }
 Some(surface)
}
pub(crate) fn effective_workflow<'a>(doc:&Document,w:&'a wf::Workflow,reference:&str)->Result<Cow<'a,wf::Workflow>>{
 if !is_reference(reference){return Ok(Cow::Borrowed(w))}
 let [workflow,node,_port,owner]=reference_parts(reference).ok_or_else(||fail("Invalid ephemeral Material Instance reference"))?;
 if workflow!=w.id{return Err(fail("Material Instance source workflow mismatch"))}
 let v=row(doc,&owner).ok_or_else(||fail("Material Instance owner missing"))?;
 let master=crate::text3d::materials::get(doc,&v.master).and_then(|m|m.graph).ok_or_else(||fail("Missing Material Instance master graph"))?;
 if master.workflow!=workflow||!reachable(w,&master.node).contains(&node){return Err(fail("Variation source is outside its master branch"))}
 let deps=reachable(w,&node);
 let mut result=w.clone();
 for (id,values) in &v.parameters{if deps.contains(id){
   let effect=result.nodes.iter_mut().find(|n|n.id==*id&&!n.muted).and_then(|n|n.effect.as_mut()).ok_or_else(||fail("Material Instance effect missing"))?;
   params(effect,values)?;
 }}
 Ok(Cow::Owned(result))
}

pub(crate) fn remove_master(doc:&mut Document,master:&str){let owners=rows(doc).unwrap_or_default().into_iter().filter_map(|(owner,v)|(v.master==master).then_some(owner)).collect::<Vec<_>>();for owner in owners{remove(doc,&owner);}}
#[derive(Clone,Debug)]
pub struct Control{pub node:String,pub node_name:String,pub parameter:String,pub value:f64,pub minimum:f64,pub maximum:f64,pub integer:bool}
pub fn controls(doc:&Document,owner:&str,master:&str)->Result<(Variation,Vec<Control>)>{
 let material=crate::text3d::materials::get(doc,master).ok_or_else(||fail("Master missing"))?;
 let graph=material.graph.clone().ok_or_else(||fail("Master is not graph-authored"))?;
 let surface=material.resolved(doc)?;
 let empty=Variation{master:master.into(),projection_scale:None,parameters:BTreeMap::new()};
 validate_row(doc,owner,&Variation{projection_scale:Some(surface.mapping.scale),..empty.clone()})?;
 let book=wf::read_material_book(doc).map_err(|e|fail(&e))?;let w=book.workflows.iter().find(|w|w.id==graph.workflow).ok_or_else(||fail("Master workflow missing"))?;
 let deps=reachable(w,&graph.node);let mut controls=Vec::new();
 for n in w.nodes.iter().filter(|n|deps.contains(&n.id)&&!n.muted){
  let Some(e)=&n.effect else{continue};let Some(manifest)=crate::plugin_api::shipped_gpu_effect_manifest(&e.kind)else{continue};
  for p in &manifest.parameters{
   let Some(value)=e.params.get(&p.id).copied().or_else(||p.default.as_f64())else{continue};
   let Some(minimum)=p.minimum.as_ref().and_then(serde_json::Value::as_f64)else{continue};let Some(maximum)=p.maximum.as_ref().and_then(serde_json::Value::as_f64)else{continue};
   if params(&mut e.clone(),&BTreeMap::from([(p.id.clone(),value)])).is_ok(){controls.push(Control{node:n.id.clone(),node_name:n.name.clone(),parameter:p.id.clone(),value,minimum,maximum,integer:p.value_type=="integer"});}
  }
 }
 Ok((row(doc,owner).unwrap_or(empty),controls))
}
