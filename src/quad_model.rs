//! A bounded quad cage. Renderer triangles never serve as face identifiers.
use crate::{
    geometry::{invalid, Evaluated},
    procedural_geometry::{Mesh, Region, MAX_FACES, MAX_VERTICES},
    Result,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
#[path="quad_segmented_bevel.rs"] mod segmented_bevel;
#[path="quad_local_dihedral.rs"] mod local_dihedral;
#[path="quad_overlap_bvh.rs"] mod overlap_bvh;
pub const LOCAL_DIHEDRAL_BEVEL_FEATURE:&str="ordered-local-dihedral-bevel.v1";
pub const LOCAL_CONCAVE_CHAMFER_FEATURE:&str="ordered-local-concave-chamfer.v1";
pub const CONVEX_SEGMENTED_BEVEL_FEATURE:&str="ordered-convex-segmented-bevel.v1";
pub const STACKED_SEGMENTED_BEVEL_FEATURE:&str="ordered-segmented-cube-bevel.v1";
pub const ORDERED_BEVEL_FEATURE:&str="ordered-cube-bevel.v1";
pub const INTERACTIVE_EXTRUDE_FEATURE:&str="native-cube-cap-transforms.v1";
pub const CAP_FLARE_FEATURE:&str="native-cube-cap-flare.v1";
pub const CAP_SCALE_MAX:f64=4.;
type P = [f64; 3];
type Edge = (usize, usize);
fn edge(a: usize, b: usize) -> Edge {
    (a.min(b), a.max(b))
}
fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: P, k: f64) -> P {
    a.map(|x| x * k)
}
fn mix(a: P, b: P, t: f64) -> P {
    add(mul(a, 1. - t), mul(b, t))
}
fn avg<const N: usize>(p: [P; N]) -> P {
    mul(p.into_iter().fold([0.; 3], add), 1. / N as f64)
}
fn normal([a, b, c]: [P; 3]) -> Result<P> {
    let u = add(b, mul(a, -1.));
    let v = add(c, mul(a, -1.));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    norm(n)
}
fn norm(n: P) -> Result<P> {
    let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
    if length < 1e-9 || !length.is_finite() {
        return Err(invalid("Degenerate quad"));
    }
    Ok(mul(n, 1. / length))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Face {
    Back,
    Front,
    Top,
    Bottom,
    Left,
    Right,
}
pub const FACES: [Face; 6] = [
    Face::Back,
    Face::Front,
    Face::Bottom,
    Face::Top,
    Face::Left,
    Face::Right,
];
/// One independently authored native root-cap transform; roll is around
/// the outward cap normal in degrees, scale uniform in its local plane.
#[derive(Debug,Clone,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct CapTransform {pub face:Face,pub distance:f64,pub scale:f64,pub roll:f64}
impl CapTransform{
    pub fn identity(face:Face,distance:f64)->Self{Self{face,distance,scale:1.,roll:0.}}
    pub fn validate(&self)->Result<()>{
        if !(0.1..=1000.).contains(&self.distance)||!(0.05..=CAP_SCALE_MAX).contains(&self.scale)||!(-45.0..=45.).contains(&self.roll){return Err(invalid("Cap distance 0.1–1000, uniform scale 0.05–4, roll ±45 degrees required"));}
        Ok(())
    }
    /// Only previously unadmitted footprints need the new global proof.
    /// Existing valid cap coordinates and their evaluator remain identical.
    pub fn expands_footprint(&self)->bool{let(s,c)=self.roll.to_radians().sin_cos();self.scale>1.||self.scale*(s.abs()+c.abs())>1.+1e-10}
    pub fn transformed(&self)->bool{self.scale!=1.||self.roll!=0.}
}
pub const INTERACTIVE_INSET_FEATURE:&str="native-cube-cap-insets.v1";
#[derive(Debug,Clone,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct CapInset{pub face:Face,pub amount:f64}
impl CapInset{pub fn validate(&self)->Result<()>{if !(0.001..=0.9).contains(&self.amount){return Err(invalid("Inset fraction must be 0.001–0.9"));}Ok(())}}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub op: Operation,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operation {
    Inset {
        faces: Vec<Face>,
        amount: f64,
    },
    Extrude {
        faces: Vec<Face>,
        amount: f64,
    },
    ExtrudeCaps { caps: Vec<CapTransform> },
    InsetCaps { caps: Vec<CapInset> },
    /// True source-local convex chamfer of the certified pre-Smooth cage.
    Bevel { width: f64 },
    SegmentedBevel { width:f64, segments:u8, #[serde(default,skip_serializing_if="Option::is_none")] profile:Option<String> },
    Smooth {
        levels: u8,
        smoothing: f64,
        crease: f64,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Lineage {
    pub root: Face,
    pub generated: Option<(String, u8)>,
}
#[derive(Clone)]
struct Quad {
    v: [usize; 4],
    uv: [[f64; 2]; 4],
    id: Lineage,
}
const UV: [[f64; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
struct Cage {
    p: Vec<P>,
    q: Vec<Quad>,
}
impl Cage {
    fn cube(width: f64) -> Self {
        let p = crate::primitives::CUBE_POINTS
            .map(|v| mul(v.map(f64::from), width * 0.5))
            .to_vec();
        let q = crate::primitives::CUBE_QUADS
            .into_iter()
            .zip(FACES)
            .map(|(v, root)| Quad {
                v,
                uv: v.map(|i| {
                    let [x, y, z] = p[i];
                    match root {
                        Face::Back => [-x, y],
                        Face::Front => [x, y],
                        Face::Bottom => [x, z],
                        Face::Top => [x, -z],
                        Face::Left => [z, y],
                        Face::Right => [-z, y],
                    }
                    .map(|u| u / width + 0.5)
                }),
                id: Lineage {
                    root,
                    generated: None,
                },
            })
            .collect();
        Self { p, q }
    }
    fn ring(&mut self, face: Face, step: &str, inset: f64, distance: f64) -> Result<()> {
        let index = self
            .q
            .iter()
            .position(|q| q.id.root == face && q.id.generated.is_none())
            .ok_or_else(|| invalid("Missing cube cap"))?;
        let old = self.q[index].v;
        let corners = old.map(|i| self.p[i]);
        let c = avg(corners);
        let n = normal([corners[0], corners[1], corners[2]])?;
        let new = corners.map(|x| {
            let i = self.p.len();
            self.p.push(add(mix(x, c, inset), mul(n, distance)));
            i
        });
        self.q[index].v = new;
        let uv = self.q[index].uv;
        let cap = uv.map(|v| v.map(|x| x * (1. - inset) + 0.5 * inset));
        self.q[index].uv = cap;
        for j in 0..4 {
            let k = (j + 1) % 4;
            self.q.push(Quad {
                v: [old[j], old[k], new[k], new[j]],
                uv: if inset > 0. {
                    [uv[j], uv[k], cap[k], cap[j]]
                } else {
                    UV
                },
                id: Lineage {
                    root: face,
                    generated: Some((step.to_owned(), j as u8)),
                },
            });
        }
        Ok(())
    }
    fn transformed_ring(&mut self,cap:&CapTransform,step:&str)->Result<()>{
        cap.validate()?;
        if !cap.transformed(){return self.ring(cap.face,step,0.,cap.distance);}
        let index=self.q.iter().position(|q|q.id.root==cap.face&&q.id.generated.is_none()).ok_or_else(||invalid("Missing native cap"))?;
        let old=self.q[index].v;let corners=old.map(|i|self.p[i]);let center=avg(corners);
        let dot=|a:P,b:P|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
        let sub=|a:P,b:P|add(a,mul(b,-1.));
        let len=|v:P|dot(v,v).sqrt();
        let x=sub(corners[1],corners[0]);let y=sub(corners[3],corners[0]);let span=len(x);let tol=span*1e-7;
        if span<=1e-8||(len(y)-span).abs()>tol||dot(x,y).abs()>span*tol||len(sub(corners[2],add(corners[0],add(x,y))))>tol{return Err(invalid("Independent transforms require a certified square planar native root cap"));}
        let u=norm(x)?;let v=norm(y)?;let n=normal([corners[0],corners[1],corners[2]])?;
        let(s,c)=cap.roll.to_radians().sin_cos();
        let new=corners.map(|p|{
            let d=sub(p,center);let a=dot(d,u);let b=dot(d,v);
            add(add(center,mul(n,cap.distance)),add(mul(u,cap.scale*(a*c-b*s)),mul(v,cap.scale*(a*s+b*c))))
        });
        // The old contained footprint path and its exact arithmetic remain
        // intact. A flare has a larger rotated footprint and must instead
        // pass the complete cage embedding proof after this ring; the local
        // radial wedge and outward side tests below still apply unchanged.
        if !cap.expands_footprint(){
            for p in new {let relative=sub(p,add(center,mul(n,cap.distance)));
                if dot(relative,u).abs()>span*0.5+tol||dot(relative,v).abs()>span*0.5+tol{return Err(invalid("Cap leaves its certified local footprint"));}
            }
        }
        // Every horizontal section of a triangulated side has the two
        // corner trajectories I_j(t), I_k(t) and the diagonal trajectory
        // D_j(t)=(1-t)old_j+t new_k. This certificate puts D_j strictly
        // between the neighboring I_j/I_k radial rays for 0<t<1:
        // their two cross-products factor as t and (1-t) times affine
        // determinants. A homothetic square with bounded roll keeps the
        // four I rays ordered and nonzero, so opposite/nonadjacent strips
        // cannot intersect. Endpoint equality at 45° is permitted; the
        // other positive endpoint makes the open interval strict.
        let cross_local=|a:P,b:P|dot(n,[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]);
        let old_rad=corners.map(|p|sub(p,center));
        let new_rad=new.map(|p|sub(p,add(center,mul(n,cap.distance))));
        let eps=span*span*1e-10;
        for j in 0..4{let k=(j+1)%4;
            if cross_local(old_rad[j],sub(new_rad[k],new_rad[j])) < -eps
                ||cross_local(new_rad[j],new_rad[k])<=eps
                ||cross_local(sub(old_rad[j],old_rad[k]),new_rad[k]) < -eps
                ||cross_local(old_rad[j],old_rad[k])<=eps{return Err(invalid("Cap side trajectories are not disjoint within the certified footprint"));}
        }
        // Both actual triangles of each twisted strip must point outward.
        for j in 0..4{let k=(j+1)%4;let edge=sub(corners[k],corners[j]);let outward=norm([edge[1]*n[2]-edge[2]*n[1],edge[2]*n[0]-edge[0]*n[2],edge[0]*n[1]-edge[1]*n[0]])?;
            for t in [[corners[j],corners[k],new[k]],[corners[j],new[k],new[j]]]{
                if dot(normal(t)?,outward)<=1e-6{return Err(invalid("Extrude cap transform would invert a side strip"));}
            }
        }
        let vertices=new.map(|p|{let i=self.p.len();self.p.push(p);i});
        self.q[index].v=vertices;
        // Root cap retains original map UV and lineage; side strips get
        // the same independent UV charts as ordinary native Extrude.
        for j in 0..4{let k=(j+1)%4;self.q.push(Quad{v:[old[j],old[k],vertices[k],vertices[j]],uv:UV,id:Lineage{root:cap.face,generated:Some((step.to_owned(),j as u8))}});}
        Ok(())
    }
    /// Construct a bounded true convex chamfer from the existing oriented
    /// quad cage. Coplanar named-cap seams keep their UV charts and produce
    /// coplanar strips; no arbitrary concave or self-intersecting offset.
    /// Native identity adjacent full-face extrusions can produce a
    /// genuine orthogonal reflex shoulder. Admit only rectangular planar
    /// manifold faces and require an actual signed reflex dihedral, not a
    /// broad "nonconvex" flag or a render-triangle guess.
    fn orthogonal_reflex(&self)->Result<bool>{
        let dot=|a:P,b:P|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
        let sub=|a:P,b:P|add(a,mul(b,-1.));
        let span=self.p.iter().map(|p|dot(*p,*p).sqrt()).fold(1.,f64::max);let tol=span*1e-7;
        let mut edges=BTreeMap::<Edge,Vec<usize>>::new();let mut normals=vec![];
        for (i,q) in self.q.iter().enumerate(){
            let p=q.v.map(|j|self.p[j]);let n=normal([p[0],p[1],p[2]])?;
            if dot(n,sub(p[3],p[0])).abs()>tol||!n.iter().any(|x|x.abs()>1.-1e-8){return Err(invalid("Local concave chamfer currently requires orthogonal planar native cage faces"));}
            for j in 0..4{
                let u=norm(sub(p[(j+1)%4],p[j]))?;let v=norm(sub(p[(j+3)%4],p[j]))?;
                if dot(u,v).abs()>1e-8{return Err(invalid("Local concave chamfer currently requires native rectangular face charts"));}
                edges.entry(edge(q.v[j],q.v[(j+1)%4])).or_default().push(i);
            }
            normals.push(n);
        }
        let mut reflex=false;
        for ((a,b),pair) in edges{
            let [l,r]=pair.as_slice()else{return Err(invalid("Local concave chamfer needs two incident authored faces per edge"));};
            let u=normals[*l];let v=normals[*r];let c=dot(u,v);
            if c.abs()>1e-8&&c<1.-1e-8{return Err(invalid("Local concave chamfer requires orthogonal or coplanar dihedrals"));}
            if c.abs()<=1e-8{
                let p=self.q[*r].v.iter().find(|i|**i!=a&&**i!=b).ok_or_else(||invalid("Missing adjacent face corner"))?;
                reflex|=dot(u,sub(self.p[*p],self.p[a]))>tol;
            }
        }
        Ok(reflex)
    }
    fn bevel(&mut self,step:&str,width:f64,local:bool,section:Option<&[[f64;2]]>)->Result<()>{
        let dot=|a:P,b:P|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
        let sub=|a:P,b:P|add(a,mul(b,-1.));
        let len=|a:P|dot(a,a).sqrt();
        let mut points=Vec::new();
        let mut polys:Vec<(Vec<usize>,Vec<[f64;2]>,Lineage)>=Vec::new();
        // Original physical edge uses two opposite directed occurrences.
        let mut edges:BTreeMap<Edge,Vec<(usize,usize,usize,usize)>>=BTreeMap::new();
        let mut corners=vec![BTreeMap::<usize,usize>::new();self.p.len()];
        let span=self.p.iter().map(|p|len(*p)).fold(1.,f64::max);
        let tol=span*1e-7;
        for q in &self.q{
            let v=q.v.map(|i|self.p[i]);
            let n=normal([v[0],v[1],v[2]])?;
            if dot(n,sub(v[3],v[0])).abs()>tol||(!local&&self.p.iter().any(|p|dot(n,sub(*p,v[0]))>tol)){
                return Err(invalid("Edge Bevel requires a closed convex planar cage before Smooth; concave shoulders and nonplanar faces are unsupported"));
            }
            let start=points.len();
            let mut uv=Vec::new();
            for i in 0..4{
                let j=(i+1)%4;let k=(i+3)%4;
                let a=sub(v[j],v[i]);let b=sub(v[k],v[i]);let la=len(a);let lb=len(b);
                if la<=tol||lb<=tol{return Err(invalid("Degenerate bevel input edge"));}
                let u=mul(a,1./la);let t=mul(b,1./lb);let cosine=dot(u,t).clamp(-1.,1.);
                let sine=(1.-cosine*cosine).sqrt();
                if sine<1e-6{return Err(invalid("Bevel needs convex non-collinear face corners"));}
                let distance=width/sine;let x=distance/la;let y=distance/lb;
                if x>=0.49||y>=0.49{return Err(invalid("Chamfer width would consume a cage face; reduce width"));}
                let p=add(v[i],mul(add(u,t),distance));
                for e in 0..4{
                    let a=v[e];let b=v[(e+1)%4];let cross=[n[1]*(b[2]-a[2])-n[2]*(b[1]-a[1]),n[2]*(b[0]-a[0])-n[0]*(b[2]-a[2]),n[0]*(b[1]-a[1])-n[1]*(b[0]-a[0])];
                    if dot(cross,sub(p,a)) < -tol{return Err(invalid("Bevel would leave the original convex face"));}
                }
                points.push(p);
                uv.push(std::array::from_fn(|a|q.uv[i][a]+x*(q.uv[j][a]-q.uv[i][a])+y*(q.uv[k][a]-q.uv[i][a])));
                edges.entry(edge(q.v[i],q.v[j])).or_default().push((q.v[i],q.v[j],start+i,start+j));
            }
            let inset=[points[start],points[start+1],points[start+2],points[start+3]];
            if dot(normal([inset[0],inset[1],inset[2]])?,n)<1.-1e-6{return Err(invalid("Bevel offset would invert a face"));}
            polys.push(((start..start+4).collect(),uv,q.id.clone()));
        }
        let base_lineage=Lineage{root:Face::Top,generated:Some((step.into(),0))};
        for occurrences in edges.values(){
            let [l,r]=occurrences.as_slice()else{return Err(invalid("Bevel requires two faces per edge"));};
            let(a,b,la,lb)=*l;let(rb,ra,rbi,rai)=*r;
            if a!=ra||b!=rb{return Err(invalid("Bevel cage has inconsistent edge orientation"));}
            // Physical local sections are generated on the two actual
            // incident native face tangents, with signed reflex geometry.
            // Coplanar authored UV seams remain the established flat strip.
            let mut section_used=false;
            if local{
                if let Some(samples)=section{
                    let left=self.q.iter().find(|q|(0..4).any(|i|q.v[i]==a&&q.v[(i+1)%4]==b)).ok_or_else(||invalid("Missing native left face"))?;
                    let right=self.q.iter().find(|q|(0..4).any(|i|q.v[i]==b&&q.v[(i+1)%4]==a)).ok_or_else(||invalid("Missing native right face"))?;
                    let face_n=|q:&Quad|normal([self.p[q.v[0]],self.p[q.v[1]],self.p[q.v[2]]]);
                    let nl=face_n(left)?;let nr=face_n(right)?;
                    if dot(nl,nr).abs()<=1e-8{
                        let expected=mul(sub(nr,nl),width);
                        let delta=sub(points[rai],points[la]);
                        let sign=if len(sub(delta,expected))<=tol*8.{1.}else if len(add(delta,expected))<=tol*8.{-1.}else{return Err(invalid("Local bevel section needs matching native edge tangencies"));};
                        if len(sub(sub(points[rbi],points[lb]),mul(expected,sign)))>tol*8.{return Err(invalid("Local bevel section ends disagree"));}
                        let other=right.v.iter().find(|i|**i!=a&&**i!=b).ok_or_else(||invalid("Missing adjacent face corner"))?;
                        let reflex=dot(nl,sub(self.p[*other],self.p[a]))>tol;
                        if reflex!=(sign<0.){return Err(invalid("Local bevel section sign disagrees with authored dihedral"));}
                        let ca=sub(points[la],mul(nl,width*sign));let cb=sub(points[lb],mul(nl,width*sign));
                        let mut aa=vec![la];let mut bb=vec![lb];
                        for sample in &samples[1..samples.len()-1]{
                            let off=mul(add(mul(nl,sample[0]),mul(nr,sample[1])),width*sign);
                            let ai=points.len();points.push(add(ca,off));aa.push(ai);
                            let bi=points.len();points.push(add(cb,off));bb.push(bi);
                        }
                        aa.push(rai);bb.push(rbi);
                        let n=aa.len()-1;
                        for k in 0..n{
                            // The same actual profile section on both ends
                            // makes welded edge strips; normalized section
                            // UV follows its real sample order.
                            let v0=k as f64/n as f64;let v1=(k+1)as f64/n as f64;
                            polys.push((vec![bb[k],aa[k],aa[k+1],bb[k+1]],vec![[1.,v0],[0.,v0],[0.,v1],[1.,v1]],base_lineage.clone()));
                            if corners[a].insert(aa[k+1],aa[k]).is_some()||corners[b].insert(bb[k],bb[k+1]).is_some(){return Err(invalid("Nonmanifold local section corner"));}
                        }
                        section_used=true;
                    }
                }
            }
            if !section_used{
                // Reverse each existing face edge; corner fan reverses the
                // connecting side of this new strip.
                polys.push((vec![lb,la,rai,rbi],UV.to_vec(),base_lineage.clone()));
                if corners[a].insert(rai,la).is_some()||corners[b].insert(lb,rbi).is_some(){return Err(invalid("Nonmanifold bevel corner"));}
            }
        }
        for fan in corners{
            let Some((&first,_))=fan.first_key_value()else{return Err(invalid("Unused bevel corner"));};
            let mut ring=vec![first];let mut next=*fan.get(&first).unwrap();
            while next!=first{
                if ring.contains(&next)||ring.len()>=fan.len(){return Err(invalid("Nonmanifold bevel corner cycle"));}
                ring.push(next);next=*fan.get(&next).ok_or_else(||invalid("Open bevel corner cycle"))?;
            }
            if ring.len()!=fan.len()||ring.len()<3{return Err(invalid("Invalid bevel corner polygon"));}
            // Use a deterministic local planar UV island for new corner face.
            let origin=points[ring[0]];let u=norm(sub(points[ring[1]],origin))?;
            let n=if local{
                let center=mul(ring.iter().map(|i|points[*i]).fold([0.;3],add),1./ring.len()as f64);
                let area=ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len()).map(|(a,b)|{
                    let u=sub(points[*a],center);let v=sub(points[*b],center);[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
                }).fold([0.;3],add);norm(area)?
            }else{normal([origin,points[ring[1]],points[ring[2]]])?};
            let v=[n[1]*u[2]-n[2]*u[1],n[2]*u[0]-n[0]*u[2],n[0]*u[1]-n[1]*u[0]];
            let uv=ring.iter().map(|i|{let p=sub(points[*i],origin);[dot(p,u)/width,dot(p,v)/width]}).collect();
            polys.push((ring,uv,base_lineage.clone()));
        }
        // Convex certification of every new polygon plane. Preserves real
        // surface geometry; non-planar/crossing corners are refused.
        if local{
            // Each actual local edge strip/corner ring is a disk, not a
            // global hull. Construct an oriented, positive-area local fan
            // for nonplanar variable-valence corners, retaining its welded
            // boundary and affine UVs; reject folded/non-star-shaped rings.
            let mut triangles=vec![];
            for (ring,uv,id) in polys{
                let center=mul(ring.iter().map(|i|points[*i]).fold([0.;3],add),1./ring.len()as f64);
                let uv_center=std::array::from_fn(|k|uv.iter().map(|v|v[k]).sum::<f64>()/uv.len()as f64);
                let c=points.len();points.push(center);
                let cross=|u:P,v:P|[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
                let areas=ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len()).map(|(a,b)|cross(sub(points[*a],center),sub(points[*b],center))).collect::<Vec<_>>();
                let n=norm(areas.iter().copied().fold([0.;3],add))?;
                for i in 0..ring.len(){
                    let j=(i+1)%ring.len();
                    if dot(areas[i],n)<=tol*tol{return Err(invalid("Local reflex chamfer corner fan folds or collapses; reduce width"));}
                    triangles.push((vec![ring[i],ring[j],c],vec![uv[i],uv[j],uv_center],id.clone()));
                }
            }
            polys=triangles;
        }else{for (ring,_,_) in &polys{
            let a=points[ring[0]];let b=points[ring[1]];let c=points[ring[2]];
            let n=normal([a,b,c])?;
            if ring.iter().any(|i|dot(n,sub(points[*i],a)).abs()>tol)||points.iter().any(|p|dot(n,sub(*p,a))>tol){
                return Err(invalid("Chamfer creates a nonplanar or non-convex corner; reduce width or use simpler convex cage"));
            }
            for i in 0..ring.len(){
                let a=points[ring[i]];let b=points[ring[(i+1)%ring.len()]];let c=points[ring[(i+2)%ring.len()]];
                if dot(normal([a,b,c])?,n)<1.-1e-6{return Err(invalid("Chamfer corner polygon would invert"));}
            }
        }}
        // One topological face split (zero smoothing) makes real all-quad
        // topology even at triangular bevel corners. Shared edge midpoints
        // preserve watertight geometry and face-varying UVs.
        let count=polys.iter().map(|(p,_,_)|p.len()).sum::<usize>();
        if count>MAX_FACES/2{return Err(invalid("Bevel triangle budget exceeded"));}
        let mut mid=BTreeMap::new();let mut quads=Vec::with_capacity(count);
        for (ring,uv,id) in polys{
            let center=points.len();points.push(mul(ring.iter().map(|i|points[*i]).fold([0.;3],add),1./ring.len()as f64));
            let uv_center=std::array::from_fn(|k|uv.iter().map(|v|v[k]).sum::<f64>()/uv.len()as f64);
            for i in 0..ring.len(){
                let j=(i+1)%ring.len();let k=(i+ring.len()-1)%ring.len();
                let mut midpoint=|a:usize,b:usize|*mid.entry(edge(a,b)).or_insert_with(||{let i=points.len();points.push(avg([points[a],points[b]]));i});
                let next=midpoint(ring[i],ring[j]);let prev=midpoint(ring[k],ring[i]);
                let uv_mid=|a:usize,b:usize|std::array::from_fn(|k|(uv[a][k]+uv[b][k])*0.5);
                quads.push(Quad{v:[ring[i],next,center,prev],uv:[uv[i],uv_mid(i,j),uv_center,uv_mid(k,i)],id:id.clone()});
            }
        }
        if points.len()>MAX_VERTICES{return Err(invalid("Bevel vertex budget exceeded"));}
        self.p=points;self.q=quads;Ok(())
    }
    // Catmull–Clark face, edge and old-vertex stencils. Sharpness propagates
    // only along original cage edges. New radial edges remain smooth.
    fn refine(&mut self, sharp: &mut BTreeSet<Edge>, strength: f64, crease: f64) -> Result<()> {
        if self.q.len() > MAX_FACES / 8 {
            return Err(invalid("Subdivision would exceed 65,536 triangles"));
        }
        let centers: Vec<_> = self.q.iter().map(|q| avg(q.v.map(|i| self.p[i]))).collect();
        let mut edges = BTreeMap::<Edge, Vec<usize>>::new();
        let mut adjacent = vec![Vec::new(); self.p.len()];
        let mut neighbors = vec![Vec::new(); self.p.len()];
        for (f, q) in self.q.iter().enumerate() {
            for i in 0..4 {
                let a = q.v[i];
                let b = q.v[(i + 1) % 4];
                edges.entry(edge(a, b)).or_default().push(f);
                adjacent[a].push(f);
                neighbors[a].push(b);
            }
        }
        if self.p.len() + edges.len() + centers.len() > MAX_VERTICES {
            return Err(invalid("Subdivision vertex budget exceeded"));
        }
        let mut p = self.p.clone();
        for (i, &v) in self.p.iter().enumerate() {
            let n = adjacent[i].len() as f64;
            if n < 3. || neighbors[i].len() != adjacent[i].len() {
                return Err(invalid("Nonmanifold cage"));
            }
            let f = mul(
                adjacent[i].iter().map(|&j| centers[j]).fold([0.; 3], add),
                1. / n,
            );
            let r = mul(
                neighbors[i]
                    .iter()
                    .map(|&j| avg([v, self.p[j]]))
                    .fold([0.; 3], add),
                1. / n,
            );
            let smooth = mul(add(add(f, mul(r, 2.)), mul(v, n - 3.)), 1. / n);
            let crease_neighbors: Vec<_> = neighbors[i]
                .iter()
                .copied()
                .filter(|&j| sharp.contains(&edge(i, j)))
                .collect();
            let hard = match crease_neighbors.as_slice() {
                [a, b] => mul(add(mul(v, 6.), add(self.p[*a], self.p[*b])), 0.125),
                [] | [_] => smooth,
                _ => v,
            };
            p[i] = mix(v, mix(smooth, hard, crease), strength);
        }
        let mut next = BTreeSet::new();
        let mut mid = BTreeMap::new();
        for ((a, b), pair) in edges {
            let [l, r] = pair.as_slice() else {
                return Err(invalid("Open edge"));
            };
            let m = avg([self.p[a], self.p[b]]);
            let s = avg([self.p[a], self.p[b], centers[*l], centers[*r]]);
            let i = p.len();
            let hard = sharp.contains(&(a, b));
            if hard {
                next.insert(edge(a, i));
                next.insert(edge(b, i));
            }
            mid.insert((a, b), i);
            p.push(mix(m, s, strength * if hard { 1. - crease } else { 1. }));
        }
        let mut children = Vec::with_capacity(self.q.len() * 4);
        for (f, q) in self.q.iter().enumerate() {
            let center = p.len();
            p.push(centers[f]);
            let uv_mid =
                |i: usize, j: usize| std::array::from_fn(|k| (q.uv[i][k] + q.uv[j][k]) * 0.5);
            for i in 0..4 {
                let j = (i + 1) % 4;
                let k = (i + 3) % 4;
                children.push(Quad {
                    v: [
                        q.v[i],
                        mid[&edge(q.v[i], q.v[j])],
                        center,
                        mid[&edge(q.v[k], q.v[i])],
                    ],
                    uv: [
                        q.uv[i],
                        uv_mid(i, j),
                        std::array::from_fn(|k| q.uv.iter().map(|v| v[k]).sum::<f64>() * 0.25),
                        uv_mid(k, i),
                    ],
                    id: q.id.clone(),
                });
            }
        }
        *sharp = next;
        self.p = p;
        self.q = children;
        Ok(())
    }
    fn finish(self, smooth: f64) -> Result<Evaluated> {
        let mut mesh = Mesh::empty();
        mesh.vertices = self.p.iter().map(|v| v.map(|x| x as f32)).collect();
        let mut ids = vec![];
        let mut sum = vec![[0.; 3]; self.p.len()];
        for q in self.q {
            let v = q.v.map(|i| self.p[i]);
            let normal_quad = normal([v[0], v[1], v[2]])?;
            for i in q.v {
                sum[i] = add(sum[i], normal_quad);
            }
            for tri in [[0, 1, 2], [0, 2, 3]] {
                let face = tri.map(|i| q.v[i]);
                let n = normal(face.map(|i| self.p[i]))?;
                mesh.push(
                    face,
                    [n; 3],
                    tri.map(|i| q.uv[i]),
                    if q.id.generated.is_some() {
                        Region::Side
                    } else {
                        Region::Front
                    },
                );
                ids.push(q.id.clone());
            }
        }
        if smooth > 0. {
            for (t, n) in mesh.faces.iter().zip(&mut mesh.normals) {
                for i in 0..3 {
                    let blend = norm(mix(n[i], norm(sum[t[i]])?, smooth))?;
                    if (0..3).map(|j| blend[j] * n[i][j]).sum::<f64>() > 0. {
                        n[i] = blend;
                    }
                }
            }
        }
        mesh.validate_closed_prism()
            .map_err(|_| invalid("Invalid closed cage"))?;
        Ok(Evaluated {
            mesh: Arc::new((mesh.vertices, mesh.faces)),
            normals: mesh.normals,
            regions: mesh.regions,
            uvs: Arc::new(mesh.uvs.into_iter().map(Some).collect()),
            lineage: ids,
            center: [0.; 2],
            side_tint: [1.; 3],
        })
    }
}
pub(crate) fn identity_adjacent_extrusions(steps:&[Step])->bool{
    let mut faces=vec![];
    for s in steps{
        match &s.op{
            Operation::Extrude{faces:f,..}=>faces.extend(f.iter().copied()),
            Operation::ExtrudeCaps{caps} if caps.iter().all(|c|!c.transformed())=>faces.extend(caps.iter().map(|c|c.face)),
            Operation::Bevel{..}|Operation::SegmentedBevel{..}|Operation::Smooth{..}=>{},
            _=>return false,
        }
    }
    faces.iter().any(|a|faces.iter().any(|b|a!=b&&!matches!((a,b),(Face::Top,Face::Bottom)|(Face::Bottom,Face::Top)|(Face::Left,Face::Right)|(Face::Right,Face::Left)|(Face::Front,Face::Back)|(Face::Back,Face::Front))))
}
pub(crate) fn uses_local_dihedral(steps:&[Step])->bool{
    let mut faces=vec![];let mut transformed=false;let mut roll=false;let mut flare=false;let mut bevel=false;
    for s in steps{match &s.op{
        Operation::Extrude{faces:f,..}=>faces.extend(f.iter().copied()),
        Operation::ExtrudeCaps{caps}=>{faces.extend(caps.iter().map(|c|c.face));transformed|=caps.iter().any(|c|c.transformed());roll|=caps.iter().any(|c|c.roll.abs()>1e-8);flare|=caps.iter().any(|c|c.expands_footprint());},
        Operation::Bevel{..}|Operation::SegmentedBevel{..}=>bevel=true,_=>{}
    }}
    bevel&&transformed&&(flare||roll||faces.iter().any(|a|faces.iter().any(|b|a!=b&&!matches!((a,b),(Face::Top,Face::Bottom)|(Face::Bottom,Face::Top)|(Face::Left,Face::Right)|(Face::Right,Face::Left)|(Face::Front,Face::Back)|(Face::Back,Face::Front)))))
}
/// The saved feature belongs to the actual new evaluator branch, not
/// merely to the presence of a tiny authored roll number. R66 already
/// admitted near-coplanar rolls through its convex tolerance.
pub(crate) fn needs_local_dihedral_at_width(width:f64,steps:&[Step])->bool{
    if !uses_local_dihedral(steps)||!(1.0..=100000.).contains(&width){return false;}
    let mut cage=Cage::cube(width);
    let result=(||->Result<bool>{
        for s in steps{match &s.op{
            Operation::Inset{faces,amount}=>for &face in faces{cage.ring(face,&s.id,*amount,0.)?;},
            Operation::Extrude{faces,amount}=>for &face in faces{cage.ring(face,&s.id,0.,*amount)?;},
            Operation::InsetCaps{caps}=>for cap in caps{cage.ring(cap.face,&s.id,cap.amount,0.)?;},
            Operation::ExtrudeCaps{caps}=>for cap in caps{cage.transformed_ring(cap,&s.id)?;},
            Operation::Bevel{..}|Operation::SegmentedBevel{..}=>return local_dihedral::needs_local(&cage),
            _=>return Ok(false),
        }}
        Ok(false)
    })();result.unwrap_or(false)
}
pub fn bevel_profile(step:&Step)->Option<&str>{match &step.op{Operation::SegmentedBevel{profile,..}=>profile.as_deref(),_=>None}}
// The original extrusion certificate covers the pre-refinement radial wedges,
// not the new Catmull-Clark positions. For a transformed stack, certify the
// actual f32 renderer triangles after refinement: an oriented closed shell
// (checked by finish) with positive enclosed volume and no intersections
// except their authored shared simplices. Conservatively refuse ambiguities
// or excessive proof work rather than returning unverified geometry.
pub(crate) fn certify_smoothed_caps(mesh:&Evaluated)->Result<()> {
    let (vertices,faces)=mesh.mesh.as_ref();
    let p:Vec<P>=vertices.iter().map(|p|p.map(f64::from)).collect();
    let dot=|a:P,b:P|a.into_iter().zip(b).map(|(x,y)|x*y).sum::<f64>();
    let sub=|a:P,b:P|add(a,mul(b,-1.));
    let cross=|a:P,b:P|[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    let len=|a:P|dot(a,a).sqrt();
    let lo:P=std::array::from_fn(|d|p.iter().map(|v|v[d]).fold(f64::INFINITY,f64::min));
    let hi:P=std::array::from_fn(|d|p.iter().map(|v|v[d]).fold(f64::NEG_INFINITY,f64::max));
    let span=len(sub(hi,lo));let eps=span*1e-10+1e-12;
    let origin=avg([lo,hi]);
    let volume=faces.iter().map(|t|{let a=t.map(|i|sub(p[i],origin));dot(a[0],cross(a[1],a[2]))/6.}).sum::<f64>();
    if !volume.is_finite()||volume<=eps.powi(3)*64.{return Err(invalid("Smoothed independent caps have no positive enclosed volume"));}
    let bounds:Vec<(P,P)>=faces.iter().map(|t|{
        let q=t.map(|i|p[i]);
        (std::array::from_fn(|d|q.iter().map(|v|v[d]).fold(f64::INFINITY,f64::min)),
         std::array::from_fn(|d|q.iter().map(|v|v[d]).fold(f64::NEG_INFINITY,f64::max)))
    }).collect();
    let axis=(0..3).max_by(|&a,&b|(hi[a]-lo[a]).total_cmp(&(hi[b]-lo[b]))).unwrap();
    let mut order:Vec<usize>=(0..faces.len()).collect();
    order.sort_by(|&a,&b|bounds[a].0[axis].total_cmp(&bounds[b].0[axis]).then(a.cmp(&b)));
    let stats=overlap_bvh::overlaps(&bounds,&order,eps,|a,b|{
            let ta=faces[a];let tb=faces[b];
            let common:Vec<_>=ta.iter().copied().filter(|i|tb.contains(i)).collect();
            let x=ta.map(|i|p[i]);let y=tb.map(|i|p[i]);
            let valid=match common.as_slice(){
                // Along a shared edge, distinct supporting planes intersect
                // only on that edge's line. Coplanar incident triangles must
                // stand on opposite sides, not fold onto each other.
                [i,j]=>{
                    let v=sub(p[*j],p[*i]);let vl=len(v);
                    if vl<=eps{false}else{
                        let u=mul(v,1./vl);
                        let radial=|t:[usize;3]|{let k=t.into_iter().find(|k|k!=i&&k!=j).unwrap();let r=sub(p[k],p[*i]);sub(r,mul(u,dot(r,u)))};
                        let r=radial(ta);let t=radial(tb);let lr=len(r);let lt=len(t);
                        lr>eps&&lt>eps&&(len(cross(r,t))>lr*lt*1e-10||dot(r,t)< -lr*lt*1e-10)
                    }
                }
                // For a shared vertex, find a strict separating supporting
                // plane through that point. Normalize the two positive and
                // two negated rays. The closest point of their convex hull
                // lies on a vertex, edge or triangular facet if it is
                // nonzero. Test those candidate normals explicitly.
                [i]=>{
                    let mut dirs=Vec::with_capacity(4);
                    for (tri,sign) in [(ta,1.),(tb,-1.)]{
                        for k in tri.into_iter().filter(|k|k!=i){
                            let r=sub(p[k],p[*i]);let l=len(r);
                            if l<=eps{return Err(invalid("Smoothed cap contains a collapsed vertex fan"));}
                            dirs.push(mul(r,sign/l));
                        }
                    }
                    let separates=|v:P|{let l=len(v);l>1e-12&&dirs.iter().all(|&r|dot(v,r)>l*1e-10)};
                    let mut ok=dirs.iter().copied().any(separates);
                    for u in 0..4{for v in u+1..4{
                        let d=sub(dirs[v],dirs[u]);let l=dot(d,d);
                        if l>1e-24{let t=(-dot(dirs[u],d)/l).clamp(0.,1.);ok|=separates(add(dirs[u],mul(d,t)));}
                        for w in v+1..4{
                            let n=cross(d,sub(dirs[w],dirs[u]));let l=dot(n,n);
                            if l>1e-24{ok|=separates(mul(n,dot(n,dirs[u])/l));}
                        }
                    }}
                    ok
                }
                []=>{
                    // Triangle SAT, including in-plane edge axes for the
                    // coplanar case. Nonadjacent contacts are also invalid.
                    let xe=std::array::from_fn::<P,3,_>(|i|sub(x[(i+1)%3],x[i]));
                    let ye=std::array::from_fn::<P,3,_>(|i|sub(y[(i+1)%3],y[i]));
                    let nx=cross(xe[0],xe[1]);let ny=cross(ye[0],ye[1]);
                    let separated=|v:P|{
                        let l=len(v);if l<=1e-20{return false}
                        let n=mul(v,1./l);
                        let ax=x.map(|q|dot(sub(q,origin),n));let by=y.map(|q|dot(sub(q,origin),n));
                        let min=|q:[f64;3]|q.into_iter().fold(f64::INFINITY,f64::min);
                        let max=|q:[f64;3]|q.into_iter().fold(f64::NEG_INFINITY,f64::max);
                        max(ax)+eps<min(by)||max(by)+eps<min(ax)
                    };
                    separated(nx)||separated(ny)||xe.iter().any(|&e|separated(cross(nx,e)))||ye.iter().any(|&e|separated(cross(ny,e)))||xe.iter().any(|&u|ye.iter().any(|&v|separated(cross(u,v))))
                }
                _=>false
            };
            if !valid{return Err(invalid("Smoothed independent caps intersect or fold; reduce taper/rotation or smoothing"));}
            Ok(())
    })?;
    crate::profile_capture::count("Smoothed cap proof BVH work",stats.work as u64);
    crate::profile_capture::count("Smoothed cap proof exact local pairs",stats.exact as u64);

    Ok(())
}

/// Convert actual closed, root-lineage-bearing triangles to a welded
/// all-quad cage by shared edge midpoints and one triangle center. Refine
/// with the same native Catmull–Clark kernel; UV seams stay per corner.
pub(crate) fn smooth_evaluated(base:&Evaluated,levels:u8,smoothing:f64,crease:f64)->Result<Evaluated>{
    let has_lineage=base.lineage.len()==base.mesh.1.len();if !has_lineage&&!base.lineage.is_empty(){return Err(invalid("Mesh Smooth requires complete source face ancestry when present"))}
    if !(1..=6).contains(&levels)||![smoothing,crease].iter().all(|v|(0.0..=1.0).contains(v))||base.mesh.1.len().checked_mul(6).and_then(|f|f.checked_mul(4usize.pow(levels as u32))).is_none_or(|f|f>MAX_FACES-1){return Err(invalid("Mesh Smooth exceeds native triangle budget"))}
    let mut p=base.mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();let mut mid=BTreeMap::new();let mut q=vec![];
    for (i,t) in base.mesh.1.iter().enumerate(){
        let uv=base.uvs[i].ok_or_else(||invalid("Mesh Smooth requires native corner UVs"))?;
        let center=p.len();p.push(avg(t.map(|j|p[j])));
        let center_uv=std::array::from_fn(|j|uv.iter().map(|u|u[j]).sum::<f64>()/3.);
        for a in 0..3{
            let b=(a+1)%3;let c=(a+2)%3;
            let mut m=|a:usize,b:usize|*mid.entry(edge(t[a],t[b])).or_insert_with(||{let i=p.len();p.push(avg([p[t[a]],p[t[b]]]));i});
            let ab=m(a,b);let ca=m(c,a);let uv_mid=|a:usize,b:usize|std::array::from_fn(|j|(uv[a][j]+uv[b][j])*0.5);
            let id=base.lineage.get(i).cloned().unwrap_or_else(||Lineage{root:Face::Top,generated:Some((i.to_string(),0))});
            q.push(Quad{v:[t[a],ab,center,ca],uv:[uv[a],uv_mid(a,b),center_uv,uv_mid(c,a)],id});
        }
    }
    let mut cage=Cage{p,q};let mut sharp=BTreeSet::new();
    for q in &cage.q{for i in 0..4{sharp.insert(edge(q.v[i],q.v[(i+1)%4]));}}
    for _ in 0..levels{cage.refine(&mut sharp,smoothing,crease)?}
    let mut g=cage.finish(smoothing*(1.-crease))?;g.center=base.center;g.side_tint=base.side_tint;
    if !has_lineage{for(i,id)in g.lineage.iter().enumerate(){let index=id.generated.as_ref().and_then(|v|v.0.parse::<usize>().ok()).ok_or_else(||invalid("Mesh Smooth lost source surface region"))?;g.regions[i]=base.regions[index];}g.lineage.clear();}
    certify_smoothed_caps(&g)?;Ok(g)
}
/// Bevel an actual certified native triangle shell, reconstructing physical
/// coplanar authored face regions before offset; optional terminal Smooth
/// consumes the real local welded quad cage, not a second triangle guess.
pub(crate) fn raw_cube_profile_local(base:&Evaluated,scale:P,step:&str,width:f64,section:&[[f64;2]])->Result<Evaluated>{
    if base.mesh.0.as_slice()!=crate::primitives::CUBE_POINTS||base.mesh.1.len()!=12||scale.iter().any(|v|!v.is_finite()||*v<=0.){return Err(invalid("Decorative bevel requires actual native Cube source"));}
    let mut cage=Cage::cube(2.);
    for p in &mut cage.p{for i in 0..3{p[i]*=scale[i];}}
    for q in &mut cage.q{
        let mut uv=[None;4];let mut count=0;
        for (i,t) in base.mesh.1.iter().enumerate(){if t.iter().all(|v|q.v.contains(v)){count+=1;let source=base.uvs[i].ok_or_else(||invalid("Decorative cube bevel requires native corner UVs"))?;
            for j in 0..3{let at=q.v.iter().position(|v|*v==t[j]).unwrap();if uv[at].is_some_and(|a:[f64;2]|a!=source[j]){return Err(invalid("Decorative Cube source has a non-affine face UV seam"));}uv[at]=Some(source[j]);}
        }}
        if count!=2||uv.iter().any(Option::is_none){return Err(invalid("Decorative Cube source is missing authored face charts"));}
        q.uv=uv.map(Option::unwrap);
    }
    let raw=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&raw)?;
    let mut g=local_dihedral::build(cage,step,width,section,false)?.finish(0.)?;
    certify_smoothed_caps(&g)?;g.center=base.center;g.side_tint=base.side_tint;
    // Raw primitive sources use Side material region for all six faces;
    // retain that established region while providing actual root lineage.
    g.regions.fill(Region::Side);Ok(g)
}
pub(crate) fn bevel_evaluated(base:&Evaluated,step:&str,width:f64,segments:u8,custom:Option<&[[f64;2]]>,smooth:Option<(u8,f64,f64)>)->Result<Evaluated>{
    if !(0.1..=100.).contains(&width)||!(1..=5).contains(&segments){return Err(invalid("Mesh Edge Bevel needs width 0.1–100 and Resolution 1–5"));}
    certify_smoothed_caps(base)?;
    let section=if let Some(sample)=custom{if sample.len()!=usize::from(segments)+1||segments<2{return Err(invalid("Mesh Edge Bevel custom section count mismatch"));}sample.to_vec()}else{(0..=segments).map(|i|{let t=f64::from(i)/f64::from(segments)*std::f64::consts::FRAC_PI_2;[t.cos(),t.sin()]}).collect::<Vec<_>>()};
    let mut cage=local_dihedral::build_mesh(base,step,width,&section,custom.is_none())?;
    let mut shade=0.;
    if let Some((levels,smoothing,crease))=smooth{
        if !(1..=6).contains(&levels)||![smoothing,crease].iter().all(|v|(0.0..=1.).contains(v)){return Err(invalid("Invalid Mesh Edge Bevel Smooth controls"));}
        let mut sharp=BTreeSet::new();for q in &cage.q{for j in 0..4{sharp.insert(edge(q.v[j],q.v[(j+1)%4]));}}
        for _ in 0..levels{cage.refine(&mut sharp,smoothing,crease)?;}
        shade=smoothing*(1.-crease);
    }
    let mut result=cage.finish(shade)?;certify_smoothed_caps(&result)?;result.center=base.center;result.side_tint=base.side_tint;Ok(result)
}
pub fn validate(steps: &[Step]) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut transformed=false;
    let mut quads = 6usize;
    let mut beveled=false;
    if steps.len() > 16 {
        return Err(invalid("Use at most 16 modeling operations"));
    }
    for (i, s) in steps.iter().enumerate() {
        if s.id.is_empty() || s.id.len() > 128 || !ids.insert(&s.id) {
            return Err(invalid("Invalid or duplicate modeling step ID"));
        }
        match &s.op {
            Operation::Inset { faces, amount } | Operation::Extrude { faces, amount } => {
                if beveled{return Err(invalid("Inset/Extrude must precede Edge Bevel"));}
                if faces.is_empty()
                    || faces.len() > 6
                    || faces
                        .iter()
                        .enumerate()
                        .any(|(j, f)| faces[..j].contains(f))
                {
                    return Err(invalid("Choose distinct cube faces"));
                }
                if !(if matches!(&s.op, Operation::Inset { .. }) {
                    0.001..=0.9
                } else {
                    0.1..=1000.
                })
                .contains(amount)
                {
                    return Err(invalid("Invalid inset fraction or outward depth"));
                }
                quads += 4 * faces.len();
            }
            Operation::InsetCaps{caps}=>{
                if beveled||caps.is_empty()||caps.len()>6||caps.iter().enumerate().any(|(i,c)|caps[..i].iter().any(|p|p.face==c.face)){return Err(invalid("Choose distinct native inset faces before Bevel"));}
                for cap in caps{cap.validate()?;}quads+=4*caps.len();
            }
            Operation::ExtrudeCaps{caps}=>{
                if beveled||caps.is_empty()||caps.len()>6||caps.iter().enumerate().any(|(i,c)|caps[..i].iter().any(|p|p.face==c.face)){return Err(invalid("Choose distinct native cap faces before Bevel"));}
                for cap in caps{cap.validate()?;transformed|=cap.transformed();}
                quads+=4*caps.len();
            }
            Operation::Bevel {width}=>{
                if beveled||!(0.1..=100.).contains(width){return Err(invalid("Use one Edge Bevel with width 0.1–100 source-local px"));}
                beveled=true;quads=quads.checked_mul(if transformed{24}else if identity_adjacent_extrusions(&steps[..i]){48}else{16}).ok_or_else(||invalid("Bevel budget exceeded"))?;
                if quads>MAX_FACES/2{return Err(invalid("Bevel triangle budget exceeded"));}
            }
            Operation::SegmentedBevel{width,segments,profile}=>{
                let suffix=i+1==steps.len()||i+2==steps.len()&&matches!(&steps[i+1].op,Operation::Smooth{..});
                if beveled||!suffix||!(0.1..=100.).contains(width)||!(2..=5).contains(segments)||profile.as_ref().is_some_and(|p|p.is_empty()){
                    return Err(invalid("Ordered segmented bevel requires bounded convex planar native cages, Resolution 2–5, followed only by optional terminal Smooth."));
                }
                beveled=true;
                // Bound worst-case clipped-face edge count conservatively.
                let factor=if identity_adjacent_extrusions(&steps[..i]){48+24*(usize::from(*segments)-1)}else{8*(usize::from(*segments)+1)};
                quads=quads.checked_mul(factor).ok_or_else(||invalid("Segmented bevel quad budget exceeded"))?;
            }
            Operation::Smooth {
                levels,
                smoothing,
                crease,
            } => {
                if i + 1 != steps.len()
                    || !(1..=6).contains(levels)
                    || ![smoothing, crease].iter().all(|v| (0.0..=1.).contains(*v))
                    || quads * 4usize.pow(*levels as u32) > MAX_FACES / 2
                {
                    return Err(invalid("Smooth must be last and fit the triangle budget"));
                }
            }
        }
    }
    Ok(())
}
// Certify actual renderer triangles (including every earlier cap). The
// local square wedge alone cannot prove disjoint adjacent outward flares.
fn certify_flared_cage(cage:&Cage)->Result<()> {
    let g=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;
    certify_smoothed_caps(&g).map_err(|e|invalid(&format!("Flared cap geometry refused: {e}. Reduce cap scale/roll or increase separation/depth.")))
}
pub fn evaluate(width: f64, steps: &[Step]) -> Result<Evaluated> {evaluate_with_section(width,steps,None)}
pub(crate) fn evaluate_with_section(width:f64,steps:&[Step],custom:Option<&crate::stone_modifiers::BevelProfileSample>)->Result<Evaluated>{
    validate(steps)?;
    if !(1.0..=100000.).contains(&width) {
        return Err(invalid("Invalid cube width"));
    }
    let mut cage = Cage::cube(width);
    let mut smooth = 0.;
    let mut transformed=false;let mut certify_smoothed=false;let mut certify_local=false;let mut expanded=false;
    for (index,s) in steps.iter().enumerate() {
        match &s.op {
            Operation::Inset { faces, amount } => {
                for &face in faces {
                    cage.ring(face, &s.id, *amount, 0.)?;if expanded{certify_flared_cage(&cage)?;}
                }
            }
            Operation::Extrude { faces, amount } => {
                for &face in faces {
                    cage.ring(face, &s.id, 0., *amount)?;if expanded{certify_flared_cage(&cage)?;}
                }
            }
            Operation::InsetCaps{caps}=>{for cap in caps{cage.ring(cap.face,&s.id,cap.amount,0.)?;if expanded{certify_flared_cage(&cage)?;}}}
            Operation::ExtrudeCaps{caps}=>{for cap in caps{cage.transformed_ring(cap,&s.id)?;transformed|=cap.transformed();expanded|=cap.expands_footprint();if expanded{certify_flared_cage(&cage)?;}}}
            Operation::Bevel {width}=>{
                if transformed{
                    // Actual single chord of the certified physical
                    // dihedral circle on a convex planar transformed cage.
                    // The original untransformed ordered quad chamfer
                    // remains byte-for-byte on its established evaluator.
                    let section=[[1.,0.],[0.,1.]];
                    if uses_local_dihedral(&steps[..=index])&&local_dihedral::needs_local(&cage)?{
                        let raw=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&raw)?;
                        cage=local_dihedral::build(cage,&s.id,*width,&section,true)?;certify_local=true;
                        continue;
                    }
                    if index+1==steps.len(){let g=segmented_bevel::evaluate(cage,&s.id,*width,&section,true)?;if expanded{certify_smoothed_caps(&g)?;}return Ok(g);}
                    cage=segmented_bevel::quad_cage(cage,&s.id,*width,&section,true)?;
                }else{
                    let local=identity_adjacent_extrusions(&steps[..index])&&cage.orthogonal_reflex()?;
                    if local{
                        // Explicit source and output certificates: no global
                        // convexification or permit-by-removing-a-guard.
                        let raw=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&raw)?;
                    }
                    cage.bevel(&s.id,*width,local,None)?;
                    if local{
                        let result=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&result)?;
                        certify_local=true;
                    }
                }
            }
            Operation::SegmentedBevel{width,segments,profile}=>{
                let section=if profile.is_some(){
                    custom.filter(|s|s.points.len()==usize::from(*segments)+1).ok_or_else(||invalid("Resolve the live open Bevel Profile source before evaluating its geometry"))?.points.clone()
                }else{(0..=*segments).map(|i|{let t=f64::from(i)/f64::from(*segments)*std::f64::consts::FRAC_PI_2;[t.cos(),t.sin()]}).collect::<Vec<_>>()};
                if custom.is_some_and(|s|s.requires_local)&&profile.is_some()||transformed&&uses_local_dihedral(&steps[..=index])&&local_dihedral::needs_local(&cage)?{
                    let raw=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&raw)?;
                    cage=local_dihedral::build(cage,&s.id,*width,&section,profile.is_none())?;certify_local=true;
                    continue;
                }
                let local=identity_adjacent_extrusions(&steps[..index])&&cage.orthogonal_reflex()?;
                if local{
                    let raw=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&raw)?;
                    cage.bevel(&s.id,*width,true,Some(&section))?;
                    let result=Cage{p:cage.p.clone(),q:cage.q.clone()}.finish(0.)?;certify_smoothed_caps(&result)?;
                    certify_local=true;
                }else{
                    if index+1==steps.len(){let g=segmented_bevel::evaluate(cage,&s.id,*width,&section,profile.is_none())?;if expanded{certify_smoothed_caps(&g)?;}return Ok(g);}
                    cage=segmented_bevel::quad_cage(cage,&s.id,*width,&section,profile.is_none())?;
                }
            }
            Operation::Smooth {
                levels,
                smoothing,
                crease,
            } => {
                let mut sharp = BTreeSet::new();
                for q in &cage.q {
                    for i in 0..4 {
                        sharp.insert(edge(q.v[i], q.v[(i + 1) % 4]));
                    }
                }
                for _ in 0..*levels {
                    cage.refine(&mut sharp, *smoothing, *crease)?
                }
                smooth = *smoothing * (1. - crease);
                certify_smoothed=transformed;
            }
        }
    }
    let evaluated=cage.finish(smooth)?;
    if certify_smoothed||certify_local||expanded{certify_smoothed_caps(&evaluated)?;}
    Ok(evaluated)
}

#[cfg(test)]
mod transformed_smooth_certificate_tests {
    use super::*;
    #[test]
    fn legal_cube_and_invalid_geometric_contacts() {
        let cube=||evaluate(2.,&[]).unwrap();
        assert!(certify_smoothed_caps(&cube()).is_ok());
        // The same connected cube indices and wound connectivity, but a
        // displaced corner punctures the opposite face. Mere edge/Euler
        // validation cannot establish an embedded shell.
        let mut folded=cube();Arc::make_mut(&mut folded.mesh).0[6]=[0.3,-1.5,0.2];
        assert!(certify_smoothed_caps(&folded).unwrap_err().to_string().contains("intersect or fold"));
        // Additional independent shell witnesses exercise nonadjacent
        // triangle crossing and a nonshared point contact directly.
        for offset in [[0.5,0.5,0.5],[2.,2.,2.]] {
            let mut a=cube();let b=cube();let(v,f)=Arc::make_mut(&mut a.mesh);let count=v.len();
            v.extend(b.mesh.0.iter().map(|v|std::array::from_fn(|i|v[i]+offset[i])));
            f.extend(b.mesh.1.iter().map(|t|t.map(|i|i+count)));
            assert!(certify_smoothed_caps(&a).unwrap_err().to_string().contains("intersect or fold"));
        }
    }
}
