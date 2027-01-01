//! Bounded object-local non-destructive geometry deformations. Source
//! geometry and UV charts remain authored independently; the live recipe
//! evaluates actual welded vertices and inverse-transpose corner normals.
use crate::{document::{Document,Time},geometry::{self,Evaluated,Geometry,invalid},
    procedural_geometry::{Region,MAX_FACES,MAX_VERTICES},quad_model::Lineage,Result};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="geometry-twist-bend.v1";
type V=[f64;3];
type UV=[f64;2];
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Kind { Twist,Bend }
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Anchor { #[default] Lower,Upper }
fn unit_scale()->V{[1.;3]}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Step{
    pub id:String,pub kind:Kind,
    pub position:V,pub rotation:V,
    pub lower:f64,pub upper:f64,pub angle:f64,
    pub anchor:Anchor,pub subdivisions:u8,
    #[serde(default="unit_scale")]pub input_scale:V,
}
impl Step{
    pub fn new(kind:Kind)->Self{Self{id:"deform".into(),kind,position:[0.;3],rotation:[0.;3],lower:-102.4,upper:102.4,angle:45.,anchor:Anchor::Lower,subdivisions:2,input_scale:[1.;3]}}
    pub fn validate(&self)->Result<()>{
        let max_angle=match self.kind{Kind::Twist=>360.,Kind::Bend=>180.};
        if self.id.is_empty()||self.id.len()>128||self.position.iter().any(|v|!(-1e5..=1e5).contains(v))
            ||self.rotation.iter().any(|v|!(-36000. ..=36000.).contains(v))
            ||!(-1e5..=1e5).contains(&self.lower)||!(-1e5..=1e5).contains(&self.upper)
            ||self.upper-self.lower<0.1||!(-max_angle..=max_angle).contains(&self.angle)
            ||self.subdivisions>4||self.input_scale.iter().any(|v|!(0.01..=100.).contains(v)){
            return Err(invalid("Twist/Bend: finite independent locator, ordered limits with span >=0.1 px, angle Twist ±360/Bend ±180, subdivisions 0–4 and input scale 0.01–100"));
        }Ok(())
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",deny_unknown_fields)]
pub enum Source { Native{source:String},Recipe{geometry:Box<Geometry>} }
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Stack {pub source:Source,pub steps:Vec<Step>}
impl Stack{
    pub fn validate(&self)->Result<()>{
        if self.steps.is_empty()||self.steps.len()>8||self.steps.iter().enumerate().any(|(i,s)|self.steps[..i].iter().any(|p|p.id==s.id)){return Err(invalid("Use 1–8 unique Twist/Bend modifier steps"));}
        match &self.source{
            Source::Native{source} if source.is_empty()=>return Err(invalid("Connect a native mesh source")),
            Source::Recipe{geometry} if matches!(geometry.as_ref(),Geometry::Deform(_)|Geometry::StoneModifiers(_)|Geometry::CellTerraces(_)|Geometry::Remesh(_)|Geometry::ProfileCollection(_)|Geometry::WaterSurface(_))=>return Err(invalid("Use one ordered deformation stack, not recursively nested deformers")),
            Source::Recipe{geometry}=>geometry.validate()?,_=>{}
        }
        for step in &self.steps{step.validate()?;}Ok(())
    }
}
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(v:V,s:f64)->V{v.map(|x|x*s)}
fn mix<const N:usize>(a:[f64;N],b:[f64;N],t:f64)->[f64;N]{std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)}
fn dot(a:V,b:V)->f64{a.iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(v:V)->Result<V>{let len=dot(v,v).sqrt();if !len.is_finite()||len<1e-12{return Err(invalid("Degenerate deformation normal or triangle"))}Ok(mul(v,len.recip()))}
pub fn rotate(mut p:V,rotation:V,inverse:bool)->V{
    let rot=rotation.map(|v|v.to_radians().sin_cos());
    let pairs=[(1,2),(2,0),(0,1)];
    for i in 0..3{let axis=if inverse{2-i}else{i};let(a,b)=pairs[axis];let(s,c)=rot[axis];let s=if inverse{-s}else{s};let x=p[a]*c-p[b]*s;p[b]=p[a]*s+p[b]*c;p[a]=x;}p
}
fn scale_normal(n:V,scale:V)->Result<V>{unit(std::array::from_fn(|i|n[i]/scale[i]))}
#[derive(Clone,Copy)]struct Corner{index:usize,uv:Option<UV>,normal:V}
impl Corner{
    fn mix(self,b:Self,index:usize,t:f64)->Self{Self{index,uv:self.uv.zip(b.uv).map(|(a,b)|mix(a,b,t)),normal:mix(self.normal,b.normal,t)}}
}
#[derive(Clone)]struct Triangle{corners:[Corner;3],region:Region,lineage:Option<Lineage>}
struct Mesh{points:Vec<V>,faces:Vec<Triangle>}
impl Mesh{
    fn from_base(base:&Evaluated,scale:V)->Result<Self>{
        let points=base.mesh.0.iter().map(|v|std::array::from_fn(|i|(v[i]as f64-base.center.get(i).copied().unwrap_or(0.))*scale[i])).collect();
        let faces=base.mesh.1.iter().enumerate().map(|(i,f)|{
            let normal=base.normals.get(i).ok_or_else(||invalid("Missing base corner normals"))?;
            let uv=base.uvs.get(i).copied().flatten();
            let mut corners=[Corner{index:0,uv:None,normal:[0.;3]};3];
            for j in 0..3{corners[j]=Corner{index:f[j],uv:uv.map(|v|v[j]),normal:scale_normal(normal[j],scale)?};}
            Ok(Triangle{corners,region:base.regions.get(i).copied().unwrap_or(Region::Side),lineage:base.lineage.get(i).cloned()})
        }).collect::<Result<Vec<_>>>()?;
        Ok(Self{points,faces})
    }
    fn budget(&self)->Result<()>{
        if self.faces.len()>MAX_FACES-1||self.points.len()>MAX_VERTICES{return Err(invalid("Deformation exceeds 65,535 triangles or 100,000 vertices"))}Ok(())
    }
    fn edge_vertex(&mut self,a:usize,b:usize,t:f64,cache:&mut BTreeMap<(usize,usize),usize>)->usize{
        let key=(a.min(b),a.max(b));*cache.entry(key).or_insert_with(||{let v=self.points.len();let (a,b,t)=if a<=b{(a,b,t)}else{(b,a,1.-t)};self.points.push(mix(self.points[a],self.points[b],t));v})
    }
    // Insert the exact two limit planes into the welded triangle stream.
    // Corners retain independent UV/normal charts at seams.
    fn split_plane(&mut self,y:f64)->Result<()>{
        let mut edges=BTreeMap::new();let mut out=Vec::new();
        for tri in std::mem::take(&mut self.faces){
            let q=tri.corners;let dist=q.map(|c|self.points[c.index][1]-y);
            if dist.iter().all(|v|*v>=-1e-10)||dist.iter().all(|v|*v<=1e-10){out.push(tri);continue;}
            for sign in [-1.,1.]{
                let mut poly=vec![];
                for i in 0..3{
                    let j=(i+1)%3;let a=q[i];let b=q[j];let da=dist[i];let db=dist[j];
                    if da*sign>=-1e-10{poly.push(a);}
                    if da*db<0.&&da.abs()>1e-10&&db.abs()>1e-10{
                        let t=da/(da-db);let index=self.edge_vertex(a.index,b.index,t,&mut edges);self.points[index][1]=y;
                        poly.push(a.mix(b,index,t));
                    }
                }
                if poly.len()>=3{for i in 1..poly.len()-1{let corners=[poly[0],poly[i],poly[i+1]];if corners[0].index!=corners[1].index&&corners[1].index!=corners[2].index&&corners[2].index!=corners[0].index{out.push(Triangle{corners,region:tri.region,lineage:tri.lineage.clone()})}}}
                if out.len()>MAX_FACES-1||self.points.len()>MAX_VERTICES{return Err(invalid("Limit-plane refinement exceeds geometry budget"));}
            }
        }
        self.faces=out;self.budget()
    }
    fn refine(&mut self)->Result<()>{
        if self.faces.len()>(MAX_FACES-1)/4{return Err(invalid("Reduce Deformer subdivisions to stay within triangle budget"))}
        let mut edges=BTreeMap::new();let mut out=Vec::with_capacity(self.faces.len()*4);
        for tri in std::mem::take(&mut self.faces){
            let[a,b,c]=tri.corners;
            let (ab,bc,ca)=(a.mix(b,self.edge_vertex(a.index,b.index,0.5,&mut edges),0.5),
                b.mix(c,self.edge_vertex(b.index,c.index,0.5,&mut edges),0.5),
                c.mix(a,self.edge_vertex(c.index,a.index,0.5,&mut edges),0.5));
            for corners in [[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]{out.push(Triangle{corners,region:tri.region,lineage:tri.lineage.clone()});}
            if self.points.len()>MAX_VERTICES{return Err(invalid("Deformer vertex budget exceeded"))}
        }
        self.faces=out;Ok(())
    }
    fn apply(&mut self,s:&Step)->Result<()>{
        s.validate()?;
        // Exact zero-angle bypass: a displaced/rotated locator cannot
        // perturb the input with an unnecessary inverse/forward float
        // rotation. Explicit input sizing remains an editable operation.
        if s.angle==0. {
            if s.input_scale!=[1.;3]{
                for p in &mut self.points{for i in 0..3{p[i]*=s.input_scale[i];}
                    if p.iter().any(|v|!(-1e7..=1e7).contains(v)){return Err(invalid("Deformed mesh exceeds finite coordinate bounds"));}
                }
                for tri in &mut self.faces{for c in &mut tri.corners{c.normal=scale_normal(c.normal,s.input_scale)?;}}
            }
            return self.budget();
        }
        // Optional input scaling precedes both the locator and the actual
        // deformation. An ordinary locator movement does not move the mesh.
        for p in &mut self.points{*p=rotate(sub(std::array::from_fn(|i|p[i]*s.input_scale[i]),s.position),s.rotation,true);}
        for tri in &mut self.faces{for c in &mut tri.corners{c.normal=rotate(scale_normal(c.normal,s.input_scale)?,s.rotation,true);}}
        if s.angle!=0.{
            self.split_plane(s.lower)?;self.split_plane(s.upper)?;
            for _ in 0..s.subdivisions{self.refine()?;}
            let k=s.angle.to_radians()/(s.upper-s.lower);
            if s.kind==Kind::Bend&&self.points.iter().any(|p|p[1]>=s.lower-1e-10&&p[1]<=s.upper+1e-10&&1.-k*p[0]<0.1){return Err(invalid("Bend radius intersects the input cross-section; reduce angle, widen range or move the locator"));}
            // Explicit resolution admission: preserve hard range boundaries
            // but refuse triangles that under-sample the actual angle.
            if self.faces.iter().any(|f|{let ys=f.corners.map(|c|self.points[c.index][1].clamp(s.lower,s.upper));let hi=ys.into_iter().fold(f64::NEG_INFINITY,f64::max);let lo=ys.into_iter().fold(f64::INFINITY,f64::min);(hi-lo)*k.abs()>std::f64::consts::PI/6.+1e-9}){
                return Err(invalid("Increase Deformer subdivisions: a face spans more than 30 degrees of curvature"));
            }
            let original=self.points.clone();
            for (p,q) in self.points.iter_mut().zip(&original){*p=map(*q,s).0;}
            for tri in &mut self.faces{let y=tri.corners.iter().map(|c|original[c.index][1]).sum::<f64>()/3.;for c in &mut tri.corners{
                // Use the triangle's active band, not an arbitrary side at
                // a split-plane corner; Twist can have a physical tangent
                // discontinuity exactly where the clamp starts/ends.
                let (_,jac)=map_with_band(original[c.index],s,y>s.lower&&y<s.upper);
                c.normal=unit(add(add(mul(cross(jac[1],jac[2]),c.normal[0]),mul(cross(jac[2],jac[0]),c.normal[1])),mul(cross(jac[0],jac[1]),c.normal[2])))?;
            }}
        }
        for p in &mut self.points{*p=add(rotate(*p,s.rotation,false),s.position);if p.iter().any(|v|!(-1e7..=1e7).contains(v)){return Err(invalid("Deformed mesh exceeds finite coordinate bounds"));}}
        for tri in &mut self.faces{for c in &mut tri.corners{c.normal=unit(rotate(c.normal,s.rotation,false))?;}}
        self.budget()
    }
    fn finish(self,side_tint:V)->Result<Arc<Evaluated>>{
        // Validate the exact f32 vertex records consumed by native GPU and
        // ray geometry, not just a higher-precision intermediate mesh.
        let points=self.points.iter().map(|v|v.map(|x|x as f32)).collect::<Vec<_>>();
        let mut faces=Vec::with_capacity(self.faces.len());let mut normals=Vec::new();let mut uvs=Vec::new();let mut regions=Vec::new();let mut lineage=Vec::new();
        for tri in self.faces{
            let f=tri.corners.map(|c|c.index);let [a,b,c]=f.map(|i|self.points[i]);let normal=unit(cross(sub(b,a),sub(c,a)))?;
            let [a,b,c]=f.map(|i|points[i].map(f64::from));let stored_normal=unit(cross(sub(b,a),sub(c,a)))?;
            if dot(normal,stored_normal)<=0.{return Err(invalid("Deformation is below representable native mesh precision"));}
            faces.push(f);normals.push(tri.corners.map(|c|c.normal));
            uvs.push(if tri.corners.iter().all(|c|c.uv.is_some()){Some(tri.corners.map(|c|c.uv.unwrap()))}else{None});
            regions.push(tri.region);if let Some(id)=tri.lineage{lineage.push(id);}
        }
        Ok(Arc::new(Evaluated{lineage,mesh:Arc::new((points,faces)),
            uvs:Arc::new(uvs),regions,normals,side_tint,center:[0.;2]}))
    }
}
/// Local Y is the independent locator's axis. Lower anchor fixes the
/// lower segment; upper anchor reflects Y before/after the same analytic
/// map. Beyond the other limit, carry the whole cross-section rigidly.
fn map(p:V,s:&Step)->(V,[V;3]){map_with_band(p,s,p[1]>s.lower&&p[1]<s.upper)}
fn map_with_band(mut p:V,s:&Step,band:bool)->(V,[V;3]){
    let upper=s.anchor==Anchor::Upper;let (lo,hi)=if upper{p[1]=-p[1];(-s.upper,-s.lower)}else{(s.lower,s.upper)};
    let k=s.angle.to_radians()/(hi-lo);if k==0.{if upper{p[1]=-p[1];}return(p,[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]])}
    let t=(p[1]-lo).clamp(0.,hi-lo);let theta=k*t;let (sn,cs)=theta.sin_cos();
    let (mut dest,mut jac)=match s.kind{
        Kind::Twist=>{let x=p[0]*cs+p[2]*sn;let z=-p[0]*sn+p[2]*cs;let d=if band{k}else{0.};
            ([x,p[1],z],[[cs,0.,-sn],[d*z,1.,-d*x],[sn,0.,cs]])},
        Kind::Bend=>{let tail=p[1]-lo-t;let a=if band{1.-k*p[0]}else{1.};
            // 1-cos(theta) evaluated without catastrophic cancellation.
            let dx=2.*(theta*0.5).sin().powi(2)/k;
            ([dx+p[0]*cs+tail*sn,lo+sn/k-p[0]*sn+tail*cs,p[2]],
             [[cs,-sn,0.],[a*sn,a*cs,0.],[0.,0.,1.]])}
    };
    if upper{dest[1]=-dest[1];for col in &mut jac{col[1]=-col[1];}jac[1]=mul(jac[1],-1.);}
    (dest,jac)
}
pub(crate) fn native_base(doc:&Document,id:&str)->Result<(Arc<Evaluated>,V)>{
    let item=doc.assets.iter().find(|a|a.id==id&&a.kind=="mesh").ok_or_else(||invalid("Deformer source must be an existing native mesh asset"))?;
    let p=item.primitive.as_ref().filter(|p|p.geometry.is_none()).ok_or_else(||invalid("Use a native primitive source or a connected native modeling recipe"))?;
    if p.kind=="plane"{return Err(invalid("Open native Plane is a planar decal, not a certified solid deformation source"));}
    let mesh=crate::primitives::geometry(p)?;
    let scale=crate::primitives::source_scale(item).map(|v|v*item.size[0].min(item.size[1])*0.32);
    // Base vertex and corner records are immutable by source identity.
    type Bases=Mutex<Vec<Arc<Evaluated>>>;static BASES:OnceLock<Bases>=OnceLock::new();
    let bases=BASES.get_or_init(Default::default);
    if let Some(v)=bases.lock().unwrap().iter().find(|b|Arc::ptr_eq(&b.mesh,&mesh)){return Ok((v.clone(),scale));}
    let uvs=crate::primitives::texture_coordinates(p)?;
    let normals=crate::primitives::shading_normals(p,&mesh,[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]);
    let regions=vec![Region::Side;mesh.1.len()];
    let v=Arc::new(Evaluated{lineage:vec![],mesh,uvs,regions,normals,side_tint:[1.;3],center:[0.;2]});
    let mut cache=bases.lock().unwrap();if cache.len()>=8{cache.remove(0);}cache.push(v.clone());Ok((v,scale))
}
pub fn evaluate(doc:&Document,stack:&Stack,time:Time)->Result<Arc<Evaluated>>{
    stack.validate()?;
    let (base,scale)=match &stack.source{
        Source::Native{source}=>native_base(doc,source)?,
        Source::Recipe{geometry}=>{
            let scale=if let Geometry::Cube{source,..}=geometry.as_ref(){doc.assets.iter().find(|a|a.id==*source).map_or([1.;3],crate::primitives::source_scale)}else{[1.;3]};
            (geometry::evaluate(doc,geometry,time)?,scale)
        }
    };
    // Mesh Arc identity captures current evaluated topology and any animated
    // upstream recipe; immutable output is shared by all raster/ray passes.
    type Cache=Mutex<Vec<(Arc<Evaluated>,V,Vec<Step>,Arc<Evaluated>)>>;
    static CACHE:OnceLock<Cache>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
    if let Some((_,_,_,v))=cache.lock().unwrap().iter().find(|(b,s,steps,_)|Arc::ptr_eq(&b.mesh,&base.mesh)&&b.side_tint==base.side_tint&&b.center==base.center&&*s==scale&&*steps==stack.steps){return Ok(v.clone());}
    let mut mesh=Mesh::from_base(&base,scale)?;
    for step in &stack.steps{mesh.apply(step)?;}
    let v=mesh.finish(base.side_tint)?;let mut cache=cache.lock().unwrap();if cache.len()>=4{cache.remove(0);}cache.push((base,scale,stack.steps.clone(),v.clone()));Ok(v)
}

#[cfg(test)]
mod analytic_tests{
    use super::*;
    fn near(a:V,b:V){assert!(sub(a,b).iter().all(|v|v.abs()<1e-8),"{a:?} {b:?}")}
    #[test]
    fn analytic_bend_twist_exact_anchors_and_rigid_beyond_range(){
        let mut s=Step::new(Kind::Bend);s.lower=0.;s.upper=100.;s.angle=90.;let r=100./std::f64::consts::FRAC_PI_2;
        near(map([2.,-40.,3.],&s).0,[2.,-40.,3.]);
        near(map([0.,100.,3.],&s).0,[r,r,3.]);
        near(map([0.,130.,3.],&s).0,[r+30.,r,3.]);
        near(map([5.,130.,3.],&s).0,[r+30.,r-5.,3.]);
        s.anchor=Anchor::Upper;
        near(map([2.,140.,3.],&s).0,[2.,140.,3.]);
        near(map([0.,-30.,3.],&s).0,[r+30.,100.-r,3.]);
        s.kind=Kind::Twist;s.anchor=Anchor::Lower;
        let h=2f64.sqrt();
        near(map([h,50.,0.],&s).0,[1.,50.,-1.]);
        near(map([h,140.,0.],&s).0,[0.,140.,-h]);
        s.anchor=Anchor::Upper;near(map([h,140.,0.],&s).0,[h,140.,0.]);near(map([h,-20.,0.],&s).0,[0.,-20.,-h]);
    }
    #[test]
    fn analytic_jacobian_matches_finite_difference_both_anchor_sides(){
        for kind in [Kind::Twist,Kind::Bend]{for anchor in [Anchor::Lower,Anchor::Upper]{
            let mut s=Step::new(kind);s.anchor=anchor;s.lower=-50.;s.upper=150.;s.angle=-86.;
            for y in [-100.,20.,200.]{
                let p=[5.,y,3.];let (_,jac)=map(p,&s);
                for i in 0..3{let mut a=p;let mut b=p;a[i]-=1e-4;b[i]+=1e-4;let numerical=mul(sub(map(b,&s).0,map(a,&s).0),5000.);
                    assert!(sub(jac[i],numerical).iter().all(|x|x.abs()<1e-8),"{kind:?}/{anchor:?}/{y}");}
                assert!(dot(jac[0],cross(jac[1],jac[2]))>0.1);
            }
        }}
    }
}

/// The scoped editor deliberately accepts only a native-preset base, not
/// arbitrary profile/graph dependencies that need a separate read grant.
pub(crate) fn editable_native_source(doc:&Document,comp:&str,layer:&str)->Result<(String,String)>{
    let l=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==layer))
        .filter(|l|l.scene_3d&&l.extrusion.is_none()).ok_or_else(||invalid("Choose an existing native 3D Deformer layer"))?;
    let old=l.source.as_ref().ok_or_else(||invalid("Layer lacks a native mesh source"))?;
    let g=doc.assets.iter().find(|a|a.id==*old).and_then(geometry::recipe).ok_or_else(||invalid("Choose a Twist/Bend source"))?;
    let Geometry::Deform(stack)=g else{return Err(invalid("Choose a Twist/Bend source"));};
    let Source::Native{source}=&stack.source else{return Err(invalid("Edit node-authored profile/face recipe modifiers in Node Editor"));};
    Ok((old.clone(),source.clone()))
}
pub(crate) fn fork_native_edit(doc:&Document,comp:&str,layer:&str,asset_id:&str,expected_source:&str,expected_base:&str,steps:&[Step])->Result<Document>{
    let (old,base)=editable_native_source(doc,comp,layer)?;
    if old!=expected_source||base!=expected_base||!crate::primitives::object_id_fresh(doc,asset_id){return Err(invalid("Deformation source changed or fresh source ID already exists"));}
    let mut asset=doc.assets.iter().find(|a|a.id==old).cloned().ok_or_else(||invalid("Missing native mesh source"))?;
    let stack=Stack{source:Source::Native{source:base},steps:steps.to_vec()};evaluate(doc,&stack,Time::new(0,1)?)?;
    asset.id=asset_id.into();asset.primitive.as_mut().unwrap().geometry=Some(Geometry::Deform(stack));
    let mut next=doc.clone();next.assets.push(asset);
    let target=next.compositions.iter_mut().find(|c|c.id==comp).unwrap().layers.iter_mut().find(|l|l.id==layer).unwrap();target.source=Some(asset_id.into());
    next.validate()?;Ok(next)
}
