//! Native preview-only projection of one bound spatial Geometry/Instances
//! branch. The authored source composition and native controller are never
//! duplicated or changed. Evaluation uses a disposable document, preserving
//! actual camera, lights, timing and the exact same native scene renderer.
use crate::{document::{Document,Time},workflows::{self as wf,Workflow,Node,Link}};
use std::collections::BTreeSet;
type Result<T>=std::result::Result<T,String>;
pub const FEATURE:&str="workflow-render-3d-image.v1";
pub const KIND:&str="render_3d_image";
fn find<'a>(w:&'a Workflow,id:&str)->Result<&'a Node>{w.nodes.iter().find(|n|n.id==id).ok_or_else(||"Missing Render 3D workflow node".into())}
fn reachable(w:&Workflow,start:&str)->BTreeSet<String>{
 let mut seen=BTreeSet::new();let mut pending=vec![start.to_owned()];
 while let Some(id)=pending.pop(){if !seen.insert(id.clone()){continue}if let Ok(n)=find(w,&id){pending.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));pending.extend(n.timeline_inputs.iter().flatten().map(|l|l.node.clone()));}}
 seen
}
pub fn has_branch_public(w:&Workflow,start:&str)->bool{has_branch(w,start)}
pub(crate) fn has_branch(w:&Workflow,start:&str)->bool{w.nodes.iter().any(|n|n.kind==KIND)&&reachable(w,start).iter().any(|id|find(w,id).is_ok_and(|n|n.kind==KIND))}
pub(crate) fn check(w:&Workflow)->Result<()>{
 if !w.nodes.iter().any(|n|n.kind==KIND){return Ok(())}
 // Rendered 3D cannot feed a material used by any scene. No recursive
 // image sampling or unsupported timeline publication is accepted.
 for n in &w.nodes{
  if matches!(n.kind.as_str(),"material"|"mesh_material")&&has_branch(w,&n.id){return Err("Render 3D to Image is a post-render branch, not a Material source".into())}
  if n.timeline_inputs.iter().flatten().any(|l|has_branch(w,&l.node)){return Err("Render 3D to Image is preview-only; same-composition live Image publication requires a native scene pass".into())}
  if n.kind==KIND&&n.instance!=wf::Instance::default(){return Err("Render 3D uses the original spatial transforms; apply 2D effects after its Image output".into())}
 }
 Ok(())
}
pub(crate) fn check_edge(to:&Node,from:&Node,port:&str)->Result<()>{
 if to.kind==KIND&&!(port=="Geometry"||port=="Instances"&&(from.object_mesh_instances||crate::mograph_instance_source::is_node(from))){return Err("Render 3D requires native Geometry or 3D Instances".into())}
 Ok(())
}
fn one(n:&Node)->Result<Link>{let mut links=n.inputs.iter().flatten();let l=links.next().cloned().ok_or("Connect native Geometry or 3D Instances to Render 3D")?;if links.next().is_some(){return Err("Use one native Image branch at a time".into())}Ok(l)}
fn actual_owner(doc:&mut Document,w:&Workflow,source:&Link)->Result<(String,String)>{
 let n=find(w,&source.node)?;
 if source.port=="Instances"{
  if !n.object_mesh_instances{return Err("Choose a native 3D Instance/controller, not 2D placement".into())}
  let comp=n.item.clone().ok_or("Bind actual Instance composition")?;let owner=n.object_layer.clone().ok_or("Connect actual Instance source first")?;
  if !crate::mograph_geometry::eligible(doc,&comp,&owner){return Err("Native 3D Instance source is not admitted".into())}
  return Ok((comp,owner));
 }
 if source.port!="Geometry"{return Err("Expected native Geometry".into())}
 // Raw bound object uses its true native layer, but the raw graph socket
 // cannot be confused with a different live applied geometry owner.
 if n.object_geometry {
  let comp=n.item.clone().ok_or("Bind Object Layer composition")?;let owner=n.object_layer.clone().ok_or("Bind Object Layer Geometry")?;
  let layer=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==owner)).ok_or("Original native Object Layer missing")?;
  if layer.source.as_deref()!=Some(crate::modeling_nodes::object_geometry_source(doc,w,n)?.as_str()){return Err("This socket is the original pre-model Geometry; connect the actual applied modifier branch instead".into())}
  return Ok((comp,owner));
 }
 // Exact previously applied same-workflow native 3D Output may already
 // own this precise branch. Reuse its actual native Timeline identity.
 for out in w.nodes.iter().filter(|v|v.kind=="geometry_output"&&!v.muted&&v.inputs.first().and_then(Option::as_ref)==Some(source)){
  if let Some(owner)=crate::live_geometry_output::owner(doc,&w.id,&out.id){return Ok((owner.composition,owner.layer));}
  if let Some(owner)=crate::modeling_nodes::object_geometry_inspection_owner(doc,&w.id,&out.id).or_else(||crate::geometry_material::direct_inspection_owner(doc,&w.id,&out.id)){return Ok(owner)}
 }
 // Native Object Layer modeling and Set Material can be evaluated on the
 // original layer in a DISPOSABLE document through the exact same native
 // Apply code. No authored layer/source change and no new user comp.
 let mut book=wf::read(doc)?;
 let authored=book.workflows.iter_mut().find(|v|v.id==w.id).ok_or("Missing native workflow")?;
 if authored.nodes.len()>=crate::workflows::MAX_WORKFLOW_NODES{return Err("Render 3D preview exceeds native 128-node scratch limit".into())}
 let mut out=wf::new_node(authored,"geometry_output");out.inputs[0]=Some(source.clone());let id=out.id.clone();authored.nodes.push(out);
 let mut scratch=doc.clone();wf::store(&mut scratch,&book)?;
 let w=book.workflows.iter().find(|v|v.id==w.id).unwrap();
 let next=if crate::modeling_nodes::object_geometry_readiness(&scratch,w,&id).is_ok(){crate::modeling_nodes::apply_object_layer_geometry(&scratch,&w.id,&id)?}
  else if crate::geometry_material::direct_readiness(&scratch,w,&id).is_ok(){crate::geometry_material::apply_direct(&scratch,&w.id,&id)?}
  else{return Err("Render 3D needs native Object Layer Geometry, its supported model/material chain, an exact live 3D Output owner, or native 3D Instances; no arbitrary independent geometry scene".into())};
 let owner=crate::modeling_nodes::object_geometry_inspection_owner(&next,&w.id,&id).or_else(||crate::geometry_material::direct_inspection_owner(&next,&w.id,&id)).ok_or("Native scratch geometry owner missing")?;
 *doc=next;Ok(owner)
}
/// Lower only a selected native render pass followed by ordinary unary Image
/// effects to the existing compiled nested-composition Image graph. The
/// original native source graph stays in the disposable document so material
/// recipes, instance density, motion and fields resolve normally at each time.
/// Do not materialize an authored nested composition or route it back into
/// the source scene (which would create recursion).
pub(crate) fn prepare(doc:&mut Document,w:&Workflow,output:&str)->Result<Workflow>{
 let mut current=find(w,output)?;let mut seen=BTreeSet::new();
 loop{
  if !seen.insert(current.id.clone()){return Err("Recursive Render 3D branch".into())}
  if current.kind==KIND{break}
  if !matches!(current.kind.as_str(),"image_output"|"render_output"|"effect")||!current.timeline_inputs.is_empty(){return Err("Render 3D preview supports a single native scene pass followed by ordinary unary 2D effects and Viewer".into())}
  let link=one(current)?;if link.port!="Image"{return Err("Connect Render 3D Image through 2D effects".into())}
  current=find(w,&link.node)?;
 }
 let render=current.id.clone();let link=one(current)?;let (comp,owner)=actual_owner(doc,w,&link)?;
 if let Some(g)=crate::node_graph::get_for_composition(doc,&comp){if g.enabled{return Err("Render 3D isolated pass requires the original native scene, not an enabled composition-node override".into())}}
 if crate::project_color::active(doc){return Err("Native Render 3D Image currently requires default project working color".into())}
 let c=doc.compositions.iter_mut().find(|c|c.id==comp).ok_or("Native scene composition missing")?;
 let defaults=crate::editor::blank();if c.working_space!=defaults.composition().working_space||c.coverage!=defaults.composition().coverage{return Err("Native Render 3D Image requires default composition color/coverage".into())}
 if c.layers.iter().any(|l|!l.modifiers.is_empty()&&!crate::mograph3d::generator(l)){return Err("Native Render 3D Image does not yet support unrelated 2D modifier expansion in the source scene".into())}
 if c.motion_blur.enabled{return Err("Disable source composition Motion Blur for the native 3D Image pass; ordinary 2D Blur is supported".into())}
 if c.width!=w.width||c.height!=w.height||c.fps!=Time::new(w.fps as i64,1).map_err(|e|e.to_string())?||c.duration!=Time::new(w.frames as i64,w.fps as i64).map_err(|e|e.to_string())?{return Err("Render 3D preview must match the original composition dimensions, frame rate and duration".into())}
 if c.layers.iter().any(|l|l.solo){return Err("Clear Timeline Solo switches before an isolated Render 3D pass".into())}
 let layer=c.layers.iter().find(|l|l.id==owner).ok_or("Native scene layer missing")?;
 if !layer.scene_3d||layer.camera.is_some()||layer.light.is_some()||layer.matte.is_some(){return Err("Render 3D requires actual 3D mesh or controller without a separate Timeline matte".into())}
 // Keep the original scene's camera/lights, hidden native target/source
 // dependency records, exact transforms/keyframes and renderer settings.
 // Only the selected subject draws; unrelated occluders do not participate.
 for l in &mut c.layers{if l.camera.is_none()&&l.light.is_none(){l.visible=l.id==owner;}}
 doc.validate().map_err(|e|e.to_string())?;
 let mut lowered=w.clone();let id=current.id.clone();let mut replacement=wf::new_node(&lowered,"object");
 replacement.id=id.clone();replacement.name=current.name.clone();replacement.position=current.position;
 wf::bind(doc,&mut replacement,&comp)?;
 let dst=lowered.nodes.iter_mut().find(|n|n.id==id).unwrap();*dst=replacement;
 for n in &mut lowered.nodes{for l in n.inputs.iter_mut().flatten(){if l.node==render{l.port="Layer".into();}}}
 Ok(lowered)
}

pub const LIVE_EXT:&str="org.aetherflow.live-render-3d-image";
#[derive(Clone,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct LiveBinding{pub workflow:String,pub output:String,pub composition:String,pub layer:String,pub source:String,pub source_visible:bool}
fn bindings(doc:&Document)->Result<Vec<LiveBinding>>{doc.extensions.get(LIVE_EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or_else(||Ok(vec![]))}
fn write(doc:&mut Document,b:&[LiveBinding])->Result<()>{
 if b.is_empty(){doc.extensions.remove(LIVE_EXT);}else{doc.extensions.insert(LIVE_EXT.into(),serde_json::to_value(b).map_err(|e|e.to_string())?);}Ok(())
}
pub fn live_owner(doc:&Document,workflow:&str,output:&str)->Option<LiveBinding>{bindings(doc).ok()?.into_iter().find(|b|b.workflow==workflow&&b.output==output)}
pub(crate) fn for_layer(doc:&Document,comp:&str,layer:&str)->Option<LiveBinding>{
 if !doc.extensions.contains_key(LIVE_EXT){return None}bindings(doc).ok()?.into_iter().find(|b|b.composition==comp&&b.layer==layer)
}
pub(crate) fn active(doc:&Document)->bool{
 if !doc.extensions.contains_key(LIVE_EXT){return false}bindings(doc).is_ok_and(|b|b.iter().any(|b|b.composition==doc.composition().id&&doc.composition().layer_order.contains(&b.layer)&&doc.composition().layers.iter().any(|l|l.id==b.layer&&l.visible)))
}
pub(crate) fn has_binding(doc:&Document)->bool{doc.extensions.contains_key(LIVE_EXT)}
fn branch_link(w:&Workflow,output:&str)->Result<Link>{
 let mut current=find(w,output)?;let mut seen=BTreeSet::new();
 loop{
  if !seen.insert(current.id.clone()){return Err("Recursive Render 3D branch".into())}
  if current.kind==KIND{return one(current)}
  if !matches!(current.kind.as_str(),"image_output"|"render_output"|"effect"){return Err("Live Render 3D Image requires one native scene branch through unary 2D effects".into())}
  let l=one(current)?;if l.port!="Image"{return Err("Connect Render 3D Image to the 2D effect/Viewer".into())}current=find(w,&l.node)?;
 }
}
fn identity(doc:&Document,w:&Workflow,link:&Link)->Result<(String,String)>{
 let mut n=find(w,&link.node)?;
 if link.port=="Instances"&&n.object_mesh_instances{return Ok((n.item.clone().ok_or("Missing controller comp")?,n.object_layer.clone().ok_or("Missing controller")?))}
 if link.port!="Geometry"{return Err("Expected native Geometry or Instances".into())}
 for out in w.nodes.iter().filter(|v|v.kind=="geometry_output"&&!v.muted&&v.inputs.first().and_then(Option::as_ref)==Some(link)){
  if let Some(b)=crate::live_geometry_output::owner(doc,&w.id,&out.id){return Ok((b.composition,b.layer))}
  if let Some(x)=crate::modeling_nodes::object_geometry_inspection_owner(doc,&w.id,&out.id).or_else(||crate::geometry_material::direct_inspection_owner(doc,&w.id,&out.id)){return Ok(x)}
 }
 let mut seen=BTreeSet::new();
 loop{
  if !seen.insert(n.id.clone()){return Err("Recursive Geometry branch".into())}
  if n.object_geometry{return Ok((n.item.clone().ok_or("Missing Object composition")?,n.object_layer.clone().ok_or("Missing Object Layer")?))}
  if n.kind!="set_material"&&!crate::modeling_nodes::live_cube_node(n){return Err("Live Render 3D requires a stable original native Object Layer, Instance, or exact applied live 3D Output".into())}
  let l=n.inputs.first().and_then(Option::as_ref).filter(|l|l.port=="Geometry").ok_or("Connect native Geometry")?;n=find(w,&l.node)?;
 }
}
fn check_carrier(doc:&Document,b:&LiveBinding)->Result<()>{
 let c=doc.compositions.iter().find(|c|c.id==b.composition).ok_or("Live Render 3D composition is missing")?;
 if crate::project_color::active(doc)||c.motion_blur.enabled||crate::node_graph::get_for_composition(doc,&c.id).is_some_and(|g|g.enabled)||c.layers.iter().any(|l|l.solo||!l.modifiers.is_empty()&&!crate::mograph3d::generator(l)){return Err("Detach live Render 3D before changing scene color, Motion Blur, composition graph, Solo or unrelated 2D modifier expansion".into())}
 let l=c.layers.iter().find(|l|l.id==b.layer).ok_or("Detach live Render 3D layer in Viewer before deleting it")?;
 if l.scene_3d||l.kind!="solid"||l.source.is_some()||l.size!=[c.width as f64,c.height as f64]||l.position!=[0.,0.]||!l.transform.is_default()||l.opacity!=1.||l.color_linear!=[0.;4]||l.blend!="normal"||l.matte.is_some()||!l.masks.is_empty()||!l.effects.is_empty()||!l.modifiers.is_empty()||!l.tracks.is_empty()||!l.animation_nodes.is_empty()||!l.expressions.is_empty()||l.timing.is_some()||l.camera.is_some()||l.light.is_some()||l.motion_blur||l.solo||crate::parenting::link(doc,&l.id).is_some(){return Err("Live Render 3D Image layer is a full-frame native 2D pass; edit effects in its workflow and detach before transforming or adding separate Timeline effects".into())}
 if !c.layers.iter().any(|l|l.id==b.source&&l.scene_3d&&l.matte.is_none())||b.layer==b.source{return Err("Detach live Render 3D before removing its original subject or adding a separate Timeline matte".into())}
 Ok(())
}
pub(crate) fn validate(doc:&Document,book:&wf::Book)->Result<()>{
 let mut comps=BTreeSet::new();let mut ids=BTreeSet::new();
 for b in bindings(doc)?{
  if !doc.required_features.iter().any(|f|f==FEATURE)||!comps.insert(b.composition.clone())||!ids.insert((b.workflow.clone(),b.output.clone())){return Err("At most one native live Render 3D Image output per composition".into())}
  check_carrier(doc,&b)?;
  if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.item.as_deref()==Some(b.composition.as_str())&&n.object_layer.as_deref()==Some(b.layer.as_str())){return Err("Live Render 3D Image layer is an output only; do not bind it back as a workflow Object Layer. Edit its upstream Image graph instead".into())}
  let w=book.workflows.iter().find(|w|w.id==b.workflow).ok_or("Detach live Render 3D before deleting its workflow")?;
  let c=doc.compositions.iter().find(|c|c.id==b.composition).ok_or("Live Render 3D composition missing")?;
  if c.width!=w.width||c.height!=w.height||c.fps!=Time::new(w.fps as i64,1).map_err(|e|e.to_string())?||c.duration!=Time::new(w.frames as i64,w.fps as i64).map_err(|e|e.to_string())?{return Err("Detach live Render 3D before changing its matched composition output extent or clock".into())}
  let n=find(w,&b.output)?;if !matches!(n.kind.as_str(),"image_output"|"render_output"){return Err("Live Render 3D output needs its original Viewer".into())}
  if identity(doc,w,&branch_link(w,&b.output)?)? != (b.composition.clone(),b.source.clone()){return Err("Detach live Render 3D before retargeting its original native subject".into())}
 }
 Ok(())
}
pub fn create_live(doc:&Document,workflow:&str,output:&str)->Result<(Document,LiveBinding)>{
 if let Some(b)=live_owner(doc,workflow,output){return Ok((doc.clone(),b))}
 let book=wf::read(doc)?;let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing native workflow")?;
 let n=find(w,output)?;if !matches!(n.kind.as_str(),"image_output"|"render_output"){return Err("Select a Viewer connected to Render 3D Image and 2D effects".into())}
 let (composition,subject)=identity(doc,w,&branch_link(w,output)?)?;
 if doc.composition().id!=composition{return Err("Open the original native subject composition before publishing this live Image pass".into())}
 let mut v=bindings(doc)?;if v.iter().any(|b|b.composition==composition){return Err("Detach the existing live Render 3D Image first (one per composition)".into())}
 // Prove actual native scratch geometry/material and camera/extent eligibility
 // before authoring a carrier. The scratch source changes never persist.
 let mut scratch=doc.clone();let _=prepare(&mut scratch,w,output)?;
 let mut next=doc.clone();let mut l=crate::editor::blank().compositions.remove(0).layers.remove(0);
 let layer=crate::editor::unique_layer_id(&next);l.id=layer.clone();l.name="Live Render 3D Image".into();l.kind="solid".into();l.source=None;l.position=[0.,0.];l.size=[next.composition().width as f64,next.composition().height as f64];l.color_linear=[0.;4];l.transform=Default::default();l.opacity=1.;l.visible=true;
 let c=next.composition_mut();let subject_layer=c.layers.iter_mut().find(|l|l.id==subject).ok_or("Original native subject missing")?;let source_visible=subject_layer.visible;subject_layer.visible=false;
 let index=c.layer_order.iter().position(|id|id==&subject).ok_or("Original subject order missing")?;
 c.layer_order.insert(index+1,layer.clone());c.layers.push(l);
 let b=LiveBinding{workflow:workflow.into(),output:output.into(),composition,layer,source:subject,source_visible};v.push(b.clone());write(&mut next,&v)?;crate::editor::feature(&mut next,FEATURE);next.validate().map_err(|e|e.to_string())?;Ok((next,b))
}
pub fn detach_live(doc:&Document,workflow:&str,output:&str)->Result<Document>{
 let mut v=bindings(doc)?;let i=v.iter().position(|b|b.workflow==workflow&&b.output==output).ok_or("No live Render 3D Image output")?;let b=v.remove(i);check_carrier(doc,&b)?;
 let mut next=doc.clone();let c=next.compositions.iter_mut().find(|c|c.id==b.composition).unwrap();
 c.layers.retain(|l|l.id!=b.layer);c.layer_order.retain(|id|id!=&b.layer);
 let subject=c.layers.iter_mut().find(|l|l.id==b.source).unwrap();if !subject.visible{subject.visible=b.source_visible;}
 write(&mut next,&v)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
thread_local!{static RENDERING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
struct PassGuard;
impl Drop for PassGuard{fn drop(&mut self){RENDERING.with(|v|v.set(false));}}
fn enter()->crate::Result<PassGuard>{if RENDERING.with(|v|v.replace(true)){return Err(crate::error("RENDER_CYCLE",LIVE_EXT,"Recursive live Render 3D Image pass"))}Ok(PassGuard)}
fn selected_branch(doc:&Document,b:&LiveBinding)->Result<(Workflow,Link)>{
 let book=wf::read(doc)?;let w=book.workflows.into_iter().find(|w|w.id==b.workflow).ok_or("Missing native workflow")?;
 let n=find(&w,&b.output)?;let link=one(n)?;Ok((w,link))
}
pub(crate) fn live_gpu(doc:&Document,b:&LiveBinding,time:Time,extent:[u32;2],cancelled:&dyn Fn()->bool)->crate::Result<crate::gpu_frame::GpuFrame>{
 let _guard=enter()?;let (w,l)=selected_branch(doc,b).map_err(|e|crate::error("INVALID_WORKFLOW",LIVE_EXT,&e))?;
 let frame=wf::evaluate_image_branch_gpu_cancelable(doc,&w,&l.node,&l.port,time,cancelled).map_err(|e|crate::error("NATIVE_IMAGE_PASS",LIVE_EXT,&e))?;
 if [frame.width(),frame.height()]!=extent{crate::gpu_resample::resize_box(&frame,extent[0],extent[1],cancelled)}else{Ok(frame)}
}
pub(crate) fn live_cpu(doc:&Document,b:&LiveBinding,time:Time,cancelled:&dyn Fn()->bool)->crate::Result<crate::render::Image>{
 let _guard=enter()?;let (w,l)=selected_branch(doc,b).map_err(|e|crate::error("INVALID_WORKFLOW",LIVE_EXT,&e))?;
 wf::evaluate_image_branch_cancelable(doc,&w,&l.node,&l.port,time,cancelled).map_err(|e|crate::error("NATIVE_IMAGE_PASS",LIVE_EXT,&e))
}
