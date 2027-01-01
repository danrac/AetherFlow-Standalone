//! Unavailable saved effect packages remain authored. Only an explicitly
//! degraded editor preview evaluates an immutable copy with those effects off.
//! No replacement plugin, execution, or persistent grant is introduced.
use crate::{document::{Document,Effect},plugin_api};
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct MissingEffect {pub package:String,pub location:String,pub name:String,pub reason:&'static str,pub generator:bool}
fn namespaced(id:&str)->bool{
 id.len()<=128 && id.split('.').count()>=3 && id.split('.').all(|p|!p.is_empty()&&p.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'))
}
fn opaque_id(id:&str)->bool{
 namespaced(id)&&!crate::effects::CATALOG.iter().any(|c|c.0==id)&&plugin_api::bundled_manifest(id).is_none()
 &&plugin_api::external_effect_manifest(id).is_none()&&plugin_api::shipped_external_effect_manifest(id).is_none()
}
/// Preserve a missing external SDK numeric effect without inventing a schema.
/// Unknown numeric keys are never evaluated while absent. Rich host-specific
/// particle/bake dependencies are deliberately not admitted by this fallback.
pub(crate) fn opaque_saved_effect(e:&Effect)->bool{
 fn key(k:&str)->bool{!k.is_empty()&&k.len()<=128&&k.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'|b'.'))}
 opaque_id(&e.kind)&&e.amount.is_finite()&&e.params.len()<=256&&e.params.iter().all(|(k,v)|key(k)&&v.is_finite())
 &&e.animation.len()<=64&&e.animation.iter().all(|(name,t)|key(name)&&key(&t.property)
 &&!t.keys.is_empty()&&t.keys.len()<=256&&["linear","smooth","hold","weighted"].contains(&t.interpolation.as_str())
 &&t.keys.windows(2).all(|w|w[0].time.compare(w[1].time).is_lt())
 &&t.keys.iter().all(|k|k.time.validated().is_ok()&&k.time.seconds().abs()<=86400.
 &&k.value.as_f64().is_some_and(f64::is_finite)&&k.tangents.is_none_or(|t|t.spatial.is_none()&&t.incoming_mode!=Some(crate::document::TemporalMode::Hold)&&t.incoming.iter().chain(&t.outgoing).all(|v|v.is_finite()&&(0.0..=1.).contains(v)))))
 &&e.expressions.len()<=64&&e.expressions.iter().all(|(k,v)|key(k)&&crate::expressions::validate_parameter_expression(v).is_ok())
 &&e.simulation_bake.is_none()&&e.sprite_source.is_none()&&e.emitter_source.is_none()&&e.curve_emitter.is_none()
 &&e.particle_appearance.is_none()&&e.particle_over_life.is_none()&&e.rain_inputs.is_empty()
}
fn package(e:&Effect)->Option<(&str,&'static str)>{
 if !e.enabled{return None}
 // A legacy alias may still have a real host-native route when its
 // optional replacement is unavailable. Do not infer a missing dependency
 // merely from its alias. The actual GPU implementation explicitly classifies
 // shipped GPU aliases as mandatory (no fallback to CPU rendering).
 let replacement=plugin_api::external_replacement_for_legacy_effect(&e.kind);
 if replacement.is_some()&&!crate::gpu_effects::is_gpu_effect(&e.kind)
     && !plugin_api::external_replacement_is_enabled_for_legacy_effect(&e.kind){return None;}
 let id=replacement.unwrap_or(&e.kind);
 if plugin_api::external_effect_is_enabled(id)&&plugin_api::external_effect_implementation_is_gpu(id)==Some(true){return None;}
 if let Some((plugin,enabled))=plugin_api::external_effect_plugin(id){
  if !enabled{return Some((id,"disabled or unverified"))}
  if matches!(plugin.manifest.implementation.kind.as_str(),"worker.stdio.v1"|"worker.stdio.persistent.v1"){
   return Some((id,"no native image implementation"));
  }
 }else if plugin_api::shipped_external_effect_manifest(id).is_some()||plugin_api::shipped_gpu_effect_manifest(id).is_some()||opaque_id(id){
  return Some((id,"not installed"));
 }
 None
}
fn entry(e:&Effect,location:String,generator:bool)->Option<MissingEffect>{
 let (id,reason)=package(e)?;
 let package=id.to_owned();
 let name=plugin_api::external_effect_manifest(id).or_else(||plugin_api::shipped_external_effect_manifest(id).cloned()).map(|m|m.name).unwrap_or_else(||package.clone());
 Some(MissingEffect{package,location,name,reason,generator})
}
pub fn report(doc:&Document)->Vec<MissingEffect>{
 let mut out=vec![];
 for c in &doc.compositions{for l in &c.layers{for e in &l.effects{
  if package(e).is_some(){out.extend(entry(e,format!("{} / {}",c.name,l.name),false));}
 }}}
 for c in &doc.compositions{if let Some(graph)=crate::node_graph::get_for_composition(doc,&c.id){
  for n in &graph.nodes{if let Some(e)=&n.effect{if package(e).is_some(){
   out.extend(entry(e,format!("{} / graph node {}",c.name,n.id),n.source.is_none()));
  }}}
 }}
 if let Ok(book)=crate::workflows::read(doc){for w in &book.workflows{for n in &w.nodes{if !n.muted{if let Some(e)=&n.effect{if package(e).is_some(){
  out.extend(entry(e,format!("{} / {}",w.name,n.name),n.inputs.first().is_none_or(Option::is_none)));
 }}}}}}
 out
}
thread_local!{static UI_REPORT:std::cell::RefCell<Option<(u64,u64,u64,Vec<MissingEffect>)>>=const{std::cell::RefCell::new(None)};}
/// Studio UI cache: never rescan the full graph on each egui frame.
pub fn cached_report(doc:&Document,session:u64,revision:u64)->Vec<MissingEffect>{
 let Some(generation)=plugin_api::external_effect_generation()else{return report(doc)};
 UI_REPORT.with(|slot|{
  if let Some((s,r,g,items))=slot.borrow().as_ref(){if (*s,*r,*g)==(session,revision,generation){return items.clone()}}
  let items=report(doc);*slot.borrow_mut()=Some((session,revision,generation,items.clone()));items
 })
}
/// Return only a temporary effective snapshot; the caller retains the original.
/// A source-free stock generator follows the existing disabled-effect carrier
/// (black opaque pattern base), not a guessed material/normal replacement.
pub fn effective_preview(doc:&Document)->(Option<Document>,Vec<MissingEffect>){
 let report=report(doc);if report.is_empty(){return(None,report)}
 let mut next=doc.clone();
 for c in &mut next.compositions{for l in &mut c.layers{for e in &mut l.effects{
  if package(e).is_some(){e.enabled=false;}
 }}}
 let comps=next.compositions.iter().map(|c|c.id.clone()).collect::<Vec<_>>();
 for id in comps{if let Some(mut graph)=crate::node_graph::get_for_composition(&next,&id){
  let mut changed=false;for n in &mut graph.nodes{if let Some(e)=n.effect.as_mut(){if package(e).is_some(){e.enabled=false;changed=true;}}}
  if changed{crate::node_graph::store_for_composition(&mut next,&id,&graph);}
 }}
 if let Ok(mut book)=crate::workflows::read(&next){
  let mut changed=false;
  for w in &mut book.workflows{for n in &mut w.nodes{if !n.muted{if let Some(e)=n.effect.as_mut(){if package(e).is_some(){e.enabled=false;changed=true;}}}}}
  if changed{if let Ok(value)=serde_json::to_value(book){next.extensions.insert(crate::workflows::EXT.into(),value);}}
 }
 (Some(next),report)
}
pub fn summary(items:&[MissingEffect])->String{
 let mut lines=vec![format!("{} unavailable effect occurrence(s) · Preview only, settings preserved",items.len())];
 for item in items.iter().take(48){
  lines.push(format!("{} — {} ({}){}",item.name,item.location,item.reason,if item.generator{"; generator uses its disabled base"}else{"; bypassed"}));
 }
 if items.len()>48{lines.push(format!("… {} more occurrences",items.len()-48));}
 lines.push("Restore/enable the verified package in Plugin Manager and restart, or disable the effect explicitly before final rendering.".into());
 lines.join("\n")
}
pub fn require_available(doc:&Document)->crate::Result<()>{
 let items=report(doc);
 if items.is_empty(){Ok(())}else{Err(crate::error("MISSING_EFFECT_PACKAGES","project",&summary(&items)))}
}
