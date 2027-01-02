//! Native typed collection admission and per-occurrence source selection.
//! First scope: existing rigid raw native primitive Object Layers and opaque
//! scalar Material providers; no generated clones or ignored material maps.
use crate::{document::{Document,Layer,Time},workflows::{self as wf,Book,Node,Workflow},lighting::Surface};
use serde::{Serialize,Deserialize};
use std::collections::BTreeSet;
pub const FEATURE:&str="mograph-instance-collections.v1";
pub const MAPPED_FEATURE:&str="mograph-mapped-material-collections.v1";
pub const EMISSION_COLLECTION_FEATURE:&str="mograph-emission-mask-collections.v1";
pub const EXPANDED_FEATURE:&str="mograph-expanded-collection-sockets.v1";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Selection { Sequential, #[default] Random }
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seeds {
    pub geometry:u32,pub material:u32,
    #[serde(default)] pub geometry_selection:Selection,
    #[serde(default)] pub material_selection:Selection,
}
type Result<T>=std::result::Result<T,String>;
pub fn collection(n:&Node)->bool{matches!(n.kind.as_str(),"geometry_collection"|"material_collection"|"object_collection")}
pub fn resize(n:&mut Node,count:usize)->Result<()>{
    if !collection(n)||!(4..=8).contains(&count){return Err("Collection sockets accept 4–8 entries".into())}
    if count<n.inputs.len()&&n.inputs[count..].iter().any(Option::is_some){
        return Err("Disconnect occupied Collection sockets before reducing size".into())
    }
    n.inputs.resize(count,None);Ok(())
}
pub fn uses_expanded(n:&Node)->bool{collection(n)&&n.inputs.len()>4}
pub fn expose(n:&mut Node,enable:bool)->Result<()>{
    if !crate::mograph_instance_2d::is_instance(n){return Err("Collections require native Instance".into())}
    if enable==n.collection_seeds.is_some(){return Ok(())}
    let count=if crate::mograph_instance_2d::is_node(n){1}else{2};
    if enable {n.collection_seeds=Some(Seeds::default());n.inputs.extend(std::iter::repeat_n(None,count));}
    else{let i=n.inputs.len().checked_sub(count).ok_or("Collection socket missing")?;if n.inputs[i..].iter().any(Option::is_some){return Err("Disconnect collection wires first".into())}n.inputs.truncate(i);n.collection_seeds=None;}
    Ok(())
}
fn entries<'a>(w:&'a Workflow,n:&Node,port:&str,kind:&str,time:Time)->Result<(Vec<&'a Node>,crate::parenting3d::Matrix)>{
    use crate::{mograph_collection_transform as group,parenting3d as mat};
    let mut transform=mat::IDENTITY;
    let Some(i)=wf::inputs(n).iter().position(|p|*p==port)else{return Ok((vec![],transform))};
    let Some(link)=n.inputs.get(i).and_then(Option::as_ref)else{return Ok((vec![],transform))};
    let mut bucket=w.nodes.iter().find(|p|p.id==link.node).ok_or("Missing typed Collection")?;
    let mut chain=BTreeSet::new();
    while group::kind(bucket){
        if !matches!((kind,bucket.kind.as_str()),("geometry_collection",group::THREE)|("object_collection",group::TWO))||!chain.insert(bucket.id.as_str())||chain.len()>8{
            return Err("Invalid/cyclic spatial Collection Transform chain (at most eight)".into())
        }
        transform=mat::multiply(transform,group::sample(w,bucket,time)?);
        let prior=bucket.inputs.first().and_then(Option::as_ref).ok_or("Connect the actual Collection into Transform Collection")?;
        bucket=w.nodes.iter().find(|p|p.id==prior.node).ok_or("Missing Collection upstream")?;
    }
    if bucket.kind!=kind||bucket.muted{return Err("Missing active typed Collection".into())}
    let mut seen=BTreeSet::new();let mut result=vec![];
    for link in bucket.inputs.iter().flatten(){
        let p=w.nodes.iter().find(|p|p.id==link.node&&(!p.muted||crate::modeling_nodes::live_cube_node(p)&&wf::manual_availability(p)==wf::ManualAvailability::Bypass)).ok_or("Missing active Collection provider")?;
        if !seen.insert(p.id.as_str()){return Err("Duplicate Collection provider".into())}
        result.push(p);
    }
    if result.is_empty(){return Err("Connect at least one native Collection entry".into())}
    Ok((result,transform))
}
/// A collection can create a controller without an extra prototype cable.
/// The first active authored provider establishes the native anchor only on
/// initial binding. Once owned, placement origin remains that native source.
pub(crate) fn first_provider<'a>(w:&'a Workflow,n:&Node,spatial:bool)->Result<Option<&'a Node>>{
    let (entries,_)=entries(w,n,if spatial{"Geometry Collection"}else{"Object Collection"},
        if spatial{"geometry_collection"}else{"object_collection"},Time::new(0,1).map_err(|e|e.to_string())?)?;
    Ok(entries.first().copied())
}
pub struct Resolved<'a>{pub geometry_seed:u32,pub material_seed:u32,pub geometry_selection:Selection,pub material_selection:Selection,
    pub transform:crate::parenting3d::Matrix,pub geometry:Vec<(String,&'a Layer)>,pub geometry_assets:Vec<Option<&'a str>>,pub materials:Vec<(String,Surface)>}
impl<'a> Resolved<'a>{
    pub fn geometry_choice(&self,identity:&str,ordinal:usize)->Option<(&'a Layer,Option<&'a str>)>{
        let index=if self.geometry_selection==Selection::Sequential{ordinal.checked_rem(self.geometry.len())?}
        else{
            let ids=self.geometry.iter().map(|(id,_)|id.as_str()).collect::<Vec<_>>();
            let p=crate::mograph_collection_choice::choose(crate::mograph_collection_choice::Domain::Geometry,self.geometry_seed as u64,identity,&ids)?;
            self.geometry.iter().position(|(id,_)|id==p)?
        };
        Some((self.geometry.get(index)?.1,*self.geometry_assets.get(index)?))
    }
    pub fn source(&self,identity:&str,ordinal:usize)->Option<&'a Layer>{self.geometry_choice(identity,ordinal).map(|(l,_)|l)}
    pub fn material_choice(&self,identity:&str,ordinal:usize)->Option<(&str,Surface)>{
        if self.material_selection==Selection::Sequential{return self.materials.get(ordinal.checked_rem(self.materials.len())?).map(|(id,s)|(id.as_str(),s.clone()))}
        let ids=self.materials.iter().map(|(id,_)|id.as_str()).collect::<Vec<_>>();
        let p=crate::mograph_collection_choice::choose(crate::mograph_collection_choice::Domain::Material,self.material_seed as u64,identity,&ids)?;
        self.materials.iter().find(|(id,_)|id==p).map(|(id,s)|(id.as_str(),s.clone()))
    }
    pub fn material(&self,identity:&str,ordinal:usize)->Option<Surface>{self.material_choice(identity,ordinal).map(|(_,s)|s)}
}
fn mapped_supported(s:&Surface)->bool{
    (crate::geometry_material::instance_whole_supported(s)||crate::lighting::emission_mask(s)&&crate::lighting::emission_mask_compatible(s))&&s.subsurface==0.&&s.transmission==0.&&s.transmission_roughness==0.
        &&!s.maps.has_height_displacement()&&s.maps.displacement==0.&&s.object_field.is_none()
}
pub(crate) fn enroll_mapped(doc:&mut Document,b:&Book)->Result<()>{
    let mut used=false;let mut emission=false;
    let time=Time::new(0,1).map_err(|e|e.to_string())?;
    for w in &b.workflows{for n in &w.nodes{
        if !crate::mograph_instance_source::is_node(n)||n.collection_seeds.is_none(){continue}
        let (providers,_)=entries(w,n,"Material Collection","material_collection",time)?;
        for p in providers{
            if p.kind!="material"{return Err("Material Collection requires Material nodes".into())}
            let s=wf::material_surface(doc,w,p)?;
            if !crate::face_materials::scalar(&s){
                if !mapped_supported(&s){return Err("Unsupported Material Collection mapped provider".into())}
                used=true;emission|=crate::lighting::emission_mask(&s);
            }
        }
    }}
    if used{crate::editor::feature(doc,MAPPED_FEATURE)}
    if emission{crate::editor::feature(doc,EMISSION_COLLECTION_FEATURE)}
    Ok(())
}
fn resolve<'a>(doc:&'a Document,w:&Workflow,n:&Node,time:Time)->Result<Option<Resolved<'a>>>{
    let Some(seeds)=&n.collection_seeds else{return Ok(None)};
    if crate::mograph_instance_2d::is_node(n){return resolve_2d(doc,w,n,seeds,time)}
    if !crate::mograph_instance_source::is_node(n){return Err("Collection seeds require native Instance".into())}
    let (ge,transform)=entries(w,n,"Geometry Collection","geometry_collection",time)?;
    let (ma,_)=entries(w,n,"Material Collection","material_collection",time)?;
    if ge.is_empty()&&ma.is_empty(){return Ok(None)}
    let owner=n.object_layer.as_deref().ok_or("Connect native anchor Geometry before collection")?;
    let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).ok_or("Collection owner composition missing")?;
    let l=c.layers.iter().find(|l|l.id==owner).ok_or("Missing Collection owner")?;
    let Some(crate::mograph::Source::Mesh(anchor))=crate::mograph::source(l)else{return Err("Collection requires a native anchor mesh".into())};
    if crate::mograph_geometry::override_item(doc,owner).is_some()||crate::geometry_material::instance_material_ids(doc,owner).is_some(){return Err("Detach independent modeled or Set Material override before using Collections".into())}
    if n.inputs.first().and_then(Option::as_ref).is_some_and(|v|w.nodes.iter().find(|p|p.id==v.node).is_none_or(|p|p.kind!="object")){return Err("Collection Instance anchor must be direct native Object Layer Geometry".into())}
    let rigid=|id:&str|->Result<&'a Layer>{
        let src=crate::mograph3d::mesh(doc,c,id).ok_or("Collection requires existing native rigid Object Layers")?;
        let primitive=src.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).and_then(|a|a.primitive.as_ref());
        if primitive.is_none()||!src.tracks.is_empty()||!src.animation_nodes.is_empty()||!src.expressions.is_empty()||src.opacity!=1.
            ||!crate::face_materials::slots(doc,id).is_empty()||!crate::face_materials::profile_slots(doc,id).is_empty()
            ||crate::lighting::authored_surface(doc,id).is_some_and(|s|!crate::face_materials::scalar(&s)){
            return Err("Collection source layers require static rigid native meshes, opaque scalar source materials, and no regional assignments".into())
        }
        Ok(src)
    };
    let anchor_layer=rigid(anchor)?;
    if ge.is_empty()&&anchor_layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).and_then(|a|a.primitive.as_ref()).is_some_and(|p|p.geometry.is_some()){
        return Err("A Material-only Collection needs raw native anchor geometry; use an explicit Geometry Collection for modeled source".into())
    }
    let mut geometry=vec![];let mut geometry_assets=vec![];
    for p in ge{
        let(root,_)=crate::mograph_collection_geometry::root(w,p)?;
        if root.item.as_ref()!=n.item.as_ref(){return Err("Geometry Collection requires the same-composition native root layer".into())}
        let (src,base)=crate::mograph_collection_geometry::layer(doc,w,p)?;
        rigid(&src.id)?;
        let item=doc.assets.iter().find(|a|a.id==base&&a.primitive.is_some()).ok_or("Geometry Collection native base mesh missing")?;
        // A genuine attached derived item or a certified native modeled
        // provider is distinguishable from its original raw Geometry socket.
        if item.primitive.as_ref().is_some_and(|v|v.geometry.is_some())&&!crate::modeling_nodes::live_cube_node(p){
            return Err("Connect the actual supported Cube modeling branch into Geometry Collection; arbitrary pre-derived source asset admission is separate".into())
        }
        geometry_assets.push(crate::mograph_collection_geometry::asset(doc,w,p,src,&base)?);
        geometry.push((format!("{}:{}",w.id,p.id),src));
    }
    let mut materials=vec![];
    for p in ma{
        if p.kind!="material"{return Err("Material Collection requires actual Material nodes".into())}
        let s=wf::material_surface(doc,w,p)?;
        if !crate::face_materials::scalar(&s){
            if !mapped_supported(&s){return Err("Material Collection admits opaque scalar or certified opaque UV/triplanar maps; SSS, transmission and geometric Height remain outside this tier".into())}
            if !doc.required_features.iter().any(|f|f==MAPPED_FEATURE){return Err("Mapped Material Collection requires its declared feature marker".into())}
            if crate::lighting::emission_mask(&s)&&!doc.required_features.iter().any(|f|f==EMISSION_COLLECTION_FEATURE){return Err("Emission Mask Collection requires its declared feature marker".into())}
        }
        materials.push((format!("{}:{}",w.id,p.id),s));
    }
    Ok(Some(Resolved{geometry_seed:seeds.geometry,material_seed:seeds.material,geometry_selection:seeds.geometry_selection,material_selection:seeds.material_selection,transform,geometry,geometry_assets,materials}))
}
fn resolve_2d<'a>(doc:&'a Document,w:&Workflow,n:&Node,seeds:&Seeds,time:Time)->Result<Option<Resolved<'a>>>{
    let (entries,transform)=entries(w,n,"Object Collection","object_collection",time)?;
    if entries.is_empty(){return Ok(None)}
    let cid=n.item.as_deref().ok_or("Connect the native 2D anchor before Object Collection")?;
    let c=doc.compositions.iter().find(|c|c.id==cid).ok_or("Missing 2D Collection composition")?;
    let own=c.layers.iter().find(|l|Some(&l.id)==n.object_layer.as_ref()).ok_or("Missing 2D Collection controller")?;
    let mut geometry=vec![];
    for p in entries{
        if p.kind!="object"||p.object_layer.is_none()||p.motion_target_3d!=Some(false)||p.item.as_deref()!=Some(cid){
            return Err("Object Collection requires existing same-composition 2D Object Layer outputs".into())
        }
        let id=p.object_layer.as_deref().unwrap();
        let layer=c.layers.iter().find(|l|l.id==id).ok_or("Missing 2D Collection source")?;
        crate::mograph::content(doc,c,&crate::mograph::Source::Layer(id.into())).map_err(|e|e.to_string())?;
        if layer.source.as_ref().is_some_and(|id|doc.compositions.iter().any(|c|c.id==*id))
          || layer.effects.len()+own.effects.len()>16||crate::parenting::link(doc,id).is_some(){
            return Err("Object Collection supports native unparented 2D artwork with combined effect stack at most 16; nested compositions pending".into())
        }
        geometry.push((format!("{}:{}",w.id,p.id),layer));
    }
    Ok(Some(Resolved{geometry_seed:seeds.geometry,material_seed:0,geometry_selection:seeds.geometry_selection,material_selection:Selection::Sequential,transform,geometry_assets:vec![None;geometry.len()],geometry,materials:vec![]}))
}
pub fn validate(doc:&Document,b:&Book)->Result<()>{
    for w in &b.workflows{for n in &w.nodes{
        if crate::mograph_collection_transform::kind(n)&&!doc.required_features.iter().any(|f|f==crate::mograph_collection_transform::FEATURE){return Err("Missing spatial Collection Transform feature".into())}
        if collection(n)||n.collection_seeds.is_some(){
            if uses_expanded(n)&&!doc.required_features.iter().any(|f|f==EXPANDED_FEATURE){return Err("Expanded Collection sockets require their feature marker".into())}
            if !doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing native Collection feature".into())}
            resolve(doc,w,n,Time::new(0,1).map_err(|e|e.to_string())?)?;
        }
    }}
    Ok(())
}
pub fn owner<'a>(doc:&'a Document,owner:&str,time:Time)->crate::Result<Option<Resolved<'a>>>{
    if !doc.required_features.iter().any(|f|f==FEATURE){return Ok(None)}
    let b=wf::read_material_book(doc).map_err(|e|crate::error("INVALID_COLLECTION",owner,&e))?;
    for w in &b.workflows{for n in &w.nodes{if n.object_layer.as_deref()==Some(owner)&&n.collection_seeds.is_some(){return resolve(doc,w,n,time).map_err(|e|crate::error("INVALID_COLLECTION",owner,&e))}}}
    Ok(None)
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::{editor,primitives};
 fn add(w:&mut Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
 fn node<'a>(w:&'a mut Workflow,id:&str)->&'a mut Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
 fn edge(d:&Document,w:&mut Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
 fn fixture()->(Document,Vec<String>){
    let(d,a)=primitives::add(&editor::blank(),"cube").unwrap();
    let(mut d,b)=primitives::add(&d,"sphere").unwrap();
    let mut w=wf::new_workflow("typed-collections","Native Instance Collections");
    let mut sources=vec![];
    for id in [&a,&b]{
        let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();
        wf::bind_object_layer(&d,&mut n,Some(id)).unwrap();sources.push(n.id.clone());w.nodes.push(n);
    }
    let geo=add(&mut w,"geometry_collection");let mat=add(&mut w,"material_collection");
    for i in 0..2{
        edge(&d,&mut w,&geo,i,&sources[i],"Geometry");
        let m=add(&mut w,"material");let s=node(&mut w,&m).material.as_mut().unwrap();
        s.enabled=true;s.color=if i==0{[1.,0.,0.]}else{[0.,1.,0.]};
        edge(&d,&mut w,&mat,i,&m,"Material");
    }
    let mut ids=vec![];
    for seed in [123,456]{
        let inst=add(&mut w,"instance_source");
        expose(node(&mut w,&inst),true).unwrap();
        node(&mut w,&inst).collection_seeds=Some(Seeds{geometry:seed,material:seed+1,..Default::default()});
        let i=wf::inputs(node(&mut w,&inst)).iter().position(|p|*p=="Geometry Collection").unwrap();
        edge(&d,&mut w,&inst,i,&geo,"Geometry Collection");
        edge(&d,&mut w,&inst,i+1,&mat,"Material Collection");ids.push(inst);
    }
    wf::store(&mut d,&Book{version:1,workflows:vec![w]}).unwrap();
    let w=wf::read(&d).unwrap().workflows.remove(0);
    let owners=ids.iter().map(|id|w.nodes.iter().find(|n|n.id==*id).unwrap().object_layer.clone().unwrap()).collect::<Vec<_>>();
    for owner in &owners{d.composition_mut().layers.iter_mut().find(|l|l.id==*owner).unwrap().modifiers[1].copies=24;}
    d.validate().unwrap();
    (d,owners)
 }
 #[test]
 fn typed_collections_actual_native_draws_and_reopen(){
    let(d,owners)=fixture();let t=Time::new(0,1).unwrap();
    fn choices(d:&Document,owner:&str,t:Time)->Vec<(String,String,[f64;3])>{
        let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
        crate::mograph3d::draws(d,&[l],t,&||false).unwrap().into_iter().map(|draw|
            (draw.id().to_owned(),draw.layer.id.clone(),draw.collection_material.unwrap().color)).collect()
    }
    let a=choices(&d,&owners[0],t);let b=choices(&d,&owners[1],t);
    assert_eq!(a.len(),24);assert_eq!(b.len(),24);
    assert_eq!(a.iter().map(|r|&r.1).collect::<BTreeSet<_>>().len(),2);
    assert!(a.iter().any(|r|r.2==[1.,0.,0.]));assert!(a.iter().any(|r|r.2==[0.,1.,0.]));
    assert_ne!(a.iter().map(|r|&r.1).collect::<Vec<_>>(),b.iter().map(|r|&r.1).collect::<Vec<_>>());
    assert_eq!(a,choices(&d,&owners[0],Time::new(1,2).unwrap()));
    let reopened=Document::parse(&d.serialize().unwrap()).unwrap();
    assert_eq!(a,choices(&reopened,&owners[0],t));
    let mut reordered=d.clone();let mut book=wf::read(&reordered).unwrap();
    for n in &mut book.workflows[0].nodes{if collection(n){n.inputs.swap(0,1);}}
    wf::store(&mut reordered,&book).unwrap();reordered.validate().unwrap();
    assert_eq!(a,choices(&reordered,&owners[0],t));
 }
 #[test]
 fn sequential_2d_object_collection_expands_actual_native_sources(){
    let mut d=editor::demo();
    let colors=d.composition().layers.iter().map(|l|(l.id.clone(),l.color_linear)).collect::<std::collections::BTreeMap<_,_>>();
    let mut w=wf::new_workflow("typed-2d-collections","Native 2D Object Collections");
    let mut sources=vec![];
    for id in ["solid-blue","solid-red"]{
        let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();
        wf::bind_object_layer(&d,&mut n,Some(id)).unwrap();sources.push(n.id.clone());w.nodes.push(n);
    }
    let bucket=add(&mut w,"object_collection");
    edge(&d,&mut w,&bucket,0,&sources[0],"Layer");edge(&d,&mut w,&bucket,1,&sources[1],"Layer");
    let inst=add(&mut w,"instance_source");crate::mograph_instance_2d::set_domain(node(&mut w,&inst),false).unwrap();
    expose(node(&mut w,&inst),true).unwrap();
    node(&mut w,&inst).collection_seeds.as_mut().unwrap().geometry_selection=Selection::Sequential;
    edge(&d,&mut w,&inst,1,&bucket,"Object Collection");
    wf::store(&mut d,&Book{version:1,workflows:vec![w]}).unwrap();
    let w=wf::read(&d).unwrap().workflows.remove(0);let owner=w.nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=6;
    d.validate().unwrap();let t=Time::new(0,1).unwrap();
    let(expanded,provenance)=crate::modifiers::expand_with_provenance(&d,t).unwrap();
    let ids=&provenance[&owner];assert_eq!(ids.len(),6);
    for(i,id)in ids.iter().enumerate(){
        let l=expanded.composition().layers.iter().find(|l|l.id==*id).unwrap();
        assert_eq!(l.color_linear,colors[if i%2==0{"solid-blue"}else{"solid-red"}]);
    }
    let reopened=Document::parse(&d.serialize().unwrap()).unwrap();
    let(_,repeated)=crate::modifiers::expand_with_provenance(&reopened,t).unwrap();
    assert_eq!(ids,&repeated[&owner]);
 }

 #[test]
 fn animated_shared_geometry_collection_preserves_choice_and_native_frames(){
    let(mut d,owners)=fixture();let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
    let geo=w.nodes.iter().find(|n|n.kind=="geometry_collection").unwrap().id.clone();
    let group=add(w,crate::mograph_collection_transform::THREE);
    edge(&d,w,&group,0,&geo,"Geometry Collection");
    let motion=add(w,"animation_linear");
    let m=node(w,&motion).motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=30.;
    edge(&d,w,&group,1,&motion,"Motion");
    let g=node(w,&group).collection_spatial_transform.as_mut().unwrap();g.scale=[2.,1.,1.];
    let consumers=w.nodes.iter().filter(|n|crate::mograph_instance_source::is_node(n)).map(|n|n.id.clone()).collect::<Vec<_>>();
    for id in consumers{
        let i=wf::inputs(node(w,&id)).iter().position(|p|*p=="Geometry Collection").unwrap();
        edge(&d,w,&id,i,&group,"Geometry Collection");
    }
    wf::store(&mut d,&book).unwrap();d.validate().unwrap();
    let draws=|t:Time|{
        let layers=owners.iter().map(|id|d.composition().layers.iter().find(|l|l.id==*id).unwrap()).collect::<Vec<_>>();
        crate::mograph3d::draws(&d,&layers,t,&||false).unwrap().into_iter().map(|draw|
            (draw.id().to_owned(),draw.layer.id.clone(),draw.placement.unwrap().world)).collect::<Vec<_>>()
    };
    let a=draws(Time::new(0,1).unwrap());let b=draws(Time::new(1,1).unwrap());
    assert_eq!(a.len(),b.len());assert!(!a.is_empty());
    for (a,b) in a.iter().zip(&b){
        assert_eq!((&a.0,&a.1),(&b.0,&b.1));assert!((b.2[3]-a.2[3]-30.).abs()<1e-8);assert_eq!(a.2[0],2.);
    }
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 }

}
