//! Typed recipe boundary for the existing true GPU 3D density field.
//! This first graph route is an isolated volume image preview, not a shared
//! scene medium or a persistent timeline publication. The authored graph is
//! retained, and an evaluation copy lowers to the actual density3d GPU effect.
use crate::workflows::{Node,Workflow};
use std::collections::BTreeSet;
pub const FIELD:&str="volume_field";
pub const RENDER:&str="volume_render";
pub const FEATURE:&str="workflow-volume-field.v1";
pub fn is_node(n:&Node)->bool{matches!(n.kind.as_str(),FIELD|RENDER)}
pub fn inputs(n:&Node)->Option<Vec<&'static str>>{match n.kind.as_str(){FIELD=>Some(vec![]),RENDER=>Some(vec!["Volume"]),_=>None}}
pub fn outputs(n:&Node)->Option<Vec<&'static str>>{match n.kind.as_str(){FIELD=>Some(vec!["Volume"]),RENDER=>Some(vec!["Image"]),_=>None}}
pub fn check(w:&Workflow)->Result<(),String>{
 for n in &w.nodes{
  if n.kind==FIELD{
   if !n.inputs.is_empty()||!n.timeline_inputs.is_empty()||!n.effect.as_ref().is_some_and(|e|e.kind==crate::volume::KIND&&crate::effects::valid(e)){
    return Err("Density 3D Field requires the native volume recipe and no image input".into());
   }
  }else if n.kind==RENDER{
   if n.effect.is_some()||n.inputs.len()!=1||!n.timeline_inputs.is_empty(){return Err("Render Volume requires one typed Volume input".into());}
   if let Some(l)=n.inputs[0].as_ref(){
    if l.port!="Volume"||!w.nodes.iter().any(|s|s.id==l.node&&s.kind==FIELD){return Err("Render Volume requires a Density 3D Field output".into());}
   }
  }
 }Ok(())
}
pub fn has_branch(w:&Workflow,output:&str)->bool{
 let mut seen=BTreeSet::new();let mut pending=vec![output];
 while let Some(id)=pending.pop(){if !seen.insert(id){continue}if let Some(n)=w.nodes.iter().find(|n|n.id==id){
  if is_node(n){return true;}pending.extend(n.inputs.iter().flatten().map(|l|l.node.as_str()));
 }}false
}
pub(crate) fn lower(w:&Workflow,output:&str)->Result<Workflow,String>{
 check(w)?;
 let mut reachable=BTreeSet::new();let mut pending=vec![output];while let Some(id)=pending.pop(){if !reachable.insert(id){continue}if let Some(n)=w.nodes.iter().find(|n|n.id==id){pending.extend(n.inputs.iter().flatten().map(|l|l.node.as_str()));}}
 let mut out=w.clone();
 for n in &mut out.nodes{
  if n.kind!=RENDER||!reachable.contains(n.id.as_str()){continue;}
  // Disconnected siblings are valid authoring state, but an output branch
  // still needs a complete source. The normal compiler checks that separately.
  let Some(l)=n.inputs[0].as_ref()else{continue;};
  let source=w.nodes.iter().find(|s|s.id==l.node).ok_or("Missing volume field")?;
  if source.muted||n.muted{return Err("Muted volume field or renderer is unavailable".into());}
  let effect=source.effect.clone().ok_or("Missing native density recipe")?;
  n.kind="effect".into();n.effect=Some(effect);n.inputs=vec![None];
 }
 out.nodes.retain(|n|n.kind!=FIELD&&(!is_node(n)||reachable.contains(n.id.as_str())));
 Ok(out)
}

// Stable native same-composition output. No nested comp or RGBA snapshot.
// Graph owns exactly the Density 3D effect; its containing 2D layer must be
// full-frame and untransformed because volume coordinates are native world.
use crate::document::{Document,Effect,Layer};
use serde::{Deserialize,Serialize};
pub const EXT:&str="org.aetherflow.live-volume-output";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner{pub workflow:String,pub output:String,pub composition:String,pub layer:String,pub asset:String}
fn owners(doc:&Document)->Result<Vec<Owner>,String>{
 doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))
}
fn put(doc:&mut Document,list:&[Owner])->Result<(),String>{
 if list.is_empty(){doc.extensions.remove(EXT);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(list).map_err(|e|e.to_string())?);}
 Ok(())
}
pub fn owner(doc:&Document,w:&str,n:&str)->Option<Owner>{owners(doc).ok()?.into_iter().find(|o|o.workflow==w&&o.output==n)}
fn recipe(w:&Workflow,output:&str)->Result<Effect,String>{
 let n=w.nodes.iter().find(|n|n.id==output&&n.kind==RENDER&&!n.muted).ok_or("Select an active Render Volume node")?;
 let l=n.inputs.first().and_then(Option::as_ref).filter(|l|l.port=="Volume").ok_or("Connect a Density 3D Field")?;
 let source=w.nodes.iter().find(|s|s.id==l.node&&s.kind==FIELD&&!s.muted).ok_or("Connect active Density 3D Field")?;
 let e=source.effect.as_ref().filter(|e|e.kind==crate::volume::KIND&&crate::effects::valid(e)).ok_or("Invalid native volume recipe")?;
 Ok(e.clone())
}
pub fn ready(w:&Workflow,output:&str)->Result<(),String>{recipe(w,output).map(|_|())}
fn owner_layer<'a>(doc:&'a Document,b:&Owner)->Result<&'a Layer,String>{
 let c=doc.compositions.iter().find(|c|c.id==b.composition).ok_or("Detach the Volume graph before deleting its composition")?;
 let l=c.layers.iter().find(|l|l.id==b.layer).ok_or("Detach the Volume graph before deleting its layer")?;
 if l.scene_3d||l.kind!="solid"||l.source.as_deref()!=Some(b.asset.as_str())||l.size!=[c.width as f64,c.height as f64]||l.position!=[0.,0.]||!l.transform.is_default()||
    !l.tracks.is_empty()||!l.masks.is_empty()||l.matte.is_some()||!l.modifiers.is_empty()||l.effects.len()!=1||l.effects[0].kind!=crate::volume::KIND{
  return Err("Edit native world container/appearance in the Volume graph. Detach before replacing the full-frame volume layer or editing its 2D transform/effect stack.".into());
 }
 if !doc.assets.iter().any(|a|a.id==b.asset&&a.kind=="solid"&&a.path.is_none()&&a.primitive.is_none()&&a.shape.is_none()&&a.path_geometry.is_none()&&a.color_linear==[0.;4]&&a.size==l.size){return Err("Live Volume carrier Project Item changed; detach before replacing its source".into());}
 Ok(l)
}
pub fn create(doc:&Document,workflow:&str,output:&str)->Result<(Document,Owner),String>{
 if let Some(b)=owner(doc,workflow,output){owner_layer(doc,&b)?;return Ok((doc.clone(),b));}
 let book=crate::workflows::read(doc)?;let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing Volume workflow")?;
 let e=recipe(w,output)?;
 let mut next=doc.clone();let mut list=owners(&next)?;if list.len()>=32{return Err("Live Volume owner limit (32)".into());}
 let size=[next.composition().width as f64,next.composition().height as f64];let asset=crate::editor::unique_layer_id(&next);
 next.assets.push(crate::document::ProjectItem{primitive:None,path_geometry:None,shape:None,path:None,duration:None,id:asset.clone(),name:"Volume · transparent carrier".into(),kind:"solid".into(),size,color_linear:[0.;4]});
 let mut l=crate::editor::blank().compositions.remove(0).layers.remove(0);l.id=crate::editor::unique_layer_id(&next);l.name="Volume · live Density 3D".into();l.source=Some(asset.clone());l.color_linear=[0.,0.,0.,0.];l.position=[0.,0.];l.size=size;l.tracks.clear();l.effects=vec![e];
 let b=Owner{workflow:workflow.into(),output:output.into(),composition:next.composition().id.clone(),layer:l.id.clone(),asset};
 next.composition_mut().layer_order.push(l.id.clone());next.composition_mut().layers.push(l);list.push(b.clone());put(&mut next,&list)?;
 for f in[FEATURE,"image-effects.v1","color-effects.v1","project-items.v1"]{crate::editor::feature(&mut next,f);}
 crate::workflows::store(&mut next,&book)?;next.validate().map_err(|e|e.to_string())?;Ok((next,b))
}
pub fn detach(doc:&Document,workflow:&str,output:&str)->Result<Document,String>{
 let mut list=owners(doc)?;let i=list.iter().position(|b|b.workflow==workflow&&b.output==output).ok_or("No live Volume layer")?;let b=list.remove(i);owner_layer(doc,&b)?;
 let mut next=doc.clone();put(&mut next,&list)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
pub(crate) fn sync(doc:&mut Document,book:&crate::workflows::Book)->Result<(),String>{
 for b in owners(doc)?{owner_layer(doc,&b)?;let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Detach Volume before removing its workflow")?;let mut e=recipe(w,&b.output)?;
  let layer=doc.compositions.iter_mut().find(|c|c.id==b.composition).unwrap().layers.iter_mut().find(|l|l.id==b.layer).unwrap();e.id=layer.effects[0].id.clone();layer.effects[0]=e;}
 Ok(())
}
pub(crate) fn validate(doc:&Document,book:&crate::workflows::Book)->Result<(),String>{
 let list=owners(doc)?;if list.len()>32||!list.is_empty()&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Invalid live Volume owner feature/limit".into());}
 let mut layers=BTreeSet::new();let mut outputs=BTreeSet::new();let mut assets=BTreeSet::new();
 for b in list{if !layers.insert(b.layer.clone())||!assets.insert(b.asset.clone())||!outputs.insert((b.workflow.clone(),b.output.clone())){return Err("Duplicate live Volume owner".into());}
 let l=owner_layer(doc,&b)?;let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Missing live Volume workflow")?;let mut e=recipe(w,&b.output)?;e.id=l.effects[0].id.clone();if l.effects[0]!=e{return Err("Live Volume effect and graph disagree".into());}}
 Ok(())
}
