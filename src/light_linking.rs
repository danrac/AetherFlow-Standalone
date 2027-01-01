//! Composition-local receiver linking. The graph provider is the sole
//! authored source; no changes to caster geometry or shared material assets.
use crate::{document::{Document,Layer},error,Result,workflows as wf};
use serde::{Serialize,Deserialize};
use std::collections::{BTreeMap,BTreeSet};
pub const FEATURE:&str="light-linking.v1";
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{
    pub composition:Option<String>,
    pub lights:Vec<String>,
    pub receivers:Vec<String>,
}
pub fn eligible(doc:&Document,l:&Layer)->bool{
    l.scene_3d&&l.light.is_none()&&l.camera.is_none()&&
    (crate::mograph3d::generator(l)||l.extrusion.is_some()||
     crate::camera_solve::is_shadow_catcher(doc,&l.id)||
     l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&matches!(a.kind.as_str(),"mesh"|"solid"|"image")))||
     (l.kind=="solid"&&l.shape.is_none()))
}
fn fail(msg:&str)->crate::Error{error("INVALID_LIGHT_LINK","lightLinking",msg)}
pub fn validate_settings(doc:&Document,s:&Settings)->Result<()>{
    let Some(comp)=&s.composition else{
        if s.lights.is_empty()&&s.receivers.is_empty(){return Ok(())}
        return Err(fail("Choose a composition before assigning lights or receivers"))
    };
    let c=doc.compositions.iter().find(|c|&c.id==comp).ok_or_else(||fail("Linked composition missing"))?;
    if s.lights.len()>8||s.receivers.len()>256||
        s.lights.iter().collect::<BTreeSet<_>>().len()!=s.lights.len()||
        s.receivers.iter().collect::<BTreeSet<_>>().len()!=s.receivers.len(){
        return Err(fail("Choose up to eight distinct scene lights and 256 distinct receivers"))
    }
    if s.lights.iter().any(|id|!c.layers.iter().any(|l|&l.id==id&&l.light.is_some())){
        return Err(fail("Every selected light must be an actual scene light in that composition"))
    }
    if s.receivers.iter().any(|id|!c.layers.iter().any(|l|&l.id==id&&eligible(doc,l))){
        return Err(fail("Select native 3D mesh, extruded text, supported plane, catcher or mesh MoGraph receiver in the same composition"))
    }
    Ok(())
}
pub(crate) fn validate_book(doc:&Document,book:&wf::Book)->Result<()>{
    let mut assigned=BTreeSet::new();
    for n in book.workflows.iter().flat_map(|w|&w.nodes){
        if let Some(s)=&n.light_link{
            if !doc.required_features.iter().any(|f|f==FEATURE){return Err(fail("Light Linking requires light-linking.v1"))}
            validate_settings(doc,s)?;
            if s.receivers.iter().any(|id|!assigned.insert(id)){
                return Err(fail("A receiver can belong to only one Light Linking group"))
            }
        }
    }
    Ok(())
}
/// Only remove references genuinely deleted or moved out of their owning
/// composition by this document edit; malformed newly authored IDs still
/// fail validation rather than silently acquiring another light.
pub fn prune_deleted(doc:&mut Document,before:&Document)->Result<()>{
    if !doc.required_features.iter().any(|f|f==FEATURE){return Ok(())}
    let mut b=wf::read(doc).map_err(|e|fail(&e))?;let mut changed=false;
    for n in b.workflows.iter_mut().flat_map(|w|&mut w.nodes){
        let Some(s)=&mut n.light_link else{continue};
        let Some(comp)=&s.composition else{continue};
        let prior=before.compositions.iter().find(|c|&c.id==comp);
        let current=doc.compositions.iter().find(|c|&c.id==comp);
        if let (Some(prior),None)=(prior,current){
            let _=prior;*s=Settings::default();changed=true;continue
        }
        if let (Some(prior),Some(current))=(prior,current){
            let was=s.lights.len()+s.receivers.len();
            s.lights.retain(|id|!prior.layers.iter().any(|l|&l.id==id&&l.light.is_some())||current.layers.iter().any(|l|&l.id==id&&l.light.is_some()));
            s.receivers.retain(|id|!prior.layers.iter().any(|l|&l.id==id&&eligible(before,l))||current.layers.iter().any(|l|&l.id==id&&eligible(doc,l)));
            changed|=was!=s.lights.len()+s.receivers.len();
        }
    }
    if changed{doc.extensions.insert(wf::EXT.into(),serde_json::to_value(b).map_err(|_|fail("Cannot preserve groups"))?);}
    Ok(())
}
/// Called at the actual deletion boundary, before a subsequent command can
/// reuse that layer ID. Undo restores the old document and membership together.
pub(crate) fn remove_layer_id(doc:&mut Document,comp:&str,id:&str)->Result<()>{
    if !doc.required_features.iter().any(|f|f==FEATURE){return Ok(())}
    let mut b=wf::read(doc).map_err(|e|fail(&e))?;let mut changed=false;
    for n in b.workflows.iter_mut().flat_map(|w|&mut w.nodes){
        let Some(s)=&mut n.light_link else{continue};
        if s.composition.as_deref()!=Some(comp){continue}
        let count=s.lights.len()+s.receivers.len();
        s.lights.retain(|v|v!=id);s.receivers.retain(|v|v!=id);
        changed|=count!=s.lights.len()+s.receivers.len();
    }
    if changed{doc.extensions.insert(wf::EXT.into(),serde_json::to_value(b).map_err(|_|fail("Cannot preserve groups"))?);}
    Ok(())
}
pub fn membership(doc:&Document,receiver:&str)->Option<serde_json::Value>{
    if !doc.required_features.iter().any(|f|f==FEATURE){return None}
    let b=wf::read(doc).ok()?;
    for w in b.workflows{for n in w.nodes{if n.muted{continue;}if let Some(g)=n.light_link{if g.receivers.iter().any(|r|r==receiver){
        return Some(serde_json::json!({"workflowId":w.id,"nodeId":n.id,"name":n.name,"compositionId":g.composition,"lightIds":g.lights}))
    }}}}
    None
}
/// Scope excludes any arbitrary graph ID or foreign layer reference. Private
/// provider IDs are minted in the native preparation journal.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Create{
    pub name:String,pub lights:Vec<String>,pub receivers:Vec<String>,
}
impl Create{
    pub fn settings(&self,comp:&str)->Result<Settings>{
        if self.name.trim().is_empty()||self.name.len()>128||self.receivers.is_empty(){return Err(fail("Name the group and choose at least one receiver"))}
        Ok(Settings{composition:Some(comp.into()),lights:self.lights.clone(),receivers:self.receivers.clone()})
    }
}
pub(crate) fn create(doc:&Document,comp:&str,settings:&Create,uuid:&str)->Result<Document>{
    let id=uuid::Uuid::parse_str(uuid).map_err(|_|fail("Invalid host group ID"))?;
    let s=settings.settings(comp)?;validate_settings(doc,&s)?;
    let mut next=doc.clone();let mut w=wf::new_workflow(&format!("light-link-{id}"),&settings.name);
    let mut n=wf::new_node(&w,"light_link");n.id=format!("light-link-node-{id}");n.name=settings.name.clone();n.light_link=Some(s);w.nodes.push(n);
    wf::append_light_link_workflow(&mut next,w).map_err(|e|fail(&e))?;
    next.validate()?;Ok(next)
}
/// Slot masks are generated afresh from stable IDs after active geometric and
/// Ambient lights are resolved. No cached array index is serialized.
pub(crate) struct Runtime{
    masks:BTreeMap<String,u8>,
    sh0:Option<Box<[[f64;3];256]>>,
}
impl Runtime{
    pub fn new(doc:&Document,geometric:&[String],ambient:&[(String,[f64;3])],base:[f64;3])->Result<Self>{
        let mut masks=BTreeMap::new();
        if doc.required_features.iter().any(|f|f==FEATURE){
            for n in wf::read(doc).map_err(|e|fail(&e))?.workflows.iter().flat_map(|w|&w.nodes){
                let Some(s)=&n.light_link else{continue};
                if n.muted{continue;}
                if s.composition.as_deref()!=Some(doc.composition().id.as_str()){continue}
                let mask=geometric.iter().chain(ambient.iter().map(|(id,_)|id)).enumerate().fold(0u8,|mask,(i,id)|
                    if s.lights.contains(id){mask|(1<<i)}else{mask});
                for r in &s.receivers{masks.insert(r.clone(),mask);}
            }
        }
        let sh0=(!masks.is_empty()).then(||Box::new(std::array::from_fn(|mask|{
            let mut sum=[0.;3];
            for (i,(_,rgb)) in ambient.iter().enumerate(){if mask&(1<<(geometric.len()+i))!=0{
                for (a,c) in sum.iter_mut().zip(rgb){*a+=c;}
            }}
            if sum==[0.;3]{base}else{std::array::from_fn(|i|base[i]+sum[i]/0.2820947918)}
        })));
        Ok(Self{masks,sh0})
    }
    pub fn mask(&self,id:&str)->Option<u8>{self.masks.get(id).copied()}
    pub fn sh0(&self,mask:Option<u8>)->Option<[f64;3]>{mask.and_then(|m|self.sh0.as_ref().map(|rows|rows[m as usize]))}
    pub fn gpu_table(&self)->Option<Box<[[f32;4];256]>>{self.sh0.as_ref().map(|rows|Box::new(std::array::from_fn(|i|[rows[i][0]as f32,rows[i][1]as f32,rows[i][2]as f32,0.])))}
}
pub(crate) fn includes(mask:Option<u8>,slot:usize)->bool{mask.is_none_or(|m|slot<8&&(m&(1<<slot))!=0)}
