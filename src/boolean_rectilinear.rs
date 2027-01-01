//! Exact bounded rectilinear Boolean. The nonuniform lattice contains every
//! certified operand plane, not sampled voxels. An occupied interval is a
//! real Cartesian cell; only the actual external boundary is emitted.
use super::*;
#[path="boolean_cut_lip.rs"] mod cut_lip;
const MAX_BOXES:usize=32;
const MAX_DEPTH:usize=8;
const MAX_CELLS:usize=262144;
#[derive(Clone,Copy,Debug,PartialEq)]
struct Box3{lo:V,hi:V}
#[derive(Clone,Debug,PartialEq)]
enum Expr{Box(Box3),Group(Operation,Vec<Expr>)}
impl Expr{
 fn occupied(&self,p:V)->bool{
  match self{Self::Box(b)=>(0..3).all(|i|p[i]>b.lo[i]&&p[i]<b.hi[i]),
  Self::Group(op,c)=>match op{Operation::Union=>c.iter().any(|e|e.occupied(p)),Operation::Intersection=>c.iter().all(|e|e.occupied(p)),Operation::Difference=>c[0].occupied(p)&&!c[1..].iter().any(|e|e.occupied(p))}}
 }
 fn boxes(&self,out:&mut Vec<Box3>){match self{Self::Box(b)=>out.push(*b),Self::Group(_,v)=>for e in v{e.boxes(out)}}}
 // Difference and intersection preserve the source A UV domain and
 // front/back material planes even when a cutter extends beyond it.
 fn reference_bounds(&self)->Box3{
  match self{
   Self::Box(b)=>*b,
   Self::Group(Operation::Difference|Operation::Intersection,v)=>v[0].reference_bounds(),
   Self::Group(Operation::Union,v)=>{
    let bounds=v.iter().map(|e|e.reference_bounds()).collect::<Vec<_>>();
    Box3{lo:std::array::from_fn(|i|bounds.iter().map(|b|b.lo[i]).fold(f64::INFINITY,f64::min)),hi:std::array::from_fn(|i|bounds.iter().map(|b|b.hi[i]).fold(f64::NEG_INFINITY,f64::max))}
   }
  }
 }
 fn transformed(self,t:&Transform)->Result<Self>{
  match self{Self::Box(b)=>Ok(Self::Box(transform_box(b,t)?)),Self::Group(op,v)=>Ok(Self::Group(op,v.into_iter().map(|e|e.transformed(t)).collect::<Result<Vec<_>>>()?))}
 }
}
fn corners(b:Box3)->[V;8]{std::array::from_fn(|j|std::array::from_fn(|i|if j&(1<<i)==0{b.lo[i]}else{b.hi[i]}))}
fn bounds(p:&[V])->Box3{Box3{lo:std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::INFINITY,f64::min)),hi:std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::NEG_INFINITY,f64::max))}}
fn box_volume(b:Box3)->f64{(0..3).map(|i|b.hi[i]-b.lo[i]).product()}
fn transform_box(b:Box3,t:&Transform)->Result<Box3>{
 let p=corners(b).map(|p|t.point(p));let c=bounds(&p);
 let tol=c.lo.iter().chain(&c.hi).map(|v|v.abs()).fold(1.,f64::max)*2e-7;
 if p.iter().any(|p|(0..3).any(|i|(p[i]-c.lo[i]).abs()>tol&&(p[i]-c.hi[i]).abs()>tol))||
 (box_volume(c)-box_volume(b)*t.scale.iter().product::<f64>()).abs()>box_volume(c)*2e-5||box_volume(c)<=tol.powi(3)*8.{
  return Err(invalid("Rectilinear Boolean requires axis-aligned box geometry; rotation must be in 90° increments"))
 }
 Ok(c)
}
fn is_plain_cube(g:&Geometry)->bool{matches!(g,Geometry::Cube{steps,..} if steps.is_empty())}
fn check_recipe(r:&Recipe,depth:usize,count:&mut usize)->Result<()>{
 if depth>MAX_DEPTH||!r.settings.rectilinear{return Err(invalid("Nested Rectilinear Boolean needs native Rectilinear recipes, maximum depth eight"))}
 r.settings.validate()?;
 if r.extras.len()!=r.settings.extra_transforms.len() {return Err(invalid("Rectilinear cutter socket/transform mismatch"))}
 for op in std::iter::once(&r.a).chain(std::iter::once(&r.b)).chain(&r.extras) {
  match op{
   Operand::Recipe(g) if matches!(g.as_ref(),Geometry::Boolean(_))=>{let Geometry::Boolean(child)=g.as_ref()else{unreachable!()};check_recipe(child,depth+1,count)?;}
   Operand::Recipe(g) if is_plain_cube(g)=>{g.validate()?;*count+=1;}
   Operand::Asset(id) if !id.is_empty()=>{*count+=1;}
   _=>return Err(invalid("Rectilinear Boolean accepts raw native cubes or nested Rectilinear Boolean recipes only")),
  }
  if *count>MAX_BOXES{return Err(invalid("Rectilinear Boolean exceeds 32 box operands"))}
 }
 Ok(())
}
pub(super) fn validate(r:&Recipe)->Result<()>{check_recipe(r,1,&mut 0)}
fn expression(doc:&Document,r:&Recipe,t:Time)->Result<Expr>{
 let resolve=|op:&Operand,transform:&Transform|->Result<Expr>{
  if let Operand::Recipe(g)=op{if let Geometry::Boolean(child)=g.as_ref(){return expression(doc,child,t)?.transformed(transform)}}
  match op{
   Operand::Asset(id)=>{let item=doc.assets.iter().find(|a|a.id==*id).ok_or_else(||invalid("Rectilinear box asset missing"))?;let Some(p)=item.primitive.as_ref() else{return Err(invalid("Rectilinear Boolean requires a native cube source"))};if p.kind!="cube"||p.geometry.as_ref().is_some_and(|g|!is_plain_cube(g)){return Err(invalid("Rectilinear Boolean requires an unmodified native cube source"))}}
   Operand::Recipe(g) if is_plain_cube(g)=>{},
   _=>return Err(invalid("Rectilinear Boolean box source is unsupported")),
  }
  let mesh=operand(doc,op,&Transform::default(),t)?;let b=bounds(&mesh.points);
  let tol=mesh.points.iter().flatten().map(|x|x.abs()).fold(1.,f64::max)*2e-7;
  let volume=certify(&mesh.points,&mesh.faces,tol)?;
  if (volume-box_volume(b)).abs()>box_volume(b)*2e-5{return Err(invalid("Rectilinear operand is not a certified solid box"))}
  Ok(Expr::Box(transform_box(b,transform)?))
 };
 let mut nodes=vec![resolve(&r.a,&r.settings.a)?,resolve(&r.b,&r.settings.b)?];
 for (op,tr) in r.extras.iter().zip(&r.settings.extra_transforms){nodes.push(resolve(op,tr)?);}
 Ok(Expr::Group(r.settings.operation,nodes))
}
fn coordinates(boxes:&[Box3])->Result<[Vec<f64>;3]>{
 let mut coords:[Vec<f64>;3]=std::array::from_fn(|axis|boxes.iter().flat_map(|b|[b.lo[axis],b.hi[axis]]).collect());
 for a in &mut coords{
  a.sort_by(f64::total_cmp);let tol=a.iter().map(|v|v.abs()).fold(1.,f64::max)*2e-7;
  // Exact identical planes and roundoff from certified 90° transforms
  // share one physical plane. Refuse distinguishable microscopic gaps.
  a.dedup_by(|x,y|(*x-*y).abs()<=tol*0.25);
  if a.windows(2).any(|w|w[1]-w[0]<=tol){return Err(invalid("Rectilinear Boolean has numerically ambiguous narrow features"))}
 }
 Ok(coords)
}
fn normal_face(axis:usize,positive:bool)->crate::quad_model::Face{
 use crate::quad_model::Face::*;match (axis,positive){(0,true)=>Right,(0,false)=>Left,(1,true)=>Top,(1,false)=>Bottom,(2,true)=>Front,_=>Back}
}
fn mesh(expr:&Expr)->Result<Arc<Evaluated>>{
 let mut boxes=vec![];expr.boxes(&mut boxes);let coords=coordinates(&boxes)?;
 let dims:[usize;3]=std::array::from_fn(|i|coords[i].len()-1);
 let count=dims.iter().try_fold(1usize,|n,v|n.checked_mul(*v)).filter(|n|*n<=MAX_CELLS).ok_or_else(||invalid("Rectilinear Boolean exact partition exceeds 262144 cells"))?;
 let idx=|p:[usize;3]|(p[2]*dims[1]+p[1])*dims[0]+p[0];
 let mut solid=vec![false;count];let mut expected=0.;
 for z in 0..dims[2]{for y in 0..dims[1]{for x in 0..dims[0]{
  let p=[x,y,z];let mid=std::array::from_fn(|i|(coords[i][p[i]]+coords[i][p[i]+1])*0.5);
  let yes=expr.occupied(mid);solid[idx(p)]=yes;
  if yes{expected+=(0..3).map(|i|coords[i][p[i]+1]-coords[i][p[i]]).product::<f64>();}
 }}}
 let b=expr.reference_bounds();
 let plane_tol=b.lo.iter().chain(&b.hi).map(|x|x.abs()).fold(1.,f64::max)*2e-7;
 let mut ids=BTreeMap::<[usize;3],usize>::new();let mut points=vec![];let mut faces=vec![];let mut uv=vec![];let mut normals=vec![];let mut regions=vec![];let mut lineage=vec![];
 for z in 0..dims[2]{for y in 0..dims[1]{for x in 0..dims[0]{let p=[x,y,z];if !solid[idx(p)]{continue}
  for axis in 0..3{for positive in [false,true]{
   let mut adjacent=p;
   let neighbor=if positive{if p[axis]+1<dims[axis]{adjacent[axis]+=1;solid[idx(adjacent)]}else{false}}else if p[axis]>0{adjacent[axis]-=1;solid[idx(adjacent)]}else{false};
   if neighbor{continue}
   let u=(axis+1)%3;let v=(axis+2)%3;let mut q=p;if positive{q[axis]+=1;}
   let mut corners=[q;4];corners[1][u]+=1;corners[2][u]+=1;corners[2][v]+=1;corners[3][v]+=1;if !positive{corners.swap(1,3);}
   let mut ring=[0;4];for (i,k) in corners.into_iter().enumerate(){
    if let Some(&j)=ids.get(&k){ring[i]=j}else{
     if points.len()>=MAX_OUTPUT_VERTICES{return Err(invalid("Rectilinear Boolean vertex budget exceeded"))}
     let j=points.len();points.push(std::array::from_fn(|i|coords[i][k[i]]));ids.insert(k,j);ring[i]=j;
    }
   }
   let n=std::array::from_fn(|i|if i==axis{if positive{1.}else{-1.}}else{0.});
   let root=normal_face(axis,positive);
   let external=(coords[axis][q[axis]]-if positive{b.hi[axis]}else{b.lo[axis]}).abs()<=plane_tol;
   let region=if external&&axis==2{if positive{Region::Front}else{Region::Back}}else{Region::Side};
   for f in [[ring[0],ring[1],ring[2]],[ring[0],ring[2],ring[3]]]{
    faces.push(f);uv.push(Some(f.map(|i|[((points[i][u]-b.lo[u])/(b.hi[u]-b.lo[u])).clamp(0.,1.),((points[i][v]-b.lo[v])/(b.hi[v]-b.lo[v])).clamp(0.,1.)])));
    normals.push([n;3]);regions.push(region);lineage.push(crate::quad_model::Lineage{root,generated:(!external).then(||("rectilinearBoolean".into(),axis as u8*2+u8::from(positive)))});
    if faces.len()>MAX_OUTPUT_FACES{return Err(invalid("Rectilinear Boolean triangle budget exceeded"))}
   }
  }}
 }}}
 let points:Vec<V>=points.into_iter().map(|p|p.map(|v|f64::from(v as f32))).collect();
 let tol=points.iter().flatten().map(|v|v.abs()).fold(1.,f64::max)*2e-7;
 let volume=certify(&points,&faces,tol)?;
 if (volume-expected).abs()>expected*2e-5+tol.powi(3)*32.{return Err(invalid("Rectilinear boundary volume disagrees with exact occupied cell volume"))}
 Ok(Arc::new(Evaluated{lineage,mesh:Arc::new((points.into_iter().map(|p|p.map(|x|x as f32)).collect(),faces)),uvs:Arc::new(uv),regions,normals,side_tint:[1.;3],center:[0.;2]}))
}
static RECT_CACHE:OnceLock<Mutex<Vec<(Expr,Arc<Evaluated>)>>>=OnceLock::new();
pub(super) fn evaluate(doc:&Document,r:&Recipe,t:Time)->Result<Arc<Evaluated>>{
 let expr=expression(doc,r,t)?;let cache=RECT_CACHE.get_or_init(Default::default);
 if let Some((_,value))=cache.lock().unwrap().iter().find(|(x,_)|x==&expr){return Ok(value.clone())}
 let value=mesh(&expr)?;let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((expr,value.clone()));Ok(value)
}

pub(super) fn bevel(doc:&Document,r:&Recipe,t:Time,step:&str,width:f64,segments:u8)->Result<Arc<Evaluated>>{cut_lip::evaluate(doc,r,t,step,width,segments)}
