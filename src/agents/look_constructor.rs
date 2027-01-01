//! Native look-development handoff: declarative model report, host-owned
//! dependency queue and versioned generation nodes. No commit or job authority.
use crate::{document::{Document,Layer,BLEND_MODES},generation::{self,ImageWorkflow,Settings},workflows as wf,editor};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::{collections::BTreeSet,path::Path};
type R<T>=Result<T,String>;

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Report{
    pub intent:String,pub reference_principles:String,pub materials:Vec<Material>,pub acceptance_criteria:Vec<String>,
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Material{
    pub target_layer_id:String,pub surface:String,pub purpose:String,pub prompt:String,pub seeds:Vec<u32>,pub resolution:[u32;2],
    pub mask:String,pub placement:String,pub blend:String,pub opacity:Opacity,pub expected_appearance:String,
    #[serde(default)] pub asset_policy:AssetPolicy,
    #[serde(default)] pub selected_seed:Option<u32>,
}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum MaterialStrength{Subtle,Moderate,Strong,Full}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(untagged)]
pub enum Opacity{Strength(MaterialStrength),Legacy(f64)}
impl Opacity{
    fn value(self)->Option<f64>{match self{
       Self::Strength(s)=>Some(match s{MaterialStrength::Subtle=>0.25,MaterialStrength::Moderate=>0.5,MaterialStrength::Strong=>0.65,MaterialStrength::Full=>1.0}),
       Self::Legacy(n)=>(0.1..=0.85).contains(&n).then_some(n),
    }}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum AssetPolicy{CacheOnly,#[default]ReuseOrGenerate}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Task{pub workflow_id:String,pub node_id:String,pub material_index:usize,pub version_index:usize,pub seed:u32,pub asset_policy:AssetPolicy}
#[derive(Clone,Debug)]
struct Connection{workflow:String,generator:String,matte:String,target:String}
/// Owns only a private staged document; caller retains session/revision
/// admission and job cancellation. No inference occurs on prepare or render.
pub struct Constructor{doc:Document,comp:String,report:Report,connections:Vec<Connection>,tasks:Vec<Task>,cursor:usize,active:bool}
fn bounded(s:&str,max:usize)->bool{!s.trim().is_empty()&&s.len()<=max}
fn bounds(layer:&Layer)->Option<[f64;4]>{
    if layer.transform.rotation!=0.||!layer.tracks.is_empty()||!layer.expressions.is_empty()||
       layer.transform.scale.iter().any(|v|!v.is_finite()||*v<=0.){return None}
    let [sx,sy]=layer.transform.scale;let [w,h]=layer.size;let [x,y]=layer.position;let [ax,ay]=layer.transform.anchor;
    let b=[x-ax*sx,y-ay*sy,w*sx,h*sy];
    (b.iter().all(|v|v.is_finite())&&b[2]>0.&&b[3]>0.).then_some(b)
}
fn opaque_full_canvas(l:&Layer,w:u32,h:u32)->bool{
    l.kind=="solid"&&l.source.is_none()&&l.shape.is_none()&&l.visible&&l.opacity==1.&&l.color_linear[3]==1.&&l.blend=="normal"&&l.effects.is_empty()&&l.masks.is_empty()&&l.matte.is_none()&&l.timing.is_none()&&l.edge_feather==0.&&l.modifiers.is_empty()&&bounds(l).is_some_and(|b|b[0]<=0.&&b[1]<=0.&&b[0]+b[2]>=w as f64&&b[1]+b[3]>=h as f64)
}
/// The same native eligibility predicate is used for both the report schema
/// and the final admission check; the model never has to guess hidden IDs.
fn target_eligible(doc:&Document,comp:&str,id:&str)->R<()>{
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Missing authorized composition")?;
    let l=c.layers.iter().find(|l|l.id==id).ok_or_else(||format!("Unknown target layer {id}"))?;
    let z=c.layer_order.iter().position(|v|v==id).ok_or("Target not in visible layer order")?;
    if !l.visible||l.opacity<=0.||!wf::object_layer_supported(doc,l)||l.timing.is_some(){
        return Err(format!("Target {id} is not an eligible static visible 2D layer"));
    }
    if c.layer_order[z+1..].iter().filter_map(|id|c.layers.iter().find(|l|&l.id==id)).any(|l|opaque_full_canvas(l,c.width,c.height)){
        return Err(format!("Target {id} is fully obscured by an opaque canvas-covering layer above it"));
    }
    Ok(())
}
pub fn eligible_targets(doc:&Document,comp:&str)->R<Vec<String>>{
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Missing authorized composition")?;
    Ok(c.layer_order.iter().filter(|id|target_eligible(doc,comp,id).is_ok()).cloned().collect())
}
fn object(properties:Value)->Value{let required=properties.as_object().unwrap().keys().cloned().collect::<Vec<_>>();json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})}
/// Machine-readable asset policy and selected seed eliminate scheduler intent
/// hidden in prose; only host-confirmed eligible layer IDs are exposed.
pub fn report_schema(doc:&Document,comp:&str)->R<Value>{
    let targets=eligible_targets(doc,comp)?;if targets.is_empty(){return Err("No eligible material targets".into())}
    let text=json!({"type":"string","minLength":1,"maxLength":1024});
    let material=object(json!({"targetLayerId":{"enum":targets},"surface":text,"purpose":text,"prompt":{"type":"string","minLength":1,"maxLength":4096},
        "seeds":{"type":"array","items":{"type":"integer","minimum":1,"maximum":999999},"minItems":1,"maxItems":2},
        "selectedSeed":{"type":"integer","minimum":1,"maximum":999999},"assetPolicy":{"enum":["cacheOnly","reuseOrGenerate"]},
        "resolution":{"type":"array","items":{"type":"integer","minimum":128,"maximum":1024},"minItems":2,"maxItems":2},
        "mask":{"const":"targetAlpha"},"placement":{"enum":["canvasCover","targetBoundsCover"]},
        "blend":{"enum":BLEND_MODES},"opacity":{"enum":["subtle","moderate","strong","full"],"description":"Material influence: subtle 25%, moderate 50%, strong 65%, full 100%. Choose a named strength, never a number."},"expectedAppearance":text}));
    Ok(object(json!({"intent":text,"referencePrinciples":text,"materials":{"type":"array","items":material,"minItems":1,"maxItems":4},
        "acceptanceCriteria":{"type":"array","items":text,"minItems":1,"maxItems":8}})))
}
impl Report{
    pub fn validate(&self,doc:&Document,comp:&str)->R<()>{
        if !bounded(&self.intent,4096)||!bounded(&self.reference_principles,4096)||!(1..=4).contains(&self.materials.len())||
            !(1..=8).contains(&self.acceptance_criteria.len())||self.acceptance_criteria.iter().any(|x|!bounded(x,1024)){
            return Err("Look report must include intent, reference principles, materials and observable acceptance criteria".into());
        }
        let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Missing authorized composition")?;
        let mut targets=BTreeSet::new();
        for m in &self.materials{
            if !targets.insert(&m.target_layer_id){return Err("One material per target in a construction report".into())}
            let l=c.layers.iter().find(|l|l.id==m.target_layer_id).ok_or_else(||format!("Unknown target layer {}",m.target_layer_id))?;
            target_eligible(doc,comp,&l.id)?;
            if !bounded(&m.surface,128)||!bounded(&m.purpose,1024)||!bounded(&m.prompt,4096)||!bounded(&m.expected_appearance,1024)||
                !(1..=2).contains(&m.seeds.len())||m.seeds.iter().any(|s|*s==0||*s>999999)||m.seeds.iter().collect::<BTreeSet<_>>().len()!=m.seeds.len()||m.selected_seed.is_some_and(|seed|!m.seeds.contains(&seed))||
                !generation::image_resolution_limits(ImageWorkflow::Flux2Klein).accepts(m.resolution[0],m.resolution[1])||
                m.mask!="targetAlpha"||!matches!(m.placement.as_str(),"canvasCover"|"targetBoundsCover")||
                !BLEND_MODES.contains(&m.blend.as_str())||m.opacity.value().is_none()||
                (m.placement=="targetBoundsCover"&&bounds(l).is_none()){
                return Err(format!("Invalid generation, placement, or treatment plan for {}",m.target_layer_id));
            }
        }
        Ok(())
    }
}
impl Constructor{
    pub fn prepare(source:&Document,comp:&str,report:Report)->R<Self>{
        report.validate(source,comp)?;
        let c=source.compositions.iter().find(|c|c.id==comp).unwrap();
        let mut doc=source.clone();let mut book=wf::read(source)?;let mut tasks=vec![];let mut connections=vec![];
        for (i,m) in report.materials.iter().enumerate(){
            let mut serial=1;while book.workflows.iter().any(|w|w.id==format!("look-{serial}")){serial+=1;}
            let mut graph=wf::new_workflow(&format!("look-{serial}"),&format!("Look · {}",m.surface));
            graph.width=c.width;graph.height=c.height;graph.frames=(c.duration.num as f64/c.duration.den as f64*c.fps.num as f64/c.fps.den as f64).ceil().max(1.) as u32;graph.fps=(c.fps.num as f64/c.fps.den as f64).round().max(1.) as u32;
            let mut node=wf::new_node(&graph,"image_generate");node.name=format!("FLUX · {}",m.surface);
            node.generation=Some(Settings{image_workflow:Some(ImageWorkflow::Flux2Klein),prompt:m.prompt.clone(),seed:m.seeds[0],width:m.resolution[0],height:m.resolution[1],..Default::default()});
            let target_layer=c.layers.iter().find(|l|l.id==m.target_layer_id).unwrap();
            let [rx,ry,rw,rh]=if m.placement=="canvasCover"{[0.,0.,c.width as f64,c.height as f64]}else{bounds(target_layer).ok_or("Measured 2D bounds unavailable")?};
            let iw=m.resolution[0] as f64;let ih=m.resolution[1] as f64;let scale=(rw/iw).max(rh/ih);
            // Native instance() centers unscaled input; explicitly derive offset
            // so cover means true coverage, not merely scaling around top-left.
            node.instance.transform.scale=[scale,scale];
            node.instance.offset=[rx+(rw-iw*scale)/2.-(c.width as f64-iw)/2.,ry+(rh-ih*scale)/2.-(c.height as f64-ih)/2.];
            let generator=node.id.clone();graph.nodes.push(node);
            let mut object=wf::new_node(&graph,"object");wf::bind(source,&mut object,comp)?;object.object_layer=Some(m.target_layer_id.clone());object.name=format!("Material mask · {}",target_layer.name);let mask=object.id.clone();graph.nodes.push(object);
            let mut matte=wf::new_node(&graph,"matte");matte.name="Texture mask".into();matte.mode="alpha".into();matte.inputs=vec![Some(wf::Link{node:generator.clone(),port:"Image".into()}),Some(wf::Link{node:mask,port:"Layer".into()})];let mid=matte.id.clone();graph.nodes.push(matte);
            let mut viewer=wf::new_node(&graph,"image_output");viewer.name="Material preview".into();viewer.inputs=vec![Some(wf::Link{node:mid.clone(),port:"Image".into()})];graph.nodes.push(viewer);
            let mut target=wf::new_node(&graph,"composition");wf::bind(source,&mut target,comp)?;let tid=target.id.clone();graph.nodes.push(target);
            for (v,seed) in m.seeds.iter().enumerate(){tasks.push(Task{workflow_id:graph.id.clone(),node_id:generator.clone(),material_index:i,version_index:v,seed:*seed,asset_policy:m.asset_policy});}
            connections.push(Connection{workflow:graph.id.clone(),generator,matte:mid,target:tid});book.workflows.push(graph);
        }
        wf::store(&mut doc,&book)?;doc.validate().map_err(|e|e.to_string())?;
        Ok(Self{doc,comp:comp.into(),report,connections,tasks,cursor:0,active:false})
    }
    pub fn document(&self)->&Document{&self.doc}
    pub fn tasks(&self)->&[Task]{&self.tasks}
    pub fn may_generate(&self,task:&Task)->bool{
        self.active&&self.tasks.get(self.cursor)==Some(task)&&task.asset_policy==AssetPolicy::ReuseOrGenerate
    }
    pub fn begin_next(&mut self)->R<Option<(Task,Settings)>>{
        if self.active{return Err("Current texture generation must finish or cancel before another starts".into())}
        let Some(task)=self.tasks.get(self.cursor).cloned()else{return Ok(None)};
        let mut book=wf::read(&self.doc)?;let n=book.workflows.iter_mut().find(|w|w.id==task.workflow_id).and_then(|w|w.nodes.iter_mut().find(|n|n.id==task.node_id)).ok_or("Scheduled node disappeared")?;
        n.generation.as_mut().ok_or("Missing generator settings")?.seed=task.seed;wf::store(&mut self.doc,&book)?;
        let settings=generation::workflow_settings(&self.doc,&task.workflow_id,&task.node_id)?;
        if settings.seed!=task.seed||settings.prompt!=self.report.materials[task.material_index].prompt{return Err("Generation request differs from validated report".into())}
        self.active=true;Ok(Some((task,settings)))
    }
    /// Call only with the authenticated worker receipt from the matching
    /// in-flight task (or a verified, identical cached recipe).
    pub fn accept_current(&mut self,task:&Task,file:&Path,directory:&Path,provider:&str)->R<()>{
        if !self.active||self.tasks.get(self.cursor)!=Some(task){return Err("Out-of-order or stale texture generation result".into())}
        let next=generation::accept(&self.doc,&task.workflow_id,&task.node_id,file,directory,provider)?;
        let book=wf::read(&next)?;let n=book.workflows.iter().find(|w|w.id==task.workflow_id).and_then(|w|w.nodes.iter().find(|n|n.id==task.node_id)).ok_or("Missing generated node")?;
        let versions=&n.generation.as_ref().ok_or("Missing generated settings")?.versions;
        if versions.len()!=task.version_index+1||versions.last().is_none_or(|v|v.seed!=task.seed){return Err("Unexpected version receipt".into())}
        self.doc=next;self.cursor+=1;self.active=false;Ok(())
    }
    pub fn finish(mut self)->R<Document>{
        if self.active||self.cursor!=self.tasks.len(){return Err("All scheduled textures must be accepted before connecting materials".into())}
        for (m,c) in self.report.materials.iter().zip(&self.connections){
            let mut book=wf::read(&self.doc)?;let n=book.workflows.iter_mut().find(|w|w.id==c.workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==c.generator)).ok_or("Generator lost before connect")?;
            let settings=n.generation.as_ref().ok_or("Missing generated settings")?;
            if settings.versions.len()!=m.seeds.len(){return Err("Incomplete material versions".into())}
            let seed=m.selected_seed.unwrap_or(*m.seeds.last().unwrap());
            let version=settings.versions.iter().find(|v|v.seed==seed).ok_or("Selected seed missing")?;
            let asset=self.doc.assets.iter().find(|a|a.id==version.asset).ok_or("Selected asset missing")?;
            n.item=Some(asset.id.clone());n.item_name=asset.name.clone();n.item_kind=asset.kind.clone();
            wf::store(&mut self.doc,&book)?;
            let mut next=wf::connect_timeline_input(&self.doc,&c.workflow,&c.target,0,&c.matte,"Image")?;
            let bridges=wf::timeline_bridges(&next)?;let bridge=bridges.bridges.iter().find(|b|b.workflow_id==c.workflow).ok_or("Missing material timeline connection")?;let id=bridge.layer_id.clone();
            let comp=next.compositions.iter_mut().find(|c|c.id==self.comp).ok_or("Missing target composition")?;
            let layer=comp.layers.iter_mut().find(|l|l.id==id).ok_or("Missing connected texture layer")?;layer.blend=m.blend.clone();layer.opacity=m.opacity.value().ok_or("Invalid material influence")?;layer.name=format!("Material · {}",m.surface);
            comp.layer_order.retain(|x|x!=&id);let z=comp.layer_order.iter().position(|x|x==&m.target_layer_id).ok_or("Target layer disappeared")?;comp.layer_order.insert(z+1,id);
            editor::feature(&mut next,"blend-mattes.v1");if crate::document::expanded_blend_mode(&m.blend){editor::feature(&mut next,crate::document::EXPANDED_BLEND_FEATURE);}next.active_composition=Some(self.comp.clone());next.validate().map_err(|e|e.to_string())?;self.doc=next;
        }
        Ok(self.doc)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn report(id:&str)->Report{Report{intent:"Wear".into(),reference_principles:"Fine material detail".into(),acceptance_criteria:vec!["Readable title".into()],materials:vec![Material{target_layer_id:id.into(),surface:"Metal".into(),purpose:"Weathered material".into(),prompt:"Fine cracked metal without directional lighting".into(),seeds:vec![11,22],resolution:[768,432],mask:"targetAlpha".into(),placement:"canvasCover".into(),blend:"overlay".into(),opacity:Opacity::Strength(MaterialStrength::Strong),expected_appearance:"Metal texture visible".into(),asset_policy:AssetPolicy::ReuseOrGenerate,selected_seed:Some(22)}]}}
    #[test]fn unknown_target_and_invalid_recipe_rejected_before_generation(){
        let doc=editor::demo();let c=doc.composition();assert!(Constructor::prepare(&doc,&c.id,report("missing")).is_err());
        let mut r=report(&c.layers[0].id);r.materials[0].resolution=[17,43];assert!(Constructor::prepare(&doc,&c.id,r).is_err());
    }
    #[test]fn validates_dependency_order_and_does_not_change_source(){
        let mut doc=editor::demo();for l in &mut doc.composition_mut().layers{l.tracks.clear();l.timing=None;}let c=doc.composition();
        let layer=c.layer_order.iter().rev().filter_map(|id|c.layers.iter().find(|l|&l.id==id)).find(|l|l.visible&&wf::object_layer_supported(&doc,l)).expect("fixture visible layer");
        let mut constructor=Constructor::prepare(&doc,&c.id,report(&layer.id)).unwrap();assert_eq!(constructor.tasks().len(),2);
        let (task,settings)=constructor.begin_next().unwrap().unwrap();assert_eq!(task.seed,11);assert_eq!(settings.seed,11);
        assert!(constructor.begin_next().is_err());assert!(constructor.finish().is_err());
    }
}
