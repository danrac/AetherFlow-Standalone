//! Provisional direct spatial collection publication preparation.
//! To be wired as a separate additive TimelineBridge native member variant.
//! No renderer or document mutation occurs until the bridge is reconciled.
use crate::{document::{Document,Time},workflows::{self as wf,Workflow,TimelineBridge},parenting3d as mat,mograph_collection_transform as group};
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
pub const FEATURE:&str="workflow-native-spatial-collection.v1";
type Result<T>=std::result::Result<T,String>;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member { pub node:String,pub layer:String }
#[derive(Clone,Debug)]
pub struct Prepared { pub spatial:bool,pub members:Vec<Member>,pub transform:mat::Matrix }
// This samples exactly the authored graph branch; attachment creates no new layers.
pub fn prepare(doc:&Document,w:&Workflow,start:&str,port:&str,comp:&str,time:Time)->Result<Prepared>{
    let spatial=match port{"Object Collection"=>false,"Geometry Collection"=>true,_=>return Err("Composition accepts native Object/Geometry Collection".into())};
    let kind=if spatial{"geometry_collection"}else{"object_collection"};
    let transform_kind=if spatial{group::THREE}else{group::TWO};
    let find=|id:&str|w.nodes.iter().find(|n|n.id==id).ok_or("Missing spatial Collection node");
    let mut n=find(start)?;
    let mut transform=mat::IDENTITY;let mut chain=BTreeSet::new();
    while group::kind(n){
        if n.kind!=transform_kind||!chain.insert(n.id.as_str())||chain.len()>8{return Err("Invalid typed spatial group chain or cycle".into())}
        transform=mat::multiply(transform,group::sample(w,n,time)?);
        let wire=n.inputs.first().and_then(Option::as_ref).ok_or("Connect actual spatial Collection")?;
        if wire.port!=port{return Err("Collection Transform socket domain does not match".into())}
        n=find(&wire.node)?;
    }
    if n.kind!=kind||n.muted{return Err("Connect active matching spatial Collection".into())}
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or("Native attachment composition missing")?;
    if crate::node_graph::get_for_composition(doc,comp).is_some_and(|g|g.enabled){
        return Err("Native Collection requires ordinary Timeline compositor, not an enabled Image graph".into());
    }
    let mut layers=BTreeSet::new();let mut members=vec![];
    for wire in n.inputs.iter().flatten(){
        let node=find(&wire.node)?;
        let require=if spatial{"Geometry"}else{"Layer"};
        if node.kind!="object"||node.muted||node.item.as_deref()!=Some(comp)||node.motion_target_3d!=Some(spatial)||wire.port!=require||node.object_instances||node.object_mesh_instances||spatial&&!node.object_geometry{return Err("Collection publication requires existing same-domain native Object Layers".into())}
        let lid=node.object_layer.as_deref().ok_or("Missing native member layer")?;
        if !layers.insert(lid){return Err("An existing native layer cannot be published twice in a collection".into())}
        let l=c.layers.iter().find(|l|l.id==lid).ok_or("Missing native member layer")?;
        if l.scene_3d!=spatial||l.camera.is_some()||l.light.is_some()||matches!(l.kind.as_str(),"null"|"audio")||!l.modifiers.is_empty()||
            crate::parenting::link(doc,lid).is_some()||crate::parenting3d::link(doc,lid).is_some()||
            c.layers.iter().any(|child|crate::parenting::link(doc,&child.id).and_then(|p|p.parent).as_deref()==Some(lid)||crate::parenting3d::link(doc,&child.id).and_then(|p|p.parent).as_deref()==Some(lid)){
            return Err("Direct group publication currently requires unparented ordinary native members without child links or modifier controllers".into())
        }
        members.push(Member{node:node.id.clone(),layer:lid.into()});
    }
    if members.is_empty(){return Err("Connect at least one native Collection member".into())}
    Ok(Prepared{spatial,members,transform})
}

pub fn is_port(port:&str)->bool{matches!(port,"Object Collection"|"Geometry Collection")}
pub fn validate_attachment(doc:&Document,w:&Workflow,b:&TimelineBridge)->Result<()>{
    let prepared=prepare(doc,w,&b.source_node,&b.source_port,&b.target_composition,Time{num:0,den:1})?;
    if prepared.members!=b.native_spatial_members{return Err("Native Collection member ledger differs from authored graph; reconnect or edit membership through graph".into())}
    Ok(())
}
/// Runtime early exit without parsing the workflow on legacy documents or
/// members absent from the exact ledger. Group motion follows the composition
/// sample time, not a copied/retimed source layer's own local render time.
fn member_bridge_value<'a>(doc:&'a Document,layer:&str)->Option<&'a serde_json::Value>{
    if !doc.required_features.iter().any(|f|f==FEATURE){return None}
    let rows=doc.extensions.get(wf::TIMELINE_BRIDGES_EXT)?.get("bridges")?.as_array()?;
    rows.iter().find(|b|b.get("native_spatial_members").and_then(|v|v.as_array()).is_some_and(|ms|
        ms.iter().any(|m|m.get("layer").and_then(|v|v.as_str())==Some(layer))))
}
pub fn member(doc:&Document,layer:&str)->bool{member_bridge_value(doc,layer).is_some()}
pub fn has_2d(doc:&Document)->bool{
    doc.required_features.iter().any(|f|f==FEATURE)&&doc.extensions.get(wf::TIMELINE_BRIDGES_EXT)
        .and_then(|v|v.get("bridges")).and_then(|v|v.as_array()).is_some_and(|rows|rows.iter().any(|b|
            b.get("source_port").and_then(|v|v.as_str())==Some("Object Collection")&&b.get("target_composition").and_then(|v|v.as_str())==Some(doc.composition().id.as_str())))
}
pub fn correction(doc:&Document,layer:&str,time:Time)->crate::Result<mat::Matrix>{
    let Some(raw)=member_bridge_value(doc,layer)else{return Ok(mat::IDENTITY)};
    let fail=|message:&str|crate::error("INVALID_WORKFLOW_BRIDGE",layer,message);
    let b:TimelineBridge=serde_json::from_value(raw.clone()).map_err(|e|fail(&e.to_string()))?;
    // Use the actual owner workflow rather than compiling a duplicate scene.
    let book=wf::read_material_book(doc).map_err(|e|fail(&e))?;
    let w=book.workflows.iter().find(|w|w.id==b.workflow_id).ok_or_else(||fail("Native Collection workflow missing"))?;
    let prepared=prepare(doc,w,&b.source_node,&b.source_port,&b.target_composition,time).map_err(|e|fail(&e))?;
    if prepared.members!=b.native_spatial_members{return Err(fail("Native Collection membership changed without accepted ledger"))}
    Ok(prepared.transform)
}

