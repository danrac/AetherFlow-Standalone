//! Typed same-composition local-channel drivers and native 3D Look At.
use crate::{document::{Document,Layer,ObjectTransform,Time},error,evaluate,parenting3d as mat,Result};
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};
pub const EXT:&str="org.aetherflow.rigging.v1";
pub const FEATURE:&str="native-driven-look-at.v1";
fn bad(message:&str)->crate::Error{error("INVALID_RIG",EXT,message)}
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Channel{PositionX,PositionY,PositionZ,RotationX,RotationY,RotationZ,ScaleX,ScaleY,ScaleZ}
impl Channel{
    pub const ALL:[Self;9]=[Self::PositionX,Self::PositionY,Self::PositionZ,Self::RotationX,Self::RotationY,Self::RotationZ,Self::ScaleX,Self::ScaleY,Self::ScaleZ];
    pub fn label(self)->&'static str{match self{Self::PositionX=>"Position X",Self::PositionY=>"Position Y",Self::PositionZ=>"Position Z",Self::RotationX=>"Rotation X",Self::RotationY=>"Rotation Y",Self::RotationZ=>"Rotation Z",Self::ScaleX=>"Scale X",Self::ScaleY=>"Scale Y",Self::ScaleZ=>"Scale Z"}}
    fn index(self)->(usize,usize){let i=Self::ALL.iter().position(|p|*p==self).unwrap();(i/3,i%3)}
    pub fn bounds(self)->[f64;2]{if self.index().0==2{[0.000001,1000.]}else{[-1e6,1e6]}}
    fn get(self,t:&ObjectTransform)->f64{let(g,i)=self.index();[t.position,t.rotation,t.scale][g][i]}
    fn set(self,t:&mut ObjectTransform,v:f64){let(g,i)=self.index();match g{0=>t.position[i]=v,1=>t.rotation[i]=v,_=>t.scale[i]=v}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum AimAxis{PositiveZ,NegativeZ}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Constraint{
    Driven{source:String,source_channel:Channel,target_channel:Channel,multiplier:f64,offset:f64,#[serde(default)]limits:Option<[f64;2]>},
    LookAt{target:String,axis:AimAxis,#[serde(default)]rotation_offset:[f64;3]},
}
impl Constraint{
    pub fn source(&self)->&str{match self{Self::Driven{source,..}=>source,Self::LookAt{target,..}=>target}}
}
type Book=BTreeMap<String,Vec<Constraint>>;
fn read(doc:&Document)->Result<Book>{doc.extensions.get(EXT).map_or(Ok(Book::new()),|value|serde_json::from_value(value.clone()).map_err(|_|bad("Malformed native rig constraints")))}
pub fn constraints(doc:&Document,id:&str)->Vec<Constraint>{doc.extensions.get(EXT).and_then(|v|v.get(id)).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()}
pub fn owns(doc:&Document,id:&str)->bool{doc.extensions.get(EXT).and_then(|v|v.get(id)).is_some()}
pub fn references(doc:&Document,id:&str)->bool{read(doc).is_ok_and(|book|book.values().flatten().any(|r|r.source()==id))}
pub fn active(doc:&Document)->bool{doc.extensions.get(EXT).and_then(|v|v.as_object()).is_some_and(|m|!m.is_empty())}
fn mesh(doc:&Document,layer:&Layer)->bool{layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))}
pub fn eligible(doc:&Document,layer:&Layer)->bool{
    layer.scene_3d&&layer.object_transform.is_some()&&layer.modifiers.is_empty()&&layer.expressions.is_empty()
    &&!crate::mograph_spatial_publication::member(doc,&layer.id)&&!crate::mograph3d::generator(layer)
    &&((layer.spatial_coordinates&&mesh(doc,layer))||layer.camera.is_some()||layer.light.is_some()||layer.kind=="null")
}
fn lookup<'a>(doc:&'a Document,id:&str)->Result<&'a Layer>{doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||bad("Rig source must be in the same composition"))}
fn valid_row(doc:&Document,owner:&Layer,rows:&[Constraint])->Result<()>{
    if !eligible(doc,owner)||rows.len()>9||rows.is_empty(){return Err(bad("Use 1–9 constraints on an ordinary native 3D object, camera, light or Null"));}
    if crate::ik::participants(doc,&owner.id){return Err(bad("IK participants cannot own or source driven channels or Look At"));}
    let mut channels=BTreeSet::new();let mut aim=false;
    for r in rows{
        let source=lookup(doc,r.source())?;
        if crate::ik::participants(doc,&source.id){return Err(bad("IK participants cannot own or source driven channels or Look At"));}
        if !eligible(doc,source)||owner.id==source.id{return Err(bad("Choose a separate eligible 3D source in this composition"));}
        if source.light.is_some()&&crate::light_graph::graph_member(doc,&doc.composition().id,&source.id).map_err(|_|bad("Light graph scope failed"))?.is_some(){return Err(bad("Graph-controlled light source is not supported by this rig tier"));}
        if owner.light.is_some()&&crate::light_graph::graph_member(doc,&doc.composition().id,&owner.id).map_err(|_|bad("Light graph scope failed"))?.is_some(){return Err(bad("Graph-controlled light destination is not supported by this rig tier"));}
        match r{
            Constraint::Driven{target_channel,multiplier,offset,limits,..}=>{
                if !channels.insert(*target_channel)||!multiplier.is_finite()||multiplier.abs()>1e6||!offset.is_finite()||offset.abs()>1e6{return Err(bad("Duplicate destination or invalid driver multiplier/offset"));}
                let b=target_channel.bounds();
                if limits.is_some_and(|v|!v.iter().all(|x|x.is_finite())||v[0]>v[1]||v[0]<b[0]||v[1]>b[1]){return Err(bad("Driver remap limits are outside destination bounds"));}
            }
            Constraint::LookAt{rotation_offset,..}=>{
                if aim||rotation_offset.iter().any(|v|!v.is_finite()||v.abs()>360.){return Err(bad("One Look At per layer with finite rotation offsets ±360°"));}
                aim=true;
            }
        }
    }
    if aim&&channels.iter().any(|c|c.index().0==1){return Err(bad("Look At owns XYZ rotation; remove conflicting rotation drivers"));}
    Ok(())
}
fn visit(doc:&Document,book:&Book,id:&str,stack:&mut BTreeSet<String>,done:&mut BTreeSet<String>,depth:usize)->Result<()>{
    if depth>=32||!stack.insert(id.into()){return Err(bad("Rig and parenting dependencies cannot form cycles or exceed depth 32"));}
    if !done.contains(id){
        if let Some(parent)=mat::link(doc,id).and_then(|p|p.parent){visit(doc,book,&parent,stack,done,depth+1)?;}
        if let Some(parent)=crate::parenting::link(doc,id).and_then(|p|p.parent){visit(doc,book,&parent,stack,done,depth+1)?;}
        if let Some(rows)=book.get(id){for r in rows{visit(doc,book,r.source(),stack,done,depth+1)?;}}
        done.insert(id.into());
    }
    stack.remove(id);Ok(())
}
pub fn validate(doc:&Document)->Result<()>{
    let book=read(doc)?;if book.is_empty(){return Ok(());}
    if book.len()>256||!doc.required_features.iter().any(|f|f==FEATURE){return Err(bad("Native rig feature and bounded layer count required"));}
    for (id,rows) in &book{
        let comp=doc.compositions.iter().find(|c|c.layers.iter().any(|l|l.id==*id)).ok_or_else(||bad("Rig destination layer missing; remove its constraints first"))?;
        let mut scoped=doc.clone();scoped.active_composition=Some(comp.id.clone());
        valid_row(&scoped,lookup(&scoped,id)?,rows)?;
        visit(&scoped,&book,id,&mut BTreeSet::new(),&mut BTreeSet::new(),0)?;
    }
    Ok(())
}
/// Exact transitive authored witness for a protected driven transform. Includes
/// same-composition source channels/keys and native parent bindings; a source
/// edit cannot silently change a protected driven layer's world pose.
pub(crate) fn preservation_witness(doc:&Document,id:&str)->Option<serde_json::Value>{
    if !owns(doc,id){return None;}
    fn append(doc:&Document,id:&str,seen:&mut BTreeSet<String>,rows:&mut Vec<serde_json::Value>){
        if !seen.insert(id.into()){return;}
        let Some(layer)=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==id)else{return;};
        let constraints=constraints(doc,id);
        rows.push(serde_json::json!({"id":id,"objectTransform":layer.object_transform,"tracks":layer.tracks,
            "motion":layer.animation_nodes,"position":layer.position,"transform":layer.transform,
            "parent3d":mat::link(doc,id),"parent2d":crate::parenting::link(doc,id),"constraints":constraints}));
        for row in constraints{append(doc,row.source(),seen,rows);}
        if let Some(parent)=mat::link(doc,id).and_then(|p|p.parent){append(doc,&parent,seen,rows);}
        if let Some(parent)=crate::parenting::link(doc,id).and_then(|p|p.parent){append(doc,&parent,seen,rows);}
    }
    let mut rows=Vec::new();append(doc,id,&mut BTreeSet::new(),&mut rows);Some(serde_json::json!(rows))
}
pub fn assign(doc:&Document,comp:&str,layer:&str,rows:Vec<Constraint>)->Result<Document>{
    let old=doc.active_composition.clone();let mut d=doc.clone();if !d.compositions.iter().any(|c|c.id==comp){return Err(bad("Rig composition missing"));}
    d.active_composition=Some(comp.into());lookup(&d,layer)?;
    let mut book=read(&d)?;
    if rows.is_empty(){book.remove(layer);}else{valid_row(&d,lookup(&d,layer)?,&rows)?;book.insert(layer.into(),rows);}
    if book.is_empty(){d.extensions.remove(EXT);}else{
        d.extensions.insert(EXT.into(),serde_json::to_value(book).map_err(|_|bad("Invalid rig values"))?);
        crate::editor::feature(&mut d,FEATURE);
    }
    d.active_composition=old;d.validate()?;Ok(d)
}
pub fn base_transform(layer:&Layer,time:Time)->Result<Option<ObjectTransform>>{evaluate::object_transform(layer,time)}
fn local_pivot(doc:&Document,l:&Layer,pose:&ObjectTransform)->[f64;3]{
    if l.camera.is_some()||l.light.is_some(){pose.position}else{[pose.position[0]+pose.anchor[0],pose.position[1]+if mesh(doc,l){-pose.anchor[1]}else{pose.anchor[1]},pose.position[2]+pose.anchor[2]]}
}
fn world_pivot(doc:&Document,l:&Layer,t:Time)->Result<[f64;3]>{
    let pose=evaluated_transform(doc,l,t)?.ok_or_else(||bad("Rig source pose missing"))?;
    Ok(mat::point(mat::correction_without_spatial(doc,l,t)?,local_pivot(doc,l,&pose)))
}
/// Native XYZ rotation order: Rz * Ry * Rx; roll zero aims +/-Z.
fn aim(direction:[f64;3],axis:AimAxis,base:[f64;3],offset:[f64;3])->[f64;3]{
    let d=direction.map(|v|if axis==AimAxis::NegativeZ{-v}else{v});
    let n=d.iter().map(|v|v*v).sum::<f64>().sqrt();
    if n<=1e-9||!n.is_finite(){return base;}
    let pitch=-(d[1]/n).clamp(-1.,1.).asin().to_degrees();
    let yaw=if d[0].hypot(d[2])<1e-9{0.}else{d[0].atan2(d[2]).to_degrees()};
    [pitch+offset[0],yaw+offset[1],offset[2]]
}
pub fn evaluated_transform(doc:&Document,layer:&Layer,time:Time)->Result<Option<ObjectTransform>>{
    if !owns(doc,&layer.id){return base_transform(layer,time);}
    let time=layer.render_time.unwrap_or(time);
    type Key=(String,i64,i64);
    #[derive(Default)] struct Evaluation{stack:BTreeSet<Key>,cache:BTreeMap<Key,Option<ObjectTransform>>,calls:usize}
    thread_local!{static EVAL:std::cell::RefCell<Evaluation>=std::cell::RefCell::new(Evaluation::default());}
    let key=(layer.id.clone(),time.num,time.den);
    if let Some(cached)=EVAL.with(|c|c.borrow().cache.get(&key).cloned()){return Ok(cached);}
    let root=EVAL.with(|c|{let mut c=c.borrow_mut();if c.stack.len()>=32||c.calls>=1024||!c.stack.insert(key.clone()){return Err(bad("Rig evaluation cycle or budget exceeded"));}c.calls+=1;Ok(c.stack.len()==1)})?;
    let result=evaluate_inner(doc,layer,time);
    EVAL.with(|c|{let mut c=c.borrow_mut();c.stack.remove(&key);if root{*c=Evaluation::default();}else if let Ok(v)=&result{c.cache.insert(key,v.clone());}});
    result
}
fn evaluate_inner(doc:&Document,layer:&Layer,time:Time)->Result<Option<ObjectTransform>>{
    let Some(mut pose)=base_transform(layer,time)?else{return Ok(None);};
    let rows=constraints(doc,&layer.id);
    // Sample all local drivers before Look At, independent of row presentation order.
    for row in &rows{
        if let Constraint::Driven{source,source_channel,target_channel,multiplier,offset,limits}=row{
            let source=evaluated_transform(doc,lookup(doc,source)?,time)?.ok_or_else(||bad("Driver source pose missing"))?;
            let b=limits.unwrap_or_else(||target_channel.bounds());
            let value=source_channel.get(&source)*multiplier+offset;
            if !value.is_finite(){return Err(bad("Driven parameter overflow"));}
            target_channel.set(&mut pose,value.clamp(b[0],b[1]));
        }
    }
    for row in &rows{
        if let Constraint::LookAt{target,axis,rotation_offset}=row{
            let world=world_pivot(doc,lookup(doc,target)?,time)?;
            let local=mat::point(mat::inverse(mat::correction_without_spatial(doc,layer,time)?)?,world);
            let pivot=local_pivot(doc,layer,&pose);let mut d=std::array::from_fn(|i|local[i]-pivot[i]);
            if mesh(doc,layer){d[1]= -d[1];}
            pose.rotation=aim(d,*axis,pose.rotation,*rotation_offset);
        }
    }
    Ok(Some(pose))
}
