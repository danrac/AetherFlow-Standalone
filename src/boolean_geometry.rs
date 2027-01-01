//! Bounded native Boolean CSG between certified closed convex polyhedra.
//! No approximation by bounds, no hidden world-instance transform, no OBJ
//! bake. Plane partitions yield actual welded boundary geometry. Fail closed
//! on ambiguous small features, nonconvex/open inputs, and empty results.
use crate::{document::{Document,Time},geometry::{self,Geometry,Evaluated,invalid},procedural_geometry::Region,Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="native-convex-boolean.v1";
pub const RECTILINEAR_FEATURE:&str="native-rectilinear-boolean.v1";
pub const MANIFOLD_FEATURE:&str="native-manifold-boolean.v1";
#[path="boolean_manifold.rs"] mod manifold_backend;
#[path="boolean_rectilinear.rs"] mod rectilinear;
const MAX_INPUT_VERTICES:usize=128;
const MAX_INPUT_FACES:usize=256;
const MAX_PLANES:usize=48;
const MAX_POLYGONS:usize=2048;
const MAX_OUTPUT_VERTICES:usize=4096;
const MAX_OUTPUT_FACES:usize=8192;
type V=[f64;3];
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|v|v*k)}
fn dot(a:V,b:V)->f64{(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:V)->f64{dot(a,a).sqrt()}
fn unit(a:V)->Result<V>{let d=len(a);if d.is_finite()&&d>1e-12{Ok(mul(a,d.recip()))}else{Err(invalid("Collapsed Boolean face"))}}
fn mean(p:&[V])->V{mul(p.iter().copied().fold([0.;3],add),(p.len()as f64).recip())}
fn basis(n:V)->Result<(V,V)>{let a=if n[0].abs()<0.8{[1.,0.,0.]}else{[0.,1.,0.]};let u=unit(cross(a,n))?;Ok((u,cross(n,u)))}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Operation{Union,Difference,Intersection}
impl Operation{
    pub const ALL:[Self;3]=[Self::Union,Self::Difference,Self::Intersection];
    pub fn label(self)->&'static str{match self{Self::Union=>"Union",Self::Difference=>"Difference (A − B)",Self::Intersection=>"Intersection"}}
    fn occupied(self,a:bool,b:bool)->bool{match self{Self::Union=>a||b,Self::Difference=>a&&!b,Self::Intersection=>a&&b}}
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Transform{pub translation:V,pub rotation:V,pub scale:V}
impl Default for Transform{fn default()->Self{Self{translation:[0.;3],rotation:[0.;3],scale:[1.;3]}}}
impl Transform{
    fn validate(&self)->Result<()>{
        if self.translation.iter().any(|v|!v.is_finite()||v.abs()>10000.)
            ||self.rotation.iter().any(|v|!v.is_finite()||v.abs()>36000.)
            ||self.scale.iter().any(|v|!(0.001..=100.).contains(v)){
            return Err(invalid("Boolean local transform exceeds finite translation/rotation/positive scale bounds"));
        }
        Ok(())
    }
    fn point(&self,v:V)->V{
        let mut p=std::array::from_fn(|i|v[i]*self.scale[i]);
        for(axis,(a,b))in[(1,2),(2,0),(0,1)].into_iter().enumerate(){
            let(s,c)=self.rotation[axis].to_radians().sin_cos();let x=p[a]*c-p[b]*s;p[b]=p[a]*s+p[b]*c;p[a]=x;
        }
        add(p,self.translation)
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{pub operation:Operation,pub a:Transform,pub b:Transform,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub rectilinear:bool,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub extra_transforms:Vec<Transform>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub manifold:bool,
}
impl Default for Settings{fn default()->Self{let mut b=Transform::default();b.translation[0]=50.;Self{operation:Operation::Union,a:Transform::default(),b,rectilinear:false,extra_transforms:vec![],manifold:false}}}
impl Settings{pub fn validate(&self)->Result<()>{self.a.validate()?;self.b.validate()?;
    if self.rectilinear&&self.manifold{return Err(invalid("Choose either Rectilinear or Manifold Boolean, not both"))}
    if self.extra_transforms.len()>6||(!self.rectilinear&&!self.manifold&&!self.extra_transforms.is_empty()){return Err(invalid("Multi-cutter Boolean supports up to six extra operands in Rectilinear or Manifold mode"))}
    for x in &self.extra_transforms{x.validate()?;}Ok(())
}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub enum Operand{Asset(String),Recipe(Box<Geometry>)}
fn admissible(g:&Geometry)->bool{matches!(g,Geometry::Cube{..}|Geometry::Shape(_)|Geometry::Solid(_)|Geometry::StoneModifiers(_))}
impl Operand{
    fn validate(&self)->Result<()>{
        match self{Self::Asset(id) if !id.is_empty()=>Ok(()),Self::Recipe(g) if admissible(g)=>g.validate(),_=>Err(invalid("Boolean operands require native bounded convex primitive or profile recipes; nested/unknown modifier branches are not admitted"))}
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recipe{pub a:Operand,pub b:Operand,pub settings:Settings,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub extras:Vec<Operand>,
}
impl Recipe{
    pub fn validate(&self)->Result<()>{self.settings.validate()?;
    if self.settings.rectilinear{return rectilinear::validate(self);}
    if self.settings.manifold{return manifold_backend::validate(self);}
    if !self.extras.is_empty(){return Err(invalid("Extra Boolean operands need Rectilinear mode"))}
    self.a.validate()?;self.b.validate()
}
}
#[derive(Clone)]
struct Input{points:Vec<V>,faces:Vec<[usize;3]>}
fn operand(doc:&Document,op:&Operand,transform:&Transform,t:Time)->Result<Input>{
    let (mesh,center,scale)=match op{
        Operand::Asset(id)=>{
            let item=doc.assets.iter().find(|a|a.id==*id&&a.kind=="mesh").ok_or_else(||invalid("Boolean requires a native mesh project source"))?;
            let primitive=item.primitive.as_ref().ok_or_else(||invalid("Imported meshes are not yet certified Boolean operands"))?;
            let scale=crate::primitives::source_scale(item);
            if let Some(g)=&primitive.geometry{
                if !admissible(g){return Err(invalid("Boolean source is not a certified convex geometry family"));}
                let e=geometry::evaluate(doc,g,t)?;(e.mesh.clone(),[e.center[0],e.center[1],0.],scale)
            }else{
                let u=item.size[0].min(item.size[1])*0.32;
                let mesh=crate::primitives::source_geometry_at(doc,item,t)?;
                (mesh,[0.;3],scale.map(|s|s*u))
            }
        }
        Operand::Recipe(g)=>{
            if !admissible(g){return Err(invalid("Nested Boolean input geometry is not yet certified"));}
            let e=geometry::evaluate(doc,g,t)?;(e.mesh.clone(),[e.center[0],e.center[1],0.],[1.;3])
        }
    };
    if mesh.0.len()>MAX_INPUT_VERTICES||mesh.1.len()>MAX_INPUT_FACES{return Err(invalid("Boolean operand exceeds 128 vertices or 256 triangles; use a simpler convex source"));}
    let points=mesh.0.iter().map(|p|transform.point(std::array::from_fn(|i|(f64::from(p[i])-center[i])*scale[i]))).collect::<Vec<_>>();
    if points.iter().flatten().any(|v|!v.is_finite()||v.abs()>100000.){return Err(invalid("Boolean coordinates exceed bounded native scene range"))}
    Ok(Input{points,faces:mesh.1.clone()})
}
fn tolerance(a:&Input,b:&Input)->f64{
    let all=a.points.iter().chain(&b.points);
    let max=all.clone().flatten().map(|v|v.abs()).fold(1.,f64::max);
    max*2e-7
}
/// Required for both input and output: each edge oppositely paired, each
/// vertex link one cycle, no collapsed/duplicate triangles, oriented volume.
/// Vertex links reject touching shells sharing just a point/edge.
fn certify(points:&[V],faces:&[[usize;3]],tol:f64)->Result<f64>{
    if points.len()<4||faces.len()<4{return Err(invalid("Boolean result is empty or not a closed volume"))}
    let mut edges=BTreeMap::<(usize,usize),[usize;2]>::new();let mut unique=BTreeSet::new();let mut links=vec![BTreeMap::<usize,Vec<usize>>::new();points.len()];
    let origin=mean(points);let mut volume=0.;
    for &f in faces{
        if f.iter().any(|&i|i>=points.len())||f[0]==f[1]||f[1]==f[2]||f[2]==f[0]{return Err(invalid("Boolean triangle has invalid indices"))}
        let mut ordered=f;ordered.sort_unstable();if !unique.insert(ordered){return Err(invalid("Boolean mesh contains duplicate overlapping triangles"))}
        let [a,b,c]=f.map(|i|points[i]);
        if len(cross(sub(b,a),sub(c,a)))<=tol*tol*4.{return Err(invalid("Boolean produced a numerically ambiguous tiny triangle"))}
        volume+=dot(sub(a,origin),cross(sub(b,origin),sub(c,origin)))/6.;
        for(i,j,k)in[(f[0],f[1],f[2]),(f[1],f[2],f[0]),(f[2],f[0],f[1])]{
            edges.entry((i.min(j),i.max(j))).or_insert([0,0])[usize::from(i<j)]+=1;
            links[i].entry(j).or_default().push(k);links[i].entry(k).or_default().push(j);
        }
    }
    if edges.values().any(|v|*v!=[1,1]){return Err(invalid("Boolean requires a welded consistently wound closed two-manifold; change overlapping/tangent operands"));}
    for link in &links{
        if link.is_empty()||link.values().any(|v|v.len()!=2||v[0]==v[1]){return Err(invalid("Boolean vertex link is not a single manifold cycle"));}
        let mut seen=BTreeSet::new();let mut stack=vec![*link.keys().next().unwrap()];
        while let Some(i)=stack.pop(){if seen.insert(i){stack.extend(link[&i].iter().copied());}}
        if seen.len()!=link.len(){return Err(invalid("Boolean tangency creates disconnected shells at one vertex"));}
    }
    if !volume.is_finite()||volume<=tol.powi(3)*8.{return Err(invalid("Boolean requires positive outward enclosed volume"))}
    Ok(volume)
}
#[derive(Clone,Copy)]
struct Plane{normal:V,height:f64}
impl Plane{fn distance(self,p:V)->f64{dot(self.normal,p)-self.height}}
struct Facet{plane:Plane,points:Vec<V>}
struct Hull{planes:Vec<Plane>,facets:Vec<Facet>,volume:f64}
fn area(poly:&[V],normal:V)->f64{
    let c=mean(poly);poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()).map(|(&a,&b)|dot(cross(sub(a,c),sub(b,c)),normal)*0.5).sum()
}
fn planar_hull(points:&[V],plane:Plane,tol:f64)->Result<Vec<V>>{
    let(u,v)=basis(plane.normal)?;let c=mean(points);
    let mut pp=points.iter().copied().map(|p|{let d=sub(p,c);([dot(d,u),dot(d,v)],p)}).collect::<Vec<_>>();
    pp.sort_by(|a,b|a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
    pp.dedup_by(|a,b|len(sub(a.1,b.1))<=tol);
    let turn=|a:([f64;2],V),b:([f64;2],V),c:([f64;2],V)| (b.0[0]-a.0[0])*(c.0[1]-a.0[1])-(b.0[1]-a.0[1])*(c.0[0]-a.0[0]);
    let chain=|items:Vec<([f64;2],V)>|{let mut out=vec![];for p in items{while out.len()>=2&&turn(out[out.len()-2],out[out.len()-1],p)<=tol*tol{out.pop();}out.push(p);}out};
    let mut lo=chain(pp.clone());pp.reverse();let mut hi=chain(pp);lo.pop();hi.pop();lo.extend(hi);
    let result=lo.into_iter().map(|(_,p)|p).collect::<Vec<_>>();
    if result.len()<3||area(&result,plane.normal)<=tol*tol*8.{return Err(invalid("Boolean input planar facet is degenerate"))}
    Ok(result)
}
fn hull(input:&Input,tol:f64)->Result<Hull>{
    let volume=certify(&input.points,&input.faces,tol)?;
    let mut groups:Vec<(Plane,f64)>=vec![];
    for f in &input.faces{
        let [a,b,c]=f.map(|i|input.points[i]);let n=cross(sub(b,a),sub(c,a));let p=Plane{normal:unit(n)?,height:dot(unit(n)?,a)};
        if input.points.iter().any(|&q|p.distance(q)>tol*8.){return Err(invalid("Boolean operands must be closed convex polyhedra; nonconvex or self-intersecting input refused"))}
        if let Some(g)=groups.iter_mut().find(|(prior,_)|dot(prior.normal,p.normal)>1.-1e-9&&(prior.height-p.height).abs()<=tol*4.){g.1+=len(n)*0.5;}
        else{groups.push((p,len(n)*0.5));}
    }
    if groups.len()<4||groups.len()>MAX_PLANES{return Err(invalid("Boolean supports 4–48 planar convex facets per operand"))}
    let mut facets=vec![];let mut planes=vec![];
    for(p,tri_area)in groups{
        let points=input.points.iter().filter(|&&v|p.distance(v).abs()<=tol*4.).copied().collect::<Vec<_>>();
        let poly=planar_hull(&points,p,tol)?;let polygon_area=area(&poly,p.normal);
        if (tri_area-polygon_area).abs()>polygon_area*1e-5+tol*tol*16.{return Err(invalid("Boolean source has overlapping or incomplete planar triangles"))}
        facets.push(Facet{plane:p,points:poly});planes.push(p);
    }
    let rebuilt=facets.iter().map(|f|area(&f.points,f.plane.normal)*dot(f.plane.normal,sub(f.points[0],mean(&input.points)))/3.).sum::<f64>();
    if (rebuilt-volume).abs()>volume*1e-5+tol.powi(3)*32.{return Err(invalid("Boolean source winding or convex hull volume disagrees"))}
    Ok(Hull{planes,facets,volume})
}
/// Independent convex intersection volume from half-space vertex triples.
/// Cross-check Boolean inclusion/exclusion volume against a construction
/// which does not depend on our boundary polygon split/triangulation.
fn intersection_volume(a:&Hull,b:&Hull,tol:f64)->Result<f64>{
    let mut planes:Vec<Plane>=vec![];
    for p in a.planes.iter().chain(&b.planes).copied(){
        if let Some(q)=planes.iter_mut().find(|q|dot(q.normal,p.normal)>1.-1e-9){
            if p.height<q.height{*q=p;}
        }else{planes.push(p);}
    }
    let mut points:Vec<V>=vec![];
    for i in 0..planes.len(){for j in i+1..planes.len(){for k in j+1..planes.len(){
        let (a,b,c)=(planes[i],planes[j],planes[k]);let det=dot(a.normal,cross(b.normal,c.normal));
        if det.abs()<1e-10{continue;}
        let q=mul(add(add(mul(cross(b.normal,c.normal),a.height),mul(cross(c.normal,a.normal),b.height)),mul(cross(a.normal,b.normal),c.height)),det.recip());
        if q.iter().any(|v|!v.is_finite())||planes.iter().any(|p|p.distance(q)>tol*4.){continue;}
        if !points.iter().any(|p|len(sub(*p,q))<=tol*4.){points.push(q);}
        if points.len()>MAX_OUTPUT_VERTICES{return Err(invalid("Boolean intersection certificate exceeds vertex budget"));}
    }}}
    if points.len()<4{return Ok(0.);}
    let c=mean(&points);let mut volume=0.;
    for p in planes{
        let on=points.iter().copied().filter(|q|p.distance(*q).abs()<=tol*4.).collect::<Vec<_>>();
        if on.len()<3{continue;}
        if let Ok(poly)=planar_hull(&on,p,tol){
            volume+=area(&poly,p.normal)*dot(p.normal,sub(poly[0],c))/3.;
        }
    }
    Ok(volume.max(0.))
}
fn dedup_poly(mut p:Vec<V>,tol:f64)->Vec<V>{
    p.dedup_by(|a,b|len(sub(*a,*b))<=tol);
    if p.len()>1&&len(sub(p[0],*p.last().unwrap()))<=tol{p.pop();}
    p
}
fn split(poly:&[V],plane:Plane,tol:f64)->(Vec<V>,Vec<V>){
    let mut inside=vec![];let mut outside=vec![];
    for (&a,&b) in poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()){
        let da=plane.distance(a);let db=plane.distance(b);
        if da<=tol{inside.push(a);}
        if da>=-tol{outside.push(a);}
        if (da>tol&&db< -tol)||(da< -tol&&db>tol){
            let point=add(a,mul(sub(b,a),da/(da-db)));
            inside.push(point);outside.push(point);
        }
    }
    (dedup_poly(inside,tol),dedup_poly(outside,tol))
}
struct Boundary{normal:V,points:Vec<V>}
fn polygon_fragments(f:&Facet,other:&Hull,tol:f64)->Result<Vec<Vec<V>>>{
    let mut pending=f.points.clone();let mut pieces=vec![];
    for &plane in &other.planes{
        if pending.len()<3{break;}
        let d=pending.iter().map(|&p|plane.distance(p)).collect::<Vec<_>>();
        if d.iter().all(|&x|x<=tol){continue;}
        if d.iter().all(|&x|x>=-tol){pieces.push(pending);return Ok(pieces);}
        let (inside,outside)=split(&pending,plane,tol);
        let substantial=|p:&[V]|p.len()>=3&&area(p,f.plane.normal).abs()>tol*tol*8.;
        if substantial(&outside){pieces.push(outside);}
        if !substantial(&inside){return Ok(pieces);}
        pending=inside;
    }
    if pending.len()>=3&&area(&pending,f.plane.normal).abs()>tol*tol*8.{pieces.push(pending);}
    Ok(pieces)
}
fn occupied_side(h:&Hull,center:V,direction:V,tol:f64)->bool{
    h.planes.iter().all(|&p|{let d=p.distance(center);d<=tol*4.&&(d< -tol*4.||dot(p.normal,direction)<=1e-8)})
}
fn boundary(a:&Hull,b:&Hull,mode:Operation,tol:f64)->Result<Vec<Boundary>>{
    let mut out=vec![];
    for(which,source,other)in[(0,a,b),(1,b,a)]{
        for f in &source.facets{
            for mut p in polygon_fragments(f,other,tol)?{
                let c=mean(&p);let n=f.plane.normal;
                // Coplanar coincident inside fragments from B duplicate A's
                // exact boundary; deterministic ownership keeps A's piece.
                if which==1&&a.planes.iter().any(|plane|plane.distance(c).abs()<=tol*4.&&dot(plane.normal,n).abs()>1.-1e-8)
                    &&a.planes.iter().all(|plane|plane.distance(c)<=tol*4.){continue;}
                let side=|dir:V|mode.occupied(occupied_side(a,c,dir,tol),occupied_side(b,c,dir,tol));
                let (inside,outside)=(side(mul(n,-1.)),side(n));
                if inside==outside{continue;}
                let normal=if inside{n}else{p.reverse();mul(n,-1.)};
                if area(&p,normal)<=tol*tol*8.{return Err(invalid("Boolean boundary facet orientation failed"))}
                out.push(Boundary{normal,points:p});
                if out.len()>MAX_POLYGONS{return Err(invalid("Boolean polygon partition exceeds native budget"));}
            }
        }
    }
    Ok(out)
}
fn weld(points:&mut Vec<V>,p:V,tol:f64)->Result<usize>{
    if let Some(i)=points.iter().position(|&q|len(sub(p,q))<=tol*4.){return Ok(i);}
    if points.len()>=MAX_OUTPUT_VERTICES{return Err(invalid("Boolean welded vertex budget exceeded"))}
    points.push(p);Ok(points.len()-1)
}
fn triangulate(pieces:Vec<Boundary>,tol:f64)->Result<(Vec<V>,Vec<[usize;3]>,Vec<[[f64;2];3]>,Vec<[[f64;3];3]>)>{
    let mut points=vec![];let mut polys=vec![];
    for p in pieces{
        let mut indices=vec![];
        for v in p.points{indices.push(weld(&mut points,v,tol)?);}
        indices.dedup();if indices.first()==indices.last(){indices.pop();}
        if indices.len()<3{return Err(invalid("Boolean clipped face collapsed during weld"))}
        polys.push((p.normal,indices));
    }
    let boundary_count=points.len();let mut faces=vec![];let mut uv=vec![];let mut normals=vec![];
    for(n,poly)in polys{
        let mut conforming=vec![];
        // Insert shared split vertices into every adjacent segment. This
        // preserves T junction conformity without discarding real boundary.
        for (&i,&j) in poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()){
            let a=points[i];let d=sub(points[j],a);let l2=dot(d,d);
            if l2<=tol*tol{return Err(invalid("Boolean tiny boundary edge"))}
            let mut between=vec![];
            for k in 0..boundary_count{
                if k==i||k==j{continue;}
                let t=dot(sub(points[k],a),d)/l2;
                if t>tol/l2.sqrt()&&t<1.-tol/l2.sqrt()&&len(sub(points[k],add(a,mul(d,t))))<=tol*4.{between.push((t,k));}
            }
            between.sort_by(|a,b|a.0.total_cmp(&b.0));
            conforming.push(i);conforming.extend(between.into_iter().map(|(_,k)|k));
        }
        let c=mean(&conforming.iter().map(|&i|points[i]).collect::<Vec<_>>());
        // Each convex fragment owns its own interior fan center. Shared
        // boundary vertices alone are welded.
        if points.len()>=MAX_OUTPUT_VERTICES{return Err(invalid("Boolean face-center budget exceeded"))}
        let ci=points.len();points.push(c);
        let (u,v)=basis(n)?;
        let uv_at=|p:V|[dot(p,u),dot(p,v)];
        let lo=conforming.iter().map(|&i|uv_at(points[i])).fold([f64::INFINITY;2],|a,b|[a[0].min(b[0]),a[1].min(b[1])]);
        let hi=conforming.iter().map(|&i|uv_at(points[i])).fold([f64::NEG_INFINITY;2],|a,b|[a[0].max(b[0]),a[1].max(b[1])]);
        if (0..2).any(|i|hi[i]-lo[i]<=tol){return Err(invalid("Boolean UV chart collapsed"))}
        for (&i,&j) in conforming.iter().zip(conforming.iter().cycle().skip(1)).take(conforming.len()){
            let f=[ci,i,j];
            if dot(cross(sub(points[i],c),sub(points[j],c)),n)<=tol*tol*4.{return Err(invalid("Boolean polygon contains a folded/tiny face"));}
            faces.push(f);uv.push(f.map(|k|{let q=uv_at(points[k]);std::array::from_fn(|i|(q[i]-lo[i])/(hi[i]-lo[i]))}));
            normals.push([n;3]);
            if faces.len()>MAX_OUTPUT_FACES{return Err(invalid("Boolean output exceeds 8192 native triangles"));}
        }
    }
    Ok((points,faces,uv,normals))
}
#[derive(PartialEq)]
struct Key{a:Vec<V>,af:Vec<[usize;3]>,b:Vec<V>,bf:Vec<[usize;3]>,operation:Operation}
static CACHE:OnceLock<Mutex<Vec<(Key,Arc<Evaluated>)>>>=OnceLock::new();
pub fn evaluate(doc:&Document,recipe:&Recipe,time:Time)->Result<Arc<Evaluated>>{
    recipe.validate()?;
    if recipe.settings.rectilinear{return rectilinear::evaluate(doc,recipe,time);}
    if recipe.settings.manifold{return manifold_backend::evaluate(doc,recipe,time);}
    let a=operand(doc,&recipe.a,&recipe.settings.a,time)?;let b=operand(doc,&recipe.b,&recipe.settings.b,time)?;
    let key=Key{a:a.points.clone(),af:a.faces.clone(),b:b.points.clone(),bf:b.faces.clone(),operation:recipe.settings.operation};
    let cache=CACHE.get_or_init(Default::default);
    if let Some((_,v))=cache.lock().unwrap().iter().find(|(k,_)|*k==key){return Ok(v.clone());}
    let tol=tolerance(&a,&b);let a=hull(&a,tol)?;let b=hull(&b,tol)?;
    let pieces=boundary(&a,&b,recipe.settings.operation,tol)?;
    if pieces.is_empty(){return Err(invalid("Boolean result is empty (no native volume to publish)"));}
    let (points,faces,uv,normals)=triangulate(pieces,tol)?;
    // Certify actual f32 renderer vertices, not just pre-quantized polygons.
    let points=points.into_iter().map(|p|p.map(|v|f64::from(v as f32))).collect::<Vec<_>>();
    let volume=certify(&points,&faces,tol)?;
    let overlap=intersection_volume(&a,&b,tol)?;
    let expected=match recipe.settings.operation{Operation::Union=>a.volume+b.volume-overlap,Operation::Difference=>a.volume-overlap,Operation::Intersection=>overlap};
    if expected<=tol.powi(3)*8.||(volume-expected).abs()>(a.volume+b.volume)*2e-5+tol.powi(3)*32.{return Err(invalid("Boolean welded boundary volume disagrees with independent convex intersection certificate"));}
    let regions=vec![Region::Side;faces.len()];
    let result=Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((points.iter().map(|p|p.map(|v|v as f32)).collect(),faces)),uvs:Arc::new(uv.into_iter().map(Some).collect()),regions,normals,side_tint:[1.;3],center:[0.;2]});
    let mut cache=cache.lock().unwrap();if cache.len()>=4{cache.remove(0);}cache.push((key,result.clone()));Ok(result)
}

/// Actual non-destructive recessed rectilinear cut-lip Edge Bevel.
pub(crate) fn bevel_cut_lips(doc:&Document,recipe:&Recipe,time:Time,step:&str,width:f64,segments:u8)->Result<Arc<Evaluated>>{recipe.validate()?;if !recipe.settings.rectilinear{return Err(invalid("Cut-lip bevel needs Rectilinear Boolean"))}rectilinear::bevel(doc,recipe,time,step,width,segments)}
