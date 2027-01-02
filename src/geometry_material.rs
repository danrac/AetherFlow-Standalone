//! Native ordered Set Material geometry annotations. Geometry compilation
//! strips only terminal annotations; the real editable layer receives
//! shared GraphSource material IDs and certified Cube root-face slots.
use crate::{document::Document,workflows::{self as wf,Book,Workflow},text3d::materials,quad_model::{Face,FACES},face_materials::{self,Slot,ProfileRegion,ProfileSlot,PROFILE_REGIONS}};
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
type Result<T>=std::result::Result<T,String>;
pub const FEATURE:&str="geometry-set-material.v1";
pub const SHARED_INSTANCE_FEATURE:&str="geometry-shared-instance-material.v1";
pub const FLOW_FEATURE:&str="geometry-material-flow.v1";
pub const INSTANCE_TRIPLANAR_FEATURE:&str="geometry-instance-triplanar.v1";
pub const INSTANCE_RELIEF_FEATURE:&str="geometry-instance-closed-height.v1";
pub(crate) const INSTANCE_EXT:&str="org.aetherflow.instance-material-bindings";
pub const EXT:&str="org.aetherflow.geometry-material-bindings";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Binding{
    workflow:String,output:String,composition:String,layer:String,
    previous:Option<String>,assigned:Option<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] previous_faces:Vec<Slot>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] assigned_faces:Vec<Slot>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] previous_regions:Vec<ProfileSlot>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] assigned_regions:Vec<ProfileSlot>,
    #[serde(default,skip_serializing_if="is_false")] direct:bool,
}
fn is_false(v:&bool)->bool{!*v}
fn bindings(doc:&Document)->Result<Vec<Binding>>{
    doc.extensions.get(EXT).map(|x|serde_json::from_value(x.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))
}
fn write(doc:&mut Document,v:&[Binding])->Result<()>{
    if v.is_empty(){doc.extensions.remove(EXT);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(v).map_err(|e|e.to_string())?);}
    Ok(())
}
fn face_index(face:Face)->usize{FACES.iter().position(|f|*f==face).unwrap()}
pub fn face_range(faces:&[Face])->Option<(usize,usize)>{
    let start=faces.first().copied().map(face_index)?;let end=faces.last().copied().map(face_index)?;
    (start<=end&&faces==&FACES[start..=end]).then_some((start,end))
}
pub fn range_faces(start:usize,end:usize)->Result<Vec<Face>>{
    if start>end||end>=FACES.len(){return Err("Select Faces requires inclusive Start ≤ End, each within 0–5".into());}
    Ok(FACES[start..=end].to_vec())
}
pub fn profile_range(regions:&[ProfileRegion])->Option<(usize,usize)>{
    let start=regions.first()?.index();let end=regions.last()?.index();
    (start<=end&&regions==&PROFILE_REGIONS[start..=end]).then_some((start,end))
}
pub fn range_profile_regions(start:usize,end:usize)->Result<Vec<ProfileRegion>>{
    if start>end||end>=PROFILE_REGIONS.len(){return Err("Select Profile Regions requires inclusive Start ≤ End, each within 0–2".into())}
    Ok(PROFILE_REGIONS[start..=end].to_vec())
}
pub(crate) fn check_workflow(w:&Workflow)->Result<()>{
    for n in &w.nodes{
        if n.material_face_selection&&n.kind!="set_material"{return Err("Face Selection socket belongs only to Set Material".into());}
        if n.kind=="face_selection"&&n.mode=="rootFaceRange"{
            let Some(crate::modeling_nodes::Settings::FaceSelection{faces})=&n.modeling else{return Err("Missing Select Faces root range".into());};
            if face_range(faces).is_none(){return Err("Select Faces range must contain a contiguous ordered native root interval".into());}
        }
        if n.kind=="face_selection"&&n.mode=="profileRegionRange"{
            let Some(crate::modeling_nodes::Settings::ProfileRegions{regions})=&n.modeling else{return Err("Missing Select Profile Regions range".into());};
            if profile_range(regions).is_none(){return Err("Select Profile Regions requires a contiguous semantic Front/Back/Side interval".into());}
        }
        for (i,link) in n.inputs.iter().enumerate().filter_map(|(i,l)|l.as_ref().map(|l|(i,l))){
            if w.nodes.iter().any(|p|p.id==link.node&&p.kind=="set_material") &&
                (link.port!="Geometry"||i!=0||!(matches!(n.kind.as_str(),"geometry_output"|"set_material"|"face_selection"|"render_3d_image")||
                    crate::mograph_instance_source::is_node(n)||unary_model(n))){
                return Err("Set Material Geometry can feed a certified unary native modifier, 3D Output or native Instance; other socket families are unsupported".into());
            }
        }
    }
    Ok(())
}
#[derive(Default,Clone,Debug,PartialEq)]
pub(crate) struct Plan{whole:Option<String>,faces:Vec<(Face,String)>,regions:Vec<(ProfileRegion,String)>}
impl Plan{pub(crate) fn is_empty(&self)->bool{self.whole.is_none()&&self.faces.is_empty()&&self.regions.is_empty()}}
fn geometry_root(w:&Workflow,mut link:wf::Link)->Result<wf::Link>{
    let mut seen=BTreeSet::new();
    loop{
        if link.port!="Geometry"||!seen.insert(link.node.clone()){return Err("Invalid Geometry provenance or cyclic Set Material chain".into());}
        let n=w.nodes.iter().find(|n|n.id==link.node).ok_or("Missing Geometry source")?;
        if n.kind!="set_material"{return Ok(link);}
        link=n.inputs.first().and_then(Option::as_ref).ok_or("Set Material requires Geometry")?.clone();
    }
}
fn unary_model(n:&wf::Node)->bool{crate::modeling_nodes::live_cube_node(n)&&wf::inputs(n).first()==Some(&"Geometry")}
fn carries_material(w:&Workflow,l:&wf::Link)->bool{
    let mut n=w.nodes.iter().find(|n|n.id==l.node);let mut seen=BTreeSet::new();
    while let Some(v)=n{if !seen.insert(v.id.as_str()){return false}if v.kind=="set_material"{return true}if !unary_model(v){return false}
        n=v.inputs.first().and_then(Option::as_ref).filter(|l|l.port=="Geometry").and_then(|l|w.nodes.iter().find(|n|n.id==l.node));
    }false
}
fn matching_shared_outputs<'a>(w:&'a Workflow,l:&'a wf::Link)->impl Iterator<Item=&'a wf::Node>{
    w.nodes.iter().filter(move |n|n.kind=="geometry_output"&&!n.muted&&n.inputs.first().and_then(Option::as_ref)==Some(l))
}
fn shared_material_link<'a>(w:&Workflow,n:&'a wf::Node)->Option<&'a wf::Link>{
    if !crate::mograph_instance_source::is_node(n){return None}
    let l=n.inputs.first().and_then(Option::as_ref)?;
    carries_material(w,l).then_some(l)
}
fn uses_shared_instance(book:&Book)->bool{book.workflows.iter().any(|w|w.nodes.iter().any(|n|shared_material_link(w,n).is_some()))}
/// Geometry normalization uses the actual branch with material annotations stripped.
pub(crate) fn instance_workflow(w:&Workflow,n:&wf::Node)->Result<Workflow>{
    if shared_material_link(w,n).is_none(){return Ok(w.clone())}
    Ok(normalize_material_chain(w,&n.id)?.0)
}
fn exact_shared_owner(doc:&Document,w:&Workflow,n:&wf::Node)->Result<bool>{
    let Some(l)=shared_material_link(w,n)else{return Ok(false)};
    let normalized=instance_workflow(w,n)?;
    let mut derived=normalized.nodes.iter().find(|v|v.id==n.id).ok_or("Missing native Instance")?;
    let mut seen=BTreeSet::new();
    loop{
        let q=derived.inputs.first().and_then(Option::as_ref).filter(|q|q.port=="Geometry").ok_or("Connect native Object Layer before Set Material")?;
        derived=normalized.nodes.iter().find(|v|v.id==q.node).ok_or("Missing native Geometry source")?;
        if !seen.insert(derived.id.as_str())||seen.len()>32{return Err("Material modeling chain cycle or exceeds 32 steps".into())}
        if !unary_model(derived){break}
    }
    if !derived.object_geometry||derived.kind!="object"||derived.muted{return Err("Set Material must originate from an existing native Object Layer before Instance".into())}
    let c=derived.item.as_deref().ok_or("Material source composition missing")?;let layer=derived.object_layer.as_deref().ok_or("Material source layer missing")?;
    let exact=matching_shared_outputs(w,l).filter(|o|crate::modeling_nodes::object_geometry_inspection_owner(doc,&w.id,&o.id).or_else(||direct_inspection_owner(doc,&w.id,&o.id)).is_some_and(|(cid,lid)|cid==c&&lid==layer)).count();
    if exact>1{return Err("Ambiguous shared native material output".into())}
    Ok(exact==1)
}
/// Actual supported source geometry readback. Root identities are semantic
/// native faces; unsupported topology returns an explicit unavailable count.
pub fn face_selection_count(doc:&Document,w:&Workflow,id:&str)->Result<usize>{
    let n=w.nodes.iter().find(|n|n.id==id&&n.kind=="face_selection").ok_or("Select Faces unavailable")?;
    let profile_mode=n.mode=="profileRegionRange";
    let link=n.inputs.first().and_then(Option::as_ref).ok_or("Connect native Geometry")?.clone();
    let root=geometry_root(w,link)?;
    let n=w.nodes.iter().find(|n|n.id==root.node).ok_or("Geometry source missing")?;
    let p=if n.kind=="object"{
        let source=if n.object_geometry{
            let cid=n.item.as_deref().ok_or("Missing Object Layer composition")?;
            let lid=n.object_layer.as_deref().ok_or("Missing Object Layer")?;
            doc.compositions.iter().find(|c|c.id==cid).and_then(|c|c.layers.iter().find(|l|l.id==lid)).and_then(|l|l.source.as_ref())
        }else{n.item.as_ref()};
        doc.assets.iter().find(|a|Some(&a.id)==source).and_then(|a|a.primitive.clone()).ok_or("Missing native mesh source")?
    }else{crate::modeling_nodes::compile_materialized_primitive(doc,w,n)?};
    if profile_mode{
        if !face_materials::certified_profile(&p){return Err("Select Profile Regions requires a certified native closed Extrude, Bevel, Profile Stone or closed Profile Collection (not Cube, Fill, Remesh or arbitrary mesh)".into())}
        let actual=crate::geometry::evaluate(doc,p.geometry.as_ref().unwrap(),crate::document::Time{num:0,den:1}).map_err(|e|e.to_string())?;
        if !face_materials::actual_profile_regions(&actual){return Err("Actual native Profile lacks complete Front/Back/Side regions".into())}
        return Ok(PROFILE_REGIONS.len())
    }
    if !face_materials::certified_primitive(&p){return Err("Select Faces requires six stable native Cube root regions; certified ordered bevel is supported, arbitrary deformation is not".into());}
    if let Some(g)=&p.geometry{
        let actual=crate::geometry::evaluate(doc,g,crate::document::Time{num:0,den:1}).map_err(|e|e.to_string())?;
        for face in FACES{if !actual.lineage.iter().any(|l|l.root==face){return Err("Native face ancestry is incomplete".into());}}
    }else{
        let raw=crate::primitives::geometry(&p).map_err(|e|e.to_string())?;
        if raw.1.len()!=12{return Err("Native Cube topology changed".into());}
    }
    Ok(FACES.len())
}
pub(crate) fn normalize_output(w:&Workflow,output:&str)->Result<(Workflow,Option<String>)>{
    let (normalized,plan)=normalize_material_chain(w,output)?;
    Ok((normalized,plan.whole))
}
pub(crate) fn normalize_material_chain(w:&Workflow,output:&str)->Result<(Workflow,Plan)>{
    let mut result=w.clone();let mut plan=Plan::default();
    let Some(sink)=w.nodes.iter().find(|n|n.id==output&&(n.kind=="geometry_output"||crate::mograph_instance_source::is_node(n)))else{return Ok((result,plan))};
    let Some(mut link)=sink.inputs.first().and_then(Option::as_ref).cloned()else{return Ok((result,plan))};
    let mut chain=vec![];let mut seen=BTreeSet::new();let mut consumer=sink.id.clone();
    loop{
        if link.port!="Geometry"||!seen.insert(link.node.clone())||seen.len()>32{return Err("Invalid or cyclic native material Geometry branch".into())}
        let n=w.nodes.iter().find(|n|n.id==link.node).ok_or("Missing Geometry producer")?;
        if n.kind=="set_material"{
            if chain.len()>=16{return Err("Set Material chain exceeds 16 assignments".into())}
            chain.push(n);link=n.inputs.first().and_then(Option::as_ref).filter(|l|l.port=="Geometry").ok_or("Set Material requires Geometry")?.clone();continue;
        }
        result.nodes.iter_mut().find(|n|n.id==consumer).unwrap().inputs[0]=Some(link.clone());
        if !unary_model(n){break}
        let Some(next)=n.inputs.first().and_then(Option::as_ref)else{break};consumer=n.id.clone();link=next.clone();
    }
    // A selection annotation referenced by a downstream native modifier must
    // also observe its true geometry ancestor, not a stripped material node.
    for n in result.nodes.iter_mut().filter(|n|n.kind=="face_selection"){
        if let Some(l)=n.inputs.first_mut().and_then(Option::as_mut){if carries_material(w,l){*l=geometry_root(w,l.clone())?;}}
    }
    chain.reverse();
    for set in chain{
        if set.muted{continue;}
        let Some(material)=set.inputs.get(1).and_then(Option::as_ref)else{continue};
        if material.port!="Material"{return Err("Set Material requires a Material cable".into());}
        let provider=w.nodes.iter().find(|n|n.id==material.node&&n.kind=="material").ok_or("Set Material requires a Material provider")?;
        if provider.muted{continue;}
        if set.material_face_selection{
            let Some(selection)=set.inputs.get(2).and_then(Option::as_ref)else{continue};
            if selection.port!="Face Selection"{return Err("Connect Select Faces to the Face Selection socket".into());}
            let selection=w.nodes.iter().find(|n|n.id==selection.node&&n.kind=="face_selection"&&!n.muted).ok_or("Missing active Select Faces node")?;
            let from=selection.inputs.first().and_then(Option::as_ref).ok_or("Connect actual Geometry to Select Faces")?.clone();
            let assigned=geometry_root(w,set.inputs[0].as_ref().ok_or("Set Material requires Geometry")?.clone())?;
            if geometry_root(w,from)?!=assigned{return Err("Select Faces must reference the same Geometry branch as Set Material; reconnect after changing the source".into());}
            match &selection.modeling{
                Some(crate::modeling_nodes::Settings::FaceSelection{faces})=>{
                    for face in faces{plan.faces.retain(|(f,_)|f!=face);plan.faces.push((*face,provider.id.clone()));}
                }
                Some(crate::modeling_nodes::Settings::ProfileRegions{regions})=>{
                    for region in regions{plan.regions.retain(|(r,_)|r!=region);plan.regions.push((*region,provider.id.clone()));}
                }
                _=>return Err("Select Faces settings missing".into())
            }
        }else{
            plan.whole=Some(provider.id.clone());plan.faces.clear();plan.regions.clear();
        }
    }
    plan.faces.sort_by_key(|(f,_)|face_index(*f));
    plan.regions.sort_by_key(|(r,_)|r.index());
    if !plan.faces.is_empty()&&!plan.regions.is_empty(){return Err("Cannot mix Cube root and Profile semantic regions on one Geometry branch".into());}
    Ok((result,plan))
}
fn native_layer<'a>(doc:&'a Document,comp:&str,id:&str)->Result<&'a crate::document::Layer>{
    doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==id))
        .filter(|l|l.scene_3d&&l.extrusion.is_none()&&l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")))
        .ok_or_else(||"Set Material owner must be a native 3D mesh layer".into())
}
fn set_layer(doc:&mut Document,comp:&str,id:&str,value:Option<String>)->Result<()>{
    native_layer(doc,comp,id)?;
    doc.compositions.iter_mut().find(|c|c.id==comp).unwrap().layers.iter_mut().find(|l|l.id==id).unwrap().material=value;
    Ok(())
}
fn ensure_material(doc:&mut Document,workflow:&str,node:&str)->Result<String>{
    if let Some(id)=materials::graph_bindings(doc,workflow,node).into_iter().next(){return Ok(id);}
    let book=wf::read(doc)?;
    let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Material workflow missing")?;
    let n=w.nodes.iter().find(|n|n.id==node&&n.kind=="material").ok_or("Material provider missing")?;
    let mut surface=wf::material_surface(doc,w,n)?;surface.smooth=false;surface.imported_normals=false;
    let id=format!("geometry-material-{}",uuid::Uuid::new_v4());
    *doc=materials::set_graph_native(doc,&id,materials::Material{name:n.name.clone(),surface,graph:Some(materials::GraphSource{workflow:workflow.into(),node:node.into()})}).map_err(|e|e.to_string())?;
    Ok(id)
}
fn apply_plan(doc:&mut Document,w:&str,l:&str,comp:&str,p:&Plan,previous:&Option<String>,previous_faces:&[Slot],previous_regions:&[ProfileSlot])->Result<(Option<String>,Vec<Slot>,Vec<ProfileSlot>)>{
    let assigned=if let Some(n)=&p.whole{
        let id=ensure_material(doc,w,n)?;
        if native_layer(doc,comp,l)?.material.as_deref()!=Some(&id){
            *doc=materials::assign_graph_native(doc,l,&id).map_err(|e|e.to_string())?;
        }
        Some(id)
    }else{
        set_layer(doc,comp,l,previous.clone())?;
        None
    };
    let mut faces=if p.whole.is_some(){vec![]}else{previous_faces.to_vec()};
    for(face,n) in &p.faces{
        let id=ensure_material(doc,w,n)?;
        if materials::get(doc,&id).and_then(|m|m.resolved(doc).ok()).is_none_or(|s|!face_materials::scalar(&s)){
            return Err("Select Faces supports opaque scalar materials only (no maps, transparency, displacement or scatter)".into());
        }
        faces.retain(|s|s.face!=*face);faces.push(Slot{face:*face,material:id});
    }
    faces.sort_by_key(|s|face_index(s.face));
    let mut regions=if p.whole.is_some(){vec![]}else{previous_regions.to_vec()};
    for(region,n)in &p.regions{
        let id=ensure_material(doc,w,n)?;
        if materials::get(doc,&id).and_then(|m|m.resolved(doc).ok()).is_none_or(|s|!face_materials::scalar(&s)){return Err("Select Profile Regions supports opaque scalar materials only (no maps, transparency, displacement or scatter)".into())}
        regions.retain(|s|s.region!=*region);regions.push(ProfileSlot{region:*region,material:id});
    }
    regions.sort_by_key(|s|s.region.index());
    face_materials::set(doc,l,faces.clone())?;
    face_materials::set_profile(doc,l,regions.clone())?;
    face_materials::validate(doc).map_err(|e|e.to_string())?;
    Ok((assigned,faces,regions))
}
pub(crate) fn assign_preview(doc:&mut Document,w:&str,p:&Plan,l:&str)->Result<()>{
    let c=doc.composition().id.clone();
    let previous=native_layer(doc,&c,l)?.material.clone();let faces=face_materials::slots(doc,l);let regions=face_materials::profile_slots(doc,l);
    apply_plan(doc,w,l,&c,p,&previous,&faces,&regions)?;Ok(())
}
fn find_w<'a>(book:&'a Book,id:&str)->Result<&'a Workflow>{book.workflows.iter().find(|w|w.id==id).ok_or_else(||"Detach live material before deleting its workflow".into())}
fn direct_target(doc:&Document,w:&Workflow,out:&str)->Result<Option<(String,String)>>{
    let has_set=w.nodes.iter().find(|n|n.id==out&&n.kind=="geometry_output").and_then(|n|n.inputs.first().and_then(Option::as_ref))
        .is_some_and(|l|w.nodes.iter().any(|n|n.id==l.node&&n.kind=="set_material"));
    if !has_set{return Ok(None);}
    let (normalized,_)=normalize_material_chain(w,out)?;
    let Some(sink)=normalized.nodes.iter().find(|n|n.id==out&&n.kind=="geometry_output")else{return Ok(None)};
    let Some(node)=sink.inputs.first().and_then(Option::as_ref).and_then(|l|normalized.nodes.iter().find(|n|n.id==l.node))else{return Ok(None)};
    if !node.object_geometry{return Ok(None);}
    let comp=node.item.clone().ok_or("Object Layer composition missing")?;let layer=node.object_layer.clone().ok_or("Object Layer missing")?;
    native_layer(doc,&comp,&layer)?;Ok(Some((comp,layer)))
}
pub fn direct_readiness(doc:&Document,w:&Workflow,out:&str)->Result<()>{
    if direct_target(doc,w,out)?.is_none()||normalize_material_chain(w,out)?.1.is_empty(){return Err("Connect an existing native Object Layer and Material through Set Material to 3D Output".into());}
    if direct_applied(doc,&w.id,out){return Err("Material graph already applied".into());}Ok(())
}
/// Direct native Material owner used by geometry inspection only.
pub fn direct_inspection_owner(doc:&Document,workflow:&str,out:&str)->Option<(String,String)>{
    bindings(doc).ok()?.into_iter().find(|b|b.direct&&b.workflow==workflow&&b.output==out).map(|b|(b.composition,b.layer))
}
pub fn direct_applied(doc:&Document,workflow:&str,out:&str)->bool{
    bindings(doc).is_ok_and(|v|v.iter().any(|b|b.direct&&b.workflow==workflow&&b.output==out))
}
pub fn apply_direct(doc:&Document,workflow:&str,out:&str)->Result<Document>{
    let book=wf::read(doc)?;let w=find_w(&book,workflow)?;direct_readiness(doc,w,out)?;
    let (comp,layer)=direct_target(doc,w,out)?.unwrap();let (_,plan)=normalize_material_chain(w,out)?;
    let mut next=doc.clone();let mut v=bindings(doc)?;
    if v.iter().any(|b|b.composition==comp&&b.layer==layer){return Err("This native layer already has a live Set Material owner".into());}
    let previous=native_layer(doc,&comp,&layer)?.material.clone();let previous_faces=face_materials::slots(doc,&layer);let previous_regions=face_materials::profile_slots(doc,&layer);
    let (assigned,assigned_faces,assigned_regions)=apply_plan(&mut next,workflow,&layer,&comp,&plan,&previous,&previous_faces,&previous_regions)?;
    v.push(Binding{workflow:workflow.into(),output:out.into(),composition:comp,layer,previous,assigned,previous_faces,assigned_faces,previous_regions,assigned_regions,direct:true});
    crate::editor::feature(&mut next,FEATURE);write(&mut next,&v)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
pub fn detach_direct(doc:&Document,workflow:&str,out:&str)->Result<Document>{
    let mut next=doc.clone();if !direct_applied(doc,workflow,out){return Err("No direct live Material binding".into());}
    detach_binding(&mut next,workflow,out,true)?;next.validate().map_err(|e|e.to_string())?;Ok(next)
}
fn current_matches(doc:&Document,b:&Binding)->Result<bool>{
    Ok(native_layer(doc,&b.composition,&b.layer)?.material==b.assigned.clone().or_else(||b.previous.clone())
        && face_materials::slots(doc,&b.layer)==b.assigned_faces
        && face_materials::profile_slots(doc,&b.layer)==b.assigned_regions)
}
fn restore(doc:&mut Document,b:&Binding)->Result<()>{
    set_layer(doc,&b.composition,&b.layer,b.previous.clone())?;
    face_materials::set(doc,&b.layer,b.previous_faces.clone())?;
    face_materials::set_profile(doc,&b.layer,b.previous_regions.clone())
}
pub(crate) fn detach_binding(doc:&mut Document,w:&str,o:&str,restore_prior:bool)->Result<()>{
    let mut v=bindings(doc)?;
    if let Some(i)=v.iter().position(|b|b.workflow==w&&b.output==o){
        let b=v.remove(i);if !current_matches(doc,&b)?{return Err("Detach Set Material before manually reassigning its native layer".into());}
        if restore_prior{restore(doc,&b)?;}write(doc,&v)?;
    }Ok(())
}
fn desired(doc:&Document,book:&Book,old:&[Binding])->Result<Vec<(String,String,String,String,Plan,bool)>>{
    let mut out=vec![];let mut seen=BTreeSet::new();
    let mut owners=crate::modeling_nodes::material_owners(doc)?;
    owners.extend(crate::live_geometry_output::owners(doc)?.into_iter().map(|b|(b.workflow,b.output,b.composition,b.layer)));
    for b in old.iter().filter(|b|b.direct){
        let w=find_w(book,&b.workflow)?;let target=direct_target(doc,w,&b.output)?;
        if target.as_ref().is_some_and(|(c,l)|*c!=b.composition||*l!=b.layer){return Err("Detach live Set Material before changing Object Layer".into());}
        if target.is_some(){owners.push((b.workflow.clone(),b.output.clone(),b.composition.clone(),b.layer.clone()));}
    }
    for (w,o,c,l) in owners{
        let flow=find_w(book,&w)?;let (_,plan)=normalize_material_chain(flow,&o)?;
        let direct=old.iter().any(|b|b.direct&&b.workflow==w&&b.output==o);
        if !plan.is_empty()||direct{
            if !seen.insert((c.clone(),l.clone())){return Err("Multiple Set Material graph outputs cannot own the same native layer".into());}
            out.push((w,o,c,l,plan,direct));
        }
    }
    Ok(out)
}
pub(crate) fn sync(doc:&mut Document,book:&Book)->Result<()>{
    if uses_shared_instance(book){crate::editor::feature(doc,SHARED_INSTANCE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="set_material"){crate::editor::feature(doc,FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.material_face_selection||n.kind=="face_selection"&&n.mode=="rootFaceRange"){crate::editor::feature(doc,face_materials::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="face_selection"&&n.mode=="profileRegionRange"){crate::editor::feature(doc,face_materials::PROFILE_FEATURE);}
    let old=bindings(doc)?;let wants=desired(doc,book,&old)?;let mut next=vec![];
    // Validate against the prior shared ledger before restoring detached
    // source materials. A pre-existing shared binding never silently changes
    // ownership; independent direct branches have no such prior binding.
    for w in &book.workflows{for n in &w.nodes{let _=instance_plan(doc,w,n)?;}}
    for b in &old{
        if !current_matches(doc,b)?{return Err("Live Set Material assignment changed outside its graph; detach first".into());}
        if !wants.iter().any(|(w,o,c,l,_,_)|*w==b.workflow&&*o==b.output&&*c==b.composition&&*l==b.layer){restore(doc,b)?;}
    }
    for(w,o,c,l,p,direct) in wants{
        let previous_binding=old.iter().find(|b|b.workflow==w&&b.output==o&&b.composition==c&&b.layer==l);
        let previous=previous_binding.map(|b|b.previous.clone()).unwrap_or(native_layer(doc,&c,&l)?.material.clone());
        let previous_faces=previous_binding.map(|b|b.previous_faces.clone()).unwrap_or(face_materials::slots(doc,&l));
        let previous_regions=previous_binding.map(|b|b.previous_regions.clone()).unwrap_or(face_materials::profile_slots(doc,&l));
        let (assigned,assigned_faces,assigned_regions)=apply_plan(doc,&w,&l,&c,&p,&previous,&previous_faces,&previous_regions)?;
        next.push(Binding{workflow:w,output:o,composition:c,layer:l,previous,assigned,previous_faces,assigned_faces,previous_regions,assigned_regions,direct});
    }
    write(doc,&next)?;
    if material_flow_used(book){crate::editor::feature(doc,FLOW_FEATURE);}
    sync_instance_materials(doc,book)
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct InstanceBinding{workflow:String,node:String,owner:String,whole:Option<String>,faces:Vec<Slot>}
fn instance_bindings(doc:&Document)->Result<Vec<InstanceBinding>>{
    doc.extensions.get(INSTANCE_EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(vec![]))
}
fn instance_plan(doc:&Document,w:&Workflow,n:&wf::Node)->Result<Option<Plan>>{
    if n.muted||shared_material_link(w,n).is_none()||n.object_layer.is_none()||exact_shared_owner(doc,w,n)?{return Ok(None)}
    // A matching but unapplied 3D Output is only a graph preview. It
    // is not yet a native owner, and must not force a separate Apply before
    // direct Instance can accept the material-bearing branch. Actual ownership
    // conflicts below still fail closed; exact applied owners are reused above.
    let (_,plan)=normalize_material_chain(w,&n.id)?;
    if plan.is_empty(){return Ok(None)}
    if !plan.regions.is_empty(){return Err("Independent native Instance currently supports Cube root regions, not Profile Regions".into())}
    let owner=n.object_layer.as_deref().unwrap();
    let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).ok_or("Missing Instance composition")?;
    let controller=c.layers.iter().find(|l|l.id==owner).ok_or("Missing native Instance owner")?;
    let Some(crate::mograph::Source::Mesh(source))=crate::mograph::source(controller)else{return Err("Instance material needs actual native mesh controller".into())};
    let layer=c.layers.iter().find(|l|l.id==source.as_str()).ok_or("Missing native Instance source")?;
    // An existing shared-output binding may not silently diverge. Detach it
    // explicitly first. Independent controller material never alters source.
    if bindings(doc)?.iter().any(|b|b.workflow==w.id&&b.layer==source.as_str()){return Err("Disconnect shared Instance before diverging its live 3D Output; detach the source material assignment first".into())}
    let item=crate::mograph_geometry::override_item(doc,owner).or(layer.source.as_deref()).and_then(|id|doc.assets.iter().find(|a|a.id==id)).ok_or("Missing Instance material geometry")?;
    if !plan.faces.is_empty()&&(!item.primitive.as_ref().is_some_and(face_materials::certified_primitive)||(plan.whole.is_none()&&crate::lighting::authored_surface(doc,&layer.id).is_none_or(|s|!face_materials::scalar(&s)))){return Err("Independent Instance face material requires certified Cube ancestry and scalar source".into())}
    Ok(Some(plan))
}
pub(crate) fn instance_whole_supported(s:&crate::lighting::Surface)->bool{
    if crate::lighting::scalar_triplanar_height(s){return false;}
    (s.subsurface>0.&&s.model==crate::lighting::Model::MetallicRoughness&&crate::lighting::valid_medium(s))||face_materials::scalar(s)||(crate::ray_scene::mapped_surface_eligible(s)&&s.texture.is_some()&&
        !s.maps.has_height_displacement()&&s.maps.displacement==0.&&s.maps.workflow.is_empty())||
        (s.enabled&&s.model==crate::lighting::Model::MetallicRoughness&&s.transmission==0.&&s.subsurface==0.&&s.emission==0.
            &&s.object_field.is_none()&&s.mapping.triplanar()&&!s.mapping.has_transparent_border()&&s.filter.is_default()
            &&(s.maps.displacement==0.||
                s.maps.has_height_source()&&s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal&&s.maps.displacement.abs()<=1.)
            &&(s.texture.is_some()||s.maps.workflow.contains_key("Image")))
}
/// First native relief tier: direct actual unmodified native Cube source,
/// no imported/derived/cut mesh, no source material mutation. Every actual
/// emitted placement still passes the native welded world-space guard.
fn certified_instance_relief(doc:&Document,owner:&str,s:&crate::lighting::Surface)->bool{
    if !s.mapping.triplanar()||!s.maps.has_height_displacement()||s.maps.displacement_direction!=crate::lighting::DisplacementDirection::ClosedSurfaceNormal||s.maps.displacement.abs()>1.{return false;}
    let Some((c,controller))=doc.compositions.iter().find_map(|c|c.layers.iter().find(|l|l.id==owner).map(|l|(c,l)))else{return false};
    let Some(crate::mograph::Source::Mesh(source))=crate::mograph::source(controller)else{return false};
    let Some(layer)=c.layers.iter().find(|l|l.id==*source)else{return false};
    let item=crate::mograph_geometry::override_item(doc,owner).or(layer.source.as_deref()).and_then(|id|doc.assets.iter().find(|a|a.id==id));
    layer.scene_3d&&layer.spatial_coordinates&&layer.extrusion.is_none()&&layer.opacity==1.
       &&layer.matte.is_none()&&layer.masks.is_empty()&&layer.effects.iter().all(|e|!e.enabled)
       &&layer.tracks.iter().all(|t|t.property!="opacity")&&layer.modifiers.is_empty()
       &&item.is_some_and(|a|a.kind=="mesh"&&a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none())&&crate::closed_displacement::supported_item(doc,a))
}
pub(crate) fn instance_relief_admitted(doc:&Document,owner:&str,s:&crate::lighting::Surface)->bool{
    doc.required_features.iter().any(|f|f==INSTANCE_RELIEF_FEATURE)&&certified_instance_relief(doc,owner,s)
}
pub(crate) fn instance_authored_subsurface(doc:&Document,owner:&str)->bool{
    instance_bindings(doc).ok().and_then(|v|v.into_iter().find(|b|b.owner==owner)).and_then(|b|b.whole)
        .and_then(|id|materials::get(doc,&id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.subsurface>0.)
}
fn certified_instance_subsurface(doc:&Document,owner:&str)->bool{
    let Some((c,controller))=doc.compositions.iter().find_map(|c|c.layers.iter().find(|l|l.id==owner).map(|l|(c,l)))else{return false};
    let Some(crate::mograph::Source::Mesh(source))=crate::mograph::source(controller)else{return false};
    let Some(layer)=c.layers.iter().find(|l|l.id==*source)else{return false};
    let item=crate::mograph_geometry::override_item(doc,owner).or(layer.source.as_deref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id));
    layer.scene_3d&&layer.spatial_coordinates&&layer.extrusion.is_none()&&layer.opacity==1.
        &&layer.matte.is_none()&&layer.masks.is_empty()&&layer.effects.iter().all(|e|!e.enabled)&&layer.modifiers.is_empty()
        &&layer.tracks.iter().all(|t|t.property!="opacity")
        &&item.is_some_and(|a|crate::lighting::closed_subsurface_item(doc,a,crate::document::Time{num:0,den:1}))
}
fn check_instance_materials(doc:&Document,owner:&str,whole:Option<&str>,faces:&[Slot])->Result<()>{
    if let Some(id)=whole{
        let surface=materials::get(doc,id).and_then(|m|m.resolved(doc).ok()).ok_or("Missing Instance material provider")?;
        if !instance_whole_supported(&surface){return Err("Independent Instance supports opaque scalar, UV still-image PBR maps or bounded opaque triplanar graph PBR; UV without Height displacement, closed triplanar Height only on certified raw native Cube".into())}
        if surface.subsurface>0.&&(!doc.required_features.iter().any(|f|f==crate::lighting::CLOSED_SUBSURFACE_FEATURE)||!certified_instance_subsurface(doc,owner)||!faces.is_empty()){return Err("Independent subsurface requires one certified closed native shell, whole opaque material and no selected-face overrides".into())}
        if surface.maps.displacement!=0.&&!certified_instance_relief(doc,owner,&surface){return Err("Independent Instance closed Height relief requires its original unmodified native Cube, opaque triplanar Height and bounded amount ±1; processed/Chip/Bevel geometry is not certified".into())}
        if surface.mapping.triplanar()&&surface.texture.iter().chain(surface.maps.ids()).any(|id|!doc.assets.iter().any(|a|&a.id==id&&a.kind=="image")){
            return Err("Independent Instance triplanar direct texture sources must be still images".into());
        }
        if !faces.is_empty()&&!face_materials::scalar(&surface){return Err("Independent Instance face overrides require an opaque scalar whole/base material".into())}
    }
    for slot in faces{
        if materials::get(doc,&slot.material).and_then(|m|m.resolved(doc).ok()).is_none_or(|s|!face_materials::scalar(&s)){return Err("Independent Instance root-face materials require opaque scalar materials".into())}
    }Ok(())
}
fn sync_instance_materials(doc:&mut Document,book:&Book)->Result<()>{
    let mut result=vec![];let mut seen=BTreeSet::new();
    for w in &book.workflows{for n in &w.nodes{
        let Some(plan)=instance_plan(doc,w,n)?else{continue};
        let owner=n.object_layer.clone().unwrap();if !seen.insert(owner.clone()){return Err("Only one material flow per native Instance controller".into())}
        let mut whole=None;let mut faces=vec![];
        if let Some(provider)=plan.whole{whole=Some(ensure_material(doc,&w.id,&provider)?);}
        for(face,provider)in plan.faces{faces.push(Slot{face,material:ensure_material(doc,&w.id,&provider)?});}
        if whole.as_deref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.subsurface>0.){
            crate::editor::feature(doc,crate::lighting::CLOSED_SUBSURFACE_FEATURE);
        }
        check_instance_materials(doc,&owner,whole.as_deref(),&faces)?;
        if whole.as_deref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.mapping.triplanar()){
            crate::editor::feature(doc,INSTANCE_TRIPLANAR_FEATURE);
        }
        if whole.as_deref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.maps.has_height_displacement()){
            crate::editor::feature(doc,INSTANCE_RELIEF_FEATURE);
        }
        result.push(InstanceBinding{workflow:w.id.clone(),node:n.id.clone(),owner,whole,faces});
    }}
    if result.is_empty(){doc.extensions.remove(INSTANCE_EXT);}else{
        crate::editor::feature(doc,FLOW_FEATURE);
        doc.extensions.insert(INSTANCE_EXT.into(),serde_json::to_value(result).map_err(|e|e.to_string())?);
    }
    Ok(())
}
fn material_flow_used(book:&Book)->bool{
    book.workflows.iter().any(|w|w.nodes.iter().any(|n|unary_model(n)&&n.inputs.first().and_then(Option::as_ref).is_some_and(|l|w.nodes.iter().any(|p|p.id==l.node&&p.kind=="set_material"))))
}
fn validate_instance_materials(doc:&Document,book:&Book)->Result<()>{
    let old=instance_bindings(doc)?;let mut count=0usize;let mut seen=BTreeSet::new();
    for w in &book.workflows{for n in &w.nodes{let Some(plan)=instance_plan(doc,w,n)?else{continue};
        let owner=n.object_layer.as_deref().unwrap();if !seen.insert(owner){return Err("Duplicate native Instance material owner".into())}
        let b=old.iter().find(|b|b.workflow==w.id&&b.node==n.id&&b.owner==owner).ok_or("Missing actual native Instance material binding")?;
        let whole_ok=match (&plan.whole,&b.whole){(Some(p),Some(id))=>provider_matches(doc,id,&w.id,p),(None,None)=>true,_=>false};
        if !whole_ok||b.faces.len()!=plan.faces.len()||plan.faces.iter().zip(&b.faces).any(|((f,p),slot)|*f!=slot.face||!provider_matches(doc,&slot.material,&w.id,p)){
            return Err("Instance material binding does not match actual graph providers".into())
        }
        check_instance_materials(doc,owner,b.whole.as_deref(),&b.faces)?;
        if b.whole.as_deref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.mapping.triplanar())&&
            !doc.required_features.iter().any(|f|f==INSTANCE_TRIPLANAR_FEATURE){return Err("Missing independent Instance triplanar feature".into())}
        if b.whole.as_deref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.maps.has_height_displacement())&&
            !doc.required_features.iter().any(|f|f==INSTANCE_RELIEF_FEATURE){return Err("Missing independent Instance closed Height feature".into())}
count+=1;
    }}
    if count!=old.len(){return Err("Orphan native Instance material binding".into())}
    if (count>0||material_flow_used(book))&&!doc.required_features.iter().any(|f|f==FLOW_FEATURE){return Err("Missing native material flow feature".into())}
    Ok(())
}
/// Controller-owned actual native material IDs; source assignments remain untouched.
pub fn instance_material_ids(doc:&Document,owner:&str)->Option<(Option<String>,Vec<Slot>)>{
    instance_bindings(doc).ok()?.into_iter().find(|b|b.owner==owner).map(|b|(b.whole,b.faces))
}
pub(crate) fn instance_whole_override(doc:&Document,owner:&str)->bool{
    doc.extensions.contains_key(INSTANCE_EXT)&&instance_bindings(doc).ok().is_some_and(|v|v.iter().any(|b|b.owner==owner&&b.whole.is_some()))
}
pub(crate) fn instance_authored_triplanar(doc:&Document,owner:&str)->bool{
    instance_bindings(doc).ok().and_then(|v|v.into_iter().find(|b|b.owner==owner)).and_then(|b|b.whole)
        .and_then(|id|materials::get(doc,&id)).and_then(|m|m.resolved(doc).ok()).is_some_and(|s|s.mapping.triplanar())
}
pub(crate) fn instance_authored_relief_surface(doc:&Document,owner:&str)->Option<crate::lighting::Surface>{
    let id=instance_bindings(doc).ok()?.into_iter().find(|b|b.owner==owner)?.whole?;
    materials::get(doc,&id)?.resolved(doc).ok().filter(|s|instance_relief_admitted(doc,owner,s))
}
pub(crate) fn instance_draw_surface(doc:&Document,owner:&str,source:&crate::document::Layer,cancelled:&dyn Fn()->bool)->crate::Result<Option<crate::lighting::Surface>>{
    instance_draw_surface_inner(doc,owner,source,false,cancelled)
}
/// Geometry-depth inspection is deliberately independent of material alpha.
/// Resolve actual provider metadata and its Height eligibility without decoding
/// color merely to prove opaque appearance. Never use this for a scene render.
pub(crate) fn instance_wire_surface(doc:&Document,owner:&str,source:&crate::document::Layer,cancelled:&dyn Fn()->bool)->crate::Result<Option<crate::lighting::Surface>>{
    instance_draw_surface_inner(doc,owner,source,true,cancelled)
}
fn instance_draw_surface_inner(doc:&Document,owner:&str,source:&crate::document::Layer,geometry_only:bool,cancelled:&dyn Fn()->bool)->crate::Result<Option<crate::lighting::Surface>>{
    let fallback=crate::scene_render_settings::surface(doc,&source.id);
    if owner==source.id||crate::scene_render_settings::layout_active(doc){return Ok(fallback)}
    let fail=|e:&str|crate::error("INVALID_INSTANCE_MATERIAL",owner,e);
    let b=instance_bindings(doc).map_err(|e|fail(&e))?.into_iter().find(|b|b.owner==owner);
    let Some(id)=b.and_then(|b|b.whole)else{return Ok(fallback)};
    let mut surface=materials::get(doc,&id).ok_or_else(||fail("Missing graph material ID"))?.resolved(doc)?;
    if !instance_whole_supported(&surface){return Err(fail("Independent Instance material outside certified opaque scalar/UV or triplanar map scope"))}
    if surface.maps.displacement!=0.&&!instance_relief_admitted(doc,owner,&surface){return Err(fail("Independent Instance closed Height source/feature no longer certified"))}
    // Triplanar proves the exact drawn material at current sample time in
    // scene3d, including bounded graph Image alpha. Legacy UV stays unchanged.
    if !geometry_only&&surface.subsurface==0.&&!surface.mapping.triplanar()&&!face_materials::scalar(&surface)&&!crate::mesh_texture::opaque_base_for_mapped_secondary(doc,&surface,cancelled)?{return Err(fail("Independent Instance UV base image must be an actual fully opaque still"))}
    if let Some(source)=fallback{surface.smooth=source.smooth;surface.imported_normals=source.imported_normals;}
    crate::scene_render_settings::effective_engine(doc).project_surface(&mut surface);surface.maps.suppress_inactive_closed_height();Ok(Some(surface))
}
pub(crate) fn instance_draw_slots(doc:&Document,owner:&str,source:&str)->crate::Result<(Vec<Slot>,Vec<ProfileSlot>)>{
    let mut faces=face_materials::slots(doc,source);let mut regions=face_materials::profile_slots(doc,source);
    if owner!=source{if let Some(b)=instance_bindings(doc).map_err(|e|crate::error("INVALID_INSTANCE_MATERIAL",owner,&e))?.into_iter().find(|b|b.owner==owner){
        if b.whole.is_some(){faces.clear();regions.clear();}
        for slot in b.faces{faces.retain(|v|v.face!=slot.face);faces.push(slot);}
    }}
    Ok((faces,regions))
}
fn provider_matches(doc:&Document,id:&str,w:&str,n:&str)->bool{
    materials::get(doc,id).and_then(|m|m.graph).is_some_and(|g|g.workflow==w&&g.node==n)
}
pub(crate) fn validate(doc:&Document,book:&Book)->Result<()>{
    validate_instance_materials(doc,book)?;
    if uses_shared_instance(book)&&!doc.required_features.iter().any(|f|f==SHARED_INSTANCE_FEATURE){return Err("Missing shared Instance material feature".into())}
    let old=bindings(doc)?;
    if (!old.is_empty()||book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="set_material"))&&!doc.required_features.iter().any(|f|f==FEATURE){return Err("Missing Set Material feature".into());}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.material_face_selection||n.kind=="face_selection"&&n.mode=="rootFaceRange")&&!doc.required_features.iter().any(|f|f==face_materials::FEATURE){return Err("Missing Select Faces feature".into());}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="face_selection"&&n.mode=="profileRegionRange")&&!doc.required_features.iter().any(|f|f==face_materials::PROFILE_FEATURE){return Err("Missing Select Profile Regions feature".into());}
    let wants=desired(doc,book,&old)?;if wants.len()!=old.len(){return Err("Live Set Material graph and native binding disagree".into());}
    for(w,o,c,l,p,direct) in wants{
        let b=old.iter().find(|b|b.workflow==w&&b.output==o&&b.composition==c&&b.layer==l&&b.direct==direct).ok_or("Missing native Set Material binding")?;
        let provider_ok=match (&p.whole,b.assigned.as_deref()){
            (Some(n),Some(id))=>provider_matches(doc,id,&w,n),(None,None)=>true,_=>false
        };
        let mut expected=if p.whole.is_some(){vec![]}else{b.previous_faces.clone()};
        for(face,n) in p.faces{
            let slot=b.assigned_faces.iter().find(|s|s.face==face&&provider_matches(doc,&s.material,&w,&n)).ok_or("Native face material does not match its actual connected provider")?;
            expected.retain(|s|s.face!=face);expected.push(slot.clone());
        }
        expected.sort_by_key(|s|face_index(s.face));
        let mut expected_regions=if p.whole.is_some(){vec![]}else{b.previous_regions.clone()};
        for(region,n)in p.regions{
            let slot=b.assigned_regions.iter().find(|s|s.region==region&&provider_matches(doc,&s.material,&w,&n)).ok_or("Native Profile region material does not match its actual connected provider")?;
            expected_regions.retain(|s|s.region!=region);expected_regions.push(slot.clone());
        }
        expected_regions.sort_by_key(|s|s.region.index());
        if !current_matches(doc,b)?||!provider_ok||expected!=b.assigned_faces||expected_regions!=b.assigned_regions{return Err("Native Set Material does not match the actual connected provider".into());}
    }Ok(())
}
