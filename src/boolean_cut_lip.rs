//! Exact recessed rectilinear cut-lip mesh. Positive width expands the
//! mouth only, then contracts through a segmented quarter-circle section
//! to the original cutter contour. No global hull, no face deletion,
//! no seam bevel on the slab or contour merges.
use super::*;
use crate::quad_model::Lineage;
type P=[f64;2];
type Loop=Vec<P>;
const MAX_RINGS:usize=64;
fn recess(e:&Expr,cuts:&mut Vec<Box3>)->Result<Box3>{
 fn union(e:&Expr,out:&mut Vec<Box3>)->Result<()> {
  match e {Expr::Box(b)=>{out.push(*b);Ok(())},
   Expr::Group(Operation::Union,v)=>{for e in v{union(e,out)?;}Ok(())},
   _=>Err(invalid("Cut-lip bevel requires union-of-box cutters"))
  }
 }
 match e{Expr::Box(b)=>Ok(*b),Expr::Group(Operation::Difference,v)=>{let slab=recess(&v[0],cuts)?;for e in &v[1..]{union(e,cuts)?;}Ok(slab)},_=>Err(invalid("Cut-lip bevel needs a rectangular slab minus closed rectangular cutters"))}
}
fn contours(boxes:&[Box3])->Result<Vec<Loop>>{
 let coords=coordinates(boxes)?;let (x,y)=(&coords[0],&coords[1]);let (nx,ny)=(x.len()-1,y.len()-1);
 let mut filled=vec![false;nx*ny];let idx=|i:usize,j:usize|j*nx+i;
 for j in 0..ny{for i in 0..nx{let p=[(x[i]+x[i+1])*0.5,(y[j]+y[j+1])*0.5];filled[idx(i,j)]=boxes.iter().any(|b|p[0]>b.lo[0]&&p[0]<b.hi[0]&&p[1]>b.lo[1]&&p[1]<b.hi[1]);}}
 let has=|i:isize,j:isize|i>=0&&j>=0&&(i as usize)<nx&&(j as usize)<ny&&filled[idx(i as usize,j as usize)];
 let mut edges=BTreeMap::<[usize;2],[usize;2]>::new();let mut incoming=BTreeSet::new();
 for j in 0..ny{for i in 0..nx{if !filled[idx(i,j)]{continue}
  let (ii,jj)=(i as isize,j as isize);
  for (a,b,k,l) in [([i,j],[i+1,j],ii,jj-1),([i+1,j],[i+1,j+1],ii+1,jj),([i+1,j+1],[i,j+1],ii,jj+1),([i,j+1],[i,j],ii-1,jj)]{
   if !has(k,l)&&(edges.insert(a,b).is_some()||!incoming.insert(b)){return Err(invalid("Cut-lip contours touch or have a branching boundary"))}
  }
 }}
 let mut loops=vec![];
 while let Some((&first,_))=edges.iter().next(){
  let mut raw=vec![first];let mut next=edges.remove(&first).unwrap();
  while next!=first {
   if raw.contains(&next){return Err(invalid("Cut-lip contour crossed itself"))}
   raw.push(next);next=edges.remove(&next).ok_or_else(||invalid("Open cut-lip contour"))?;
  }
  let mut ring=vec![];for (i,p) in raw.iter().enumerate(){
   let a=raw[(i+raw.len()-1)%raw.len()];let b=raw[(i+1)%raw.len()];
   if (a[0]==p[0]&&p[0]==b[0])||(a[1]==p[1]&&p[1]==b[1]){continue}
   ring.push([x[p[0]],y[p[1]]]);
  }
  if ring.len()<4{return Err(invalid("Cut-lip contour collapsed"))}
  loops.push(ring);if loops.len()>MAX_RINGS{return Err(invalid("Cut-lip contour budget exceeded"))}
 }
 Ok(loops)
}
fn signed_area(r:&[P])->f64{r.iter().zip(r.iter().cycle().skip(1)).take(r.len()).map(|(a,b)|a[0]*b[1]-a[1]*b[0]).sum::<f64>()*0.5}
fn area_loops(r:&[Loop])->f64{r.iter().map(|p|signed_area(p)).sum()}
fn dir(a:P,b:P)->P{let d=[b[0]-a[0],b[1]-a[1]];let l=d[0].abs()+d[1].abs();[d[0]/l,d[1]/l]}
fn right(v:P)->P{[v[1],-v[0]]}
fn offset(loops:&[Loop],w:f64)->Vec<Loop>{
 loops.iter().map(|r|r.iter().enumerate().map(|(i,&p)|{let a=right(dir(r[(i+r.len()-1)%r.len()],p));let b=right(dir(p,r[(i+1)%r.len()]));[p[0]+w*(a[0]+b[0]),p[1]+w*(a[1]+b[1])]}).collect()).collect()
}
fn separation(a:P,b:P,c:P,d:P)->f64{
 (0..2).map(|i|{let lo=a[i].min(b[i]);let hi=a[i].max(b[i]);let l=c[i].min(d[i]);let h=c[i].max(d[i]);0f64.max(lo-h).max(l-hi)}).fold(0.,f64::max)
}
fn certify_clearance(slab:Box3,loops:&[Loop],width:f64,tol:f64)->Result<()>{
 // Orthogonal miter offsets move every contour point by at most width
 // in L∞. Two non-adjacent segments with original L∞ separation >2w
 // therefore cannot meet anywhere during the continuous sweep.
 let mut min_clear=f64::INFINITY;
 for (i,r) in loops.iter().enumerate(){for (j,&a) in r.iter().enumerate(){
  let b=r[(j+1)%r.len()];
  min_clear=min_clear.min((a[0]-b[0]).abs()+(a[1]-b[1]).abs());
  for k in 0..2{min_clear=min_clear.min((a[k]-slab.lo[k])*2.).min((slab.hi[k]-a[k])*2.);}
  for (m,q) in loops.iter().enumerate(){for (n,&c) in q.iter().enumerate(){
   if i==m&&(j==n||(j+1)%r.len()==n||(n+1)%r.len()==j){continue}
   min_clear=min_clear.min(separation(a,b,c,q[(n+1)%q.len()]));
  }}
 }}
 if !min_clear.is_finite()||2.*width+tol*8.>=min_clear{return Err(invalid(&format!("Cut-lip bevel width would collapse or merge original contours; use less than {:.5} px (no automatic clamp)",min_clear*0.5)))}
 Ok(())
}
fn inside(p:P,loops:&[Loop])->bool{
 let mut yes=false;
 for r in loops{for(a,b)in r.iter().zip(r.iter().cycle().skip(1)).take(r.len()){
  if (a[1]>p[1])!=(b[1]>p[1]) && p[0]<(b[0]-a[0])*(p[1]-a[1])/(b[1]-a[1])+a[0]{yes=!yes}
 }}
 yes
}
fn point(p:P,z:f64)->V{[p[0],p[1],z]}
fn polygon(out:&mut Vec<Boundary>,p:Vec<V>)->Result<()>{
 let n=unit(cross(sub(p[1],p[0]),sub(p[2],p[0])))?;
 if out.len()>=MAX_POLYGONS{return Err(invalid("Cut-lip bevel polygon budget exceeded"))}
 out.push(Boundary{normal:n,points:p});Ok(())
}
fn plane(out:&mut Vec<Boundary>,slab:Box3,loops:&[Loop],z:f64,cut_only:bool)->Result<()>{
 let mut x=vec![slab.lo[0],slab.hi[0]];let mut y=vec![slab.lo[1],slab.hi[1]];
 for r in loops{for p in r{x.push(p[0]);y.push(p[1]);}}
 x.sort_by(f64::total_cmp);y.sort_by(f64::total_cmp);x.dedup_by(|a,b|(*a-*b).abs()<1e-10);y.dedup_by(|a,b|(*a-*b).abs()<1e-10);
 if x.len()*y.len()>MAX_CELLS{return Err(invalid("Cut-lip cap grid budget exceeded"))}
 for xx in x.windows(2){for yy in y.windows(2){
  let p=[(xx[0]+xx[1])*0.5,(yy[0]+yy[1])*0.5];if inside(p,loops)!=cut_only{continue}
  polygon(out,vec![[xx[0],yy[0],z],[xx[1],yy[0],z],[xx[1],yy[1],z],[xx[0],yy[1],z]])?;
 }}
 Ok(())
}
fn connect(out:&mut Vec<Boundary>,lower:&[Loop],z0:f64,upper:&[Loop],z1:f64)->Result<()>{
 for (r,s) in lower.iter().zip(upper){for i in 0..r.len(){let j=(i+1)%r.len();
  // CCW cut contour has removed interior on the left. Boundary of
  // remaining stone faces into that void, and upward on the shoulder.
  polygon(out,vec![point(r[j],z0),point(r[i],z0),point(s[i],z1),point(s[j],z1)])?;
 }}
 Ok(())
}
pub(super) fn evaluate(doc:&Document,r:&Recipe,t:Time,step:&str,width:f64,segments:u8)->Result<Arc<Evaluated>>{
 if !(0.1..=100.).contains(&width)||!(1..=5).contains(&segments){return Err(invalid("Cut-lip Edge Bevel requires width 0.1–100 and 1–5 segments"))}
 let expr=expression(doc,r,t)?;
 type Cache=Mutex<Vec<(Expr,String,f64,u8,Arc<Evaluated>)>>;
 static CACHE:OnceLock<Cache>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
 if let Some((_,_,_,_,v))=cache.lock().unwrap().iter().find(|(e,s,w,n,_)|e==&expr&&s==step&&*w==width&&*n==segments){return Ok(v.clone())}
 let mut cuts=vec![];let slab=recess(&expr,&mut cuts)?;if cuts.is_empty(){return Err(invalid("Cut-lip bevel requires at least one recessed cutter"))}
 let tol=slab.lo.iter().chain(&slab.hi).map(|v|v.abs()).fold(1.,f64::max)*2e-7;
 let floor=cuts[0].lo[2];let top=slab.hi[2];
 if floor<=slab.lo[2]+tol*8.||floor+width>=top-tol*8.||
 cuts.iter().any(|b|(b.lo[2]-floor).abs()>tol*0.25||b.hi[2]<top+tol||(0..2).any(|i|b.lo[i]<=slab.lo[i]+tol*8.||b.hi[i]>=slab.hi[i]-tol*8.)){
  return Err(invalid("Cut-lip bevel requires same-depth recessed cutters crossing the +Z slab face, clear of the outer slab and floor"))
 }
 let loops=contours(&cuts)?;if loops.is_empty(){return Err(invalid("Cut-lip contour empty"))}
 certify_clearance(slab,&loops,width,tol)?;
 let mouth=offset(&loops,width);let mut out=vec![];
 // Four true slab walls and unmodified bottom; top cap excludes the
 // exact expanded contour. The original cut bottom remains planar.
 let [x0,y0,z0]=slab.lo;let[x1,y1,z1]=slab.hi;
 polygon(&mut out,vec![[x0,y0,z0],[x0,y1,z0],[x1,y1,z0],[x1,y0,z0]])?;
 for p in [
  vec![[x0,y0,z0],[x1,y0,z0],[x1,y0,z1],[x0,y0,z1]],
  vec![[x1,y0,z0],[x1,y1,z0],[x1,y1,z1],[x1,y0,z1]],
  vec![[x1,y1,z0],[x0,y1,z0],[x0,y1,z1],[x1,y1,z1]],
  vec![[x0,y1,z0],[x0,y0,z0],[x0,y0,z1],[x0,y1,z1]],
 ]{polygon(&mut out,p)?;}
 plane(&mut out,slab,&mouth,top,false)?;
 plane(&mut out,slab,&loops,floor,true)?;
 let lip_bottom=top-width;connect(&mut out,&loops,floor,&loops,lip_bottom)?;
 let mut previous=loops.clone();let mut last_d=0.;let mut last_z=lip_bottom;
 let mut removed=area_loops(&loops)*(lip_bottom-floor);
 for i in 1..=segments{
  // From the original vertical wall to horizontal top: d=w(1-cos θ),
  // z=top-w+w sin θ. Exact piecewise-linear native surface between rings.
  let theta=f64::from(i)/f64::from(segments)*std::f64::consts::FRAC_PI_2;
  let d=if i==segments{width}else{width*(1.-theta.cos())};
  let z=if i==segments{top}else{lip_bottom+width*theta.sin()};
  let next=offset(&loops,d);
  connect(&mut out,&previous,last_z,&next,z)?;
  let mid=offset(&loops,(last_d+d)*0.5);
  removed+=(z-last_z)*(area_loops(&previous)+4.*area_loops(&mid)+area_loops(&next))/6.;
  previous=next;last_d=d;last_z=z;
 }
 let (points,faces,_uv,normals)=triangulate(out,tol)?;
 let points=points.into_iter().map(|p|p.map(|v|f64::from(v as f32))).collect::<Vec<_>>();
 let volume=certify(&points,&faces,tol)?;let expected=box_volume(slab)-removed;
 if (volume-expected).abs()>expected*2e-5+tol.powi(3)*32.{return Err(invalid("Cut-lip manifold volume disagrees with integrated exact contour section"))}
 let mut uv=vec![];let mut regions=vec![];let mut lineage=vec![];
 for (i,f) in faces.iter().enumerate(){
  let n=normals[i][0];let axis=(0..3).max_by(|&a,&b|n[a].abs().total_cmp(&n[b].abs())).unwrap();let u=(axis+1)%3;let v=(axis+2)%3;
  uv.push(Some(f.map(|i|[((points[i][u]-slab.lo[u])/(slab.hi[u]-slab.lo[u])).clamp(0.,1.),((points[i][v]-slab.lo[v])/(slab.hi[v]-slab.lo[v])).clamp(0.,1.)])));
  let front=n[2]>1.-1e-8&&f.iter().all(|&i|(points[i][2]-top).abs()<=tol*4.);
  let back=n[2]< -1.+1e-8&&f.iter().all(|&i|(points[i][2]-slab.lo[2]).abs()<=tol*4.);
  regions.push(if front{Region::Front}else if back{Region::Back}else{Region::Side});
  let slope=n[2]>1e-6&&n[2]<1.-1e-6;
  lineage.push(Lineage{root:normal_face(axis,n[axis]>=0.),generated:slope.then(||(step.into(),0))});
 }
 let value=Arc::new(Evaluated{lineage,mesh:Arc::new((points.into_iter().map(|p|p.map(|v|v as f32)).collect(),faces)),uvs:Arc::new(uv),regions,normals,center:[0.;2],side_tint:[1.;3]});
 let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((expr,step.into(),width,segments,value.clone()));Ok(value)
}
