//! Certified native Cube root-face material slots. Stable modeling lineage,
//! not render triangle IDs. Scalar opaque materials only in first increment.
use crate::{document::{Document,Layer,ProjectItem},geometry::{Geometry,Evaluated},lighting::{Surface,Model},quad_model::{Face,FACES,Operation},text3d::materials};
use serde::{Serialize,Deserialize};
use std::collections::{BTreeMap,BTreeSet};
pub const FEATURE:&str="cube-face-materials.v1";
pub const EXT:&str="org.aetherflow.native-face-materials";
pub const PROFILE_FEATURE:&str="profile-region-materials.v1";
pub const PROFILE_EXT:&str="org.aetherflow.profile-region-materials";
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum ProfileRegion{Front,Back,Side}
pub const PROFILE_REGIONS:[ProfileRegion;3]=[ProfileRegion::Front,ProfileRegion::Back,ProfileRegion::Side];
impl ProfileRegion{
    pub fn label(self)->&'static str{match self{Self::Front=>"Front cap",Self::Back=>"Back cap",Self::Side=>"Sides / bevel / chips"}}
    pub fn index(self)->usize{match self{Self::Front=>0,Self::Back=>1,Self::Side=>2}}
    fn from_native(r:crate::procedural_geometry::Region)->Self{match r{crate::procedural_geometry::Region::Front=>Self::Front,crate::procedural_geometry::Region::Back=>Self::Back,crate::procedural_geometry::Region::Side=>Self::Side}}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSlot{pub region:ProfileRegion,pub material:String}
pub fn profile_slots(doc:&Document,id:&str)->Vec<ProfileSlot>{
    doc.extensions.get(PROFILE_EXT).and_then(|v|v.get(id)).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}
fn profile_book(doc:&Document)->Result<BTreeMap<String,Vec<ProfileSlot>>>{
    doc.extensions.get(PROFILE_EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(BTreeMap::new()))
}
pub(crate) fn set_profile(doc:&mut Document,id:&str,slots:Vec<ProfileSlot>)->Result<()>{
    let mut all=profile_book(doc)?;
    if slots.is_empty(){all.remove(id);}else{all.insert(id.into(),slots);crate::editor::feature(doc,PROFILE_FEATURE);}
    if all.is_empty(){doc.extensions.remove(PROFILE_EXT);}else{doc.extensions.insert(PROFILE_EXT.into(),serde_json::to_value(all).map_err(|e|e.to_string())?);}
    Ok(())
}
pub(crate) fn certified_profile(p:&crate::primitives::Primitive)->bool{
    matches!(&p.geometry,Some(Geometry::Shape(_)))
    ||matches!(&p.geometry,Some(Geometry::Solid(s)) if matches!(s.form,crate::profile_solid::Form::Bevel{..}|crate::profile_solid::Form::RoundedBevel{..}))
    ||matches!(&p.geometry,Some(Geometry::StoneModifiers(s)) if matches!(s.source,crate::stone_modifiers::Source::Profile{..}))
    ||matches!(&p.geometry,Some(Geometry::ProfileCollection(r)) if !matches!(r.operation,crate::profile_collection::Operation::Fill))
}
pub(crate) fn actual_profile_regions(g:&Evaluated)->bool{
    g.regions.len()==g.mesh.1.len()&&PROFILE_REGIONS.iter().all(|r|g.regions.iter().any(|q|ProfileRegion::from_native(*q)==*r))
}

type Result<T>=std::result::Result<T,String>;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot{pub face:Face,pub material:String}
fn index(face:Face)->usize{FACES.iter().position(|f|*f==face).unwrap()}
pub fn slots(doc:&Document,id:&str)->Vec<Slot>{
    doc.extensions.get(EXT).and_then(|v|v.get(id)).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}
fn book(doc:&Document)->Result<BTreeMap<String,Vec<Slot>>>{
    doc.extensions.get(EXT).map(|v|serde_json::from_value(v.clone()).map_err(|e|e.to_string())).unwrap_or(Ok(BTreeMap::new()))
}
pub(crate) fn set(doc:&mut Document,id:&str,slots:Vec<Slot>)->Result<()>{
    let mut all=book(doc)?;
    if slots.is_empty(){all.remove(id);}else{all.insert(id.into(),slots);crate::editor::feature(doc,FEATURE);}
    if all.is_empty(){doc.extensions.remove(EXT);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(all).map_err(|e|e.to_string())?);}
    Ok(())
}
pub fn scalar(s:&Surface)->bool{
    s.enabled&&s.model!=Model::Holdout&&s.texture.is_none()&&s.maps.is_empty()&&s.mapping.is_default()&&s.object_field.is_none()
      &&s.transmission==0.&&s.transmission_roughness==0.&&s.subsurface==0.
}
fn certified(item:&ProjectItem)->bool{
    item.primitive.as_ref().is_some_and(certified_primitive)
}
pub(crate) fn certified_primitive(p:&crate::primitives::Primitive)->bool{
    if p.kind=="cube"&&p.geometry.is_none(){return true;}
    matches!(&p.geometry,Some(Geometry::Cube{..}))
}
fn layer_item<'a>(doc:&'a Document,l:&Layer)->Option<&'a ProjectItem>{l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id))}
pub(crate) fn validate(doc:&Document)->crate::Result<()>{
    let fail=|m:&str|crate::error("INVALID_FACE_MATERIAL",EXT,m);
    let all=book(doc).map_err(|e|fail(&e))?;
    if !all.is_empty()&&!doc.required_features.iter().any(|x|x==FEATURE){return Err(fail("Missing Cube face materials feature"));}
    for(id,slots)in all{
        let l=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==id).ok_or_else(||fail("Native face material layer missing"))?;
        if !l.scene_3d||l.extrusion.is_some()||!layer_item(doc,l).is_some_and(certified)||slots.is_empty()||slots.len()>6{
            return Err(fail("Face regions currently require an existing native Cube or Cube Inset/Extrude/Smooth lineage, with ordered native bevel, excluding arbitrary deformation"));
        }
        if l.material.as_ref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).or_else(||crate::lighting::authored_surface(doc,&l.id)).is_none_or(|s|!scalar(&s)){
            return Err(fail("Base material of a face-assigned Cube must be opaque scalar shading (no maps, transmission or scatter)"));
        }
        if let Some(item)=layer_item(doc,l){if let Some(Geometry::Cube{steps,..})=item.primitive.as_ref().and_then(|p|p.geometry.as_ref()){
            if steps.iter().any(|s|matches!(s.op,Operation::Bevel{..}|Operation::SegmentedBevel{..})){
                let evaluated=crate::geometry::evaluate(doc,item.primitive.as_ref().unwrap().geometry.as_ref().unwrap(),crate::document::Time{num:0,den:1})?;
                if evaluated.lineage.len()!=evaluated.mesh.1.len()||crate::quad_model::FACES.iter().any(|f|!evaluated.lineage.iter().any(|l|l.root==*f&&!generated_bevel(steps,l))){
                    return Err(fail("Ordered bevel must retain every authored Cube root region"));
                }
            }
        }}
        let mut seen=BTreeSet::new();
        for s in slots{
            if !seen.insert(index(s.face))||materials::get(doc,&s.material).and_then(|m|m.resolved(doc).ok()).is_none_or(|s|!scalar(&s)){
                return Err(fail("Face material slots require distinct root-face identities and opaque scalar materials"));
            }
        }
    }
    let pfail=|m:&str|crate::error("INVALID_FACE_MATERIAL",PROFILE_EXT,m);
    let profiles=profile_book(doc).map_err(|e|pfail(&e))?;
    if !profiles.is_empty()&&!doc.required_features.iter().any(|x|x==PROFILE_FEATURE){return Err(pfail("Missing native Profile region materials feature"));}
    for(id,slots)in profiles{
        let l=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==id).ok_or_else(||pfail("Native Profile region layer missing"))?;
        let primitive=layer_item(doc,l).and_then(|a|a.primitive.as_ref()).filter(|p|certified_profile(p)).ok_or_else(||pfail("Profile regions require native closed Extrude, Bevel, Profile Stone or closed Profile Collection; not Cube, Fill, Remesh or arbitrary mesh"))?;
        if !l.scene_3d||l.extrusion.is_some()||!self::slots(doc,&id).is_empty()||slots.is_empty()||slots.len()>3{return Err(pfail("Profile regions require a native closed Profile layer with distinct compatible region slots"));}
        let g=crate::geometry::evaluate(doc,primitive.geometry.as_ref().unwrap(),crate::document::Time{num:0,den:1})?;
        if !actual_profile_regions(&g){return Err(pfail("Actual profile mesh has no complete Front/Back/Side semantic regions"));}
        if l.material.as_ref().and_then(|id|materials::get(doc,id)).and_then(|m|m.resolved(doc).ok()).or_else(||crate::lighting::authored_surface(doc,&l.id)).is_none_or(|s|!scalar(&s)){
            return Err(pfail("Base material of a region-assigned Profile must be opaque scalar shading (no maps, transmission or scatter)"));
        }
        let mut seen=BTreeSet::new();
        for slot in slots{
            if !seen.insert(slot.region)||materials::get(doc,&slot.material).and_then(|m|m.resolved(doc).ok()).is_none_or(|s|!scalar(&s)){
                return Err(pfail("Profile material slots require distinct semantic regions and opaque scalar materials"));
            }
        }
    }
    Ok(())
}
fn generated_bevel(steps:&[crate::quad_model::Step],l:&crate::quad_model::Lineage)->bool{
    l.generated.as_ref().is_some_and(|(id,_)|steps.iter().any(|s|s.id==*id&&matches!(s.op,Operation::Bevel{..}|Operation::SegmentedBevel{..})))
}
/// Resolve actual source cage lineage once per native draw. Geometry and
/// authored slot IDs are stable over certified Inset/Extrude/Smooth edits.
pub(crate) fn draw_surfaces(doc:&Document,layer:&Layer,owner:&str,item:Option<&ProjectItem>,procedural:Option<&Evaluated>,faces:&[[usize;3]])->crate::Result<Option<Vec<Option<Surface>>>>{
    let (slots,profile_slots)=crate::geometry_material::instance_draw_slots(doc,owner,&layer.id)?;
    if crate::scene_render_settings::layout_active(doc){return Ok(None)}
    if !profile_slots.is_empty(){
        let fail=||crate::error("INVALID_FACE_MATERIAL",&layer.id,"Actual drawn mesh has no certified Front/Back/Side Profile region lineage");
        if !slots.is_empty()||!item.and_then(|a|a.primitive.as_ref()).is_some_and(certified_profile){return Err(fail())}
        let g=procedural.filter(|g|g.mesh.1.as_slice()==faces&&actual_profile_regions(g)).ok_or_else(fail)?;
        let mut surfaces:[Option<Surface>;3]=std::array::from_fn(|_|None);
        for slot in profile_slots{
            let mut surface=materials::get(doc,&slot.material).ok_or_else(fail)?.resolved(doc)?;
            if !scalar(&surface){return Err(fail())}
            crate::scene_render_settings::effective_engine(doc).project_surface(&mut surface);
            surfaces[slot.region.index()]=Some(surface);
        }
        return Ok(Some(g.regions.iter().map(|&r|surfaces[ProfileRegion::from_native(r).index()].clone()).collect()))
    }
    if slots.is_empty(){return Ok(None);}
    let fail=||crate::error("INVALID_FACE_MATERIAL",&layer.id,"Actual drawn mesh has no certified Cube root lineage");
    let item=item.filter(|item|certified(item)).ok_or_else(fail)?;
    let mut surfaces:[Option<Surface>;6]=std::array::from_fn(|_|None);
    for slot in slots{
        let mut surface=materials::get(doc,&slot.material).ok_or_else(fail)?.resolved(doc)?;
        if !scalar(&surface){return Err(fail());}
        // Geometry normals remain the actual mesh's; material does not own
        // its triangulation or tessellation. Same native engine projection.
        crate::scene_render_settings::effective_engine(doc).project_surface(&mut surface);
        surfaces[index(slot.face)]=Some(surface);
    }
    let roots:Vec<Option<Face>>=if let Some(g)=procedural{
        if g.lineage.len()!=faces.len(){return Err(fail());}
        let steps=match item.primitive.as_ref().and_then(|p|p.geometry.as_ref()){Some(Geometry::Cube{steps,..})=>steps.as_slice(),_=>&[]};
        if crate::quad_model::FACES.iter().any(|f|!g.lineage.iter().any(|q|q.root==*f&&!generated_bevel(steps,q))){return Err(fail())}
        // A fresh bevel strip/corner is not a true original root face.
        // It receives whole/base material, never arbitrary Top ancestry.
        g.lineage.iter().map(|q|(!generated_bevel(steps,q)).then_some(q.root)).collect()
    }else{
        let p=item.primitive.as_ref().unwrap();
        let raw=crate::primitives::geometry(p)?;
        if raw.1.as_slice()!=faces||faces.len()!=12{return Err(fail());}
        FACES.into_iter().flat_map(|f|[Some(f),Some(f)]).collect()
    };
    Ok(Some(roots.into_iter().map(|f|f.and_then(|f|surfaces[index(f)].clone())).collect()))
}
