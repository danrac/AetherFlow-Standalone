//! Non-destructive certified convex native stone modeling. Actual half-space
//! clipped facets and chamfer faces; optional bounded star-shaped deformation.
//! There is deliberately no arbitrary mesh Boolean or closed Height admission.
use crate::{document::{Document,Time},geometry::{self,Evaluated,Geometry,invalid},
    procedural_geometry::Region,Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,Mutex,OnceLock}};
pub const DECORATIVE_BEVEL_PROFILE_FEATURE:&str="decorative-monotone-bevel-profile.v1";
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct BevelProfileSample {pub points:Vec<[f64;2]>,pub requires_local:bool}
pub const CUSTOM_BEVEL_PROFILE_FEATURE:&str="cube-edge-bevel-profile.v1";
#[path="stone_bevel_profile.rs"] mod bevel_profile;
pub const SEGMENTED_BEVEL_FEATURE:&str="segmented-cube-edge-bevel.v1";
#[path="stone_rounded_cube.rs"] mod rounded_cube;
pub const FEATURE:&str="stone-geometry-modifiers.v1";
pub const CURVED_PROFILE_FEATURE:&str="stone-curved-profile.v1";
#[path="stone_curved_profile.rs"] mod curved_profile;
#[path="stone_fissure.rs"] mod fissure;
pub use fissure::{GrooveKnot,GroovePath};
pub const FISSURE_FEATURE:&str=fissure::FEATURE;
pub const PLANAR_FISSURE_FEATURE:&str="stone-planar-fissure.v1";
pub const FACET_FEATURE:&str="stone-directional-facet.v1";
#[path="stone_shoulder.rs"] mod shoulder;
pub use shoulder::ShoulderRow;
pub const SHOULDER_FEATURE:&str="stone-fracture-shoulder.v1";
pub const MULTI_SHOULDER_FEATURE:&str="stone-multi-fracture-shoulder.v1";
type V=[f64;3];type UV=[f64;2];
const MAX_PLANES:usize=72;const MAX_FACES:usize=8192;
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,b:f64)->V{a.map(|x|x*b)}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:V)->f64{dot(a,a).sqrt()}
fn unit(a:V)->Result<V>{let l=len(a);if !l.is_finite()||l<=1e-12{return Err(invalid("Degenerate stone plane"))}Ok(mul(a,l.recip()))}
fn basis(n:V)->Result<(V,V)>{let r=if n[2].abs()<0.9{[0.,0.,1.]}else{[0.,1.,0.]};let u=unit(cross(r,n))?;Ok((u,cross(n,u)))}
fn mean(p:impl Iterator<Item=V>)->V{let(mut s,mut n)=([0.;3],0);for p in p{s=add(s,p);n+=1;}mul(s,1./n.max(1) as f64)}
fn no(v:&bool)->bool{!*v}
fn one_segment()->u8{1}
fn is_one_segment(v:&u8)->bool{*v==1}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Source{Cube{source:String},Profile{shape:String,depth:f64}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recess{pub focus:[f64;2],pub radius:f64}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Step{
    FractureChip{id:String,seed:u32,count:u8,depth:f64,scale:f64,irregularity:f64,front_only:bool,
        #[serde(default,skip_serializing_if="Option::is_none")]focus:Option<[f64;2]>,#[serde(default,skip_serializing_if="no")]bypass:bool},
    EdgeBevel{id:String,width:f64,#[serde(default="one_segment",skip_serializing_if="is_one_segment")]segments:u8,#[serde(default,skip_serializing_if="Option::is_none")]profile:Option<String>,#[serde(default,skip_serializing_if="no")]bypass:bool},
    SurfaceDeform{id:String,seed:u32,depth:f64,scale:f64,irregularity:f64,subdivisions:u8,#[serde(default,skip_serializing_if="Option::is_none")]recess:Option<Recess>,#[serde(default,skip_serializing_if="no")]bypass:bool},
    FractureShoulder{id:String,rows:Vec<ShoulderRow>,#[serde(default,skip_serializing_if="Vec::is_empty")]smooth_seams:Vec<u8>,#[serde(default,skip_serializing_if="no")]bypass:bool},
    DirectionalFacet{id:String,paths:Vec<GroovePath>,section:Vec<[f64;2]>,taper:f64,#[serde(default,skip_serializing_if="no")]bypass:bool},
    FissureGroove{id:String,paths:Vec<GroovePath>,seed:u32,irregularity:f64,profile:f64,#[serde(default,skip_serializing_if="no")]planar_cap:bool,#[serde(default,skip_serializing_if="no")]bypass:bool},
}
impl Step{
    pub fn chip()->Self{Self::FractureChip{id:"chip".into(),seed:17,count:3,depth:9.,scale:1.2,irregularity:0.65,front_only:true,focus:None,bypass:false}}
    pub fn bevel()->Self{Self::EdgeBevel{id:"bevel".into(),width:1.5,segments:1,profile:None,bypass:false}}
    pub fn deform()->Self{Self::SurfaceDeform{id:"surface".into(),seed:23,depth:6.,scale:3.0,irregularity:0.65,subdivisions:2,recess:None,bypass:false}}
    pub fn shoulder()->Self{let s=|h:f64|vec![[-9.,0.],[-4.,-0.2*h],[-2.,0.1*h],[0.,h],[2.,0.8*h],[9.,0.]];Self::FractureShoulder{id:"shoulder".into(),smooth_seams:vec![],rows:vec![ShoulderRow{point:[-0.5,0.1],section:s(0.)},ShoulderRow{point:[-0.2,0.05],section:s(3.)},ShoulderRow{point:[0.15,-0.08],section:s(3.5)},ShoulderRow{point:[0.5,-0.2],section:s(0.)}],bypass:false}}
    pub fn facet()->Self{Self::DirectionalFacet{id:"facet".into(),paths:vec![GroovePath{knots:vec![GrooveKnot::new([-0.5,-0.3],30.,7.),GrooveKnot::new([0.1,-0.42],30.,7.),GrooveKnot::new([0.6,-0.3],26.,6.)]}],section:vec![[-1.,0.],[-0.65,-0.35],[-0.30,1.],[0.1,0.85],[1.,0.]],taper:0.3,bypass:false}}
    pub fn fissure()->Self{Self::FissureGroove{id:"fissure".into(),paths:vec![GroovePath::default_path()],seed:17,irregularity:0.3,profile:1.0,planar_cap:false,bypass:false}}
    pub fn id(&self)->&str{match self{Self::FractureChip{id,..}|Self::EdgeBevel{id,..}|Self::SurfaceDeform{id,..}|Self::FissureGroove{id,..}|Self::DirectionalFacet{id,..}|Self::FractureShoulder{id,..}=>id}}
    pub fn set_id(&mut self,v:String){match self{Self::FractureChip{id,..}|Self::EdgeBevel{id,..}|Self::SurfaceDeform{id,..}|Self::FissureGroove{id,..}|Self::DirectionalFacet{id,..}|Self::FractureShoulder{id,..}=>*id=v}}
    fn bypass(&self)->bool{match self{Self::FractureChip{bypass,..}|Self::EdgeBevel{bypass,..}|Self::SurfaceDeform{bypass,..}|Self::FissureGroove{bypass,..}|Self::DirectionalFacet{bypass,..}|Self::FractureShoulder{bypass,..}=>*bypass}}
    pub fn bevel_profile(&self)->Option<&str>{match self{Self::EdgeBevel{profile,..}=>profile.as_deref(),_=>None}}
    pub fn segmented_bevel(&self)->bool{matches!(self,Self::EdgeBevel{segments,..} if *segments>1)}
    pub fn planar_fissure(&self)->bool{matches!(self,Self::FissureGroove{planar_cap:true,..})}
    pub fn validate(&self)->Result<()>{
        let valid=match self{
            Self::FractureShoulder{rows,smooth_seams,..}=>shoulder::valid(rows,smooth_seams),
            Self::DirectionalFacet{paths,section,taper,..}=>fissure::valid_facet(paths,section,*taper),
            Self::FissureGroove{paths,seed,irregularity,profile,..}=>fissure::valid(paths,*seed,*irregularity,*profile),
            Self::FractureChip{seed,count,depth,scale,irregularity,focus,..}=>*seed<=65534&&(1..=6).contains(count)&&(0.1..=200.).contains(depth)&&(0.2..=4.).contains(scale)&&(0. ..=1.).contains(irregularity)&&focus.is_none_or(|p|p.iter().all(|v|(-1. ..=1.).contains(v))),
            Self::EdgeBevel{width,segments,profile,..}=>(0.1..=100.).contains(width)&&(1..=12).contains(segments)&&profile.as_ref().is_none_or(|p|!p.is_empty()&&(2..=5).contains(segments)),
            Self::SurfaceDeform{seed,depth,scale,irregularity,subdivisions,recess,..}=>*seed<=65534&&(0. ..=100.).contains(depth)&&(0.25..=12.).contains(scale)&&(0. ..=1.).contains(irregularity)&&(1..=3).contains(subdivisions)&&recess.as_ref().is_none_or(|r|(0.1..=1.5).contains(&r.radius)&&r.focus.iter().all(|v|(-1. ..=1.).contains(v))),
        };
        if self.id().is_empty()||self.id().len()>128||!valid{return Err(invalid("Invalid stone modifier controls (finite positive cut/bevel, bounded field, 1–6 cuts or 1–3 subdivisions)"))}Ok(())
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Stack{pub source:Source,pub steps:Vec<Step>}
impl Stack{
    pub fn has_custom_bevel_profile(&self)->bool{self.steps.iter().any(|s|s.bevel_profile().is_some())}
    pub fn has_segmented_bevel(&self)->bool{self.steps.iter().any(Step::segmented_bevel)}
    pub fn has_shoulder(&self)->bool{self.steps.iter().any(|s|matches!(s,Step::FractureShoulder{..}))}
    pub fn has_multiple_shoulders(&self)->bool{self.steps.iter().filter(|s|matches!(s,Step::FractureShoulder{..})).count()>1}
    pub fn has_facet(&self)->bool{self.steps.iter().any(|s|matches!(s,Step::DirectionalFacet{..}))}
    pub fn active_facet(&self)->bool{self.steps.iter().any(|s|matches!(s,Step::DirectionalFacet{bypass:false,..}))}
    pub fn has_planar_fissure(&self)->bool{self.steps.iter().any(Step::planar_fissure)}
    pub fn has_fissure(&self)->bool{self.steps.iter().any(|s|matches!(s,Step::FissureGroove{..}))}
    pub fn active_fissure(&self)->bool{self.steps.iter().any(|s|matches!(s,Step::FissureGroove{bypass:false,..}))}
    pub fn source_id(&self)->&str{match &self.source{Source::Cube{source}=>source,Source::Profile{shape,..}=>shape}}
    pub fn validate(&self)->Result<()>{
        if self.source_id().is_empty()||matches!(&self.source,Source::Profile{depth,..} if !(0.1..=1000.).contains(depth))||self.steps.is_empty()||self.steps.len()>8{return Err(invalid("Connect a native Cube or one certified static convex closed Profile extrusion and 1–8 steps"))}
        if self.steps.iter().any(|s|s.segmented_bevel()&&!s.bypass())&&(!matches!(&self.source,Source::Cube{..})||self.steps.iter().filter(|s|!s.bypass()).count()!=1){
            return Err(invalid("Segmented Edge Bevel currently requires a standalone raw native Cube; use one segment for ordered or profile stacks"));
        }
        let mut rank=0;let mut ids=BTreeSet::new();let mut cuts=0u8;let mut bevels=0;let mut deforms=0;let mut shoulders=0;
        for s in &self.steps{s.validate()?;if !ids.insert(s.id()){return Err(invalid("Stone modifier IDs must be unique"))}
            if s.bypass(){continue}let r=match s{Step::FractureChip{count,..}=>{cuts=cuts.saturating_add(*count);0},Step::EdgeBevel{..}=>{bevels+=1;0},Step::FractureShoulder{..}=>{deforms+=1;shoulders+=1;2},Step::SurfaceDeform{..}|Step::FissureGroove{..}|Step::DirectionalFacet{..}=>{deforms+=1;2}};
            if r<rank||cuts>8||bevels>1||(deforms>1&&(deforms!=shoulders||shoulders>3)){return Err(invalid("Order: Fracture/Chip and Edge Bevel cut the convex hull; Fissure Groove, Directional Facet, Surface Deform and Fracture Shoulders are terminal actual geometry fields. Move Edge Bevel before a groove/ledge; post-groove bevel is not supported. Up to eight cuts, one bevel and one field (or three disjoint shoulders)."))}rank=r;
        }Ok(())
    }
}
#[derive(Clone)]struct Chart{origin:V,offset:UV,axes:[V;2]}
impl Chart{fn at(&self,p:V)->UV{let a=sub(p,self.origin);std::array::from_fn(|i|self.offset[i]+dot(a,self.axes[i]))}}
#[derive(Clone)]struct Plane{n:V,h:f64,chart:Chart,region:Region}
#[derive(Clone)]struct Hull{points:Vec<V>,faces:Vec<(usize,Vec<usize>)>}
fn bounds(points:&[V])->(V,V){(std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min)),std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max)))}
fn extent(points:&[V])->f64{let(a,b)=bounds(points);len(sub(b,a)).max(1.)}
fn metric_plane(n:V,h:f64,center:V,scale:f64)->Result<Plane>{let(u,v)=basis(n)?;Ok(Plane{n,h,chart:Chart{origin:center,offset:[0.5;2],axes:[mul(u,1./scale),mul(v,1./scale)]},region:Region::Side})}
fn original_plane(p:[V;3],uv:[UV;3],region:Region)->Result<Plane>{
    let a=sub(p[1],p[0]);let b=sub(p[2],p[0]);let n=unit(cross(a,b))?;let aa=dot(a,a);let bb=dot(b,b);let ab=dot(a,b);let det=aa*bb-ab*ab;if det<=1e-16{return Err(invalid("Degenerate base UV chart"))}
    let axes=std::array::from_fn(|i|{let x=uv[1][i]-uv[0][i];let y=uv[2][i]-uv[0][i];add(mul(a,(x*bb-y*ab)/det),mul(b,(y*aa-x*ab)/det))});
    Ok(Plane{n,h:dot(n,p[0]),chart:Chart{origin:p[0],offset:uv[0],axes},region})
}
fn manifold(faces:&[[usize;3]])->bool{let mut edges=BTreeMap::<(usize,usize),(u32,i32)>::new();for f in faces{if f[0]==f[1]||f[1]==f[2]||f[2]==f[0]{return false}for(a,b)in[(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}}edges.values().all(|&(n,s)|n==2&&s==0)}
fn base_planes(base:&Evaluated,points:&[V])->Result<Vec<Plane>>{
    if points.len()>128||base.mesh.1.len()>256||!manifold(&base.mesh.1){return Err(invalid("Use a certified static straight convex base, not a curved/imported mesh"))}
    let tol=extent(points)*2e-6;let mut planes:Vec<Plane>=Vec::new();
    for (i,f) in base.mesh.1.iter().enumerate(){let p=f.map(|i|points[i]);let uv=base.uvs[i].ok_or_else(||invalid("Missing native base UV"))?;let plane=original_plane(p,uv,base.regions[i])?;
        if points.iter().any(|q|dot(*q,plane.n)>plane.h+tol){return Err(invalid("Stone modifiers require convex outward closed source geometry"))}
        if let Some(prior)=planes.iter().find(|q|dot(q.n,plane.n)>1.-1e-8&&(q.h-plane.h).abs()<tol){
            if p.iter().zip(uv).any(|(p,uv)|prior.chart.at(*p).into_iter().zip(uv).any(|(a,b)|(a-b).abs()>1e-4)){return Err(invalid("Base has a split planar UV chart; use native convex Shape extrusion or Cube"))}
        }else{planes.push(plane);}
    }
    if !(4..=16).contains(&planes.len()){return Err(invalid("Use a simple native convex source with 4–16 planar faces"))}Ok(planes)
}
fn intersect(planes:&[Plane],extent:f64,interior:V)->Result<Hull>{intersect_bounded(planes,extent,interior,MAX_PLANES,256)}
fn intersect_bounded(planes:&[Plane],extent:f64,interior:V,plane_limit:usize,point_limit:usize)->Result<Hull>{
    if planes.len()>plane_limit{return Err(invalid("Stone facet budget exceeded; reduce cuts/bevel"))}
    let tol=extent*1e-7;
    if planes.iter().any(|p|p.h-dot(p.n,interior)<tol*8.){return Err(invalid("Cut or bevel would consume the safe solid interior; reduce depth/width"))}
    let mut points:Vec<V>=Vec::new();
    for i in 0..planes.len(){for j in i+1..planes.len(){for k in j+1..planes.len(){let(a,b,c)=(&planes[i],&planes[j],&planes[k]);let det=dot(a.n,cross(b.n,c.n));if det.abs()<=1e-9{continue}
        let q=mul(add(add(mul(cross(b.n,c.n),a.h),mul(cross(c.n,a.n),b.h)),mul(cross(a.n,b.n),c.h)),det.recip());
        if !q.iter().all(|v|v.is_finite())||planes.iter().any(|p|dot(p.n,q)>p.h+tol){continue}
        if !points.iter().any(|p|len(sub(*p,q))<=tol*4.){points.push(q)}
    }}}
    if points.len()<4||points.len()>point_limit{return Err(invalid("Closed stone hull failed vertex budget or collapsed"))}
    let mut faces=vec![];for(i,p)in planes.iter().enumerate(){let mut f=points.iter().enumerate().filter(|(_,q)|(dot(p.n,**q)-p.h).abs()<=tol*5.).map(|(j,_)|j).collect::<Vec<_>>();if f.len()<3{continue}
        let center=mean(f.iter().map(|&j|points[j]));let(u,v)=basis(p.n)?;
        f.sort_by(|&a,&b|{let a=sub(points[a],center);let b=sub(points[b],center);dot(a,v).atan2(dot(a,u)).total_cmp(&dot(b,v).atan2(dot(b,u)))});
        let area=f.iter().zip(f.iter().cycle().skip(1)).take(f.len()).map(|(&a,&b)|dot(cross(sub(points[a],center),sub(points[b],center)),p.n)).sum::<f64>()*0.5;
        if area<=tol*tol*20.{return Err(invalid("Cut leaves an unstable tiny facet; reduce depth or use a different seed"))}faces.push((i,f));
    }
    let mut edges=BTreeMap::<(usize,usize),(u32,i32)>::new();for(_,f)in &faces{for(&a,&b)in f.iter().zip(f.iter().cycle().skip(1)).take(f.len()){let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}}
    if faces.len()<4||edges.values().any(|&(n,s)|n!=2||s!=0){return Err(invalid("Stone hull did not produce a welded outward two-manifold"))}Ok(Hull{points,faces})
}
fn random(s:&mut u64)->f64{*s=s.wrapping_add(0x9e3779b97f4a7c15);let mut z=*s;z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);z^=z>>31;(z>>11)as f64/(1u64<<53)as f64}
fn chip(planes:&mut Vec<Plane>,hull:&Hull,step:&Step,center:V,span:f64)->Result<Hull>{
    let Step::FractureChip{seed,count,depth,scale,irregularity,front_only,focus,..}=step else{unreachable!()};
    let(min,max)=bounds(&hull.points);let min_span=(0..3).map(|k|max[k]-min[k]).fold(f64::INFINITY,f64::min);
    if *depth>min_span*0.36{return Err(invalid("Chip depth exceeds 36% of shortest solid dimension"))}
    let mut state=u64::from(*seed);let mut candidates=hull.points.iter().enumerate().filter(|(_,p)|!*front_only||p[2]>=max[2]-span*1e-5).map(|(i,p)|{
        let rank=if let Some(f)=focus{(0..2).map(|k|{let x=(p[k]-min[k])/(max[k]-min[k])*2.-1.;(x-f[k]).powi(2)}).sum::<f64>()+random(&mut state)*0.04}else{random(&mut state)};(rank,i)
    }).collect::<Vec<_>>();candidates.sort_by(|a,b|a.0.total_cmp(&b.0));
    if candidates.len()<usize::from(*count){return Err(invalid("More chips than admitted distinct front corners; reduce count"))}
    let mut current=hull.clone();
    for (_,i) in candidates.into_iter().take(usize::from(*count)){
        let p=hull.points[i];let adjacent=hull.faces.iter().filter(|(_,f)|f.contains(&i)).map(|(id,_)|*id).collect::<Vec<_>>();
        if adjacent.len()<3{return Err(invalid("Chip seed did not select a stable convex corner"))}
        let n=unit(adjacent.iter().fold([0.;3],|sum,&id|{let a=planes[id].n;let w=if a[2]>0.5{*scale}else{1.};add(sum,mul(a,w*(1.+*irregularity*(random(&mut state)-0.5)*1.3)))}))?;
        let support=current.points.iter().map(|q|dot(*q,n)).fold(f64::NEG_INFINITY,f64::max);
        // Avoid re-cutting a previously removed corner or aimlessly clipping a
        // distant face. The seeded plane is supported at the selected corner.
        if (support-dot(p,n)).abs()>span*1e-5{return Err(invalid("Chip corners overlap; reduce cut depth/count or choose another focus"))}
        let d=*depth*(1.+*irregularity*(random(&mut state)-0.5)*0.65);let plane=metric_plane(n,support-d,center,span)?;
        planes.push(plane);let id=planes.len()-1;current=intersect(planes,span,center)?;
        if !current.faces.iter().any(|(p,_)|*p==id){return Err(invalid("Chip plane did not form a real cap"))}
    }Ok(current)
}
fn bevel(planes:&mut Vec<Plane>,hull:&Hull,width:f64,center:V,span:f64)->Result<Hull>{
    let mut edges=BTreeMap::<(usize,usize),Vec<usize>>::new();for(i,f)in &hull.faces{for(&a,&b)in f.iter().zip(f.iter().cycle().skip(1)).take(f.len()){edges.entry((a.min(b),a.max(b))).or_default().push(*i)}}
    let before=planes.len();for((a,_),p)in edges{if p.len()!=2{return Err(invalid("Invalid bevel adjacency"))}let u=planes[p[0]].n;let v=planes[p[1]].n;let c=dot(u,v).clamp(-1.,1.);if c>0.99999{continue}let n=unit(add(u,v))?;let cut=width*((1.-c)*0.5).sqrt();let h=dot(n,hull.points[a])-cut;planes.push(metric_plane(n,h,center,span)?);if planes.len()>MAX_PLANES{return Err(invalid("Bevel plane budget exceeded"))}}
    let result=intersect(planes,span,center)?;
    if !hull.faces.iter().all(|(i,_)|result.faces.iter().any(|(j,_)|j==i))||result.faces.iter().filter(|(i,_)|*i>=before).count()==0{return Err(invalid("Bevel would remove existing fracture facet; reduce width"))}Ok(result)
}
#[derive(Clone)]struct Face{p:[usize;3],uv:[UV;3],group:usize,region:Region}
struct Mesh{points:Vec<V>,faces:Vec<Face>}
impl Mesh{
    fn from_hull(h:Hull,planes:&[Plane])->Self{let mut points=h.points;let mut faces=vec![];for(i,f)in h.faces{let center=mean(f.iter().map(|&j|points[j]));let c=points.len();points.push(center);let plane=&planes[i];for(&a,&b)in f.iter().zip(f.iter().cycle().skip(1)).take(f.len()){let p=[c,a,b];faces.push(Face{p,uv:p.map(|j|plane.chart.at(points[j])),group:i,region:plane.region});}}Self{points,faces}}
    fn deform(&mut self,step:&Step,center:V,span:f64)->Result<()>{
        let Step::SurfaceDeform{seed,depth,scale,irregularity,subdivisions,recess,..}=step else{unreachable!()};if *depth==0.{return Ok(())}
        for _ in 0..*subdivisions{if self.faces.len()*4>MAX_FACES{return Err(invalid("Stone deformation exceeds 8192 triangle per-object budget"))}let mut edges=BTreeMap::new();let mut new=vec![];
            for f in self.faces.drain(..){let mut mid=|a:usize,b:usize|*edges.entry((a.min(b),a.max(b))).or_insert_with(||{let i=self.points.len();self.points.push(mul(add(self.points[a],self.points[b]),0.5));i});let[a,b,c]=f.p;let ab=mid(a,b);let bc=mid(b,c);let ca=mid(c,a);let [u,v,w]=f.uv;let m=|a:UV,b:UV|[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5];let(uv,vw,wu)=(m(u,v),m(v,w),m(w,u));for(p,uv)in[([a,ab,ca],[u,uv,wu]),([ab,b,bc],[uv,v,vw]),([ca,bc,c],[wu,vw,w]),([ab,bc,ca],[uv,vw,wu])]{new.push(Face{p,uv,group:f.group,region:f.region});}}
            self.faces=new;
        }
        let radius=self.points.iter().map(|p|len(sub(*p,center))).fold(f64::INFINITY,f64::min);
        if *depth>radius*0.4{return Err(invalid("Surface Deform depth exceeds 40% of shortest safe interior radius"))}
        let field=crate::object_field::Field{seed:*seed,frequency:*scale as f32,..Default::default()};field.validate()?;
        let old=self.points.clone();let(lo,hi)=bounds(&old);let smooth=|v:f64|{let v=v.clamp(0.,1.);v*v*(3.-2.*v)};
        for p in &mut self.points{let d=sub(*p,center);let l=len(d);let v=2.*f64::from(field.value(d.map(|x|(x/(span*0.5))as f32)))-1.;let h=if let Some(r)=recess{
            let xy=std::array::from_fn::<_,2,_>(|k|(p[k]-lo[k])/(hi[k]-lo[k])*2.-1.);let distance=(xy[0]-r.focus[0]).hypot(xy[1]-r.focus[1]);
            let footprint=smooth(1.-distance/r.radius);let front=smooth(1.-(hi[2]-p[2])/((hi[2]-lo[2])*0.35));
            -footprint*front*(1.-*irregularity*0.45*(v+1.))
        }else{v.signum()*v.abs().powf(1.-*irregularity*0.5)};*p=add(center,mul(d,1.+h*depth/l));}
        // Every vertex remains on its original radial ray with positive
        // radius. Cones of convex source triangles have disjoint interiors;
        // deformation cannot cross them. Require oriented f32 payload as well.
        for f in &self.faces{let[a,b,c]=f.p.map(|i|self.points[i].map(|v|v as f32).map(f64::from));let x=f.p.map(|i|old[i]);let n=cross(sub(b,a),sub(c,a));let prev=cross(sub(x[1],x[0]),sub(x[2],x[0]));
            if dot(n,prev)<=len(prev).powi(2)*0.02||dot(n,sub(a,center))<=0.{return Err(invalid("Surface Deform would fold or nearly invert a facet"))}}
        Ok(())
    }
    fn finish(self,center:[f64;2],tint:[f64;3])->Result<Arc<Evaluated>>{
        let vertices=self.points.iter().map(|v|v.map(|x|x as f32)).collect::<Vec<_>>();let faces=self.faces.iter().map(|f|f.p).collect::<Vec<_>>();if faces.len()>MAX_FACES||!manifold(&faces){return Err(invalid("Stone mesh exceeds budget or is not watertight"))}
        let mut normals=BTreeMap::<(usize,usize),V>::new();for f in &self.faces{let[a,b,c]=f.p.map(|i|vertices[i].map(f64::from));let n=cross(sub(b,a),sub(c,a));unit(n)?;for i in f.p{let p=normals.entry((i,f.group)).or_default();*p=add(*p,n);}}
        let ns=self.faces.iter().map(|f|{let v=f.p.map(|i|unit(normals[&(i,f.group)]));let[a,b,c]=v;Ok([a?,b?,c?])}).collect::<Result<Vec<_>>>()?;
        Ok(Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((vertices,faces)),uvs:Arc::new(self.faces.iter().map(|f|Some(f.uv)).collect()),regions:self.faces.iter().map(|f|f.region).collect(),normals:ns,side_tint:tint,center}))
    }
}
/// The legacy straight source uses the exact existing native evaluator.
fn static_profile<'a>(doc:&'a Document,id:&str,time:Time)->Result<geometry::ResolvedProfile<'a>>{
    if crate::curve3d::profile_source(doc,id){
        let items=crate::curve3d::items(doc)?;
        if items.get(id).is_none_or(|c|c.knots.iter().any(|k|!k.tracks.is_empty())){
            return Err(invalid("Stone Curve3D Profile must be static local XY; animated curve geometry is not yet certified"));
        }
    }
    let p=geometry::resolve_profile(doc,id,time)?;
    if !p.path.closed||!p.path.geometry_modifiers.is_empty(){return Err(invalid("Stone needs a single static closed Shape or local XY Curve3D Profile, without path modifiers"))}
    Ok(p)
}
pub(crate) fn curved_profile_source(doc:&Document,s:&Source)->bool{
    let Source::Profile{shape,..}=s else{return false};
    let Ok(profile)=geometry::resolve_profile(doc,shape,Time{num:0,den:1}) else{return false};
    profile.path.as_path().is_ok_and(|p|!curved_profile::legacy_straight(&p))
}
/// Artist edits can turn an old straight linked source into a certified
/// curved profile. Enroll only when that actual authored dependency changes;
/// loading an unchanged legacy document remains byte-for-byte.
pub(crate) fn enroll_curved_profiles(doc:&mut Document){
    if !doc.required_features.iter().any(|f|f==CURVED_PROFILE_FEATURE)
        &&doc.assets.iter().filter_map(geometry::recipe).any(|g|geometry::uses_curved_stone(doc,g)){
        crate::editor::feature(doc,CURVED_PROFILE_FEATURE);
    }
    enroll_decorative_profiles(doc);
}
pub(crate) fn enroll_decorative_profiles(doc:&mut Document){
    if doc.required_features.iter().any(|f|f==DECORATIVE_BEVEL_PROFILE_FEATURE)||!doc.required_features.iter().any(|f|f==CUSTOM_BEVEL_PROFILE_FEATURE){return;}
    if doc.assets.iter().filter_map(geometry::recipe).any(|g|geometry::uses_decorative_bevel_profile(doc,g))
        ||crate::workflows::read(doc).is_ok_and(|b|crate::workflows::uses_decorative_bevel_links(doc,&b)){
        crate::editor::feature(doc,DECORATIVE_BEVEL_PROFILE_FEATURE);
    }
}
fn source(doc:&Document,s:&Source,time:Time,curve_error:f64)->Result<(Arc<Evaluated>,V)>{match s{
    Source::Profile{shape,depth}=>{
        let p=static_profile(doc,shape,time)?;
        let path=p.path.as_path().map_err(|_|invalid("Invalid static Profile cubic path"))?;
        let base=if curved_profile::legacy_straight(&path){
            geometry::evaluate(doc,&Geometry::Shape(geometry::Profile::extrusion(shape.clone(),*depth)),time)?
        }else{curved_profile::evaluate(&p.path,p.size,*depth,curve_error)?};
        Ok((base,[1.;3]))
    },
    Source::Cube{source}=>{let item=doc.assets.iter().find(|a|a.id==*source&&a.kind=="mesh").ok_or_else(||invalid("Missing native cube"))?;if !item.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none()){return Err(invalid("Stone stack supports native Cube or certified static convex Profile extrusion at its input"))}crate::deformation::native_base(doc,source)}
}}
pub fn validate_bevel_profile(doc:&Document,asset:&str,segments:u8)->Result<()>{sample_bevel_profile(doc,asset,segments).map(|_|())}
pub(crate) fn sample_bevel_profile(doc:&Document,asset:&str,segments:u8)->Result<BevelProfileSample>{bevel_profile::sample(doc,asset,segments)}
pub fn evaluate(doc:&Document,stack:&Stack,time:Time)->Result<Arc<Evaluated>>{
    let coarse=(stack.active_fissure()||stack.active_facet())&&crate::scene_render_settings::closed_relief_motion_active(doc);
    match evaluate_detail(doc,stack,time,coarse){Err(e) if coarse&&e.code=="INVALID_GEOMETRY"=>{crate::profile_capture::count("3D fissure motion full-detail fallback",1);evaluate_detail(doc,stack,time,false)},v=>v}
}
// The immutable resolved curve and authored modifier steps determine the
// certified local geometry. Cache the successful *whole* evaluation, including
// its deterministic outline-error retries; camera, instance transforms and
// world-space bounds are still evaluated normally on each call. This also
// avoids pointer-key thrash in the legacy small caches when a wall has >8 stones.
const CURVED_STACK_RESIDENT_BYTES:usize=64*1024*1024;
const CURVED_STACK_RESIDENT_ENTRIES:usize=128;
type CurvedCacheEntry=(Vec<u8>,Arc<Evaluated>,usize);
#[derive(Default)] struct CurvedStackCache{entries:Vec<CurvedCacheEntry>,bytes:usize}
static CURVED_STACK_CACHE:OnceLock<Mutex<CurvedStackCache>>=OnceLock::new();
fn curved_stack_bytes(key:&Vec<u8>,g:&Evaluated)->usize{
    // Curved Stone finish has no lineage; count all backing payload capacities,
    // plus conservative allocation/Arc overhead. Reject unknown lineage.
    if !g.lineage.is_empty(){return usize::MAX;}
    key.capacity()
        .saturating_add(g.mesh.0.capacity().saturating_mul(std::mem::size_of::<[f32;3]>()))
        .saturating_add(g.mesh.1.capacity().saturating_mul(std::mem::size_of::<[usize;3]>()))
        .saturating_add(g.uvs.capacity().saturating_mul(std::mem::size_of::<Option<[[f64;2];3]>>()))
        .saturating_add(g.regions.capacity().saturating_mul(std::mem::size_of::<Region>()))
        .saturating_add(g.normals.capacity().saturating_mul(std::mem::size_of::<[[f64;3];3]>()))
        .saturating_add(1024)
}
fn evaluate_detail(doc:&Document,stack:&Stack,time:Time,coarse:bool)->Result<Arc<Evaluated>>{
    // Preserve ordinary cube, straight-profile and fully bypassed routes.
    if let Source::Profile{shape,depth}=&stack.source{
        if !stack.steps.iter().all(Step::bypass){
            // Validate every authored invocation, including time-dependent
            // resolution and static-profile prerequisites, before any hit.
            stack.validate()?;
            let p=static_profile(doc,shape,time)?;
            if p.path.as_path().is_ok_and(|path|!curved_profile::legacy_straight(&path)){
                // Exact canonical bytes, not hash-only or floating-point
                // equality; source identity can safely differ only when all
                // resolved local inputs are identical.
                if let Ok(key)=serde_json::to_vec(&(&*p.path,p.size,depth,&stack.steps,coarse)){
                    let c=CURVED_STACK_CACHE.get_or_init(Default::default);
                    {
                        let mut cache=c.lock().unwrap();
                        if let Some(i)=cache.entries.iter().position(|(k,_,_)|*k==key){
                            let hit=cache.entries.remove(i);let g=hit.1.clone();cache.entries.push(hit);
                            crate::profile_capture::count("3D exact curved stone stack resident hit",1);
                            return Ok(g)
                        }
                    }
                    // Keep all existing native certification, retry, and error
                    // semantics; only successful results can become resident.
                    let result=evaluate_detail_uncached(doc,stack,time,coarse)?;
                    let bytes=curved_stack_bytes(&key,&result);
                    if bytes<=CURVED_STACK_RESIDENT_BYTES{
                        let mut cache=c.lock().unwrap();
                        if let Some(i)=cache.entries.iter().position(|(k,_,_)|*k==key){
                            let hit=cache.entries.remove(i);let g=hit.1.clone();cache.entries.push(hit);return Ok(g)
                        }
                        while cache.entries.len()>=CURVED_STACK_RESIDENT_ENTRIES||cache.bytes.saturating_add(bytes)>CURVED_STACK_RESIDENT_BYTES{
                            let old=cache.entries.remove(0);cache.bytes-=old.2;
                        }
                        cache.bytes+=bytes;cache.entries.push((key,result.clone(),bytes));
                    }
                    crate::profile_capture::count("3D exact curved stone stack resident miss",1);
                    return Ok(result)
                }
            }
        }
    }
    evaluate_detail_uncached(doc,stack,time,coarse)
}
fn evaluate_detail_uncached(doc:&Document,stack:&Stack,time:Time,coarse:bool)->Result<Arc<Evaluated>>{
    // When an exact authored convex curve is sampled finely, a tiny
    // intermediate outline facet can make the requested real bevel fail
    // its original no-lost-facet certificate. Retry a coarser sampling
    // only within the explicit original-curve chord error bound. Keep
    // authored bevel width, chip parameters, and every convex/closed guard.
    let retry=curved_profile_source(doc,&stack.source)&&stack.steps.iter().any(|s|matches!(s,Step::EdgeBevel{bypass:false,..}));
    let mut error=0.25f64;
    loop{
        match evaluate_detail_sample(doc,stack,time,coarse,error){
            Ok(g)=>return Ok(g),
            Err(e) if retry&&error<3.&&(e.message.contains("Bevel would remove existing fracture facet")||e.message.contains("Stone facet budget exceeded"))=>{
                error=(error*1.5).min(3.);
            }
            Err(e)=>return Err(e),
        }
    }
}
fn evaluate_detail_sample(doc:&Document,stack:&Stack,time:Time,coarse:bool,curve_error:f64)->Result<Arc<Evaluated>>{
    stack.validate()?;
    // All-bypassed Profile uses the actual original native extrusion,
    // including its full curved contour, not the bounded convex solver.
    if stack.steps.iter().all(Step::bypass){
        if let Source::Profile{shape,depth}=&stack.source{
            static_profile(doc,shape,time)?;
            return geometry::evaluate(doc,&Geometry::Shape(geometry::Profile::extrusion(shape.clone(),*depth)),time);
        }
    }
    let(base,scale)=source(doc,&stack.source,time,curve_error)?;
    // Bypassed profile shares exact original evaluation, no remeshing.
    if stack.steps.iter().all(Step::bypass){
        if matches!(stack.source,Source::Profile{..}){return Ok(base)}
        let vertices=base.mesh.0.iter().map(|v|std::array::from_fn(|k|(f64::from(v[k])*scale[k])as f32)).collect();
        let normals=base.normals.iter().map(|n|n.map(|v|unit(std::array::from_fn(|k|v[k]/scale[k])).expect("positive validated native cube scale"))).collect();
        return Ok(Arc::new(Evaluated{lineage:base.lineage.clone(),mesh:Arc::new((vertices,base.mesh.1.clone())),uvs:base.uvs.clone(),regions:base.regions.clone(),normals,side_tint:base.side_tint,center:base.center}));
    }
    if let Some(Step::EdgeBevel{id,width,segments,profile:Some(profile),..})=stack.steps.iter().find(|s|s.bevel_profile().is_some()&&!s.bypass()){
        return bevel_profile::evaluate(doc,&base,scale,*width,*segments,profile,id);
    }
    type Entry=(Arc<Evaluated>,V,Vec<Step>,bool,Arc<Evaluated>);static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
    if let Some((_,_,_,_,g))=cache.lock().unwrap().iter().find(|(b,s,t,q,_)|Arc::ptr_eq(&b.mesh,&base.mesh)&&b.center==base.center&&b.side_tint==base.side_tint&&*s==scale&&*t==stack.steps&&*q==coarse){if stack.active_fissure(){crate::profile_capture::count("3D fissure local geometry cache hit",1);}if stack.active_facet(){crate::profile_capture::count("3D directional facet local geometry cache hit",1);}return Ok(g.clone())}
    let points=base.mesh.0.iter().map(|p|std::array::from_fn(|i|f64::from(p[i])*scale[i])).collect::<Vec<_>>();
    if let Some(Step::EdgeBevel{width,segments,..})=stack.steps.iter().find(|s|s.segmented_bevel()&&!s.bypass()){
        let result=rounded_cube::evaluate(&base,&points,*width,*segments)?;
        let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base,scale,stack.steps.clone(),coarse,result.clone()));return Ok(result)
    }
    let span=extent(&points);let center=mean(points.iter().copied());let mut planes=base_planes(&base,&points)?;
    let mut hull=intersect(&planes,span,center)?;let mut deform=None;let mut shoulders=vec![];
    for step in &stack.steps{if step.bypass(){continue}match step{Step::FractureChip{..}=>hull=chip(&mut planes,&hull,step,center,span)?,Step::EdgeBevel{width,..}=>hull=bevel(&mut planes,&hull,*width,center,span)?,Step::FractureShoulder{..}=>shoulders.push(step),Step::SurfaceDeform{..}|Step::FissureGroove{..}|Step::DirectionalFacet{..}=>deform=Some(step)}}
    let mut m=Mesh::from_hull(hull,&planes);if !shoulders.is_empty(){m.shoulder(&shoulders,&planes,span)?;}else if let Some(s)=deform{if s.planar_fissure(){m.planar_fissure(s,&planes,span,coarse)?;}else if matches!(s,Step::FissureGroove{..}){m.fissure(s,center,span,coarse)?;}else if matches!(s,Step::DirectionalFacet{..}){m.directional_facet(s,&planes,span,coarse)?;}else{m.deform(s,center,span)?;}}
    let result=m.finish(base.center,base.side_tint)?;let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base,scale,stack.steps.clone(),coarse,result.clone()));Ok(result)
}

/// Scoped edits fork a fresh native source, never mutate the original source
/// asset or unrelated instances. Both the original recipe and its input are
/// checked by the host read grant before this native transaction.
pub(crate) fn editable_source(doc:&Document,comp:&str,layer:&str)->Result<(String,Source)>{
    let layer=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==layer)).filter(|l|l.scene_3d&&l.extrusion.is_none()).ok_or_else(||invalid("Choose a native 3D stone modifier layer"))?;
    let id=layer.source.as_ref().ok_or_else(||invalid("Missing stone source"))?;let recipe=doc.assets.iter().find(|a|a.id==*id).and_then(geometry::recipe).ok_or_else(||invalid("Choose Stone Modifiers source"))?;
    let Geometry::StoneModifiers(stack)=recipe else{return Err(invalid("Choose Stone Modifiers source"))};Ok((id.clone(),stack.source.clone()))
}
pub(crate) fn fork_edit(doc:&Document,comp:&str,layer:&str,asset_id:&str,expected_source:&str,expected_base:&Source,steps:&[Step])->Result<Document>{
    let (old,source)=editable_source(doc,comp,layer)?;if old!=expected_source||&source!=expected_base||!crate::primitives::object_id_fresh(doc,asset_id){return Err(invalid("Stone source changed or fresh ID already used"))}
    let mut asset=doc.assets.iter().find(|a|a.id==old).cloned().ok_or_else(||invalid("Missing stone asset"))?;
    let stack=Stack{source,steps:steps.to_vec()};evaluate(doc,&stack,Time::new(0,1)?)?;
    asset.id=asset_id.into();asset.primitive.as_mut().unwrap().geometry=Some(Geometry::StoneModifiers(stack));let mut next=doc.clone();crate::primitives::enroll_profile_options(&mut next,asset.primitive.as_ref().unwrap());next.assets.push(asset);
    next.compositions.iter_mut().find(|c|c.id==comp).unwrap().layers.iter_mut().find(|l|l.id==layer).unwrap().source=Some(asset_id.into());next.validate()?;Ok(next)
}

/// Bounded real section cuts for an orthogonal convex native cage. Duplicate
/// coplanar face charts are intentionally *not* merged by the caller.
pub(crate) fn convex_section_hull(points:&[V],quads:&[[usize;4]],width:f64,section:&[[f64;2]],circular:bool)->Result<(Vec<(V,f64)>,Vec<V>,Vec<(usize,Vec<usize>)>,bool)>{
    if points.len()>128||quads.len()>64||!(if circular{1}else{2}..=5).contains(&section.len().saturating_sub(1))||!(0.1..=100.).contains(&width){return Err(invalid("Ordered segmented bevel requires bounded native convex cage, 1–5 circular or 2–5 custom segments and positive width"));}
    let span=extent(points);let tol=span*1e-7;let center=mean(points.iter().copied());let mut planes:Vec<Plane>=vec![];
    for q in quads{
        let p=q.map(|i|points[i]);let n=unit(cross(sub(p[1],p[0]),sub(p[2],p[0])))?;let h=dot(n,p[0]);
        if (dot(n,p[3])-h).abs()>tol||points.iter().any(|p|dot(n,*p)>h+tol){return Err(invalid("Ordered segmented bevel requires convex planar native cage"));}
        if !planes.iter().any(|q|dot(q.n,n)>1.-1e-8&&(q.h-h).abs()<tol){planes.push(metric_plane(n,h,center,span)?);}
    }
    let base=intersect(&planes,span,center)?;let before=planes.len();
    let mut edges=BTreeMap::<(usize,usize),Vec<usize>>::new();
    for(i,f)in &base.faces{for(&a,&b)in f.iter().zip(f.iter().cycle().skip(1)).take(f.len()){edges.entry((a.min(b),a.max(b))).or_default().push(*i);}}
    let mut generalized=false;
    for ((a,_),p)in edges{
       if p.len()!=2{return Err(invalid("Invalid section bevel adjacency"));}
       let u=planes[p[0]].n;let v=planes[p[1]].n;
       let c=dot(u,v).clamp(-1.,1.);let origin=base.points[a];
       if c.abs()<=1e-8{
           // Exact previously qualified orthogonal path, including custom
           // sections and original numeric evaluation order.
           for s in section.windows(2){
              let n=unit(add(mul(u,s[1][1]-s[0][1]),mul(v,s[0][0]-s[1][0])))?;
              let q=sub(origin,mul(add(mul(u,1.-s[0][0]),mul(v,1.-s[0][1])),width));
              let h=dot(n,q);planes.push(metric_plane(n,h,center,span)?);
           }
       }else{
           generalized=true;
           let theta=c.acos();
           if !(0.01..std::f64::consts::PI-0.01).contains(&theta){return Err(invalid("Convex bevel dihedral is too shallow or narrow for stable facet construction"));}
           let tangent=unit(sub(v,mul(u,c)))?;
           if circular{
               // Radius R circle tangent to both actual planes: its center
               // is distance R inward from each plane. Sample the actual
               // normal-plane arc over theta, not a 90-degree interpolation.
               let arc_center=sub(origin,mul(add(u,v),width/(1.+c)));
               let count=section.len()-1;
               let normal_at=|t:f64|add(mul(u,t.cos()),mul(tangent,t.sin()));
               for j in 0..count{
                  let t0=theta*j as f64/count as f64;let t1=theta*(j+1)as f64/count as f64;
                  let n=unit(normal_at((t0+t1)*0.5))?;
                  let q=add(arc_center,mul(normal_at(t0),width));
                  planes.push(metric_plane(n,dot(n,q),center,span)?);
               }
           }else{
               // Affine map from the certified editable 2D section into
               // the actual face tangent basis. Endpoints have identical
               // radius-reference tangency distance R*tan(theta/2). The
               // control-sampled section remains convex under this map.
               let other=unit(sub(u,mul(v,c)))?;
               let d=width*(theta*0.5).tan();
               for s in section.windows(2){
                  let n=unit(add(mul(u,s[1][1]-s[0][1]),mul(v,s[0][0]-s[1][0])))?;
                  let q=sub(origin,mul(add(mul(tangent,1.-s[0][1]),mul(other,1.-s[0][0])),d));
                  planes.push(metric_plane(n,dot(n,q),center,span)?);
               }
           }
       }
    }
    // Tapered hulls have more physical edges than a raw box. The
    // larger bound applies only to this certified convex geometry family;
    // legacy stone/orthogonal budgets and exact outputs are untouched.
    let result=if generalized{intersect_bounded(&planes,span,center,120,384)?}else{intersect(&planes,span,center)?};
    if result.faces.len()!=planes.len()||before>=planes.len(){return Err(invalid("Section width or resolution removes a physical face; reduce width"));}
    Ok((planes.iter().map(|p|(p.n,p.h)).collect(),result.points,result.faces,generalized))
}
