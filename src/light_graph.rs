//! Typed Light and Light Collection workflow sources. Native scene-light
//! layers remain the renderer's only emitters: the graph stores source
//! authoring defaults and group transforms, not a second lighting engine.
use crate::{collection_transform::Transform,document::{Document,ObjectTransform,Time,Track},scene_lights::{self,Kind,Source},workflows::{self as wf,Node,Workflow}};
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
pub const FEATURE:&str="workflow-light-collection.v1";
type Result<T>=std::result::Result<T,String>;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightSource {
    pub source:Source,
    /// Local offset from the bound composition center.
    pub position:[f64;3],
    pub rotation:[f64;3],
    pub scale:[f64;3],
    pub anchor:[f64;3],
    pub visible:bool,
    pub solo:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub timing:Option<crate::document::LayerTiming>,
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty")]
    pub expressions:std::collections::BTreeMap<String,crate::expressions::Expression>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub animation:Vec<crate::animation_nodes::Motion>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub tracks:Vec<Track>,
}
impl LightSource{
    pub fn new(kind:Kind)->Self{Self{source:Source{kind,..Default::default()},position:[0.,0.,500.],rotation:[0.;3],scale:[1.;3],anchor:[0.;3],visible:true,solo:false,timing:None,expressions:Default::default(),animation:vec![],tracks:vec![]}}
    pub fn pose(&self,center:[f64;3])->ObjectTransform{ObjectTransform{position:std::array::from_fn(|i|center[i]+self.position[i]),rotation:self.rotation,scale:self.scale,anchor:self.anchor}}
    fn basic_valid(&self)->bool{
        let s=&self.source;
        self.position.iter().chain(&self.rotation).chain(&self.scale).chain(&self.anchor).all(|v|v.is_finite()&&v.abs()<=1e6)
            && (0..scene_lights::PROPERTIES.len()).all(|i|scene_lights::bounds(i).contains(&scene_lights::base(s,i)))
            && s.bias.is_finite()&&(0.0001..=10.).contains(&s.bias)
            && s.softness.is_finite()&&(0. ..=if s.kind==Kind::Directional{15.}else{10000.}).contains(&s.softness)
            && [1,4,8,16].contains(&s.shadow_samples)
            && self.scale.iter().all(|v|*v>0.&&*v<=1000.)
            && self.animation.iter().all(|m|m.owner.is_none()&&m.valid())
            && (!matches!(s.kind,Kind::Ambient|Kind::Area)||s.softness==0.&&s.shadow_samples==1)
            && (s.kind!=Kind::Ambient||!s.shadows)
            && (s.kind==Kind::Spot||s.cone_angle==60.&&s.cone_feather==0.&&s.barn_doors.is_default())
            && (s.kind==Kind::Area||s.area_shape.is_rectangle()&&s.area_width==200.&&s.area_height==200.)
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="type",rename_all="camelCase",deny_unknown_fields)]
pub enum Settings{
    Source{light:LightSource},
    Collection,
    Transform{transform:Transform},
}
pub fn defaults(kind:&str)->Option<Settings>{Some(match kind{
    "light_directional"=>Settings::Source{light:LightSource::new(Kind::Directional)},
    "light_point"=>Settings::Source{light:LightSource::new(Kind::Point)},
    "light_spot"=>Settings::Source{light:LightSource::new(Kind::Spot)},
    "light_area"=>Settings::Source{light:LightSource::new(Kind::Area)},
    "light_ambient"=>Settings::Source{light:LightSource::new(Kind::Ambient)},
    "light_collection"=>Settings::Collection,
    "light_collection_transform"=>Settings::Transform{transform:Default::default()},
    _=>return None
})}
pub fn inputs(n:&Node)->Option<Vec<&'static str>>{Some(match n.light_graph.as_ref()?{
    Settings::Source{..}=>vec![],
    Settings::Collection=>["Light A","Light B","Light C","Light D","Light E","Light F","Light G","Light H"][..n.inputs.len().clamp(4,8)].to_vec(),
    Settings::Transform{..}=>std::iter::once("Light Collection").chain(crate::collection_transform::MOTION_PORTS).collect(),
})}
pub fn outputs(n:&Node)->Option<Vec<&'static str>>{Some(match n.light_graph.as_ref()?{
    Settings::Source{..}=>vec!["Light"],
    Settings::Collection|Settings::Transform{..}=>vec!["Light Collection"],
})}
pub fn source(n:&Node)->Option<&LightSource>{match n.light_graph.as_ref()?{Settings::Source{light}=>Some(light),_=>None}}
pub fn check_node(n:&Node)->Result<()>{
    match (defaults(&n.kind),n.light_graph.as_ref()){
        (None,None)=>Ok(()),
        (Some(Settings::Source{light:default}),Some(Settings::Source{light}))
            if light.source.kind==default.source.kind&&light.basic_valid()&&n.item.is_none()&&n.object_layer.is_none()=>Ok(()),
        (Some(Settings::Collection),Some(Settings::Collection)) if (4..=8).contains(&n.inputs.len())=>Ok(()),
        (Some(Settings::Transform{..}),Some(Settings::Transform{transform})) if transform.valid()=>Ok(()),
        _=>Err("Invalid typed native Light workflow node".into()),
    }
}
#[derive(Clone,Debug)]
pub struct Member{pub node:String,pub transforms:Vec<String>,pub disabled:bool}
/// Resolve ordered, unique source members and explicit transform stack; no
/// implicit conversion to pixels, no shared source duplicated in a bucket.
pub fn members(w:&Workflow,start:&str)->Result<Vec<Member>>{
    fn visit(w:&Workflow,id:&str,active:&mut BTreeSet<String>)->Result<Vec<Member>>{
        if !active.insert(id.into()){return Err("Light Collection cycle".into())}
        if active.len()>8{return Err("Light Collection transform stack exceeds 8 levels".into())}
        let n=w.nodes.iter().find(|n|n.id==id).ok_or("Missing Light node")?;
        let mut out=match n.light_graph.as_ref().ok_or("Expected native Light or Light Collection")?{
            Settings::Source{..}=>vec![Member{node:n.id.clone(),transforms:vec![],disabled:n.muted}],
            Settings::Collection=>{
                let mut list=Vec::new();
                for link in n.inputs.iter().flatten(){
                    if link.port!="Light"{return Err("Light Collection accepts only Light outputs".into())}
                    list.extend(visit(w,&link.node,active)?);
                }
                if n.muted{for member in &mut list{member.disabled=true;}}
                list
            },
            Settings::Transform{..}=>{
                let link=n.inputs.first().and_then(Option::as_ref).ok_or("Connect a Light Collection first")?;
                if link.port!="Light Collection"{return Err("Transform requires Light Collection".into())}
                let mut list=visit(w,&link.node,active)?;
                if !n.muted{for member in &mut list{member.transforms.push(n.id.clone());}}
                list
            },
        };
        active.remove(id);
        if out.len()>8{return Err("At most eight native lights per collection".into())}
        let mut seen=BTreeSet::new();if !out.iter().all(|m|seen.insert(m.node.clone())){return Err("A Light node cannot occur twice in one collection".into())}
        Ok(std::mem::take(&mut out))
    }
    visit(w,start,&mut BTreeSet::new())
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerMember{
    pub node:String,pub layer:String,
    /// Last explicitly authored graph defaults. Independent native layer
    /// fields/keys are never overwritten merely because a group changes.
    pub authored:LightSource,
}
pub fn center(doc:&Document,composition:&str)->Result<[f64;3]>{
    let c=doc.compositions.iter().find(|c|c.id==composition).ok_or("Missing Light target composition")?;
    Ok([c.width as f64*0.5,c.height as f64*0.5,0.])
}
pub fn graph_member(doc:&Document,comp:&str,layer:&str)->Result<Option<(String,String)>>{
    for b in wf::timeline_bridges(doc)?.bridges{
        if b.target_composition!=comp{continue}
        if let Some(m)=b.native_lights.iter().find(|m|m.layer==layer){return Ok(Some((b.workflow_id,m.node.clone())))}
    }
    Ok(None)
}
/// Actual native evaluated local transform followed by graph-authored group
/// transforms. Ordinary native lights take the original exact evaluator path.
pub fn world_pose(doc:&Document,layer:&crate::document::Layer,time:Time)->crate::Result<Option<ObjectTransform>>{
    let Some(mut pose)=crate::rigging::evaluated_transform(doc,layer,time)?else{return Ok(None)};
    if layer.light.is_none()||!doc.required_features.iter().any(|f|f==FEATURE){return Ok(Some(pose))}
    let result=(||->Result<Option<ObjectTransform>>{
        let comp=&doc.composition().id;
        let bridges=wf::timeline_bridges(doc)?;
        let Some(bridge)=bridges.bridges.iter().find(|b|b.target_composition==*comp&&b.native_lights.iter().any(|m|m.layer==layer.id))else{return Ok(Some(pose))};
        let row=bridge.native_lights.iter().find(|m|m.layer==layer.id).unwrap();
        let book=wf::read(doc)?;let w=book.workflows.iter().find(|w|w.id==bridge.workflow_id).ok_or("Missing Light workflow")?;
        let member=members(w,&bridge.source_node)?.into_iter().find(|m|m.node==row.node).ok_or("Missing Light group membership")?;
        if member.disabled{return Ok(None)}
        let center=center(doc,comp)?;
        for id in member.transforms{
            let n=w.nodes.iter().find(|n|n.id==id).ok_or("Missing Light Transform")?;
            let Some(Settings::Transform{transform})=n.light_graph.as_ref()else{return Err("Missing typed Light Transform".into())};
            let mut sampled=transform.sampled(w,n,time,1)?;
            for i in 0..3{sampled.pivot[i]+=center[i];}
            pose=sampled.apply_pose(&pose);
        }
        Ok(Some(pose))
    })();
    result.map_err(|e|crate::error("INVALID_LIGHT_COLLECTION",&layer.id,&e))
}

fn enroll(doc:&mut Document,s:&Source){
    crate::editor::feature(doc,"scene-lights.v1");
    match s.kind{
        Kind::Spot=>crate::editor::feature(doc,"spotlight.v1"),
        Kind::Ambient=>crate::editor::feature(doc,"ambient-light.v1"),
        Kind::Area=>crate::editor::feature(doc,"area-light.v1"),
        _=>{}
    }
    if s.softness>0.{crate::editor::feature(doc,"soft-shadows.v1")}
    if !s.area_shape.is_rectangle(){crate::editor::feature(doc,scene_lights::AREA_SHAPES_FEATURE)}
    if !s.barn_doors.is_default(){crate::editor::feature(doc,scene_lights::BARN_DOORS_FEATURE)}
}
fn new_native_layer(doc:&mut Document,comp:&str,name:&str,source:&LightSource)->Result<String>{
    // Reuse the actual native light factory in a disposable empty document:
    // it builds the same native layer and features, without validating an
    // intermediate target bridge whose ownership is being atomically updated.
    let template=crate::editor::blank();
    let (template,id)=scene_lights::create(&template,source.source.kind).map_err(|e|e.to_string())?;
    let mut layer=template.composition().layers.iter().find(|l|l.id==id).unwrap().clone();
    layer.id=crate::editor::unique_layer_id(doc);layer.name=name.into();
    let midpoint=center(doc,comp)?;
    layer.position=[midpoint[0]-layer.size[0]*0.5,midpoint[1]-layer.size[1]*0.5];
    layer.light=Some(source.source.clone());layer.object_transform=Some(source.pose(midpoint));
    layer.tracks=source.tracks.clone();layer.animation_nodes=source.animation.clone();layer.visible=source.visible;layer.solo=source.solo;layer.timing=source.timing.clone();layer.expressions=source.expressions.clone();
    for f in &template.required_features{crate::editor::feature(doc,f);}
    enroll(doc,&source.source);
    let id=layer.id.clone();
    let c=doc.compositions.iter_mut().find(|c|c.id==comp).unwrap();
    c.layers.push(layer);c.layer_order.push(id.clone());
    Ok(id)
}
fn update_native_layer(doc:&mut Document,comp:&str,row:&LayerMember,new:&LightSource)->Result<()>{
    let base=center(doc,comp)?;
    let layer=doc.compositions.iter_mut().find(|c|c.id==comp).and_then(|c|c.layers.iter_mut().find(|l|l.id==row.layer)).ok_or("Missing native Light Collection layer")?;
    let actual=layer.light.as_mut().ok_or("Native Light Collection member is no longer a light")?;
    let previous=&row.authored.source;
    // Only graph fields actually edited since previous reconciliation replace
    // the native authored value. Group-only edits and other lights' edits
    // cannot overwrite independent timeline source changes or keyframes.
    macro_rules! update{($($field:ident),*)=>{$(if new.source.$field!=previous.$field{actual.$field=new.source.$field.clone();})*}}
    update!(kind,cone_angle,cone_feather,barn_doors,area_width,area_height,area_shape,intensity,color,distance,shadows,bias,softness,shadow_samples);
    let pose=layer.object_transform.as_mut().ok_or("Native Light member pose missing")?;
    for i in 0..3{
        if new.position[i]!=row.authored.position[i]{pose.position[i]=base[i]+new.position[i];}
        if new.rotation[i]!=row.authored.rotation[i]{pose.rotation[i]=new.rotation[i];}
        if new.scale[i]!=row.authored.scale[i]{pose.scale[i]=new.scale[i];}
        if new.anchor[i]!=row.authored.anchor[i]{pose.anchor[i]=new.anchor[i];}
    }
    if new.tracks!=row.authored.tracks{layer.tracks=new.tracks.clone();}
    if new.animation!=row.authored.animation{
        layer.animation_nodes.retain(|m|m.owner.is_some());layer.animation_nodes.extend(new.animation.clone());
    }
    if new.visible!=row.authored.visible{layer.visible=new.visible;}
    if new.solo!=row.authored.solo{layer.solo=new.solo;}
    if new.timing!=row.authored.timing{layer.timing=new.timing.clone();}
    if new.expressions!=row.authored.expressions{layer.expressions=new.expressions.clone();}
    let actual=actual.clone();enroll(doc,&actual);
    Ok(())
}
/// Save authored individual native properties/keys back into the source draft
/// when explicitly removing an emitter. Group rotation is never baked.
pub fn retire(doc:&mut Document,w:&mut Workflow,comp:&str,row:&LayerMember)->Result<()>{
    let base=center(doc,comp)?;
    let c=doc.compositions.iter_mut().find(|c|c.id==comp).ok_or("Missing Light composition")?;
    let layer=c.layers.iter().find(|l|l.id==row.layer).ok_or("Missing native Light member")?;
    if let Some(n)=w.nodes.iter_mut().find(|n|n.id==row.node){
        if let Some(Settings::Source{light})=n.light_graph.as_mut(){
            let pose=layer.object_transform.as_ref().ok_or("Native Light pose missing")?;
            light.source=layer.light.as_ref().ok_or("Missing native Light source")?.clone();
            n.kind=kind_code(light.source.kind).into();
            light.position=std::array::from_fn(|i|pose.position[i]-base[i]);
            light.rotation=pose.rotation;light.scale=pose.scale;light.anchor=pose.anchor;light.tracks=layer.tracks.clone();light.animation=layer.animation_nodes.iter().filter(|m|m.owner.is_none()).cloned().collect();light.visible=layer.visible;light.solo=layer.solo;light.timing=layer.timing.clone();light.expressions=layer.expressions.clone();
        }
    }
    c.layers.retain(|l|l.id!=row.layer);c.layer_order.retain(|id|id!=&row.layer);
    Ok(())
}
/// Reconcile the typed collection into actual same-comp native light members.
/// Existing IDs and individual animated channels survive group/membership edits.
pub fn publish(doc:&mut Document,w:&mut Workflow,start:&str,comp:&str,previous:&[LayerMember])->Result<Vec<LayerMember>>{
    let members=members(w,start)?;
    if members.is_empty(){return Err("Connect at least one Light to the collection before publishing".into())}
    let count=doc.compositions.iter().find(|c|c.id==comp).ok_or("Missing Light target")?.layers.iter().filter(|l|l.light.is_some()).count();
    if count.saturating_sub(previous.len())+members.len()>8{return Err("At most eight native light layers per composition".into())}
    for old in previous.iter().filter(|r|!members.iter().any(|m|m.node==r.node)){retire(doc,w,comp,old)?;}
    let mut out=vec![];
    for m in members{
        let n=w.nodes.iter().find(|n|n.id==m.node).ok_or("Missing Light source")?;
        let light=source(n).ok_or("Invalid Light source")?.clone();
        let layer=if let Some(old)=previous.iter().find(|row|row.node==m.node){update_native_layer(doc,comp,old,&light)?;old.layer.clone()}
        else{new_native_layer(doc,comp,&n.name,&light)?};
        out.push(LayerMember{node:m.node,layer,authored:light});
    }
    Ok(out)
}
pub fn validate_attachment(doc:&Document,w:&Workflow,b:&wf::TimelineBridge)->Result<()>{
    let set=members(w,&b.source_node)?;
    if set.len()!=b.native_lights.len()||set.is_empty()||b.layer_id!=b.native_lights[0].layer{return Err("Light Collection bridge membership mismatch".into())}
    let c=doc.compositions.iter().find(|c|c.id==b.target_composition).ok_or("Missing Light target composition")?;
    if crate::node_graph::get_for_composition(doc,&c.id).is_some_and(|g|g.enabled){return Err("Native Light Collection requires ordinary Timeline compositor".into())}
    if !set.iter().zip(&b.native_lights).all(|(m,row)|m.node==row.node&&w.nodes.iter().find(|n|n.id==row.node).and_then(source)==Some(&row.authored)&&c.layers.iter().any(|l|l.id==row.layer&&l.light.is_some()&&l.scene_3d&&l.source.is_none()&&l.object_transform.is_some())){return Err("Missing or invalid native Light Collection member".into())}
    Ok(())
}
/// Source inspector uses the actual native layer after publication, including
/// individual Timeline keys, not stale graph defaults.
pub fn current_source(doc:&Document,workflow:&str,node:&str)->Result<Option<LightSource>>{
    for b in wf::timeline_bridges(doc)?.bridges{
        if b.workflow_id!=workflow{continue}
        if let Some(row)=b.native_lights.iter().find(|r|r.node==node){
            let c=doc.compositions.iter().find(|c|c.id==b.target_composition).ok_or("Missing native Light composition")?;
            let l=c.layers.iter().find(|l|l.id==row.layer).ok_or("Missing native Light member")?;
            let t=l.object_transform.as_ref().ok_or("Native Light member pose missing")?;
            let source=l.light.as_ref().ok_or("Native Light settings missing")?.clone();
            let center=center(doc,&c.id)?;
            return Ok(Some(LightSource{source,position:std::array::from_fn(|i|t.position[i]-center[i]),rotation:t.rotation,scale:t.scale,anchor:t.anchor,tracks:l.tracks.clone(),animation:l.animation_nodes.iter().filter(|m|m.owner.is_none()).cloned().collect(),visible:l.visible,solo:l.solo,timing:l.timing.clone(),expressions:l.expressions.clone()}))
        }
    }
    Ok(None)
}
pub fn kind_code(kind:Kind)->&'static str{match kind{
    Kind::Directional=>"light_directional",Kind::Point=>"light_point",Kind::Spot=>"light_spot",Kind::Area=>"light_area",Kind::Ambient=>"light_ambient"
}}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::workflows::{Book,Link};
    fn nearer(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-7,"{a:?} != {b:?}")}}
    fn link(node:&str,port:&str)->Option<Link>{Some(Link{node:node.into(),port:port.into()})}
    #[test]
    fn native_lights_collection_attach_motion_and_source_identity(){
        let mut doc=crate::editor::blank();let comp=doc.composition().id.clone();
        let mut w=wf::new_workflow("light-rig","Light rig");
        let mut point=wf::new_node(&w,"light_point");
        let Settings::Source{light}=point.light_graph.as_mut().unwrap()else{unreachable!()};
        light.position=[100.,0.,0.];light.source.intensity=2.;light.source.color=[0.8,0.4,0.2];
        let point_id=point.id.clone();w.nodes.push(point);
        let mut directional=wf::new_node(&w,"light_directional");
        let Settings::Source{light}=directional.light_graph.as_mut().unwrap()else{unreachable!()};light.rotation=[0.,0.,0.];light.source.intensity=3.;
        let directional_id=directional.id.clone();w.nodes.push(directional);
        let mut collection=wf::new_node(&w,"light_collection");collection.inputs[0]=link(&point_id,"Light");collection.inputs[1]=link(&directional_id,"Light");
        let collection_id=collection.id.clone();w.nodes.push(collection);
        let mut motion=wf::new_node(&w,"animation_linear");
        let m=motion.motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=90.;
        let motion_id=motion.id.clone();w.nodes.push(motion);
        let mut rig=wf::new_node(&w,"light_collection_transform");
        rig.inputs[0]=link(&collection_id,"Light Collection");
        rig.inputs[5]=link(&motion_id,"Motion"); // Rotation Y
        let rig_id=rig.id.clone();w.nodes.push(rig);
        let mut target=wf::new_node(&w,"composition");wf::bind(&doc,&mut target,&comp).unwrap();let target_id=target.id.clone();w.nodes.push(target);
        wf::store(&mut doc,&Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut attached=wf::connect_timeline_input(&doc,&w.id,&target_id,0,&rig_id,"Light Collection").unwrap();
        assert_eq!(attached.compositions.len(),doc.compositions.len());assert_eq!(attached.assets.len(),doc.assets.len());
        let bridges=wf::timeline_bridges(&attached).unwrap();let rows=&bridges.bridges[0].native_lights;assert_eq!(rows.len(),2);let first=rows[0].layer.clone();
        let center=center(&attached,&comp).unwrap();
        let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();
        let a=scene_lights::resolved(&attached,t0).unwrap();let b=scene_lights::resolved(&attached,t1).unwrap();
        nearer(a[0].vector,[center[0]+100.,center[1],0.]);nearer(b[0].vector,[center[0],center[1],-100.]);
        nearer(a[1].vector,[0.,0.,1.]);nearer(b[1].vector,[1.,0.,0.]);assert_eq!(a[0].source,b[0].source);
        let local=attached.composition_mut().layers.iter_mut().find(|l|l.id==first).unwrap();
        local.light.as_mut().unwrap().intensity=4.;
        local.tracks.push(Track{property:"lightIntensity".into(),interpolation:"linear".into(),keys:vec![
            crate::document::Key{time:t0,value:serde_json::json!(4.),tangents:None},crate::document::Key{time:t1,value:serde_json::json!(5.),tangents:None}
        ]});
        crate::editor::feature(&mut attached,"animated-3d.v1");attached.validate().unwrap();
        let mut edited=wf::read(&attached).unwrap();let n=edited.workflows[0].nodes.iter_mut().find(|n|n.id==rig_id).unwrap();
        let Settings::Transform{transform}=n.light_graph.as_mut().unwrap()else{unreachable!()};transform.translation=[20.,0.,0.];
        wf::store(&mut attached,&edited).unwrap();
        let rows_after=wf::timeline_bridges(&attached).unwrap();assert_eq!(rows_after.bridges[0].native_lights.iter().map(|r|&r.layer).collect::<Vec<_>>(),rows.iter().map(|r|&r.layer).collect::<Vec<_>>());
        assert_eq!(scene_lights::resolved(&attached,t1).unwrap()[0].source.intensity,5.);
        let mut muted=wf::read(&attached).unwrap();
        muted.workflows[0].nodes.iter_mut().find(|n|n.id==collection_id).unwrap().muted=true;
        let mut off=attached.clone();wf::store(&mut off,&muted).unwrap();
        assert!(scene_lights::resolved(&off,t1).unwrap().is_empty());
        assert_eq!(wf::timeline_bridges(&off).unwrap().bridges[0].native_lights,rows_after.bridges[0].native_lights,"mute does not destroy identities or authoring");
        muted.workflows[0].nodes.iter_mut().find(|n|n.id==collection_id).unwrap().muted=false;
        wf::store(&mut off,&muted).unwrap();assert_eq!(scene_lights::resolved(&off,t1).unwrap()[0].source.intensity,5.);
        let opened=Document::parse(&attached.serialize().unwrap()).unwrap();assert_eq!(opened,attached);
        let detached=wf::disconnect_timeline_input(&opened,&w.id,&target_id,0).unwrap();
        assert!(scene_lights::resolved(&detached,t0).unwrap().is_empty());
        let reattached=wf::connect_timeline_input(&detached,&w.id,&target_id,0,&rig_id,"Light Collection").unwrap();
        assert_eq!(scene_lights::resolved(&reattached,t1).unwrap()[0].source.intensity,5.,"individual animated source survives disconnect/reconnect without baking group transform");
    }
    #[test]
    fn all_five_native_light_types_own_real_layers_cap_and_duplicates(){
        let mut doc=crate::editor::blank();let comp=doc.composition().id.clone();
        let mut w=wf::new_workflow("light-types","Five types");
        let mut ids=vec![];
        for kind in ["light_directional","light_point","light_spot","light_area","light_ambient"]{
            let node=wf::new_node(&w,kind);ids.push(node.id.clone());w.nodes.push(node);
        }
        let mut target=wf::new_node(&w,"composition");wf::bind(&doc,&mut target,&comp).unwrap();target.timeline_inputs=vec![None;8];
        let target_id=target.id.clone();w.nodes.push(target);wf::store(&mut doc,&Book{version:1,workflows:vec![w.clone()]}).unwrap();
        for (i,id) in ids.iter().enumerate(){doc=wf::connect_timeline_input(&doc,&w.id,&target_id,i,id,"Light").unwrap();}
        let lights=scene_lights::resolved(&doc,Time::new(0,1).unwrap()).unwrap();
        assert_eq!(lights.iter().map(|l|l.source.kind).collect::<Vec<_>>(),vec![Kind::Directional,Kind::Point,Kind::Spot,Kind::Area,Kind::Ambient]);
        assert!(wf::connect_timeline_input(&doc,&w.id,&target_id,5,&ids[0],"Light").is_err());
        for _ in 0..3{doc=scene_lights::create(&doc,Kind::Point).unwrap().0;}
        assert!(scene_lights::create(&doc,Kind::Point).is_err());
    }
}
