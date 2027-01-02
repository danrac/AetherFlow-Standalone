//! Stable native same-composition ownership for ordinary 3D Output.
//! The workflow is authoritative; its private native mesh source is a
//! materialized recipe, never a duplicate composition or rendered image.
use crate::{document::{Document,Time},modeling_nodes,primitives::{self,Primitive},workflows::{self as wf,Book,Workflow}};
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
type Result<T>=std::result::Result<T,String>;
pub const FEATURE:&str="live-geometry-output-layer.v1";
pub const EXT:&str="org.aetherflow.live-geometry-output-layers";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Owner{pub workflow:String,pub output:String,pub composition:String,pub layer:String,pub asset:String}
pub(crate) fn owners(doc:&Document)->Result<Vec<Owner>>{doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))}
fn write(doc:&mut Document,owners:&[Owner])->Result<()>{
 if owners.is_empty(){doc.extensions.remove(EXT);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(owners).map_err(|e|e.to_string())?);}
 Ok(())
}
pub fn owner(doc:&Document,workflow:&str,output:&str)->Option<Owner>{owners(doc).ok()?.into_iter().find(|b|b.workflow==workflow&&b.output==output)}
pub fn asset_owner(doc:&Document,asset:&str)->Option<Owner>{owners(doc).ok()?.into_iter().find(|b|b.asset==asset)}
pub fn workflow_in_composition(doc:&Document,workflow:&str,composition:&str)->bool{owners(doc).is_ok_and(|o|o.iter().any(|b|b.workflow==workflow&&b.composition==composition))}
fn plan(doc:&Document,w:&Workflow,output:&str)->Result<Primitive>{
 let effective=wf::effective_workflow(w,output)?;
 let (effective,_)=crate::geometry_material::normalize_output(&effective,output)?;
 let sink=effective.nodes.iter().find(|n|n.id==output&&n.kind=="geometry_output").ok_or("Select a 3D Output")?;
 if sink.muted{return Err("Detach this live 3D Output before muting its output".into());}
 let link=sink.inputs.first().and_then(Option::as_ref).ok_or("Connect a Geometry output")?;
 if link.port!="Geometry"{return Err("3D Output requires Geometry".into());}
 let owned:BTreeSet<_>=owners(doc)?.into_iter().map(|o|o.asset).collect();
 let mut pending=vec![link.node.clone()];let mut seen=BTreeSet::new();
 while let Some(id)=pending.pop(){
  if !seen.insert(id.clone()){continue;}
  let n=effective.nodes.iter().find(|n|n.id==id).ok_or("Missing connected Geometry node")?;
  if n.object_geometry||n.object_layer.is_some(){
   return Err("Use Apply to existing Object Layer for a bound Timeline mesh; a live output must not duplicate an existing target".into());
  }
  if n.item.as_ref().is_some_and(|id|owned.contains(id)){return Err("A live Geometry output cannot feed its own or another materialized live output. Connect the original Geometry graph instead.".into());}
  pending.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));
 }
 let terminal=effective.nodes.iter().find(|n|n.id==link.node).ok_or("Missing Geometry producer")?;
 let p=if terminal.modeling.is_some(){modeling_nodes::compile_materialized_primitive(doc,&effective,terminal)?}else{
  // A fully bypassed authored chain restores the exact native raw primitive
  // renderer while retaining the stable owner asset/layer ID.
  if terminal.kind!="object"||terminal.item_kind!="mesh"{return Err("Connect a native mesh or a supported Modeling operation".into());}
  let item=doc.assets.iter().find(|a|Some(&a.id)==terminal.item.as_ref()&&a.kind=="mesh").ok_or("Missing native mesh")?;
  if item.size!=[320.;2]{return Err("Raw live output currently requires the native 320px primitive cage".into());}
  item.primitive.as_ref().filter(|p|p.geometry.is_none()).cloned().ok_or("Connect the original native primitive, not a derived mesh cache")?
 };
 p.validate().map_err(|e|e.to_string())?;
 Ok(p)
}
pub fn readiness(doc:&Document,w:&Workflow,output:&str)->Result<()>{plan(doc,w,output).map(|_|())}
fn check_owner(doc:&Document,b:&Owner)->Result<()>{
 let l=doc.compositions.iter().find(|c|c.id==b.composition).and_then(|c|c.layers.iter().find(|l|l.id==b.layer)).ok_or("Detach the live 3D Output before deleting its native layer")?;
 if !l.scene_3d||l.source.as_deref()!=Some(&b.asset)||l.object_transform.is_none(){return Err("Detach this live 3D Output before replacing its native layer source".into());}
 if !doc.assets.iter().any(|a|a.id==b.asset&&a.kind=="mesh"&&a.primitive.is_some()){return Err("Live Geometry output mesh source missing".into());}
 Ok(())
}
pub fn create(doc:&Document,workflow:&str,output:&str)->Result<(Document,Owner)>{
 if let Some(b)=owner(doc,workflow,output){check_owner(doc,&b)?;return Ok((doc.clone(),b));}
 let book=wf::read(doc)?;let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing workflow")?;
 let primitive=plan(doc,w,output)?;
 if matches!(&primitive.geometry,Some(crate::geometry::Geometry::VolumeToMesh(_)))&&(w.width!=doc.composition().width||w.height!=doc.composition().height){return Err("Volume to Mesh output requires matching authored workflow and composition dimensions".into());}
 let mut next=doc.clone();crate::editor::feature(&mut next,crate::geometry::FEATURE);
 let(mut next,layer)=primitives::add_source(&next,primitive).map_err(|e|e.to_string())?;
 let composition=next.composition().id.clone();let asset=next.composition().layers.iter().find(|l|l.id==layer).and_then(|l|l.source.clone()).ok_or("Native output layer source missing")?;
 crate::project_folders::organize_workflow_items(doc,&mut next)?;
 let b=Owner{workflow:workflow.into(),output:output.into(),composition,layer,asset};
 let mut list=owners(&next)?;list.push(b.clone());write(&mut next,&list)?;
 crate::editor::feature(&mut next,FEATURE);
 wf::store(&mut next,&book)?;next.validate().map_err(|e|e.to_string())?;
 Ok((next,b))
}
pub fn detach(doc:&Document,workflow:&str,output:&str)->Result<Document>{
 let mut list=owners(doc)?;let i=list.iter().position(|b|b.workflow==workflow&&b.output==output).ok_or("No live Geometry output")?;
 let b=list.remove(i);check_owner(doc,&b)?;let mut next=doc.clone();
 // Keep the actual last native recipe and layer. Its graph no longer owns
 // it; no destructive asset/layer deletion or source mutation.
 write(&mut next,&list)?;crate::geometry_material::detach_binding(&mut next,workflow,output,false)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
pub(crate) fn sync(doc:&mut Document,book:&Book)->Result<()>{
 for b in owners(doc)?{
  check_owner(doc,&b)?;
  let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Detach live 3D Output before removing its workflow")?;
  let p=plan(doc,w,&b.output)?;
  if matches!(&p.geometry,Some(crate::geometry::Geometry::VolumeToMesh(_)))&&doc.compositions.iter().find(|c|c.id==b.composition).is_none_or(|c|[c.width,c.height]!=[w.width,w.height]){return Err("Volume to Mesh output requires matching authored workflow and composition dimensions".into());}
  primitives::enroll_profile_options(doc,&p);
  crate::editor::feature(doc,crate::geometry::FEATURE);
  doc.assets.iter_mut().find(|a|a.id==b.asset).unwrap().primitive=Some(p);
 }
 Ok(())
}
pub(crate) fn validate(doc:&Document,book:&Book)->Result<()>{
 let list=owners(doc)?;
 if !list.is_empty()&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing live Geometry output feature".into());}
 let mut seen_outputs=BTreeSet::new();let mut seen_layers=BTreeSet::new();let mut seen_assets=BTreeSet::new();
 for b in list{
  if !seen_outputs.insert((b.workflow.clone(),b.output.clone()))||!seen_layers.insert((b.composition.clone(),b.layer.clone()))||!seen_assets.insert(b.asset.clone()){return Err("Duplicate live Geometry owner".into());}
  check_owner(doc,&b)?;
  let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Missing live Geometry workflow")?;
  let p=plan(doc,w,&b.output)?;
  if matches!(&p.geometry,Some(crate::geometry::Geometry::VolumeToMesh(_)))&&doc.compositions.iter().find(|c|c.id==b.composition).is_none_or(|c|[c.width,c.height]!=[w.width,w.height]){return Err("Volume to Mesh output requires matching authored workflow and composition dimensions".into());}
  if doc.assets.iter().find(|a|a.id==b.asset).and_then(|a|a.primitive.as_ref())!=Some(&p){return Err("Live Geometry output source and editable graph disagree".into());}
 }
 Ok(())
}
// A selected already-authored Geometry Output resolves its actual composition
// in both preview and normal build. Explicit publication cannot duplicate it.
pub(crate) fn existing_route(doc:&Document,w:&Workflow,output:&str)->Result<Option<(Document,String)>>{
 let Some(b)=owner(doc,&w.id,output)else{return Ok(None);};
 let mut next=doc.clone();let mut book=wf::read(&next)?;
 *book.workflows.iter_mut().find(|x|x.id==w.id).ok_or("Missing live Geometry workflow")?=w.clone();
 wf::store(&mut next,&book)?;
 if next.composition().id!=b.composition{next.active_composition=Some(b.composition.clone());}next.validate().map_err(|e|e.to_string())?;
 Ok(Some((next,b.composition)))
}
