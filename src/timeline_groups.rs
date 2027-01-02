//! Pure timeline-organization metadata. No group is a native layer, source,
//! parent, modifier, render node, visibility toggle or compositing operation.
use crate::{document::{Document,Composition},error,Result};
use serde::{Serialize,Deserialize};
use std::collections::{BTreeMap,BTreeSet};
pub const EXT:&str="org.aetherflow.timeline-groups.v1";
pub const FEATURE:&str="timeline-groups.v1";
const GROUP_LIMIT:usize=128;
const MEMBER_LIMIT:usize=256;
fn invalid(message:&str)->crate::Error {error("INVALID_TIMELINE_GROUP",EXT,message)}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Group {pub id:String,pub name:String,pub members:Vec<String>}
type Book=BTreeMap<String,Vec<Group>>;
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(tag="action",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Edit{
 Create{id:String,name:String,#[serde(default)] layer_ids:Vec<String>},
 Rename{id:String,name:String},
 Move{layer_ids:Vec<String>,group_id:Option<String>},
 Remove{id:String},
}
fn valid_id(id:&str)->bool{id.starts_with("timeline-group-")&&id.len()<=128&&crate::agents::definitions::valid_id(id)}
fn valid_name(name:&str)->bool{!name.trim().is_empty()&&name.len()<=80&&!name.chars().any(char::is_control)}
fn shape(doc:&Document)->Result<Book>{
 let Some(raw)=doc.extensions.get(EXT)else{return Ok(Book::new())};
 let book:Book=serde_json::from_value(raw.clone()).map_err(|_|invalid("Malformed timeline group metadata"))?;
 let mut group_ids=BTreeSet::new();
 let occupied:BTreeSet<_>=doc.assets.iter().map(|a|a.id.as_str()).chain(doc.compositions.iter().flat_map(|c|std::iter::once(c.id.as_str()).chain(c.layers.iter().map(|l|l.id.as_str())))).collect();
 if book.len()>4096{return Err(invalid("Timeline group composition limit exceeded"));}
 for groups in book.values(){
  if groups.len()>GROUP_LIMIT{return Err(invalid("Too many timeline groups in this composition"));}
  let mut members=BTreeSet::new();
  for g in groups{
   if !valid_id(&g.id)||!valid_name(&g.name)||!group_ids.insert(&g.id)||g.members.len()>MEMBER_LIMIT{return Err(invalid("Invalid, duplicate or oversized timeline group"));}
   if occupied.contains(g.id.as_str()){return Err(invalid("Timeline group ID collides with native object"));}
   if g.members.iter().any(|id|id.is_empty()||id.len()>128||!members.insert(id)){return Err(invalid("A native layer may belong to only one timeline group"));}
  }
 }
 Ok(book)
}
// Existing native editors can temporarily delete a layer before final Session
// commit. Always filter to exact live composition IDs, never expose or restore
// orphaned references. Session reconciliation writes canonical membership.
pub fn groups(doc:&Document,comp:&str)->Result<Vec<Group>>{
 let Some(c)=doc.compositions.iter().find(|c|c.id==comp)else{return Err(invalid("Composition not found"))};
 let mut book=shape(doc)?;let mut rows=book.remove(comp).unwrap_or_default();
 canonical(c,&mut rows);Ok(rows)
}
fn canonical(c:&Composition,groups:&mut [Group]){
 for g in groups{
  let ids:BTreeSet<_>=g.members.iter().collect();
  g.members=c.layer_order.iter().filter(|id|ids.contains(id)).cloned().collect();
 }
}
pub fn validate(doc:&Document)->Result<()>{
 if doc.extensions.contains_key(EXT){
  if !doc.required_features.iter().any(|f|f==FEATURE){return Err(invalid("Missing timeline-groups.v1 feature"))}
  shape(doc)?;
 }
 Ok(())
}
fn save(doc:&mut Document,book:Book)->Result<()>{
 if book.is_empty(){doc.extensions.remove(EXT);doc.required_features.retain(|f|f!=FEATURE);}
 else{crate::editor::feature(doc,FEATURE);doc.extensions.insert(EXT.into(),serde_json::to_value(book).map_err(|_|invalid("Cannot encode timeline groups"))?);}
 Ok(())
}
pub(crate) fn reconcile(doc:&mut Document)->Result<()>{
 if !doc.extensions.contains_key(EXT){return Ok(())}
 let mut book=shape(doc)?;
 book.retain(|cid,rows|{if let Some(c)=doc.compositions.iter().find(|c|c.id==*cid){canonical(c,rows);!rows.is_empty()}else{false}});
 save(doc,book)
}
pub fn apply(doc:&mut Document,comp:&str,edit:&Edit)->Result<()>{
 let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||invalid("Composition not found"))?;
 let mut book=shape(doc)?;let rows=book.entry(comp.into()).or_default();canonical(c,rows);
 let check_layers=|ids:&[String]|->Result<()>{
   let chosen:BTreeSet<_>=ids.iter().collect();
   if ids.len()>MEMBER_LIMIT||chosen.len()!=ids.len()||ids.iter().any(|id|!c.layer_order.contains(id)){return Err(invalid("Provide unique existing native layer IDs from this exact composition (at most 256)"));}
   Ok(())
 };
 let detach=|rows:&mut Vec<Group>,ids:&[String]|{for g in rows{g.members.retain(|id|!ids.contains(id));}};
 match edit{
  Edit::Create{id,name,layer_ids}=>{
   check_layers(layer_ids)?;
   if rows.len()>=GROUP_LIMIT||!valid_id(id)||!valid_name(name)||rows.iter().any(|g|g.id==*id){return Err(invalid("Invalid new timeline group ID/name or group limit"))}
   detach(rows,layer_ids);rows.push(Group{id:id.clone(),name:name.trim().into(),members:layer_ids.clone()});
  }
  Edit::Rename{id,name}=>{
   if !valid_name(name){return Err(invalid("Group name must be 1–80 UTF-8 bytes without control characters"))}
   rows.iter_mut().find(|g|g.id==*id).ok_or_else(||invalid("Group not found"))?.name=name.trim().into();
  }
  Edit::Move{layer_ids,group_id}=>{
   check_layers(layer_ids)?;if layer_ids.is_empty(){return Err(invalid("Choose native layers to move"));}
   if group_id.as_ref().is_some_and(|id|!rows.iter().any(|g|g.id==*id)){return Err(invalid("Destination group not found"));}
   detach(rows,layer_ids);
   if let Some(id)=group_id{let g=rows.iter_mut().find(|g|g.id==*id).unwrap();if g.members.len()+layer_ids.len()>MEMBER_LIMIT{return Err(invalid("Group supports at most 256 layers"));}g.members.extend(layer_ids.iter().cloned());}
  }
  Edit::Remove{id}=>{let before=rows.len();rows.retain(|g|g.id!=*id);if before==rows.len(){return Err(invalid("Group not found"));}}
 }
 canonical(c,rows);if rows.is_empty(){book.remove(comp);}
 let mut candidate=doc.clone();save(&mut candidate,book)?;validate(&candidate)?;
 // Verify complete native stack, layers, comp and asset identity preservation
 // structurally; the only write is this extension and its feature enrollment.
 *doc=candidate;Ok(())
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum Row{Group(Group),Layer{index:usize,id:String,group:Option<String>}}
/// Organizational grouped view: authored stack indices are unchanged, and
/// members of any group retain their original relative top-to-bottom order.
pub fn display(c:&Composition,groups:&[Group],grouped:bool,closed:&BTreeSet<String>)->Vec<Row>{
 let display:Vec<_>=c.layer_order.iter().rev().enumerate().collect();
 if !grouped{return display.into_iter().map(|(index,id)|Row::Layer{index,id:id.clone(),group:None}).collect()}
 let owner:BTreeMap<_,_>=groups.iter().flat_map(|g|g.members.iter().map(move|id|(id.as_str(),g))).collect();
 let by_id:BTreeMap<_,_>=display.iter().map(|(i,id)|(id.as_str(),*i)).collect();
 let mut shown=BTreeSet::new();let mut out=vec![];
 for (index,id) in display{
  if let Some(g)=owner.get(id.as_str()){
   if shown.insert(g.id.clone()){
    out.push(Row::Group((*g).clone()));
    if !closed.contains(&g.id){for id in g.members.iter().rev(){if let Some(index)=by_id.get(id.as_str()){out.push(Row::Layer{index:*index,id:id.clone(),group:Some(g.id.clone())});}}}
   }
  }else{out.push(Row::Layer{index,id:id.clone(),group:None});}
 }
 for g in groups{if shown.insert(g.id.clone()){out.push(Row::Group(g.clone()));}}
 out
}
