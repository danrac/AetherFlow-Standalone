//! Graph-owned native 3D primitive source. The node is authoritative; the
//! project mesh item is a single stable native evaluator input, not a baked
//! mesh, repeated duplicate or hidden timeline layer.
use crate::{document::{Document,ProjectItem,Time},editor,primitives::{Primitive,SourceSettings},workflows::{self as wf,Book,Node}};
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};
pub const FEATURE:&str="primitive-workflow-source.v1";
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Kind{Cube,Sphere,Cylinder}
impl Kind{
    pub fn name(self)->&'static str{match self{Self::Cube=>"Cube",Self::Sphere=>"Sphere",Self::Cylinder=>"Cylinder"}}
    fn code(self)->&'static str{match self{Self::Cube=>"cube",Self::Sphere=>"sphere",Self::Cylinder=>"cylinder"}}
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Spec{pub kind:Kind,pub dimensions:[f64;3],pub segments:u32,pub color:[f64;3]}
impl Default for Spec{fn default()->Self{Self{kind:Kind::Cube,dimensions:[200.;3],segments:32,color:crate::lighting::Surface::default().color}}}
impl Spec{
    pub fn check(&self)->Result<(),String>{
        if self.dimensions.iter().any(|v|!v.is_finite()||!(1.0..=10000.).contains(v))||self.color.iter().any(|v|!v.is_finite()||!(0.0..=1.).contains(v))
            ||!(8..=64).contains(&self.segments)||self.kind==Kind::Cube&&self.segments!=32{return Err("3D Primitive requires 1–10,000 scene-pixel dimensions, 8–64 round segments (cube fixed) and linear 0–1 color".into())}
        Ok(())
    }
    pub fn asset(&self,doc:&Document,id:&str,name:&str)->Result<ProjectItem,String>{
        self.check()?;
        let mut asset=ProjectItem{id:id.into(),name:name.into(),kind:"mesh".into(),size:[320.;2],color_linear:[1.;4],primitive:Some(Primitive{version:1,kind:self.kind.code().into(),segments:self.segments,geometry:None,source:None}),path:None,path_geometry:None,shape:None,duration:None};
        // Use the exact native mesh evaluator and same normalization used by
        // scene3d, including curved mesh bounds at the selected segment count.
        static EXTENTS:std::sync::OnceLock<std::sync::Mutex<BTreeMap<(Kind,u32),[f64;3]>>>=std::sync::OnceLock::new();
        let cache=EXTENTS.get_or_init(Default::default);
        let key=(self.kind,self.segments);
        let cached=cache.lock().ok().and_then(|m|m.get(&key).copied());
        let extent=if let Some(v)=cached{v}else{
            let mesh=crate::primitives::source_geometry_at(doc,&asset,Time::new(0,1).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
            for v in &mesh.0{for j in 0..3{let p=v[j]as f64;lo[j]=lo[j].min(p);hi[j]=hi[j].max(p);}}
            let radius=(0..3).map(|j|(hi[j]-lo[j])*0.5).fold(0.,f64::max);
            if !radius.is_finite()||radius<=0.{return Err("Native primitive has invalid bounds".into())}
            let unit=320.*0.32/radius;
            let value=std::array::from_fn(|j|(hi[j]-lo[j])*unit);
            if let Ok(mut m)=cache.lock(){m.insert(key,value);}value
        };
        let scale=std::array::from_fn(|j|self.dimensions[j]/extent[j]);
        let p=asset.primitive.as_mut().unwrap();p.source=Some(SourceSettings{scale,color:self.color});p.validate().map_err(|e|e.to_string())?;
        Ok(asset)
    }
}
pub fn fresh_id()->String{format!("primitive-source-{}",uuid::Uuid::new_v4())}
pub fn init(n:&mut Node){
    n.primitive_source=Some(Spec::default());n.mode="primitiveSource".into();n.item=Some(fresh_id());n.item_kind="mesh".into();n.item_name="3D Primitive".into();n.name="3D Primitive".into();
}
pub fn check_node(n:&Node)->Result<(),String>{
    if let Some(spec)=&n.primitive_source{
        spec.check()?;
        if n.kind!="object"||n.mode!="primitiveSource"||n.item_kind!="mesh"||n.item.as_ref().is_none_or(|id|!id.starts_with("primitive-source-"))||n.object_layer.is_some()||n.object_geometry||n.object_instances||n.motion_target_3d.is_some(){
            return Err("Invalid graph-owned 3D Primitive source".into());
        }
    }else if n.mode=="primitiveSource"{return Err("Missing graph-owned 3D Primitive settings".into())}
    Ok(())
}
fn owners(book:&Book)->Result<BTreeMap<String,(String,String)>,String>{
    let mut map=BTreeMap::new();
    for w in &book.workflows{for n in &w.nodes{check_node(n)?;if n.primitive_source.is_some(){
        let id=n.item.clone().ok_or("Missing primitive asset")?;
        if map.insert(id,(w.id.clone(),n.id.clone())).is_some(){return Err("A native primitive asset can have only one graph owner; duplicate its source explicitly".into())}
    }}}
    Ok(map)
}
pub fn owner(doc:&Document,id:&str)->Option<(String,String)>{owners(&wf::read(doc).ok()?).ok()?.remove(id)}
/// Reconcile actual native assets before graph lowering. No asset deletion on
/// removal: ownership detaches, referenced timeline items remain valid.
pub fn sync(doc:&mut Document,book:&Book)->Result<(),String>{
    let next=owners(book)?;
    if next.is_empty(){return Ok(())}
    let previous=owners(&wf::read(doc)?)?;
    editor::feature(doc,FEATURE);editor::feature(doc,"project-items.v1");editor::feature(doc,"native-primitives.v1");editor::feature(doc,"primitive-source-properties.v1");
    for w in &book.workflows{for n in &w.nodes{let Some(spec)=&n.primitive_source else{continue;};let id=n.item.as_deref().unwrap();
        let fresh=previous.get(id).is_none();
        if previous.get(id).is_some_and(|p|Some(p)!=next.get(id)){return Err("Primitive source ownership cannot be reassigned by changing graph identity".into())}
        let desired=spec.asset(doc,id,&format!("3D {}",spec.kind.name()))?;
        if let Some(index)=doc.assets.iter().position(|a|a.id==id){
            if fresh{return Err("3D Primitive asset identity collides with an existing project item".into())}
            let old=doc.assets[index].primitive.as_ref().ok_or("Native primitive asset type changed")?;
            if old.geometry.is_some()||doc.assets[index].kind!="mesh"{return Err("Owned primitive source is no longer a raw native mesh".into())}
            if old!=desired.primitive.as_ref().unwrap(){
                let old_color=old.source.as_ref().map(|s|s.color);
                let color=spec.color;
                doc.assets[index].primitive=desired.primitive;
                if doc.assets[index].name.starts_with("3D "){doc.assets[index].name=desired.name;}
                if old_color!=Some(color){crate::lighting::update_source_color(doc,id,color).map_err(|e|e.to_string())?;}
            }
        }else{
            if !fresh{return Err("Graph-owned 3D Primitive source is missing".into())}
            if doc.compositions.iter().any(|c|c.id==id||c.layers.iter().any(|l|l.id==id)){return Err("Primitive source identity collision".into())}
            doc.assets.push(desired);
        }
    }}
    Ok(())
}
pub fn validate(doc:&Document,book:&Book)->Result<(),String>{
    let map=owners(book)?;
    if map.is_empty(){return Ok(())}
    if !doc.required_features.iter().any(|f|f==FEATURE){return Err("Graph-owned native primitive requires primitive-workflow-source.v1".into())}
    let mut seen=BTreeSet::new();
    for w in &book.workflows{for n in &w.nodes{let Some(spec)=&n.primitive_source else{continue;};let id=n.item.as_deref().unwrap();
        if !seen.insert(id){return Err("Duplicate graph primitive owner".into())}
        let actual=doc.assets.iter().find(|a|a.id==id).ok_or("Missing graph-owned native primitive asset")?;
        let wanted=spec.asset(doc,id,"3D Primitive")?;
        if actual.kind!="mesh"||actual.primitive!=wanted.primitive||actual.size!=wanted.size||actual.path.is_some(){return Err("Edit graph-owned native primitive settings through the 3D Primitive node; native cache must match".into())}
    }}
    Ok(())
}
/// Materialize a real native 3D layer from the graph-owned source. Geometry
/// and Layer consumers use the same mesh asset and exact native dimensions.
pub fn initialize_layer(doc:&mut Document,id:&str,spec:&Spec)->Result<(),String>{
    *doc=crate::scene3d::toggle(doc,&[id.into()],true).map_err(|e|e.to_string())?;
    let c=doc.composition_mut();let position=[c.width as f64*0.5,c.height as f64*0.5,0.];
    let layer=c.layers.iter_mut().find(|l|l.id==id).ok_or("Native primitive layer missing")?;
    let pose=layer.object_transform.as_mut().ok_or("Native 3D pose missing")?;
    pose.position=position;pose.rotation=[15.,25.,0.];
    let mut surface=crate::lighting::Surface::default();surface.color=spec.color;surface.smooth=spec.kind!=Kind::Cube;
    let light=crate::lighting::light(doc);crate::lighting::set(doc,id,surface,light).map_err(|e|e.to_string())?;
    Ok(())
}
