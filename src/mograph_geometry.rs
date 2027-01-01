//! Live normal-workflow Geometry input for an existing native 3D MoGraph
//! controller. The controller still references its original source layer;
//! only its local mesh item is graph-derived. No Layer clone is authored.
use crate::{document::{Document,Layer,Time},geometry::{self,Geometry},modeling_nodes,workflows::{self as wf,Book,Node,Workflow}};
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
type Result<T>=std::result::Result<T,String>;
pub const FEATURE:&str="mograph-geometry-input.v1";
pub const EXT:&str="org.aetherflow.mograph-geometry-inputs";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Binding {workflow:String,node:String,composition:String,owner:String,source_layer:String,base:String,asset:String,active:bool}
fn bindings(doc:&Document)->Result<Vec<Binding>>{
    doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))
}
pub fn eligible(doc:&Document,comp:&str,owner:&str)->bool{
    let Some(c)=doc.compositions.iter().find(|c|c.id==comp)else{return false;};
    let Some(l)=c.layers.iter().find(|l|l.id==owner)else{return false;};
    matches!(crate::mograph::source(l),Some(crate::mograph::Source::Mesh(source))if crate::mograph3d::mesh(doc,c,source).is_some()&&crate::mograph::validate(doc,c,l).is_ok())
}
fn owner<'a>(doc:&'a Document,n:&Node)->Result<(&'a crate::document::Composition,&'a Layer,&'a Layer)>{
    let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).ok_or("MoGraph Geometry target composition missing")?;
    let l=c.layers.iter().find(|l|Some(&l.id)==n.object_layer.as_ref()).ok_or("MoGraph Geometry controller missing")?;
    let Some(crate::mograph::Source::Mesh(id))=crate::mograph::source(l)else{return Err("Bind an actual native 3D MoGraph controller".into());};
    let src=crate::mograph3d::mesh(doc,c,id).ok_or("Native MoGraph source no longer supports rigid mesh instances")?;
    crate::mograph::validate(doc,c,l).map_err(|e|e.to_string())?;
    Ok((c,l,src))
}
fn input<'a>(w:&'a Workflow,n:&Node)->Result<&'a Node>{
    let i=if n.object_mesh_instances{wf::inputs(n).iter().position(|p|*p=="Geometry").ok_or("Missing Geometry input")?}else{0};
    let link=n.inputs.get(i).and_then(Option::as_ref).ok_or("Connect Geometry input")?;
    if link.port!="Geometry"{return Err("Native MoGraph mesh input requires Geometry".into());}
    w.nodes.iter().find(|x|x.id==link.node).ok_or_else(||"Missing Geometry producer".into())
}
fn raw<'a>(doc:&'a Document,id:&str)->Option<&'a crate::document::ProjectItem>{
    doc.assets.iter().find(|a|a.id==id&&a.kind=="mesh"&&a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none()))
}
fn recipe(doc:&Document,w:&Workflow,target:&Node)->Result<(Binding,Option<Geometry>)>{
    let (c,l,src)=owner(doc,target)?;
    let normalized=crate::geometry_material::instance_workflow(w,target)?;
    let w=&normalized;let target=w.nodes.iter().find(|v|v.id==target.id).ok_or("Missing native Instance")?;
    let mut n=input(w,target)?;
    let mut seen=BTreeSet::from([target.id.clone()]);let mut nodes=vec![];
    while modeling_nodes::live_cube_node(n){
        if !seen.insert(n.id.clone())||nodes.len()>=16{return Err("Geometry chain exceeds 16 steps or contains a cycle".into());}
        nodes.push(n);n=input(w,n)?;
    }
    let exact_layer=n.object_geometry&&n.item.as_ref()==Some(&c.id)&&n.object_layer.as_ref()==Some(&src.id);
    // Native Object Layer's Geometry output is the original mesh even while
    // its own same-workflow live 3D Output is applied. Do not subdivide the
    // already derived source a second time, or lose stable raw identity.
    let base=if exact_layer{modeling_nodes::object_geometry_source(doc,w,n)?}
        else{src.source.clone().ok_or("Native source item missing")?};
    // A graph-owned native Primitive may supply the exact stable raw asset
    // already instanced by this real controller's source layer. Do not
    // silently relink another native layer or manufacture a source.
    let exact_owned_primitive=n.primitive_source.is_some()&&n.item.as_deref()==Some(base.as_str());
    if !seen.insert(n.id.clone())||n.kind!="object"||n.muted||!(exact_layer||exact_owned_primitive){
        return Err("Use Geometry from this controller's original mesh layer or its exact graph-owned 3D Primitive asset; a different or recursive source must be explicitly relinked in native MoGraph first".into());
    }
    let geometry=if nodes.is_empty(){None}else{
        let g=modeling_nodes::live_cube_recipe(doc,&base,src.size,w,&n.id,nodes)?;
        if matches!(&g,Geometry::Cube{steps,..}if steps.is_empty()){None}
        else if exact_layer&&modeling_nodes::object_geometry_base_for_layer(doc,&w.id,&c.id,src).as_deref()==Some(base.as_str())
            &&src.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).and_then(geometry::recipe)==Some(&g){
            // Both graph outputs use the exact same actual native geometry
            // item. Do not retain a second active derived mesh for Instance.
            None
        }else{Some(g)}
    };
    Ok((Binding{workflow:w.id.clone(),node:target.id.clone(),composition:c.id.clone(),owner:l.id.clone(),source_layer:src.id.clone(),base,asset:String::new(),active:geometry.is_some()},geometry))
}
fn desired(doc:&Document,book:&Book)->Result<Vec<(Binding,Option<Geometry>)>>{
    let mut claimed=BTreeSet::new();let mut out=vec![];
    for w in &book.workflows{for n in &w.nodes{
        if !n.object_mesh_instances{continue;}
        let i=wf::inputs(n).iter().position(|p|*p=="Geometry").ok_or("Missing MoGraph Geometry socket")?;
        let connected=n.inputs.get(i).and_then(Option::as_ref).is_some();
        let (b,g)=if connected&&!n.muted{recipe(doc,w,n)?}else{
            // Disconnection/mute restores raw source, retaining stable
            // cache identity for reconnect without creating duplicate assets.
            let Ok((c,l,src))=owner(doc,n)else{continue;};
            let Some(base)=modeling_nodes::object_geometry_base_for_layer(doc,&w.id,&c.id,src).or_else(||src.source.clone())else{continue;};
            (Binding{workflow:w.id.clone(),node:n.id.clone(),composition:c.id.clone(),owner:l.id.clone(),source_layer:src.id.clone(),base,asset:String::new(),active:false},None)
        };
        if connected&&!n.muted&&!claimed.insert((b.composition.clone(),b.owner.clone())){return Err("A native MoGraph controller can have only one live Geometry input".into());}
        if connected||bindings(doc)?.iter().any(|x|same_owner(x,&b)){out.push((b,g));}
    }}
    Ok(out)
}
fn same_owner(a:&Binding,b:&Binding)->bool{a.workflow==b.workflow&&a.node==b.node&&a.composition==b.composition&&a.owner==b.owner&&a.source_layer==b.source_layer&&a.base==b.base}
fn set_recipe(doc:&mut Document,b:&Binding,g:&Geometry)->Result<()>{
    write_derived_recipe(doc,&b.base,&b.asset,g,"MoGraph Geometry")
}
pub(crate) fn write_derived_recipe(doc:&mut Document,base_id:&str,asset_id:&str,g:&Geometry,label:&str)->Result<()>{
    let base=raw(doc,base_id).ok_or("Native base Cube missing")?.clone();
    let mut item=base;item.id=asset_id.into();item.name=format!("{} · {}",item.name.chars().take(180).collect::<String>(),label);
    let p=item.primitive.as_mut().unwrap();p.kind="geometry".into();p.segments=32;p.geometry=Some(g.clone());p.validate().map_err(|e|e.to_string())?;
    if let Some(i)=doc.assets.iter().position(|a|a.id==asset_id){
        doc.assets[i]=item;
    }else{
        doc.assets.push(item);
        let mut folders=crate::project_folders::project_folders(doc)?;
        let id=if let Some(f)=folders.folders.iter().find(|f|f.name.eq_ignore_ascii_case("Assets")){f.id.clone()}else{
            let id=format!("mograph-assets-{}",uuid::Uuid::new_v4());folders.folders.push(crate::project_folders::ProjectFolder{id:id.clone(),name:"Assets".into(),parent:None});id};
        folders.memberships.insert(asset_id.into(),id);crate::project_folders::store_project_folders(doc,&folders)?;
    }
    crate::editor::feature(doc,geometry::FEATURE);
    if geometry::uses_mesh_modifiers(g){let p=doc.assets.iter().find(|a|a.id==asset_id).unwrap().primitive.as_ref().unwrap().clone();crate::primitives::enroll_profile_options(doc,&p);}
    if matches!(g,Geometry::Deform(_)){crate::editor::feature(doc,modeling_nodes::LIVE_CUBE_TERMINAL_DEFORM_FEATURE);}
    if modeling_nodes::uses_ordered_bevel(g){crate::editor::feature(doc,crate::quad_model::ORDERED_BEVEL_FEATURE);}
    if modeling_nodes::uses_local_dihedral_bevel(doc,g){crate::editor::feature(doc,crate::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE);}
    if modeling_nodes::uses_local_concave_chamfer(g){crate::editor::feature(doc,crate::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE);}
    if modeling_nodes::uses_convex_segmented_bevel(g){crate::editor::feature(doc,crate::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE);}
    if modeling_nodes::uses_stacked_segmented_bevel(g){crate::editor::feature(doc,crate::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE);}
    if modeling_nodes::uses_cap_transforms(g){crate::editor::feature(doc,crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE);}
    if modeling_nodes::uses_cap_flare(g){crate::editor::feature(doc,crate::quad_model::CAP_FLARE_FEATURE);}
    if modeling_nodes::uses_cap_insets(g){crate::editor::feature(doc,crate::quad_model::INTERACTIVE_INSET_FEATURE);}
    if modeling_nodes::uses_live_face_edits(g){crate::editor::feature(doc,modeling_nodes::LIVE_CUBE_FACE_EDITS_FEATURE);}
    if matches!(g,Geometry::StoneModifiers(_)){crate::editor::feature(doc,modeling_nodes::LIVE_CUBE_BEVEL_FEATURE);}
    Ok(())
}
pub(crate) fn sync(doc:&mut Document,book:&Book)->Result<()>{
    let old=bindings(doc)?;let desired=desired(doc,book)?;
    let mut next=vec![];
    for(mut b,g)in desired{
        let previous=old.iter().find(|x|same_owner(x,&b));
        if let Some(g)=g{
            b.asset=previous.map(|x|x.asset.clone()).filter(|x|!x.is_empty()
                &&!doc.compositions.iter().flat_map(|c|&c.layers).any(|l|l.source.as_ref()==Some(x)))
                .unwrap_or_else(||crate::editor::unique_layer_id(doc));
            set_recipe(doc,&b,&g)?;
        }else if let Some(p)=previous{
            // Bypass raw Geometry: keep stable cache identity available for
            // unmute, but never substitute it for the actual raw source.
            b.asset=p.asset.clone();
        }
        next.push(b);
    }
    if next.is_empty(){doc.extensions.remove(EXT);}else{
        doc.extensions.insert(EXT.into(),serde_json::to_value(&next).map_err(|e|e.to_string())?);
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.object_mesh_instances){crate::editor::feature(doc,FEATURE);}
    Ok(())
}
pub(crate) fn validate(doc:&Document,book:&Book)->Result<()>{
    let old=bindings(doc)?;let desired=desired(doc,book)?;
    if (!old.is_empty()||book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.object_mesh_instances))&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing native MoGraph Geometry feature".into());}
    if old.len()!=desired.len(){return Err("MoGraph Geometry graph and materialized bindings disagree".into());}
    let mut ids=BTreeSet::new();
    for(b,g)in desired{
        let actual=old.iter().find(|x|same_owner(x,&b)).ok_or("MoGraph Geometry target changed outside graph")?;
        if actual.active!=g.is_some(){return Err("MoGraph Geometry bypass state disagrees with graph".into());}
        if !actual.asset.is_empty()&&!ids.insert(&actual.asset){return Err("Multiple MoGraph controllers claim one derived Geometry cache".into());}
        if let Some(g)=g{
            if matches!(g,Geometry::Deform(_))&&!doc.required_features.iter().any(|f|f==modeling_nodes::LIVE_CUBE_TERMINAL_DEFORM_FEATURE){return Err("Missing live cube terminal deformation feature".into());}
            if modeling_nodes::uses_ordered_bevel(&g)&&!doc.required_features.iter().any(|f|f==crate::quad_model::ORDERED_BEVEL_FEATURE){return Err("Missing ordered Cube bevel feature".into());}
            if modeling_nodes::uses_live_face_edits(&g)&&!doc.required_features.iter().any(|f|f==modeling_nodes::LIVE_CUBE_FACE_EDITS_FEATURE){return Err("Missing live Cube face edit feature".into());}
            if matches!(g,Geometry::StoneModifiers(_))&&!doc.required_features.iter().any(|f|f==modeling_nodes::LIVE_CUBE_BEVEL_FEATURE){return Err("Missing live Cube Edge Bevel feature".into());}
            if actual.asset==actual.base||doc.assets.iter().find(|a|a.id==actual.asset).and_then(geometry::recipe)!=Some(&g){return Err("MoGraph Geometry cache and connected recipe disagree".into());}
        }
    }
    Ok(())
}
/// Scoped authoring may update only its own registered private derived asset.
/// Include the inactive retained cache identity so a real native mute/unmute
/// is not mistaken for an unrelated mesh consumer. All independent users of
/// that asset still go through the existing scope consumer checks.
pub(crate) fn owned_asset(doc:&Document,workflow:&str,node:&str,comp:&str,owner:&str)->Result<Option<String>>{
    let Some(b)=bindings(doc)?.into_iter().find(|b|b.workflow==workflow&&b.node==node&&b.composition==comp&&b.owner==owner&&!b.asset.is_empty())else{return Ok(None)};
    let invalid=||"MoGraph derived cache is not the exact private native source; refuse scoped edits".to_owned();
    if b.asset==b.base{return Err(invalid());}
    let item=doc.assets.iter().find(|a|a.id==b.asset).ok_or_else(invalid)?;
    let recipe=geometry::recipe(item).ok_or_else(invalid)?;
    if modeling_nodes::live_cube_base(recipe)!=Some(b.base.as_str()){return Err(invalid());}
    let mut expected=raw(doc,&b.base).ok_or_else(invalid)?.clone();
    expected.id=b.asset.clone();expected.name=format!("{} · MoGraph Geometry",expected.name.chars().take(180).collect::<String>());
    let primitive=expected.primitive.as_mut().ok_or_else(invalid)?;
    primitive.kind="geometry".into();primitive.segments=32;primitive.geometry=Some(recipe.clone());
    if &expected!=item{return Err(invalid());}
    Ok(Some(b.asset))
}
/// Borrow the exact native derived asset only when the connected live graph
/// still has an active Smooth recipe. Raw/muted branch uses original item.
pub fn override_item<'a>(doc:&'a Document,owner_id:&str)->Option<&'a str>{
    let c=&doc.composition().id;let list=doc.extensions.get(EXT)?.as_array()?;
    let binding=list.iter().find(|v|v.get("composition").and_then(|x|x.as_str())==Some(c)&&v.get("owner").and_then(|x|x.as_str())==Some(owner_id)&&v.get("active").and_then(|x|x.as_bool())==Some(true))?;
    let asset=binding.get("asset")?.as_str()?;
    binding.get("active").and_then(|x|x.as_bool()).unwrap_or(false).then_some(asset)
}
