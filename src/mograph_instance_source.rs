//! Normal-graph Instance is an editable reference to one native controller.
//! Geometry wiring creates the controller once; native modeling and renderer
//! remain the only geometry/placement evaluators. No scene-source clone.
use crate::{document::{Document,Time},mograph::{self,Source},modeling_nodes,workflows::{self as wf,Book,Node,Workflow}};
use std::collections::BTreeSet;
pub const FEATURE:&str="mograph-direct-instance.v1";
pub const TARGET_FEATURE:&str="mograph-direct-instance-target.v1";
pub const MODE:&str="nativeInstance";
pub fn is_node(n:&Node)->bool{n.kind=="object"&&n.mode==MODE}
type Result<T>=std::result::Result<T,String>;
fn input<'a>(w:&'a Workflow,n:&Node)->Result<Option<&'a Node>>{
    let Some(link)=n.inputs.first().and_then(Option::as_ref)else{return Ok(None)};
    if link.port!="Geometry"{return Err("Instance requires a Geometry output".into())}
    Ok(Some(w.nodes.iter().find(|v|v.id==link.node).ok_or("Missing Instance Geometry source")?))
}
fn source<'a>(doc:&'a Document,w:&Workflow,n:&Node)->Result<Option<(&'a str,&'a str)>>{
    let normalized=crate::geometry_material::instance_workflow(w,n)?;
    let w=&normalized;let n=w.nodes.iter().find(|v|v.id==n.id).ok_or("Missing native Instance")?;
    let from_collection=if n.inputs.first().and_then(Option::as_ref).is_none(){crate::mograph_collections::first_provider(w,n,true)?}else{None};
    let Some(mut v)=input(w,n)?.or(from_collection) else{return Ok(None)};
    if from_collection.is_some()&&n.object_layer.is_some(){
        let(comp,_,anchor)=actual_owner(doc,n)?;
        return Ok(Some((comp,anchor)))
    }
    let mut seen=BTreeSet::new();
    while modeling_nodes::live_cube_node(v){
        if !seen.insert(v.id.as_str())||seen.len()>16{return Err("Instance modeling chain contains a cycle or exceeds 16 steps".into())}
        v=input(w,v)?.ok_or("Connect a native Object Layer Geometry source before Instance")?;
    }
    // Only an actual authored timeline mesh. Graph-only assets have no
    // native source layer to carry material, transform and source animation.
    if !v.object_geometry||v.kind!="object"||v.muted{return Err("Instance needs Geometry from an existing native 3D Object Layer through a supported modeling chain".into())}
    let cid=v.item.as_deref().ok_or("Instance source composition missing")?;
    let lid=v.object_layer.as_deref().ok_or("Instance source layer missing")?;
    let c=doc.compositions.iter().find(|c|c.id==cid).ok_or("Instance source composition missing")?;
    let l=crate::mograph3d::mesh(doc,c,lid).ok_or("Instance requires an eligible rigid native mesh layer")?;
    Ok(Some((c.id.as_str(),l.id.as_str())))
}
fn actual_owner<'a>(doc:&'a Document,n:&Node)->Result<(&'a str,&'a str,&'a str)>{
    let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).ok_or("Instance controller composition missing")?;
    let l=c.layers.iter().find(|l|Some(&l.id)==n.object_layer.as_ref()).ok_or("Instance controller layer missing")?;
    let Some(Source::Mesh(id))=mograph::source(l)else{return Err("Instance requires the original native mesh controller".into())};
    if !crate::mograph_geometry::eligible(doc,&c.id,&l.id){return Err("Instance native controller is no longer eligible".into())}
    Ok((&c.id,&l.id,id))
}
/// Non-rendering target backing is graph-owned, but uses the same actual
/// native layer/asset as Surface sampling. Existing explicit attachments win.
pub const PRIMITIVE_TARGET_FEATURE:&str="mograph-primitive-surface-target.v1";
const HIDDEN_TARGETS:&str="org.aetherflow.mograph-primitive-surface-targets";
#[derive(Clone,Debug,serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct HiddenTarget{workflow:String,node:String,composition:String,asset:String,layer:String}
fn hidden_targets(doc:&Document)->Result<Vec<HiddenTarget>>{
    match doc.extensions.get(HIDDEN_TARGETS){Some(v)=>serde_json::from_value(v.clone()).map_err(|e|e.to_string()),None=>Ok(vec![])}
}
fn write_hidden(doc:&mut Document,rows:&[HiddenTarget])->Result<()>{
    if rows.is_empty(){doc.extensions.remove(HIDDEN_TARGETS);}
    else{crate::editor::feature(doc,PRIMITIVE_TARGET_FEATURE);doc.extensions.insert(HIDDEN_TARGETS.into(),serde_json::to_value(rows).map_err(|e|e.to_string())?);}
    Ok(())
}
fn hidden_layer<'a>(doc:&'a Document,row:&HiddenTarget)->Result<&'a crate::document::Layer>{
    let c=doc.compositions.iter().find(|c|c.id==row.composition).ok_or("Hidden Surface target composition missing")?;
    let l=crate::mograph3d::surface_target(doc,c,&row.layer).ok_or("Hidden Surface target backing is no longer eligible")?;
    if l.visible||l.source.as_deref()!=Some(row.asset.as_str()){return Err("Hidden Surface target ownership or visibility changed; explicitly attach before editing visibility".into());}
    Ok(l)
}
/// Atomically transfer an existing hidden target into the explicit native
/// Composition attachment transaction; the caller must install its bridge
/// ledger before reconciling workflow targets.
pub fn adopt_hidden_primitive_target(doc:&mut Document,workflow:&str,node:&str,composition:&str)->Result<Option<String>>{
    let mut rows=hidden_targets(doc)?;
    let Some(index)=rows.iter().position(|r|r.workflow==workflow&&r.node==node&&r.composition==composition)else{return Ok(None)};
    let row=rows.remove(index);hidden_layer(doc,&row)?;
    let c=doc.compositions.iter_mut().find(|c|c.id==composition).ok_or("Surface target parent missing")?;
    let l=c.layers.iter_mut().find(|l|l.id==row.layer).ok_or("Surface target backing missing")?;
    l.visible=true;
    write_hidden(doc,&rows)?;
    Ok(Some(row.layer))
}
/// The explicit Composition bridge may be removed while the native Surface
/// stage still refers to its layer. Transfer the existing native identity
/// back into hidden ownership; do not create a replacement or delete it.
pub fn demote_attached_primitive_target(doc:&mut Document,workflow:&str,node:&str,composition:&str,asset:&str,layer:&str)->Result<bool>{
    let c=doc.compositions.iter().find(|c|c.id==composition).ok_or("Surface target parent missing")?;
    if !c.layers.iter().any(|l|l.modifiers.iter().any(|m|matches!(&m.node,Some(mograph::Node::Surface{layer:id})if id==layer))){return Ok(false)}
    let l=crate::mograph3d::surface_target(doc,c,layer).ok_or("Surface target backing is no longer eligible")?;
    if l.source.as_deref()!=Some(asset){return Err("Surface target asset identity mismatch".into())}
    let mut rows=hidden_targets(doc)?;
    if rows.iter().any(|r|r.composition==composition&&r.layer==layer||r.workflow==workflow&&r.node==node&&r.composition==composition){return Err("Hidden target ownership already exists".into())}
    let c=doc.compositions.iter_mut().find(|c|c.id==composition).unwrap();c.layers.iter_mut().find(|l|l.id==layer).unwrap().visible=false;
    rows.push(HiddenTarget{workflow:workflow.into(),node:node.into(),composition:composition.into(),asset:asset.into(),layer:layer.into()});
    write_hidden(doc,&rows)?;Ok(true)
}
fn value_mentions(value:&serde_json::Value,id:&str)->bool{match value{
    serde_json::Value::String(v)=>v==id,
    serde_json::Value::Array(v)=>v.iter().any(|v|value_mentions(v,id)),
    serde_json::Value::Object(v)=>v.iter().any(|(k,v)|k==id||value_mentions(v,id)),
    _=>false,
}}
/// A disconnected target remains owned while the last native Surface
/// placement references it. Retire only unreferenced owned backing.
fn retire_unreferenced_hidden(doc:&mut Document,b:&Book)->Result<()>{
    let mut rows=hidden_targets(doc)?;
    if rows.is_empty(){return Ok(())}
    let book=serde_json::to_value(b).map_err(|e|e.to_string())?;
    let mut retire=Vec::new();
    for row in &rows{
        hidden_layer(doc,row)?;
        if value_mentions(&book,&row.layer){continue}
        let mut referenced=false;
        for c in &doc.compositions{for l in &c.layers{if c.id==row.composition&&l.id==row.layer{continue}
            let v=serde_json::to_value(l).map_err(|e|e.to_string())?;
            if value_mentions(&v,&row.layer){referenced=true;break}
        }}
        if referenced{continue}
        // The normal per-layer lighting record is pruned on deletion.
        // Other extension references are conservatively treated as owners.
        if doc.extensions.iter().any(|(k,v)|k!=HIDDEN_TARGETS&&k!="org.aetherflow.workflows"&&k!="org.aetherflow.surface-lighting"&&value_mentions(v,&row.layer)){continue}
        retire.push((row.composition.clone(),row.layer.clone()));
    }
    for (cid,lid) in retire{
        let c=doc.compositions.iter_mut().find(|c|c.id==cid).ok_or("Hidden target parent missing")?;
        c.layers.retain(|l|l.id!=lid);c.layer_order.retain(|id|id!=&lid);
        rows.retain(|r|r.composition!=cid||r.layer!=lid);
    }
    write_hidden(doc,&rows)?;
    crate::lighting::prune(doc);
    Ok(())
}
fn primitive_target<'a>(doc:&'a Document,w:&Workflow,n:&Node,v:&Node)->Result<(&'a str,&'a str)>{
    let (cid,_,_)=actual_owner(doc,n)?;
    let asset=v.item.as_deref().ok_or("Primitive target asset missing")?;
    let c=doc.compositions.iter().find(|c|c.id==cid).ok_or("Target composition missing")?;
    let id=if let Some(id)=wf::attached_primitive_layer(doc,&w.id,&v.id,cid)?{id}else{
        let rows=hidden_targets(doc)?;
        let row=rows.iter().find(|r|r.workflow==w.id&&r.node==v.id&&r.composition==cid&&r.asset==asset).ok_or("Primitive target backing has not been attached")?;
        hidden_layer(doc,row)?;row.layer.clone()
    };
    let l=crate::mograph3d::surface_target(doc,c,&id).ok_or("Primitive target needs a native eligible independent surface")?;
    if l.source.as_deref()!=Some(asset){return Err("Primitive target asset identity mismatch".into())}
    Ok((&c.id,&l.id))
}
fn ensure_primitive_targets(doc:&mut Document,b:&Book)->Result<()>{
    let mut rows=hidden_targets(doc)?;
    let mut wanted=Vec::new();
    for w in &b.workflows{for n in &w.nodes{
        if !is_node(n){continue}
        let Some(i)=wf::inputs(n).iter().position(|p|*p=="Target Geometry")else{continue};
        let Some(link)=n.inputs.get(i).and_then(Option::as_ref)else{continue};
        let Some(v)=w.nodes.iter().find(|v|v.id==link.node&&v.primitive_source.is_some()&&!v.muted)else{continue};
        if link.port!="Geometry"{return Err("Target Geometry requires native Geometry".into())}
        let (cid,_,original)=actual_owner(doc,n)?;let cid=cid.to_owned();
        let asset=v.item.clone().ok_or("Missing Primitive target asset")?;
        let c=doc.compositions.iter().find(|c|c.id==cid).unwrap();
        if c.layers.iter().find(|l|l.id==original).and_then(|l|l.source.as_ref())==Some(&asset){return Err("Instance source and Surface target must be independent".into())}
        if wf::attached_primitive_layer(doc,&w.id,&v.id,&cid)?.is_some(){continue;}
        if let Some(row)=rows.iter().find(|r|r.workflow==w.id&&r.node==v.id&&r.composition==cid){if row.asset!=asset{return Err("Primitive target asset identity changed".into())};hidden_layer(doc,row)?;continue}
        if wanted.iter().any(|r:&(String,String,String,String,crate::primitive_workflow::Spec)|r.0==w.id&&r.1==v.id&&r.2==cid){continue}
        if c.layers.iter().any(|l|l.source.as_deref()==Some(asset.as_str())){return Err("Primitive already has an independent layer; use that Object Layer or explicit Composition attachment".into())}
        wanted.push((w.id.clone(),v.id.clone(),cid,asset,v.primitive_source.clone().unwrap()));
    }}
    for (workflow,node,composition,asset,spec) in wanted{
        let active=doc.active_composition.clone();doc.active_composition=Some(composition.clone());
        let (id,crate::session::Command::ReplaceDocument{document})=crate::editor::instance(doc,&asset).map_err(|e|e.to_string())? else{return Err("Primitive target native instance creation failed".into())};
        *doc=document;
        crate::primitive_workflow::initialize_layer(doc,&id,&spec)?;
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.name=format!("Surface Target · {}",spec.kind.name());l.visible=false;
        if let Some(p)=&mut l.object_transform{p.rotation=[0.;3];}
        doc.active_composition=active;
        rows.push(HiddenTarget{workflow,node,composition,asset,layer:id});
        write_hidden(doc,&rows)?;
    }
    Ok(())
}
/// Target Geometry is a separate optional native surface layer, not another
/// source mesh clone. Only a real Object Layer's Geometry (including its live
/// attached modeled asset) is admitted; an unattached hypothetical branch is
/// not silently sampled as if it existed in the timeline.
fn target_layer<'a>(doc:&'a Document,w:&Workflow,n:&Node)->Result<Option<(&'a str,&'a str)>>{
    let Some(i)=wf::inputs(n).iter().position(|p|*p=="Target Geometry")else{return Ok(None)};
    let Some(link)=n.inputs.get(i).and_then(Option::as_ref)else{return Ok(None)};
    if link.port!="Geometry"{return Err("Target Geometry requires a native Geometry output".into())}
    let v=w.nodes.iter().find(|v|v.id==link.node).ok_or("Missing target Geometry source")?;
    if v.primitive_source.is_some()&&!v.muted{return primitive_target(doc,w,n,v).map(Some)}
    if v.kind!="object"||!v.object_geometry||v.muted{return Err("Connect the independent native target Object Layer Geometry; attach modeled target geometry to that layer first".into())}
    let cid=v.item.as_deref().ok_or("Target composition missing")?;
    let lid=v.object_layer.as_deref().ok_or("Target layer missing")?;
    let c=doc.compositions.iter().find(|c|c.id==cid).ok_or("Target composition missing")?;
    let l=crate::mograph3d::surface_target(doc,c,lid).ok_or("Target Geometry needs an eligible native primitive surface layer without displacement, parenting, effects or masks")?;
    Ok(Some((&c.id,&l.id)))
}
pub fn set_target_stage(doc:&Document,n:&mut Node,stage:Option<&str>)->Result<()>{
    if !is_node(n){return Err("Target Geometry belongs to a direct Instance node".into())}
    if n.target_geometry_stage.as_deref()==stage{return Ok(())}
    if let Some(id)=stage{
        let (_,owner,_)=actual_owner(doc,n)?;
        let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).unwrap();
        if !c.layers.iter().find(|l|l.id==owner).is_some_and(|l|l.modifiers.iter().any(|m|m.id==id&&matches!(m.kind.as_str(),"array"|"grid"|"surface"|"path"))){return Err("Choose a native Array, Matrix/Grid, Path or Surface placement stage".into())}
    }
    if n.target_geometry_stage.is_some(){
        if n.inputs.get(1).is_some_and(Option::is_some){return Err("Disconnect Target Geometry before changing its placement stage".into())}
        n.inputs.remove(1);
    }
    n.target_geometry_stage=stage.map(str::to_owned);
    if stage.is_some(){n.inputs.insert(1,None);}
    Ok(())
}
/// True only for a connected graph-owned placement stage. Timeline and graph
/// inspector both keep the target/placement mode authoritative at this wire.
pub fn target_wired(doc:&Document,composition:&str,owner:&str,stage:&str)->bool{
    wf::read_material_book(doc).is_ok_and(|b|b.workflows.iter().flat_map(|w|&w.nodes).any(|n|is_node(n)&&n.item.as_deref()==Some(composition)&&n.object_layer.as_deref()==Some(owner)&&n.target_geometry_stage.as_deref()==Some(stage)&&n.inputs.get(1).is_some_and(Option::is_some)))
}
fn desired_targets(doc:&Document,b:&Book)->Result<Vec<(String,String,String,String)>>{
    let mut desired=vec![];
    for w in &b.workflows{for n in &w.nodes{if !is_node(n){continue}
        let Some(stage)=n.target_geometry_stage.as_deref()else{continue};
        if stage.is_empty()||stage.len()>128{return Err("Invalid native Target Geometry stage identity".into())}
        let Some((cid,target))=target_layer(doc,w,n)?else{continue};
        if let Some((src_comp,src))=source(doc,w,n)?{if cid!=src_comp||target==src{return Err("Target Geometry must be a different native mesh in the same composition".into())}}
        if n.object_layer.is_none(){continue;}
        let (comp,owner,original)=actual_owner(doc,n)?;
        if cid!=comp||target==original||target==owner{return Err("Target Geometry must be a different native mesh in the same composition".into())}
        desired.push((comp.to_owned(),owner.to_owned(),stage.to_owned(),target.to_owned()));
    }}
    Ok(desired)
}
/// Called after native geometry materialization, before the new workflow and
/// its Density binding are committed. Wire and controller change together.
pub(crate) fn sync_targets(doc:&mut Document,b:&Book)->Result<()>{
    ensure_primitive_targets(doc,b)?;
    let desired=desired_targets(doc,b)?;
    if b.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.target_geometry_stage.is_some()){crate::editor::feature(doc,TARGET_FEATURE);}
    if !desired.is_empty(){crate::editor::feature(doc,mograph::UNIFIED_INSTANCE_FEATURE);}
    for (comp,owner,stage,target) in desired {
        let c=doc.compositions.iter_mut().find(|c|c.id==comp).ok_or("Target owner composition missing")?;
        let l=c.layers.iter_mut().find(|l|l.id==owner).ok_or("Target owner missing")?;
        let prior=l.modifiers.clone();let m=l.modifiers.iter_mut().find(|m|m.id==stage&&matches!(m.kind.as_str(),"array"|"grid"|"surface"|"path")).ok_or("Target Geometry needs its original placement stage; disconnect the wire before removing it")?;
        m.kind="surface".into();m.node=Some(mograph::Node::Surface{layer:target});m.grid_depth_layers=None;
        if m.tracks.iter().any(|t|!mograph::parameter(m,&t.property)){return Err("Target Geometry cannot replace incompatible animated placement parameters; existing keys are preserved".into())}
        mograph::reconcile_instance_stack(&prior,&mut l.modifiers).map_err(|e|e.to_string())?;
    }
    retire_unreferenced_hidden(doc,b)?;
    Ok(())
}
fn native_clock(doc:&Document,w:&mut Workflow,cid:&str)->Result<()>{
    let c=doc.compositions.iter().find(|c|c.id==cid).ok_or("Instance source composition missing")?;
    if c.fps.den!=1||!(1..=240).contains(&c.fps.num){return Err("Instance preview needs integer native frame rate".into())}
    let frames=(c.duration.seconds()*c.fps.seconds()).round()as u32;
    if frames==0||Time::new(frames as i64,c.fps.num).map_err(|e|e.to_string())?!=c.duration{return Err("Instance preview needs exact native frame duration".into())}
    w.width=c.width;w.height=c.height;w.fps=c.fps.num as u32;w.frames=frames;Ok(())
}
pub(crate) fn sync(doc:&mut Document,book:&mut Book)->Result<()>{
    let previous=wf::read(doc).ok();
    for w in &mut book.workflows{
        for i in 0..w.nodes.len(){
            if !is_node(&w.nodes[i]){continue}
            let src=source(doc,w,&w.nodes[i])?.map(|(c,l)|(c.to_owned(),l.to_owned()));
            if w.nodes[i].object_layer.is_some(){
                let (c,owner,base)=actual_owner(doc,&w.nodes[i])?;
                if src.as_ref().is_some_and(|(comp,source)|comp!=c||source!=base){return Err("Instance is bound to its original mesh. Create a new Instance for a different source".into())}
                // A copied or manually retargeted bound node is not allowed to
                // claim another controller. Normal node duplication can add a
                // clean unbound Instance, then connect it explicitly.
                if !previous.as_ref().is_some_and(|b|b.workflows.iter().any(|old|old.id==w.id&&old.nodes.iter().any(|n|is_node(n)&&n.id==w.nodes[i].id&&n.object_layer.as_deref()==Some(owner)))){
                    return Err("Copied or retargeted Instance controller; add a new unbound Instance and connect Geometry".into())
                }
                continue;
            }
            let Some((cid,source))=src else{continue};
            if doc.composition().id!=cid{return Err("Instance Geometry must come from a mesh in the current composition".into())}
            native_clock(doc,w,&cid)?;
            // The actual existing source is not modified. The new Timeline
            // controller is the same native layer used by all existing
            // distribution, fields, delay, density and rendering paths.
            let (next,owner)=crate::mograph3d::create(doc,&source).map_err(|e|e.to_string())?;
            *doc=next;
            let c=doc.composition();
            let n=&mut w.nodes[i];n.item=Some(c.id.clone());n.item_name=c.name.clone();n.item_kind="composition".into();n.object_layer=Some(owner);
            n.object_instances=true;n.object_mesh_instances=true;n.motion_target_3d=Some(true);n.object_geometry=false;
        }
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(is_node){crate::editor::feature(doc,FEATURE);}
    Ok(())
}
pub(crate) fn validate(doc:&Document,book:&Book)->Result<()>{
    let rows=hidden_targets(doc)?;
    if !rows.is_empty()&&!doc.required_features.iter().any(|f|f==PRIMITIVE_TARGET_FEATURE){return Err("Hidden Primitive Surface target requires feature marker".into())}
    let mut names=BTreeSet::new();let mut layers=BTreeSet::new();
    for row in &rows{hidden_layer(doc,row)?;if !names.insert((&row.workflow,&row.node,&row.composition))||!layers.insert((&row.composition,&row.layer)){return Err("Duplicate hidden Primitive Surface target ownership".into())}}

    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.target_geometry_stage.is_some())&&!doc.required_features.iter().any(|f|f==TARGET_FEATURE){return Err("Native Target Geometry requires its feature marker".into())}
    for (comp,owner,stage,target) in desired_targets(doc,book)?{
        let l=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==owner)).ok_or("Target controller missing")?;
        if !l.modifiers.iter().any(|m|m.id==stage&&m.kind=="surface"&&matches!(&m.node,Some(mograph::Node::Surface{layer})if layer==&target)){return Err("Target Geometry wire and native Surface placement disagree; disconnect the wire to change placement or target".into())}
    }
    let mut claimed=BTreeSet::new();
    for w in &book.workflows{for n in &w.nodes{
        if !is_node(n){continue}
        if !doc.required_features.iter().any(|f|f==FEATURE){return Err("Direct Instance requires its native feature marker".into())}
        if n.object_layer.is_some(){
            let (c,owner,base)=actual_owner(doc,n)?;
            if !n.object_instances||!n.object_mesh_instances||n.object_geometry||n.motion_target_3d!=Some(true)||n.item_kind!="composition"||!claimed.insert((c,owner)){
                return Err("Invalid or duplicate native Instance controller".into())
            }
            if source(doc,w,n)?.is_some_and(|(comp,source)|comp!=c||source!=base){return Err("Instance source does not match its native controller".into())}
        }else if n.item.is_some()||n.object_instances||n.object_mesh_instances||n.object_geometry||n.motion_target_3d.is_some()||n.density_target.is_some()||input(w,n)?.is_some(){
            return Err("Connected Instance must materialize its native controller".into())
        }
    }}
    Ok(())
}
