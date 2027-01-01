//! Bounded live planar profile collection. Each member uses the original
//! certified local native profile kernel. No mesh union, bake or duplication
//! of authored sources. The collection is an explicitly disjoint mesh group.
use crate::{document::{Document,Time,Track},geometry::{self,Evaluated,Geometry,Modifier,Profile,invalid},profile_solid::{Form,Solid},stone_modifiers::{Source,Stack,Step},Result};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeSet,sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="profile-collection.v1";
pub const LIMIT:usize=4;
const MAX_FACES:usize=32768;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Member{pub source:String,pub offset:[f64;2]}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Operation{
    Fill,
    Extrude{depth:f64,animation:Option<Track>,side_tint:[f64;3]},
    Bevel{depth:f64,width:f64},
    Stone{depth:f64,steps:Vec<Step>},
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recipe{pub members:Vec<Member>,pub operation:Operation}
pub fn valid_offset(v:[f64;2])->bool{v.iter().all(|n|(-10000. ..=10000.).contains(n))}
impl Recipe{
    pub fn validate(&self)->Result<()>{
        let mut ids=BTreeSet::new();
        if !(2..=LIMIT).contains(&self.members.len())||self.members.iter().any(|m|m.source.is_empty()||!ids.insert(&m.source)||!valid_offset(m.offset)){
            return Err(invalid("Profile Collection requires 2–4 distinct native profiles and finite ±10000 px local XY offsets"));
        }
        if let Operation::Stone{steps,..}=&self.operation{
            if steps.iter().any(|s|!matches!(s,Step::FractureChip{..}|Step::EdgeBevel{..})){
                return Err(invalid("Collection Stone supports convex Fracture / Chip and Edge Bevel only; other geometry fields require independent branches"));
            }
        }
        for m in &self.members{self.member_recipe(m)?.validate()?;}
        Ok(())
    }
    pub fn member_recipe(&self,m:&Member)->Result<Geometry>{
        Ok(match &self.operation{
            Operation::Fill=>Geometry::Solid(Solid{shape:m.source.clone(),guide:None,form:Form::Fill,metric_uvs:false,fine_relief:false,edge_relief:false,linear_levels:None}),
            Operation::Extrude{depth,animation,side_tint}=>Geometry::Shape(Profile{shape:m.source.clone(),modifiers:vec![Modifier::Extrude{depth:*depth,animation:animation.clone(),side_tint:*side_tint}]}),
            Operation::Bevel{depth,width}=>Geometry::Solid(Solid{shape:m.source.clone(),guide:None,form:Form::Bevel{depth:*depth,width:*width},metric_uvs:false,fine_relief:false,edge_relief:false,linear_levels:None}),
            Operation::Stone{depth,steps}=>Geometry::StoneModifiers(Stack{source:Source::Profile{shape:m.source.clone(),depth:*depth},steps:steps.clone()}),
        })
    }
}
fn oriented_normal(p:[[f32;3];3])->[f64;3]{
    let [a,b,c]=p.map(|v|v.map(f64::from));
    let x=std::array::from_fn::<_,3,_>(|i|b[i]-a[i]);let y=std::array::from_fn::<_,3,_>(|i|c[i]-a[i]);
    [x[1]*y[2]-x[2]*y[1],x[2]*y[0]-x[0]*y[2],x[0]*y[1]-x[1]*y[0]]
}
type Entry=(Vec<(Arc<Evaluated>,[f64;2])>,Arc<Evaluated>);
static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();
pub fn evaluate(doc:&Document,r:&Recipe,time:Time)->Result<Arc<Evaluated>>{
    r.validate()?;
    let parts=r.members.iter().enumerate().map(|(i,m)|{
        geometry::evaluate(doc,&r.member_recipe(m)?,time).and_then(|g|{
            // Closed collections expose homologous semantic profile regions
            // only when every individual actual component retains all three.
            // Fill remains an explicitly open, non-region-assignable mesh.
            if !matches!(r.operation,Operation::Fill)&&!crate::face_materials::actual_profile_regions(&g){
                return Err(invalid("Closed Profile Collection member lacks native Front/Back/Side lineage"));
            }
            Ok((g,m.offset))
        }).map_err(|e|invalid(&format!("Profile Collection member {} ({}): {}",i+1,m.source,e.message)))
    }).collect::<Result<Vec<_>>>()?;
    let cache=CACHE.get_or_init(Default::default);
    if let Some((_,g))=cache.lock().unwrap().iter().find(|(old,_)|old.len()==parts.len()&&old.iter().zip(&parts).all(|((a,x),(b,y))|Arc::ptr_eq(a,b)&&x==y)){
        crate::profile_capture::count("3D profile collection cached mesh",1);
        return Ok(g.clone())
    }
    let mut vertices=vec![];let mut faces=vec![];let mut uvs=vec![];let mut normals=vec![];let mut regions=vec![];
    let mut bounds:Vec<([f32;2],[f32;2])>=vec![];
    for (i,(g,offset)) in parts.iter().enumerate(){
        if faces.len()+g.mesh.1.len()>MAX_FACES||vertices.len()+g.mesh.0.len()>MAX_FACES{return Err(invalid("Profile Collection exceeds 32768 vertices or triangles; simplify members"))}
        let first=vertices.len();let mut lo=[f32::INFINITY;2];let mut hi=[f32::NEG_INFINITY;2];
        for p in &g.mesh.0{
            let world:[f64;3]=[f64::from(p[0])-g.center[0]+offset[0],f64::from(p[1])-g.center[1]+offset[1],f64::from(p[2])];
            let q=world.map(|x|x as f32);
            if q.iter().any(|x|!x.is_finite())||(0..3).any(|k|(f64::from(q[k])-world[k]).abs()>0.002){return Err(invalid("Profile Collection placement loses native vertex precision"))}
            for k in 0..2{lo[k]=lo[k].min(q[k]);hi[k]=hi[k].max(q[k]);}
            vertices.push(q);
        }
        if bounds.iter().any(|(a,b)|(0..2).all(|k|lo[k]<=b[k]+0.01&&hi[k]>=a[k]-0.01)){
            return Err(invalid(&format!("Profile Collection member {} overlaps another placed XY extent; separate offsets (not a Boolean union)",i+1)));
        }
        bounds.push((lo,hi));
        for f in &g.mesh.1{
            let a=oriented_normal(f.map(|i|g.mesh.0[i]));
            let q=f.map(|i|i+first);let b=oriented_normal(q.map(|i|vertices[i]));
            if a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>()<=0.||b.iter().map(|x|x*x).sum::<f64>()<=1e-20{return Err(invalid("Profile Collection placement would invert or collapse a real f32 facet"))}
            faces.push(q);
        }
        uvs.extend(g.uvs.iter().copied());normals.extend(g.normals.iter().copied());regions.extend(&g.regions);
    }
    // Each member retains its native indexed topology and independently
    // evaluated local UVs. Different members have disjoint XY bounds, so
    // no cross-member contact or self-intersection is introduced.
    let side_tint=parts[0].0.side_tint;
    if parts.iter().any(|(g,_)|g.side_tint!=side_tint){return Err(invalid("Collection operation must share one side tint"))}
    let result=Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((vertices,faces)),uvs:Arc::new(uvs),normals,regions,side_tint,center:[0.;2]});
    crate::profile_capture::count("3D profile collection merged mesh",1);
    let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((parts,result.clone()));Ok(result)
}
