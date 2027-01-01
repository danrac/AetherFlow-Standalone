//! Native exact solid CSG using pinned Apache-2.0 Manifold core via a narrow
//! no-exception C ABI. Inputs are existing native evaluated mesh values,
//! never remeshed/baked/repaired. General Edge Bevel is not implied.
use super::*;
use crate::quad_model::Lineage;
const MAX_INPUT_FACES:usize=8192;
const MAX_OUTPUT_FACES:usize=32768;
const MAX_VERTICES:usize=65536;
#[repr(C)]
struct FfiMesh{positions:*const f64,triangles:*const u32,corners:*const f64,vertex_count:u32,triangle_count:u32}
#[repr(C)]struct FfiResult{_private:[u8;0]}
#[cfg_attr(target_os="macos",link(name="c++"))]
#[cfg_attr(all(target_os="windows",target_env="gnu"),link(name="stdc++"))]
#[cfg_attr(target_os="linux",link(name="stdc++"))]
#[link(name="afs_manifold",kind="static")]
unsafe extern "C"{
 fn afs_manifold_boolean(a:*const FfiMesh,b:*const FfiMesh,op:u32,out:*mut *mut FfiResult)->i32;
 fn afs_manifold_free(p:*mut FfiResult);
 fn afs_manifold_vertex_count(p:*const FfiResult)->u32;
 fn afs_manifold_triangle_count(p:*const FfiResult)->u32;
 fn afs_manifold_volume(p:*const FfiResult)->f64;
 fn afs_manifold_copy(p:*const FfiResult,pos:*mut f64,tris:*mut u32,corner:*mut f64,operand:*mut u32,face:*mut u32)->i32;
}
struct Owned(*mut FfiResult);
impl Drop for Owned{fn drop(&mut self){unsafe{afs_manifold_free(self.0)}}}
#[derive(Clone,PartialEq)]
struct Mesh{positions:Vec<V>,triangles:Vec<[usize;3]>,attrs:Vec<[[f64;5];3]>,regions:Vec<Region>,lineage:Vec<Lineage>}
fn admissible(g:&Geometry)->bool{matches!(g,Geometry::Cube{..}|Geometry::Shape(_)|Geometry::Solid(_)|Geometry::StoneModifiers(_)|Geometry::MeshModifiers(_)|Geometry::Deform(_)|Geometry::Boolean(_)|Geometry::Remesh(_)|Geometry::CellTerraces(_))}
fn check_input(op:&Operand,depth:usize,total:&mut usize)->Result<()>{
 if depth>8{return Err(invalid("Manifold Boolean exceeds eight nested Boolean levels"))}
 match op{
  Operand::Asset(id) if !id.is_empty()=>{*total+=1;},
  Operand::Recipe(g) if admissible(g)=>{
   if let Geometry::Boolean(r)=g.as_ref(){if r.settings.manifold{validate_at(r,depth+1,total)?;}else{r.validate()?;*total+=1;}}
   else {g.validate()?;*total+=1;}
  },
  _=>return Err(invalid("Manifold Boolean requires native evaluated closed mesh sources")),
 }
 if *total>32{return Err(invalid("Manifold Boolean exceeds 32 direct leaf operands"))}Ok(())
}
fn validate_at(recipe:&Recipe,depth:usize,total:&mut usize)->Result<()>{
 recipe.settings.validate()?;
 if !recipe.settings.manifold||recipe.extras.len()!=recipe.settings.extra_transforms.len(){return Err(invalid("Manifold Boolean cutter socket/transform mismatch"))}
 for op in std::iter::once(&recipe.a).chain(std::iter::once(&recipe.b)).chain(&recipe.extras){check_input(op,depth,total)?;}
 Ok(())
}
pub(super) fn validate(r:&Recipe)->Result<()>{validate_at(r,1,&mut 0)}
/// Conservative separating-axis triangle intersection on actual unmodified
/// points. Shared-simplex-only contact is certified independently; possible
/// ambiguous intersections refuse. Closed-welded topology is separately certified.
fn triangles_overlap(a:[V;3],b:[V;3],eps:f64)->bool{
 let ae=[sub(a[1],a[0]),sub(a[2],a[1]),sub(a[0],a[2])];
 let be=[sub(b[1],b[0]),sub(b[2],b[1]),sub(b[0],b[2])];
 let an=cross(ae[0],ae[1]);let bn=cross(be[0],be[1]);
 let mut axes=vec![an,bn];
 for e in ae{for f in be{axes.push(cross(e,f));}axes.push(cross(an,e));}
 for e in be{axes.push(cross(bn,e));}
 for axis in axes{
  let l=len(axis);if l<=1e-20{continue}
  let n=mul(axis,l.recip());
  let extent=|tri:[V;3]|tri.into_iter().map(|p|dot(sub(p,a[0]),n)).fold([f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],v|[lo.min(v),hi.max(v)]);
  let x=extent(a);let y=extent(b);
  if x[1]<y[0]-eps||y[1]<x[0]-eps{return false}
 }
 true
}
// Shared edge: two distinct planes intersect only at their common edge;
// coplanar neighbors must lie on opposite sides. Shared vertex: enumerate
// support candidates of the convex hull of four signed unit rays. A strict
// separating witness proves the actual unshrunk triangles can meet only
// at the shared point. No tolerance is widened and no topology is repaired.
fn shared_simplex_only(a:[usize;3],b:[usize;3],points:&[V])->bool{
 let ids=a.iter().filter(|v|b.contains(v)).copied().collect::<Vec<_>>();
 if ids.len()==2{
  let p=points[ids[0]];let edge=sub(points[ids[1]],p);
  let va=sub(points[*a.iter().find(|v|!ids.contains(v)).unwrap()],p);
  let vb=sub(points[*b.iter().find(|v|!ids.contains(v)).unwrap()],p);
  let na=cross(edge,va);let nb=cross(edge,vb);let norm=len(na)*len(nb);
  return norm>0.&&(len(cross(na,nb))>norm*1e-12||dot(na,nb)<0.)
 }
 if ids.len()!=1{return false}
 let p=points[ids[0]];
 let av=a.iter().filter(|v|!ids.contains(v)).map(|v|sub(points[*v],p)).collect::<Vec<_>>();
 let bv=b.iter().filter(|v|!ids.contains(v)).map(|v|sub(points[*v],p)).collect::<Vec<_>>();
 // The four signed unit rays have a strict separating plane through
 // the shared vertex iff their convex hull excludes the origin.
 let rays=[mul(av[0],len(av[0]).recip()),mul(av[1],len(av[1]).recip()),mul(bv[0],-len(bv[0]).recip()),mul(bv[1],-len(bv[1]).recip())];
 let witness=|v:V|{
  let l=len(v);l>1e-18&&rays.iter().all(|r|dot(v,*r)>l*1e-12)
 };
 for v in rays{if witness(v){return true}}
 for i in 0..4{for j in i+1..4{
  let d=sub(rays[j],rays[i]);let n=dot(d,d);
  if n>1e-24{let t=(-dot(rays[i],d)/n).clamp(0.,1.);if witness(add(rays[i],mul(d,t))){return true}}
  for k in j+1..4{
   let n=cross(d,sub(rays[k],rays[i]));let q=dot(n,n);
   if q>1e-30&&witness(mul(n,dot(n,rays[i])/q)){return true}
  }
 }}
 false
}

fn check_intersections(points:&[V],faces:&[[usize;3]])->Result<()>{
 // This bounded first slice rejects rather than skips uncertain or expensive
 // input. Sweep uses per-face bounds before exact pair checks.
 let mut boxes=faces.iter().enumerate().map(|(i,f)|{
  let p=f.map(|i|points[i]);let lo:V=std::array::from_fn(|j|p.iter().map(|v|v[j]).fold(f64::INFINITY,f64::min));
  let hi:V=std::array::from_fn(|j|p.iter().map(|v|v[j]).fold(f64::NEG_INFINITY,f64::max));(i,lo,hi)
 }).collect::<Vec<_>>();
 boxes.sort_by(|a,b|a.1[0].total_cmp(&b.1[0]));
 let extent=points.iter().flatten().map(|v|v.abs()).fold(1.,f64::max);
 let eps=extent*1e-11;
 let mut tested=0usize;let mut examined=0usize;
 for (k,&(i,lo,hi)) in boxes.iter().enumerate(){
  for &(j,l,h) in &boxes[k+1..]{
   if l[0]>hi[0]+eps{break}
   examined+=1;if examined>8_000_000{return Err(invalid("Manifold Boolean broad-phase certificate budget exceeded"))}
   if (1..3).any(|d|l[d]>hi[d]+eps||lo[d]>h[d]+eps){continue}
   tested+=1;if tested>2_000_000{return Err(invalid("Manifold Boolean input intersection certificate budget exceeded"))}
   let a=faces[i];let b=faces[j];
   if shared_simplex_only(a,b,points){continue}
   let pa=a.map(|v|points[v]);let pb=b.map(|v|points[v]);
   if triangles_overlap(pa,pb,eps){return Err(invalid("Manifold Boolean requires a non-self-intersecting native welded input/output shell"))}
  }
 }
 Ok(())
}
fn to_mesh(doc:&Document,op:&Operand,tr:&Transform,time:Time)->Result<Mesh>{
 // A connected robust Boolean must remain one double-precision modeling
 // expression, not round through an intermediate renderer mesh.
 if let Operand::Recipe(g)=op{if let Geometry::Boolean(r)=g.as_ref(){if r.settings.manifold{
  let mut m=evaluate_intermediate(doc,r,time)?;
  let rotation=Transform{translation:[0.;3],scale:[1.;3],rotation:tr.rotation};
  for p in &mut m.positions{*p=tr.point(*p);}
  for t in &mut m.attrs{for a in t{
   let n=unit(rotation.point(std::array::from_fn(|i|a[i+2]/tr.scale[i])))?;
   a[2..5].copy_from_slice(&n);
  }}
  let tol=m.positions.iter().flatten().map(|v|v.abs()).fold(1.,f64::max)*1e-12;
  certify(&m.positions,&m.triangles,tol)?;return Ok(m)
 }}}
 let (e,scale,raw_half)=match op{
  Operand::Asset(id)=>{
   let item=doc.assets.iter().find(|a|a.id==*id&&a.kind=="mesh").ok_or_else(||invalid("Manifold Boolean needs a native mesh item"))?;
   let primitive=item.primitive.as_ref().ok_or_else(||invalid("Imported meshes are not yet certified for Manifold Boolean"))?;
   let e=if let Some(g)=&primitive.geometry{
    if !admissible(g){return Err(invalid("Unsupported native solid source"))}
    geometry::evaluate(doc,g,time)?
   }else{
    if primitive.kind!="cube"{return Err(invalid("First Manifold Boolean slice requires evaluated native geometry or raw Cube"))}
    geometry::evaluate(doc,&Geometry::Cube{source:id.clone(),steps:vec![]},time)?
   };
   (e,crate::primitives::source_scale(item),primitive.geometry.is_none().then_some(item.size[0].min(item.size[1])*0.32))
  },
  Operand::Recipe(g)=>{
   if !admissible(g){return Err(invalid("Unsupported native solid recipe"))}
   let raw_half=if let Geometry::Cube{source,steps}=g.as_ref(){if steps.is_empty(){
    doc.assets.iter().find(|a|a.id==*source).map(|a|a.size[0].min(a.size[1])*0.32)
   }else{None}}else{None};
   (geometry::evaluate(doc,g,time)?,[1.;3],raw_half)
  },
 };
 let (p,f)=e.mesh.as_ref();
 if p.len()>24576||f.len()>MAX_INPUT_FACES||e.uvs.len()!=f.len()||e.normals.len()!=f.len()||e.regions.len()!=f.len(){return Err(invalid("Manifold Boolean input exceeds its native mesh/attribute budget"))}
 let center=[e.center[0],e.center[1],0.];
 // A raw native cube has an exact normalized ±1 source, with authored
 // f64 half-width. Its quad evaluator stores f32 positions solely for
 // rendering. Restore that known primitive representation *only* for
 // unmodified cubes; using rounded ±102.4000015 instead of ±102.4 before
 // author transforms fabricates gaps between coincident cutter boundaries.
 // All modeled/chipped/deformed vertices remain the actual evaluated mesh.
 if let Some(half)=raw_half{
  if !half.is_finite()||half<=0.||p.iter().flatten().any(|v|v.abs()!=half as f32){return Err(invalid("Raw cube does not match canonical native source geometry"))}
 }
 let positions=p.iter().map(|v|tr.point(std::array::from_fn(|i|{
  let x=raw_half.map_or(f64::from(v[i]),|half|half.copysign(f64::from(v[i])));
  (x-center[i])*scale[i]
 }))).collect::<Vec<_>>();
 if positions.iter().flatten().any(|v|!v.is_finite()||v.abs()>100000.){return Err(invalid("Manifold Boolean coordinates exceed native range"))}
 let tol=positions.iter().flatten().map(|v|v.abs()).fold(1.,f64::max)*1e-9;
 certify(&positions,f,tol)?;
 check_intersections(&positions,f)?;
 let rotation=Transform{translation:[0.;3],scale:[1.;3],rotation:tr.rotation};
 let mut attrs=Vec::with_capacity(f.len());
 for k in 0..f.len(){
  let uv=e.uvs[k].ok_or_else(||invalid("Manifold Boolean needs actual native corner UVs"))?;
  let mut corner=[[0.;5];3];
  for j in 0..3{
   let n=unit(rotation.point(std::array::from_fn(|i|e.normals[k][j][i]/(scale[i]*tr.scale[i]))))?;
   corner[j]=[uv[j][0],uv[j][1],n[0],n[1],n[2]];
  }
  attrs.push(corner);
 }
 Ok(Mesh{positions,triangles:f.clone(),attrs,regions:e.regions.clone(),lineage:e.lineage.clone()})
}
fn pair(a:&Mesh,b:&Mesh,op:Operation)->Result<Mesh>{
 if a.triangles.len()>MAX_INPUT_FACES||b.triangles.len()>MAX_INPUT_FACES{return Err(invalid("Manifold Boolean nested intermediate exceeds input triangle budget"))}
 let indices=|m:&Mesh|m.triangles.iter().flatten().map(|i|*i as u32).collect::<Vec<_>>();
 let ia=indices(a);let ib=indices(b);
 let view=|m:&Mesh,i:&Vec<u32>|FfiMesh{positions:m.positions.as_ptr().cast(),triangles:i.as_ptr(),corners:m.attrs.as_ptr().cast(),vertex_count:m.positions.len() as u32,triangle_count:m.triangles.len() as u32};
 let va=view(a,&ia);let vb=view(b,&ib);
 let mut out=std::ptr::null_mut();
 let status=unsafe{afs_manifold_boolean(&va,&vb,match op{Operation::Union=>0,Operation::Difference=>1,Operation::Intersection=>2},&mut out)};
 if status!=0||out.is_null(){return Err(invalid(&format!("Manifold Boolean refused native operation (backend status {status}: invalid/empty/over-budget mesh)")))}
 let out=Owned(out);
 let (nv,nf,expected)=unsafe{(afs_manifold_vertex_count(out.0)as usize,afs_manifold_triangle_count(out.0)as usize,afs_manifold_volume(out.0))};
 if nv>MAX_VERTICES||nf>MAX_OUTPUT_FACES||nv<4||nf<4{return Err(invalid("Manifold Boolean output exceeds native geometry budgets"))}
 let mut positions:Vec<V>=vec![[0.;3];nv];let mut tris=vec![[0u32;3];nf];let mut attrs=vec![[[0.;5];3];nf];let mut owner=vec![0u32;nf];let mut sources=vec![0u32;nf];
 if unsafe{afs_manifold_copy(out.0,positions.as_mut_ptr().cast(),tris.as_mut_ptr().cast(),attrs.as_mut_ptr().cast(),owner.as_mut_ptr(),sources.as_mut_ptr())}!=0{return Err(invalid("Manifold output copy refused"))}
 let triangles=tris.iter().map(|f|f.map(|v|v as usize)).collect::<Vec<_>>();
 // Retain actual F64 solver results for all subsequent cutters. Never
 // round between consecutive Boolean operations.
 let tol=positions.iter().flatten().map(|v|v.abs()).fold(1.,f64::max)*1e-12;
 let volume=certify(&positions,&triangles,tol)?;
 if (volume-expected).abs()>expected.abs().max(1.)*2e-5{return Err(invalid("Manifold Boolean intermediate volume disagrees with backend output"))}
 let mut regions=Vec::with_capacity(nf);let mut lineage=Vec::new();
 let preserve_lineage=a.lineage.len()==a.triangles.len()&&b.lineage.len()==b.triangles.len();
 for i in 0..nf{
  let src=match owner[i]{0=>a,1=>b,_=>return Err(invalid("Manifold Boolean invalid source provenance"))};
  let face=sources[i]as usize;if face>=src.regions.len(){return Err(invalid("Manifold Boolean invalid face provenance"))}
  regions.push(if op==Operation::Difference&&owner[i]==1{Region::Side}else{src.regions[face]});
  if preserve_lineage{
   let mut v=src.lineage[face].clone();
   if op==Operation::Difference&&owner[i]==1{v.generated=Some((format!("manifold-cut-{face}"),0));}
   lineage.push(v);
  }
  let f=triangles[i];let geom=unit(cross(sub(positions[f[1]],positions[f[0]]),sub(positions[f[2]],positions[f[0]])))?;
  for k in &mut attrs[i]{
   let n=unit([k[2],k[3],k[4]])?;
   // Retain interpolated attributes; back-side normals must follow actual
   // resulting geometry, not the original cutter exterior.
   let sign=if dot(n,geom)<0.{-1.}else{1.};let n=mul(n,sign);k[2..5].copy_from_slice(&n);
  }
 }
 Ok(Mesh{positions,triangles,attrs,regions,lineage})
}
#[derive(PartialEq)]
struct Key{inputs:Vec<Mesh>,operation:Operation}
static CACHE:OnceLock<Mutex<Vec<(Key,Arc<Evaluated>)>>>=OnceLock::new();
fn actual_inputs(doc:&Document,r:&Recipe,t:Time)->Result<Vec<Mesh>>{
 std::iter::once((&r.a,&r.settings.a)).chain(std::iter::once((&r.b,&r.settings.b))).chain(r.extras.iter().zip(&r.settings.extra_transforms))
  .map(|(o,tr)|to_mesh(doc,o,tr,t)).collect::<Result<Vec<_>>>()
}
fn combine(inputs:&[Mesh],op:Operation)->Result<Mesh>{
 let mut output=inputs[0].clone();
 for other in &inputs[1..]{output=pair(&output,other,op)?;}
 Ok(output)
}
fn evaluate_intermediate(doc:&Document,r:&Recipe,t:Time)->Result<Mesh>{
 combine(&actual_inputs(doc,r,t)?,r.settings.operation)
}
pub(super) fn evaluate(doc:&Document,r:&Recipe,t:Time)->Result<Arc<Evaluated>>{
 let key=Key{inputs:actual_inputs(doc,r,t)?,operation:r.settings.operation};
 let cache=CACHE.get_or_init(Default::default);
 if let Some((_,out))=cache.lock().unwrap().iter().find(|(k,_)|*k==key){return Ok(out.clone())}
 let mut output=combine(&key.inputs,r.settings.operation)?;
 let extent=output.positions.iter().flatten().map(|v|v.abs()).fold(1.,f64::max);
 let volume=certify(&output.positions,&output.triangles,extent*1e-12)?;
 for p in &mut output.positions{*p=p.map(|v|f64::from(v as f32));}
 let actual=certify(&output.positions,&output.triangles,extent*1e-9)?;
 if (actual-volume).abs()>volume.abs().max(1.)*2e-5{return Err(invalid("Manifold Boolean renderer F32 volume differs from native F64 result"))}
 check_intersections(&output.positions,&output.triangles)?;
 let result=Arc::new(Evaluated{lineage:output.lineage,mesh:Arc::new((output.positions.into_iter().map(|p|p.map(|v|v as f32)).collect(),output.triangles)),
  uvs:Arc::new(output.attrs.iter().map(|c|Some(c.map(|v|[v[0],v[1]]))).collect()),
  normals:output.attrs.iter().map(|c|c.map(|v|[v[2],v[3],v[4]])).collect(),
  regions:output.regions,side_tint:[1.;3],center:[0.;2]});
 let mut c=cache.lock().unwrap();if c.len()>=2{c.remove(0);}c.push((key,result.clone()));Ok(result)
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn shared_simplex_witness_uses_actual_unshrunk_triangles(){
  let p=vec![[0.,0.,0.],[30.,0.001,0.],[0.,0.0015,0.],[30.,0.,0.],[30.,0.002,0.],[0.,0.002,0.],
     [15.,0.0008,0.],[5.,0.0004,0.]];
  assert!(shared_simplex_only([0,1,2],[0,3,1],&p));
  assert!(shared_simplex_only([0,1,2],[2,4,5],&p));
  assert!(!shared_simplex_only([0,1,2],[0,6,7],&p),"overlapping shared vertex cannot be excused");
  assert!(!shared_simplex_only([0,1,2],[0,1,6],&p),"coplanar overlapping shared edge cannot be excused");
 }
 #[test]fn closed_manifold_topology_alone_does_not_admit_intersecting_shells(){
  let p=vec![[0.,0.,0.],[3.,0.,0.],[0.,3.,0.],[0.,0.,3.],[1.,1.,-1.],[4.,1.,-1.],[1.,4.,-1.],[1.,1.,2.]];
  let f=vec![[0,2,1],[0,1,3],[1,2,3],[2,0,3],[4,6,5],[4,5,7],[5,6,7],[6,4,7]];
  certify(&p,&f,1e-8).unwrap();assert!(check_intersections(&p,&f).is_err());
  let mut separate=p;for v in &mut separate[4..]{v[0]+=10.;}
  certify(&separate,&f,1e-8).unwrap();assert!(check_intersections(&separate,&f).is_ok());
  let mut missing=f;missing.pop();assert!(certify(&separate,&missing,1e-8).is_err());
 }
}
