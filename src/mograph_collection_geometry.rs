//! Actual modeled Geometry Collection providers share a private native mesh
//! recipe cache by stable workflow/node identity, not per consumer or copy.
use crate::{document::{Document,Layer,Time},geometry::{self,Geometry},modeling_nodes,workflows::{self as wf,Book,Node,Workflow}};
use serde::{Serialize,Deserialize};
use std::collections::BTreeSet;
pub const FEATURE:&str="mograph-modeled-geometry-collections.v1";
pub const EXT:&str="org.aetherflow.mograph-collection-geometry";
type Result<T>=std::result::Result<T,String>;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding{workflow:String,node:String,composition:String,source_layer:String,base:String,asset:String,cache:Option<String>,active:bool}
fn bindings(doc:&Document)->Result<Vec<Binding>>{
    doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))
}
/// Actual root Object Layer for a supported native unary modeling branch.
pub(crate) fn root<'a>(w:&'a Workflow,provider:&'a Node)->Result<(&'a Node,Vec<&'a Node>)>{
    let mut current=provider;let mut nodes=vec![];let mut seen=BTreeSet::new();
    while modeling_nodes::live_cube_node(current){
        if !seen.insert(current.id.as_str())||nodes.len()>=16{return Err("Geometry Collection modeling chain contains a cycle or exceeds 16 steps".into())}
        nodes.push(current);
        let link=current.inputs.first().and_then(Option::as_ref).ok_or("Connect actual Geometry before Collection modeling provider")?;
        if link.port!="Geometry"{return Err("Modeled collection provider needs native Geometry".into())}
        current=w.nodes.iter().find(|n|n.id==link.node).ok_or("Missing native Collection modeling source")?;
    }
    if current.kind!="object"||!current.object_geometry||current.muted{return Err("Geometry Collection requires an actual native 3D Object Layer root".into())}
    Ok((current,nodes))
}
pub(crate) fn layer<'a>(doc:&'a Document,w:&Workflow,provider:&Node)->Result<(&'a Layer,String)>{
    let(root,_)=root(w,provider)?;
    let c=doc.compositions.iter().find(|c|Some(&c.id)==root.item.as_ref()).ok_or("Missing Collection source composition")?;
    let id=root.object_layer.as_deref().ok_or("Missing actual Collection source layer")?;
    let l=crate::mograph3d::mesh(doc,c,id).ok_or("Collection requires actual rigid native Object Layer")?;
    let base=modeling_nodes::object_geometry_source(doc,w,root)?;
    Ok((l,base))
}
fn plan(doc:&Document,w:&Workflow,p:&Node)->Result<(Binding,Option<Geometry>)>{
    let(root,nodes)=root(w,p)?;let(layer,base)=layer(doc,w,p)?;
    let composition=root.item.clone().ok_or("Missing Collection source composition")?;
    let actual_item=doc.assets.iter().find(|a|a.id==base&&a.primitive.is_some()).ok_or("Collection requires a native mesh asset")?;
    let g=if nodes.is_empty(){None}else{
        let recipe=modeling_nodes::live_cube_recipe(doc,&base,layer.size,w,&root.id,nodes)?;
        if matches!(&recipe,Geometry::Cube{steps,..}if steps.is_empty()){None}else{Some(recipe)}
    };
    let mut asset=actual_item.id.clone();
    if let Some(g)=g.as_ref(){
        if let Some(id)=layer.source.as_ref().filter(|id|doc.assets.iter().find(|a|a.id==**id).and_then(geometry::recipe)==Some(g)){asset=id.clone()}else{asset.clear();}
    }
    Ok((Binding{workflow:w.id.clone(),node:p.id.clone(),composition,source_layer:layer.id.clone(),base,asset,cache:None,active:true},g))
}
fn wanted(doc:&Document,b:&Book)->Result<Vec<(Binding,Option<Geometry>)>>{
    let mut seen=BTreeSet::new();let mut out=vec![];
    for w in &b.workflows{for bucket in w.nodes.iter().filter(|n|n.kind=="geometry_collection"){
        for wire in bucket.inputs.iter().flatten(){
            let p=w.nodes.iter().find(|n|n.id==wire.node).ok_or("Missing Collection Geometry provider")?;
            if !modeling_nodes::live_cube_node(p){continue}
            if seen.insert((w.id.as_str(),p.id.as_str())){out.push(plan(doc,w,p)?)}
        }
    }}
    Ok(out)
}
fn identity(a:&Binding,b:&Binding)->bool{a.workflow==b.workflow&&a.node==b.node}
fn same(a:&Binding,b:&Binding)->bool{a.workflow==b.workflow&&a.node==b.node&&a.composition==b.composition&&a.source_layer==b.source_layer&&a.base==b.base}
fn folder(doc:&mut Document,asset:&str)->Result<()>{
    let mut folders=crate::project_folders::project_folders(doc)?;
    let root=folders.folders.iter().find(|f|f.name.eq_ignore_ascii_case("Assets")&&f.parent.is_none()).map(|f|f.id.clone()).ok_or("Native derived Mesh Assets folder missing")?;
    let id=if let Some(f)=folders.folders.iter().find(|f|f.name.eq_ignore_ascii_case("Workflows")&&f.parent.as_deref()==Some(root.as_str())){f.id.clone()}else{
        let id=format!("collection-workflows-{}",uuid::Uuid::new_v4());folders.folders.push(crate::project_folders::ProjectFolder{id:id.clone(),name:"Workflows".into(),parent:Some(root)});id
    };
    folders.memberships.insert(asset.into(),id);crate::project_folders::store_project_folders(doc,&folders)
}
fn json_ref(v:&serde_json::Value,id:&str)->bool{
    match v{serde_json::Value::String(s)=>s==id,serde_json::Value::Array(a)=>a.iter().any(|v|json_ref(v,id)),
        serde_json::Value::Object(m)=>m.values().any(|v|json_ref(v,id)),_=>false}
}
fn private_cache_available(doc:&Document,b:&Book,id:&str)->bool{
    doc.assets.iter().any(|a|a.id==id&&a.primitive.as_ref().is_some_and(|p|p.geometry.is_some()))
        &&!doc.compositions.iter().flat_map(|c|&c.layers).any(|l|l.source.as_deref()==Some(id))
        &&!b.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.item.as_deref()==Some(id))
        &&!doc.assets.iter().filter(|a|a.id!=id).filter_map(geometry::recipe).any(|g|serde_json::to_value(g).is_ok_and(|v|json_ref(&v,id)))
        &&!doc.extensions.iter().filter(|(key,_)|key.as_str()!=EXT).any(|(_,v)|json_ref(v,id))
}
/// A scoped edit may refresh only the existing native private cache owned by
/// this exact graph and composition, never another independently owned mesh.
pub(crate) fn scoped_private_assets(doc:&Document,b:&Book,workflow:&str,composition:&str)->Result<BTreeSet<String>>{
    let mut assets=BTreeSet::new();
    let owned=bindings(doc)?;
    if !owned.iter().any(|v|v.workflow==workflow&&v.composition==composition){return Ok(assets);}
    validate(doc,b)?;
    for row in owned.iter().filter(|v|v.workflow==workflow&&v.composition==composition){
        if let Some(cache)=row.cache.as_ref().filter(|id|private_cache_available(doc,b,id)){
            assets.insert(cache.clone());
        }
    }
    Ok(assets)
}
pub(crate) fn sync(doc:&mut Document,b:&Book)->Result<()>{
    let old=bindings(doc)?;let desired=wanted(doc,b)?;let mut next=vec![];
    for(mut binding,g)in desired{
        let prior=old.iter().find(|p|identity(p,&binding));
        binding.cache=prior.and_then(|p|p.cache.clone());
        // Private caches are never overwritten if an unrelated authored layer
        // or graph explicitly claimed the cache as its own source.
        if binding.asset.is_empty(){
            let recipe=g.as_ref().ok_or("Missing modeled Collection recipe")?;
            let cache=binding.cache.clone().filter(|id|private_cache_available(doc,b,id))
                .unwrap_or_else(||crate::editor::unique_layer_id(doc));
            crate::mograph_geometry::write_derived_recipe(doc,&binding.base,&cache,recipe,"Collection Geometry")?;
            folder(doc,&cache)?;binding.asset=cache.clone();binding.cache=Some(cache);
        }
        next.push(binding);
    }
    // Keep inactive private cache identity while its provider node still
    // exists. Disconnect/reconnect must not create repeated orphan assets;
    // edits while disconnected are compiled when the wire returns.
    for mut prior in old{
        if next.iter().any(|n|identity(n,&prior)){continue}
        if prior.cache.as_ref().is_some_and(|id|private_cache_available(doc,b,id))
            &&b.workflows.iter().any(|w|w.id==prior.workflow&&w.nodes.iter().any(|n|n.id==prior.node&&modeling_nodes::live_cube_node(n))){
            prior.active=false;next.push(prior);
        }
    }
    if next.is_empty(){doc.extensions.remove(EXT);}else{
        crate::editor::feature(doc,FEATURE);doc.extensions.insert(EXT.into(),serde_json::to_value(next).map_err(|e|e.to_string())?);
    }
    Ok(())
}
pub(crate) fn validate(doc:&Document,b:&Book)->Result<()>{
    let old=bindings(doc)?;let desired=wanted(doc,b)?;
    if old.iter().filter(|v|v.active).count()!=desired.len()||!old.is_empty()&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Modeled Collection provider ledger/feature disagrees with graph".into())}
    let mut caches=BTreeSet::new();let mut identities=BTreeSet::new();
    for v in &old{
        if !identities.insert((v.workflow.as_str(),v.node.as_str())){return Err("Duplicate modeled Collection provider binding".into())}
        if let Some(cache)=&v.cache{
            if cache==&v.base||!caches.insert(cache.as_str())||!doc.assets.iter().any(|a|a.id==*cache){return Err("Invalid or shared private Collection geometry cache".into())}
        }
        if !v.active&&(!v.cache.as_ref().is_some_and(|id|private_cache_available(doc,b,id))||!b.workflows.iter().any(|w|w.id==v.workflow&&w.nodes.iter().any(|n|n.id==v.node&&modeling_nodes::live_cube_node(n)))){
            return Err("Inactive modeled Collection cache has no private provider".into())
        }
    }
    for (p,g) in desired{
        let v=old.iter().find(|v|v.active&&same(v,&p)).ok_or("Modeled Collection provider changed outside graph")?;
        if p.asset.is_empty(){
            if v.cache.as_ref()!=Some(&v.asset)||doc.assets.iter().find(|a|a.id==v.asset).and_then(geometry::recipe)!=g.as_ref(){return Err("Actual Collection geometry cache does not match native modeled branch".into())}
        }else if p.asset!=v.asset{return Err("Modeled Collection borrowed native asset disagrees".into())}
    }
    Ok(())
}
pub(crate) fn asset<'a>(doc:&'a Document,w:&Workflow,p:&Node,layer:&Layer,base:&str)->Result<Option<&'a str>>{
    let id=if modeling_nodes::live_cube_node(p){
        if !doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing modeled Geometry Collection feature".into())}
        bindings(doc)?.into_iter().find(|b|b.active&&b.workflow==w.id&&b.node==p.id&&b.source_layer==layer.id&&b.base==base).ok_or("Missing native modeled Collection geometry binding")?.asset
    }else{base.to_owned()};
    if layer.source.as_deref()==Some(id.as_str()){return Ok(None)}
    Ok(Some(doc.assets.iter().find(|a|a.id==id).ok_or("Actual Collection mesh missing")?.id.as_str()))
}
