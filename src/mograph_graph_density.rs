//! Strict first native Workflow Image -> existing Surface distribution density.
//! The wire is authoritative; the native modifier stores only its scoped link.
//! Evaluation only in the resident scene preflight, never document validation or UI.
use crate::{document::{Document,Time},workflows::{self as wf,Book,Node,Workflow},editor,error,Result};
use std::{collections::BTreeMap,sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="mograph-workflow-density.v1";
type WResult<T>=std::result::Result<T,String>;
fn fail(id:&str,msg:&str)->crate::Error{error("INVALID_GRAPH_DENSITY",id,msg)}
pub fn stage_eligible(m:&crate::modifiers::Modifier)->bool{
    m.kind=="surface"&&matches!(m.node,Some(crate::mograph::Node::Surface{..}))&&m.surface_density_map.is_none()
      &&!m.surface_placement.as_ref().is_some_and(|s|s.mode==crate::mograph::SurfaceMode::Vertices)
}
pub fn source_eligible(n:&Node)->bool{
    n.kind=="effect"&&!n.muted&&n.item.is_none()&&n.object_layer.is_none()&&n.inputs.iter().all(Option::is_none)
      &&n.timeline_inputs.is_empty()&&n.instance==wf::Instance::default()&&n.material.is_none()&&n.modeling.is_none()&&n.generation.is_none()&&n.agent.is_none()&&n.motion.is_none()&&n.motion_target_3d.is_none()&&n.primitive_source.is_none()&&n.light_link.is_none()&&n.maps.is_none()&&n.caption_style.is_none()&&n.caption_key.is_empty()&&n.segments.is_empty()&&n.sequencer_slots.is_empty()&&!n.object_instances&&!n.object_geometry&&!n.object_mesh_instances
      &&n.effect.as_ref().is_some_and(|e|e.enabled&&matches!(e.kind.as_str(),"voronoi"|"turbulence_noise"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise")
      &&e.animation.is_empty()&&e.expressions.is_empty()&&e.simulation_bake.is_none()&&e.sprite_source.is_none()&&e.emitter_source.is_none()&&e.curve_emitter.is_none()&&e.particle_appearance.is_none()&&e.particle_over_life.is_none()&&e.rain_inputs.is_empty())
}
pub fn set_target(doc:&Document,n:&mut Node,stage:Option<&str>)->WResult<()>{
    if !n.object_mesh_instances{return Err("Density input needs a native 3D MoGraph Object Layer".into())}
    if let Some(s)=stage{
        let l=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).and_then(|c|c.layers.iter().find(|l|Some(&l.id)==n.object_layer.as_ref())).ok_or("Native controller missing")?;
        if !l.modifiers.iter().any(|m|m.id==s&&stage_eligible(m)){return Err("Select a native Area or Face Centers Surface with no PNG map".into())}
    }
    if n.density_target.as_deref()==stage{return Ok(())}
    if n.density_target.is_some(){
        let i=wf::inputs(n).iter().position(|p|*p=="Density").ok_or("Missing Density socket")?;
        if n.inputs.get(i).is_some_and(Option::is_some){return Err("Disconnect Density wire before changing its Surface target".into())}
        n.inputs.remove(i);
    }
    n.density_target=stage.map(str::to_owned);
    if stage.is_some(){let i=wf::inputs(n).iter().position(|p|*p=="Density").ok_or("Missing Density socket")?;n.inputs.insert(i,None);}
    Ok(())
}
type Key=(String,String,String);
fn desired(doc:&Document,b:&Book)->WResult<BTreeMap<Key,String>>{
    let mut out=BTreeMap::new();
    for w in &b.workflows {for n in &w.nodes{
        let Some(stage)=&n.density_target else{continue};
        if !n.object_mesh_instances{return Err("Density target is not a native 3D MoGraph controller".into())}
        let comp=n.item.as_ref().ok_or("Density composition missing")?;
        let owner=n.object_layer.as_ref().ok_or("Density controller missing")?;
        let l=doc.compositions.iter().find(|c|c.id==*comp).and_then(|c|c.layers.iter().find(|l|l.id==*owner)).ok_or("Density controller missing")?;
        let m=l.modifiers.iter().find(|m|m.id==*stage&&stage_eligible(m)).ok_or("Density Surface target no longer supports unambiguous Image UV")?;
        let _=m;
        let index=wf::inputs(n).iter().position(|p|*p=="Density").ok_or("Density socket missing")?;
        if let Some(link)=n.inputs.get(index).and_then(Option::as_ref){
            let source=w.nodes.iter().find(|s|s.id==link.node&&source_eligible(s)).ok_or("Connect an enabled source-free stock Voronoi or Turbulence Noise Image")?;
            if link.port!="Image"||w.width==0||w.height==0||u64::from(w.width)*u64::from(w.height)>2_073_600{return Err("Density graph requires Image output and at most Full HD dimensions".into())}
            if crate::project_color::active(doc){return Err("Live graph Density currently requires legacy scene-linear project working space".into())}
            if !n.muted&&out.insert((comp.clone(),owner.clone(),stage.clone()),wf::image_reference(&w.id,&source.id,"Image")).is_some(){return Err("Multiple workflows drive the same Surface Density stage".into())}
        }
    }}
    Ok(out)
}
pub(crate) fn sync(doc:&mut Document,b:&Book)->WResult<()>{
    let mut desired=desired(doc,b)?;
    if b.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.density_target.is_some()){editor::feature(doc,FEATURE);}
    for c in &mut doc.compositions {for l in &mut c.layers {for m in &mut l.modifiers{
        m.surface_density_workflow=desired.remove(&(c.id.clone(),l.id.clone(),m.id.clone()));
    }}}
    Ok(())
}
pub(crate) fn validate(doc:&Document,b:&Book)->WResult<()>{
    let mut d=desired(doc,b)?;
    if b.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.density_target.is_some())&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing native graph Density feature".into())}
    for c in &doc.compositions{for l in &c.layers{for m in &l.modifiers{
        if m.surface_density_workflow!=d.remove(&(c.id.clone(),l.id.clone(),m.id.clone())){return Err("Native Density wire and materialized Surface stage disagree".into())}
    }}}
    Ok(())
}
thread_local!{static RENDER:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(crate) fn render_scope<T>(enabled:bool,f:impl FnOnce()->T)->T{
    struct Restore(bool);impl Drop for Restore{fn drop(&mut self){RENDER.with(|c|c.set(self.0));}}
    let _r=Restore(RENDER.with(|c|c.replace(enabled)));f()
}
pub(crate) fn image(doc:&Document,reference:&str,time:Time)->Result<Arc<crate::render::Image>>{
    let b=wf::read(doc).map_err(|e|fail(reference,&e))?;
    let(w,n,port)=wf::resolve_image_reference(&b,reference).map_err(|e|fail(reference,&e))?;
    if port!="Image"||!source_eligible(n)||u64::from(w.width)*u64::from(w.height)>2_073_600||crate::project_color::active(doc){return Err(fail(reference,"Unsupported live Density Image branch."))}
    if time.num<0||time.den<=0||i128::from(time.num)*i128::from(w.fps)>=i128::from(time.den)*i128::from(w.frames){return Err(fail(reference,"Density source time is outside its workflow."))}
    let id=n.effect.as_ref().unwrap().kind.as_str();
    let package=crate::plugin_api::external_replacement_for_legacy_effect(id).unwrap_or(id);
    let (plugin,true)=crate::plugin_api::external_effect_plugin(package).ok_or_else(||fail(reference,"Stock Density effect is not enabled."))? else{return Err(fail(reference,"Stock Density effect is not enabled."))};
    let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).map_err(|e|fail(reference,&e.to_string()))?;
    if !crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader){return Err(fail(reference,"Only exact shipped stock Density shaders are supported."))}
    let registry=crate::plugin_api::external_effect_generation().ok_or_else(||fail(reference,"Effect registry unavailable."))?;
    let mut node=n.clone();node.position=[0.;2];
    let key=crate::particle_bake::sha256(&serde_json::to_vec(&(doc.document_id.as_str(),&w.id,w.width,w.height,w.fps,w.frames,&node,time,crate::precision::depth(doc),crate::precision::explicit(doc),registry,crate::particle_bake::sha256(shader.as_bytes()))).map_err(|e|fail(reference,&e.to_string()))?);
    type Cache=Mutex<Vec<([u8;32],Arc<crate::render::Image>)>>;
    static CACHE:OnceLock<Cache>=OnceLock::new();
    let cache=CACHE.get_or_init(Default::default);
    if let Some(image)=cache.lock().unwrap().iter().find(|(k,_)|*k==key).map(|(_,v)|v.clone()){return Ok(image)}
    if !RENDER.with(|c|c.get()){return Err(fail(reference,"Live Density waits for the native scene render; no GPU work is launched by the Inspector."))}
    // Exactly the authored single stock source node at original graph dimensions
    // and project precision, in a disposable compiler view, with no host
    // composition or native instance dependency. Never recurse into the scene.
    let mut detached=editor::blank();
    if crate::precision::explicit(doc){crate::precision::set(&mut detached,crate::precision::depth(doc))?;}
    let mut branch:Workflow=w.clone();branch.nodes=vec![node];
    let frame=wf::evaluate_image_branch_gpu_cancelable(&detached,&branch,&n.id,&port,time,&||false).map_err(|e|fail(reference,&e))?;
    let image=Arc::new(frame.readback_image()?);
    if crate::plugin_api::external_effect_generation()!=Some(registry)||image.width!=w.width||image.height!=w.height||!image.role.is_color()
      ||image.pixels.iter().any(|p|!p[0].is_finite()||p[3]!=1.){return Err(fail(reference,"Density source changed or was not an opaque numeric Image."))}
    let mut c=cache.lock().unwrap();let bytes=image.pixels.len()*16;
    if bytes<=64*1024*1024{while c.len()>=4||c.iter().map(|(_,i)|i.pixels.len()*16).sum::<usize>()+bytes>64*1024*1024{c.remove(0);}c.push((key,image.clone()));}
    Ok(image)
}
