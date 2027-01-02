//! Bounded host-side live baseline and authored identity delta. No native
//! project bytes, media paths, or unauthorized resource identities leave the host.
use super::{Grant, PreparedInvocation};
use crate::{document::{Composition, Document, Layer}, error, session::Session, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,atomic::{AtomicBool,Ordering}}};

const MAX_PAGE:usize=32;
const MAX_REPLY:usize=64*1024;
fn default_limit()->usize{MAX_PAGE}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct Input{
    #[serde(default)] baseline_id:Option<String>,
    #[serde(default)] after_revision:Option<u64>,
    #[serde(default)] offset:usize,
    #[serde(default="default_limit")] limit:usize,
}
struct Scope{
    compositions:BTreeSet<String>,
    assets:BTreeSet<String>,
    workflows:BTreeMap<String,String>,
}
impl Scope{
    fn capture(doc:&Document,grant:&Grant,previous:Option<&PreparedInvocation>)->Self{
        let mut compositions=grant.compositions.clone();
        if let Some(p)=previous{compositions.extend(p.created_compositions());}
        compositions.retain(|id|doc.compositions.iter().any(|c|c.id==*id));
        let assets=grant.readable_assets(doc,&compositions).map(|a|a.id.clone()).collect();
        // Explicitly host-enrolled graph IDs only; API-owned graphs are
        // also resolved by the native readable-workflow predicate below.
        let mut workflows=BTreeMap::new();
        if let Some(rows)=doc.extensions.get(crate::workflows::EXT).and_then(|v|v.get("workflows")).and_then(Value::as_array){
            for w in rows{
                if let Some(id)=w.get("id").and_then(Value::as_str){
                    for comp in &compositions{
                        if grant.authoring.get(comp).is_some_and(|r|r.existing_workflow(comp,id)){
                            workflows.insert(id.to_owned(),comp.clone());break;
                        }
                    }
                }
            }
        }
        Self{compositions,assets,workflows}
    }
    fn readable(&self,id:&str)->bool{self.compositions.contains(id)||self.assets.contains(id)}
}
/// One retained immutable owner revision per grant, never one document clone
/// per operation. The live document's existing native size/validation cap
/// applies. Capturing a new baseline releases the old Arc. No history log,
/// automatic replay or cross-grant cache is maintained.
pub(super) struct Baseline{
    id:String,session:u64,revision:u64,document:Arc<Document>,scope:Scope,
}
fn reset(session:&Session,preview:Option<u64>)->Value{
    json!({"sessionId":session.session_id(),"revision":session.revision(),"view":if preview.is_some(){"scratch"}else{"live"},"previewId":preview,"status":"baselineRequired","changes":[],"totalChanges":0,"nextOffset":null,"guidance":"Baseline unavailable or replaced. Inspect current state and capture a new live baseline. No changes inferred."})
}
fn cancelled(cancel:&AtomicBool)->Result<()>{
    if cancel.load(Ordering::Acquire){Err(error("CANCELLED","revisionDelta","Native delta cancelled"))}else{Ok(())}
}
struct Page{offset:usize,limit:usize,total:usize,rows:Vec<Value>}
impl Page{
    fn push(&mut self,row:impl FnOnce()->Value){
        if self.total>=self.offset&&self.rows.len()<self.limit{self.rows.push(row());}
        self.total+=1;
    }
}
fn row<'a>(doc:&'a Document,ext:&str,container:Option<&str>,id:&str)->Option<&'a Value>{
    let v=doc.extensions.get(ext)?;
    if let Some(key)=container{v.get(key)?.get(id)}else{v.get(id)}
}
fn layer_metadata_changed(a:&Document,b:&Document,l:&Layer)->Vec<&'static str>{
    let mut fields=vec![];
    for (ext,container,label) in [
        (crate::lighting::EXT,Some("materials"),"localMaterial"),
        (crate::parenting::EXT,None,"parent2d"),
        (crate::parenting3d::EXT,None,"parent3d"),
        (crate::rigging::EXT,None,"rigging"),
        (crate::ik::EXT,None,"twoBoneIk"),
        (crate::uv_placement::EXT,None,"cubeUvPlacement"),
        (crate::material_instance_variation::EXT,None,"materialVariation"),
    ]{
        if row(a,ext,container,&l.id)!=row(b,ext,container,&l.id){fields.push(label);}
    }
    if l.material.as_ref().is_some_and(|id|row(a,crate::text3d::materials::EXT,Some("materials"),id)!=row(b,crate::text3d::materials::EXT,Some("materials"),id)){
        fields.push("sharedMaterial");
    }
    fields
}
fn fields(a:&Layer,b:&Layer)->Vec<&'static str>{
    let mut f=vec![];
    if a.name!=b.name{f.push("name");}
    if a.position!=b.position||a.transform!=b.transform||a.spatial_anchor!=b.spatial_anchor||a.spatial_coordinates!=b.spatial_coordinates{f.push("transform2d");}
    if a.object_transform!=b.object_transform{f.push("transform3d");}
    if a.size!=b.size{f.push("size");}
    if a.visible!=b.visible||a.solo!=b.solo||a.guide_layer!=b.guide_layer{f.push("visibility");}
    if a.opacity!=b.opacity||a.blend!=b.blend||a.matte!=b.matte{f.push("compositing");}
    if a.source!=b.source||a.kind!=b.kind{f.push("source");}
    if a.scene_3d!=b.scene_3d||a.camera!=b.camera||a.light!=b.light{f.push("scene3d");}
    if a.material!=b.material||a.color_linear!=b.color_linear||a.extrusion!=b.extrusion{f.push("material");}
    if a.tracks!=b.tracks||a.expressions!=b.expressions||a.animation_nodes!=b.animation_nodes||a.timing!=b.timing||a.motion_blur!=b.motion_blur{f.push("animation");}
    if a.effects!=b.effects||a.masks!=b.masks{f.push("effectsMasks");}
    if a.shape!=b.shape||a.path_style!=b.path_style||a.edge_feather!=b.edge_feather||a.modifiers!=b.modifiers{f.push("geometry");}
    // Never silently omit an authored row change that isn't in a named
    // category (including future native fields).
    if f.is_empty()&&a!=b{f.push("nativeLayer");}
    f
}
fn layer_summary(l:&Layer,index:Option<usize>,scope:&Scope)->Value{
    json!({"name":l.name,"type":l.kind,"sourceId":l.source.as_deref().filter(|s|scope.readable(s)),
        "position":l.position,"size":l.size,"visible":l.visible,"opacity":l.opacity,"objectTransform":l.object_transform,"orderIndex":index})
}
fn comp_fields(a:&Composition,b:&Composition)->Vec<&'static str>{
    let mut f=vec![];
    if a.name!=b.name{f.push("name");}
    if a.width!=b.width||a.height!=b.height||a.default_camera_reference!=b.default_camera_reference{f.push("canvas");}
    if a.fps!=b.fps||a.duration!=b.duration{f.push("clock");}
    if a.working_space!=b.working_space||a.coverage!=b.coverage{f.push("colorCoverage");}
    if a.scene_samples!=b.scene_samples||a.render_engine!=b.render_engine||a.motion_blur!=b.motion_blur{f.push("renderSettings");}
    if a.layer_order!=b.layer_order{f.push("layerOrder");}
    f
}
fn comp_summary(c:&Composition)->Value{json!({"name":c.name,"width":c.width,"height":c.height,"fps":c.fps,"duration":c.duration,"layerCount":c.layers.len()})}
fn workflow_rows(doc:&Document)->Option<&Vec<Value>>{doc.extensions.get(crate::workflows::EXT).and_then(|v|v.get("workflows")).and_then(Value::as_array)}
fn delta(a:&Document,sa:&Scope,b:&Document,sb:&Scope,page:&mut Page,cancel:&AtomicBool)->Result<()>{
    let before:BTreeMap<_,_>=a.compositions.iter().filter(|c|sa.compositions.contains(&c.id)).map(|c|(c.id.as_str(),c)).collect();
    let after:BTreeMap<_,_>=b.compositions.iter().filter(|c|sb.compositions.contains(&c.id)).map(|c|(c.id.as_str(),c)).collect();
    for (id,c) in &after{
        cancelled(cancel)?;
        let old=before.get(id).copied();
        let cf=old.map(|p|comp_fields(p,c)).unwrap_or_default();
        if old.is_none()||!cf.is_empty(){page.push(||json!({"kind":"composition","compositionId":id,"change":if old.is_some(){"changed"}else{"addedToView"},"fields":cf,"current":comp_summary(c)}));}
        let old_groups=if old.is_some(){crate::timeline_groups::groups(a,id)?}else{vec![]};
        let new_groups=crate::timeline_groups::groups(b,id)?;
        for group in &new_groups{
            let prior=old_groups.iter().find(|g|g.id==group.id);
            if prior!=Some(group){page.push(||json!({"kind":"timelineGroup","compositionId":id,"groupId":group.id,"change":if prior.is_some(){"changed"}else{"addedToView"},"current":{"name":group.name,"memberCount":group.members.len()},"organizationalOnly":true}));}
        }
        for group in old_groups.iter().filter(|g|!new_groups.iter().any(|n|n.id==g.id)){page.push(||json!({"kind":"timelineGroup","compositionId":id,"groupId":group.id,"change":"removedFromView"}));}
        let old_layers:BTreeMap<_,_>=old.into_iter().flat_map(|p|p.layers.iter()).map(|l|(l.id.as_str(),l)).collect();
        let new_layers:BTreeMap<_,_>=c.layers.iter().map(|l|(l.id.as_str(),l)).collect();
        let old_order:BTreeMap<_,_>=old.into_iter().flat_map(|p|p.layer_order.iter().enumerate()).map(|(i,id)|(id.as_str(),i)).collect();
        let new_order:BTreeMap<_,_>=c.layer_order.iter().enumerate().map(|(i,id)|(id.as_str(),i)).collect();
        for (lid,l) in &new_layers{
            cancelled(cancel)?;
            let prior=old_layers.get(lid).copied();
            let mut f=prior.map(|p|fields(p,l)).unwrap_or_default();
            if prior.is_some(){
                f.extend(layer_metadata_changed(a,b,l));
                if old_order.get(lid)!=new_order.get(lid){f.push("orderIndex");}
            }
            if prior.is_none()||!f.is_empty(){page.push(||json!({"kind":"layer","compositionId":id,"layerId":lid,"change":if prior.is_some(){"changed"}else{"addedToView"},"fields":f,"current":layer_summary(l,new_order.get(lid).copied(),sb)}));}
        }
        for lid in old_layers.keys().filter(|id|!new_layers.contains_key(*id)){page.push(||json!({"kind":"layer","compositionId":id,"layerId":lid,"change":"removedFromView"}));}
    }
    for id in before.keys().filter(|id|!after.contains_key(*id)){page.push(||json!({"kind":"composition","compositionId":id,"change":"removedFromView"}));}
    let before_assets:BTreeMap<_,_>=a.assets.iter().filter(|x|sa.assets.contains(&x.id)).map(|x|(x.id.as_str(),x)).collect();
    let after_assets:BTreeMap<_,_>=b.assets.iter().filter(|x|sb.assets.contains(&x.id)).map(|x|(x.id.as_str(),x)).collect();
    for (id,x) in &after_assets{
        cancelled(cancel)?;
        let old=before_assets.get(id);
        if old!=Some(x){page.push(||json!({"kind":"asset","assetId":id,"change":if old.is_some(){"changed"}else{"addedToView"},"current":{"name":x.name,"type":x.kind,"size":x.size}}));}
    }
    for id in before_assets.keys().filter(|id|!after_assets.contains_key(*id)){page.push(||json!({"kind":"asset","assetId":id,"change":"removedFromView"}));}
    if a.extensions.get(crate::workflows::EXT)!=b.extensions.get(crate::workflows::EXT)||sa.workflows!=sb.workflows||sa.compositions!=sb.compositions||sa.assets!=sb.assets{
        // Reuse the real graph admission predicate; never disclose opaque
        // unrelated graph identities or any node arguments/source paths.
        let visible=|doc:&Document,s:&Scope|crate::creative::workflow::revision_workflow_ids(doc,&s.compositions,&s.workflows,&|id|s.readable(id));
        let av=visible(a,sa)?;let bv=visible(b,sb)?;
        // Build both indexes without cloning workflow JSON.
        let am:BTreeMap<_,_>=workflow_rows(a).into_iter().flatten().filter_map(|w|Some((w.get("id")?.as_str()?,w))).collect();
        let bm:BTreeMap<_,_>=workflow_rows(b).into_iter().flatten().filter_map(|w|Some((w.get("id")?.as_str()?,w))).collect();
        for(wid,comp)in &bv{
            cancelled(cancel)?;
            if !av.contains_key(wid)||am.get(wid.as_str())!=bm.get(wid.as_str()){page.push(||json!({"kind":"workflow","compositionId":comp,"workflowId":wid,"change":if av.contains_key(wid){"changed"}else{"addedToView"}}));}
        }
        for(wid,comp)in av.iter().filter(|(id,_)|!bv.contains_key(*id)){page.push(||json!({"kind":"workflow","compositionId":comp,"workflowId":wid,"change":"removedFromView"}));}
    }
    Ok(())
}
pub(super) fn inspect(session:&Session,grant:&Grant,doc:&Document,previous:Option<&PreparedInvocation>,input:Input,cancel:&AtomicBool)->Result<Value>{
    cancelled(cancel)?;
    if input.limit==0||input.limit>MAX_PAGE||input.baseline_id.as_ref().is_some_and(|s|s.len()>64)||input.baseline_id.is_some()!=input.after_revision.is_some(){
        return Err(error("INVALID_ARGUMENTS","revisionDelta","Use limit 1..32, baselineId and afterRevision together, or omit both"));
    }
    let preview=previous.map(PreparedInvocation::id);
    let mut slot=grant.revision_baseline.lock().map_err(|_|error("SNAPSHOT_CONFLICT","revisionDelta","Baseline storage unavailable"))?;
    // Live capture is explicit. Scratch without a token always compares
    // against its exact live owner revision and never changes live baseline.
    if preview.is_none()&&input.baseline_id.is_none(){
        if input.offset!=0{return Err(error("INVALID_ARGUMENTS","offset","Baseline capture starts at zero"));}
        let id=uuid::Uuid::new_v4().to_string();
        let scope=Scope::capture(doc,grant,None);
        cancelled(cancel)?;
        *slot=Some(Baseline{id:id.clone(),session:session.session_id(),revision:session.revision(),document:session.shared_document(),scope});
        return Ok(json!({"sessionId":session.session_id(),"revision":session.revision(),"view":"live","previewId":null,"status":"baselineCaptured","baselineId":id,"afterRevision":session.revision(),"changes":[],"totalChanges":0,"nextOffset":null,"guidance":"Record afterRevision and baselineId after inspecting current scene; query subsequent changes with exact current expectedRevision. Capture a new baseline after consuming all pages."}));
    }
    let owner_scope;
    let (before,scope,bid,rev)=if let Some(id)=input.baseline_id.as_deref(){
        let Some(s)=slot.as_ref().filter(|s|s.id==id&&s.session==session.session_id()&&Some(s.revision)==input.after_revision)else{return Ok(reset(session,preview));};
        (s.document.as_ref(),&s.scope,Some(s.id.as_str()),s.revision)
    }else{
        owner_scope=Scope::capture(session.document(),grant,None);
        (session.document(),&owner_scope,None,session.revision())
    };
    let current=Scope::capture(doc,grant,previous);
    let mut page=Page{offset:input.offset,limit:input.limit,total:0,rows:vec![]};
    if !(std::ptr::eq(before,doc)&&scope.compositions==current.compositions&&scope.assets==current.assets&&scope.workflows==current.workflows){
        delta(before,scope,doc,&current,&mut page,cancel)?;
    }
    cancelled(cancel)?;
    if input.offset>page.total{return Err(error("INVALID_ARGUMENTS","offset","Offset exceeds bounded changed identity count"));}
    let next=input.offset+page.rows.len();
    let value=json!({"sessionId":session.session_id(),"revision":session.revision(),"view":if preview.is_some(){"scratch"}else{"live"},"previewId":preview,"status":"delta","baselineId":bid,"afterRevision":rev,"offset":input.offset,"totalChanges":page.total,"nextOffset":(next<page.total).then_some(next),"changes":page.rows,
        "coverage":"Authored scoped composition/layer/order/asset, timeline group and readable workflow identities; known per-layer native material, parent, rig and UV rows. Not an evaluated visual/resource-file or all-extension diff; inspect changed dependencies and render when needed. Added/removedFromView include scope changes, not proof of creation/deletion. No edit or commit authorization."});
    if serde_json::to_vec(&value).map_or(usize::MAX,|v|v.len())>MAX_REPLY{return Err(error("LIMIT_EXCEEDED","revisionDelta","Request a smaller page"));}
    Ok(value)
}
pub(super) fn entry()->Value{
    json!({"id":"project.revisionDelta","version":1,"description":"Read only compact scoped authored identity changes after an explicit live baseline. Capture with empty arguments; after multiple edits/Undo call with its baselineId and afterRevision plus current expectedRevision. Page with nextOffset at the same expectedRevision; capture a new live baseline only after consuming pages. An exact scratch request without a token compares scratch to current live owner without advancing baseline. No image/render or permission change.",
      "parameters":{"type":"object","additionalProperties":false,"properties":{"baselineId":{"type":"string","minLength":1,"maxLength":64},"afterRevision":{"type":"integer","minimum":0},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":32}},"required":[]},
      "result":{"type":"object","description":"Baseline status/token or paged changed identity summaries and explicit coverage; no full document/media path, no automatic replay."},"permissions":["scoped-project-read"],"preconditions":["Exact current session and revision","Host-granted native read scope","Exact active scratch preview if supplied"],"sideEffects":[],"undo":"none","units":"Opaque stable IDs, zero-based offsets/order indices","limits":{"replyBytes":65536,"rowsPerPage":32,"liveBaselinesPerGrant":1},"errors":["PERMISSION_DENIED","REVISION_CONFLICT","SESSION_CONFLICT","INVALID_ARGUMENTS","LIMIT_EXCEEDED","CANCELLED"]})
}
