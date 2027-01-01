//! Owned planar Voronoi relief. No displaced or independently stacked polygons.
//! Convex plates are joined by a narrow, welded, single-valued transition ring.
//! The resulting surface is a rectangularly registered top and closed underside.
#[path="warp_phase.rs"] mod warp_phase;
use std::collections::{BTreeMap,BTreeSet};
pub type P=[f64;2]; pub type V=[f64;3];
#[derive(Clone,Copy,Debug)]
pub struct Controls {pub seed:u32,pub jitter:f64,pub rotation:f64,pub scale:f64,pub offset:P,pub levels:u32,pub relief:f64,pub bevel:f64,pub depth:f64,pub texture:P}
#[derive(Debug,PartialEq)]
pub struct Mesh {pub vertices:Vec<V>,pub faces:Vec<[usize;3]>,pub plateau_faces:usize,pub plateau_area:f64,pub area:f64,pub levels:BTreeSet<i32>,pub cell_count:usize}
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn add(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1]]}
fn mul(a:P,k:f64)->P{[a[0]*k,a[1]*k]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]}
fn cross(a:P,b:P)->f64{a[0]*b[1]-a[1]*b[0]}
fn length(a:P)->f64{dot(a,a).sqrt()}
fn mean(p:&[P])->P{mul(p.iter().copied().fold([0.;2],add),1./p.len() as f64)}
fn area(p:&[P])->f64{p.iter().zip(p.iter().cycle().skip(1)).take(p.len()).map(|(&a,&b)|cross(a,b)).sum::<f64>()*0.5}
fn hash(x:i32,y:i32,seed:u32)->f64{let mut n=(x as i64 as u64).wrapping_mul(0x9e3779b97f4a7c15)^(y as i64 as u64).wrapping_mul(0xbf58476d1ce4e5b9)^u64::from(seed);n=(n^(n>>30)).wrapping_mul(0xbf58476d1ce4e5b9);n=(n^(n>>27)).wrapping_mul(0x94d049bb133111eb);n^=n>>31;((n>>32) as f64)/4294967296.}
fn site(x:i32,y:i32,c:Controls)->P{[x as f64+0.5+(hash(x,y,c.seed)-0.5)*c.jitter,y as f64+0.5+(hash(x,y,c.seed+19)-0.5)*c.jitter]}
fn level(x:i32,y:i32,c:Controls)->i32{(hash(x,y,c.seed+19937)*c.levels as f64).floor().min((c.levels-1) as f64) as i32}
fn tex_to_site(p:P,c:Controls)->P{
 let a=c.rotation.to_radians();let mid=mul(c.texture,0.5);let d=sub(p,mid);
 mul(add(add([d[0]*a.cos()-d[1]*a.sin(),d[0]*a.sin()+d[1]*a.cos()],mid),c.offset),1./c.scale)
}
fn site_to_tex(q:P,c:Controls)->P{let a=c.rotation.to_radians();let mid=mul(c.texture,0.5);let d=sub(sub(mul(q,c.scale),mid),c.offset);add([d[0]*a.cos()+d[1]*a.sin(),-d[0]*a.sin()+d[1]*a.cos()],mid)}
fn clip(p:&[P],n:P,h:f64)->Vec<P>{let mut out=vec![];for (&a,&b) in p.iter().zip(p.iter().cycle().skip(1)).take(p.len()){let da=dot(a,n)-h;let db=dot(b,n)-h;if da<=1e-10{out.push(a)}if (da< -1e-10&&db>1e-10)||(da>1e-10&&db< -1e-10){out.push(add(a,mul(sub(b,a),da/(da-db))));}else if da>1e-10&&db.abs()<=1e-10{/* b will appear next */}}out}
fn key(p:P)->(i64,i64){((p[0]*1e8).round()as i64,(p[1]*1e8).round()as i64)}
fn clean(mut p:Vec<P>)->Vec<P>{p.dedup_by(|a,b|key(*a)==key(*b));if p.len()>1&&key(p[0])==key(*p.last().unwrap()){p.pop();}p}
fn convex(p:&[P])->bool{p.len()>=3&&area(p)>1e-10&&(0..p.len()).all(|i|cross(sub(p[(i+1)%p.len()],p[i]),sub(p[(i+2)%p.len()],p[(i+1)%p.len()]))>=-1e-9)}
#[derive(Clone)]struct Cell {id:(i32,i32),poly:Vec<P>,value:i32}
/// Inset each vertex by the intersection of its two offset lines. Reject an
/// inverted/collapsed ring instead of hiding geometry errors. Use a bounded
/// narrower bevel for tiny corner cells; the actual width is reported via area.
fn inset(poly:&[P],requested:f64)->Option<Vec<P>>{
 let mut w=requested;
 for _ in 0..12 {
 let mut out=vec![];
 for i in 0..poly.len(){let p=poly[i];let a=sub(p,poly[(i+poly.len()-1)%poly.len()]);let b=sub(poly[(i+1)%poly.len()],p);
 let na=mul([-a[1],a[0]],1./length(a));let nb=mul([-b[1],b[0]],1./length(b));let d=cross(na,nb);
 if d.abs()<1e-10{return None}
 let move_by=[w*(nb[1]-na[1])/d,w*(na[0]-nb[0])/d];out.push(add(p,move_by));
 }
 if convex(&out)&&area(&out)>area(poly)*0.15&&out.iter().all(|&p|(0..poly.len()).all(|i|cross(sub(poly[(i+1)%poly.len()],poly[i]),sub(p,poly[i]))>=-1e-8)){return Some(out)}
 w*=0.5;
 } None
}
#[derive(Default)]struct Builder{vertices:Vec<V>,faces:Vec<[usize;3]>,ids:BTreeMap<(i64,i64,i64),usize>}
impl Builder{
 fn v(&mut self,p:P,z:f64)->usize{let (x,y)=key(p);*self.ids.entry((x,y,(z*1e8).round()as i64)).or_insert_with(||{let i=self.vertices.len();self.vertices.push([p[0],p[1],z]);i})}
 fn tri(&mut self,a:usize,b:usize,c:usize)->Result<(),String>{if a==b||a==c||b==c{return Err("degenerate triangle".into())}self.faces.push([a,b,c]);Ok(())}
}
pub fn validate_controls(c:Controls)->bool { (2..=16).contains(&c.levels)&&c.seed<=65535&&(0.0..=1.0).contains(&c.jitter)&&(-360.0..=360.0).contains(&c.rotation)&&(2.0..=1000.0).contains(&c.scale)&&(0.1..=40.0).contains(&c.bevel)&&(0.1..=1000.0).contains(&c.depth)&&c.relief.is_finite()&&c.relief>0.&&c.relief<=c.depth*0.3&&c.texture.iter().all(|v|(2.0..=4096.0).contains(v))&&c.offset.iter().all(|v|(-100000.0..=100000.0).contains(v)) }
pub fn build(profile:&[P],c:Controls)->Result<Mesh,String>{
 if !profile.iter().flatten().all(|v|v.is_finite())||!convex(profile)||!(3..=8).contains(&profile.len())||!validate_controls(c){return Err("invalid or unsafe controls/profile".into())}
 let site_profile:Vec<_>=profile.iter().map(|&p|tex_to_site(p,c)).collect();
 let lo:[i32;2]=std::array::from_fn(|k|site_profile.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min).floor()as i32-2);
 let hi:[i32;2]=std::array::from_fn(|k|site_profile.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max).ceil()as i32+2);
 if i64::from(hi[0]-lo[0]+1)*i64::from(hi[1]-lo[1]+1)>2048{return Err("cell candidate budget".into())}
 let mut cells=vec![];
 for y in lo[1]..=hi[1]{for x in lo[0]..=hi[0]{let a=site(x,y,c);let mut p=site_profile.clone();
 for dy in -2..=2{for dx in -2..=2{if dx==0&&dy==0{continue}let b=site(x+dx,y+dy,c);let n=sub(b,a);p=clip(&p,n,(dot(b,b)-dot(a,a))*0.5);if p.is_empty(){break}}if p.is_empty(){break}}
 let p=clean(p.into_iter().map(|q|site_to_tex(q,c)).collect());
 if p.len()>=3&&area(&p)>1e-6{if !convex(&p){return Err("nonconvex clipped cell".into())}cells.push(Cell{id:(x,y),poly:p,value:level(x,y,c)});}
 }}
 assemble(profile,c,cells,false)
}
pub fn build_warped(profile:&[P],c:Controls,warp:f64,ragged:f64)->Result<Mesh,String>{
 if warp==0.&&ragged==0.{return build(profile,c)}
 if !validate_controls(c)||!convex(profile)||profile.len()>8{return Err("invalid warped controls/profile".into())}
 let w=warp_phase::W{seed:c.seed,jitter:c.jitter,scale:c.scale,warp,ragged,rotation:c.rotation,texture:c.texture};
 if c.offset!=[0.;2]{return Err("warped first tier requires zero offset".into())}
 let loops=warp_phase::build(profile,w,if ragged>0.{6}else{5})?;
 let cells=loops.into_iter().map(|((x,y),poly)|Cell{id:(x,y),value:level(x,y,c),poly}).collect();
 assemble(profile,c,cells,true)
}
fn star_inset(poly:&[P],requested:f64)->Option<(Vec<P>,P)>{
 // Intersect edge halfspaces for a star-kernel point. This is not simply
 // accepting a non-simple polygon fan; all rays lie in the admitted cell.
 let lo:[f64;2]=std::array::from_fn(|k|poly.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min));
 let hi:[f64;2]=std::array::from_fn(|k|poly.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max));
 let mut region=vec![lo,[hi[0],lo[1]],hi,[lo[0],hi[1]]];
 for (&a,&b)in poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()){
  let d=sub(b,a);let n=[d[1],-d[0]];region=clip(&region,n,dot(a,n));if region.len()<3{return None}
 }
 let center=mean(&region);let star=(0..poly.len()).all(|i|cross(sub(poly[(i+1)%poly.len()],poly[i]),sub(center,poly[i]))>1e-9);if !star{return None}
 let r=poly.iter().map(|&p|length(sub(p,center))).sum::<f64>()/poly.len()as f64;
 let fraction=(requested/r).clamp(0.005,0.22);
 let inner=poly.iter().map(|&p|add(center,mul(sub(p,center),1.-fraction))).collect();
 Some((inner,center))
}
fn assemble(profile:&[P],c:Controls,cells:Vec<Cell>,warped:bool)->Result<Mesh,String>{
 if cells.is_empty()||cells.len()>256{return Err("plate budget".into())}
 let sum=cells.iter().map(|cell|area(&cell.poly)).sum::<f64>();let total=area(profile);
 if (sum-total).abs()>total*1e-7{return Err(format!("partition area mismatch {sum} != {total}"))}
 // Share the same quantized planar vertex ID at all neighboring polygons.
 let mut corners=BTreeMap::<(i64,i64),(P,BTreeMap<(i32,i32),i32>)>::new();
 let mut edges=BTreeMap::<((i64,i64),(i64,i64)),Vec<(P,P)>>::new();
 for cell in &cells{for (&a,&b) in cell.poly.iter().zip(cell.poly.iter().cycle().skip(1)).take(cell.poly.len()){corners.entry(key(a)).or_insert_with(||(a,BTreeMap::new())).1.insert(cell.id,cell.value);
 let (ka,kb)=(key(a),key(b));edges.entry((ka.min(kb),ka.max(kb))).or_default().push((a,b));}}
 if edges.values().any(|v|v.len()>2){return Err("nonmanifold planar partition".into())}
 let level_z=|v:f64|c.relief*(v/(c.levels-1)as f64-0.5);
 let boundary_z=|p:P|{let k=&corners[&key(p)].1;level_z(k.values().map(|&v|v as f64).sum::<f64>()/k.len()as f64)};
 let mut b=Builder::default();let mut plateau_faces=0;let mut plateau_area=0.;let mut levels=BTreeSet::new();
 for cell in &cells {let poly:Vec<_>=cell.poly.iter().map(|&p|corners[&key(p)].0).collect();let (inner,center)=if warped{star_inset(&poly,c.bevel*0.5).ok_or("warped cell not star-shaped; lower warp")?}else{let inner=inset(&poly,c.bevel*0.5).ok_or("collapsed inset")?;let center=mean(&inner);(inner,center)};let z=level_z(cell.value as f64);levels.insert(cell.value);let core=b.v(center,z);
 let outer:Vec<_>=poly.iter().map(|&p|b.v(p,boundary_z(p))).collect();let raised:Vec<_>=inner.iter().map(|&p|b.v(p,z)).collect();
 for i in 0..poly.len(){let j=(i+1)%poly.len();b.tri(core,raised[i],raised[j])?;plateau_faces+=1;b.tri(outer[i],outer[j],raised[j])?;b.tri(outer[i],raised[j],raised[i])?;}
 plateau_area+=area(&inner);
 }
 // Outer edge has one incident cell. Inner edges are already welded by rings.
 let bottom=-c.depth;
 let bottom_center=b.v(mean(profile),bottom);
 for vs in edges.values().filter(|v|v.len()==1) {let (a,q)=vs[0];let a=corners[&key(a)].0;let q=corners[&key(q)].0;
 if !(0..profile.len()).any(|i|{let p=profile[i];let e=sub(profile[(i+1)%profile.len()],p);cross(e,sub(a,p)).abs()<1e-5&&cross(e,sub(q,p)).abs()<1e-5}){return Err("open interior seam or T junction".into())}
 let (ta,tb)=(b.v(a,boundary_z(a)),b.v(q,boundary_z(q)));let (ba,bb)=(b.v(a,bottom),b.v(q,bottom));b.tri(ta,ba,bb)?;b.tri(ta,bb,tb)?;b.tri(bottom_center,bb,ba)?;
 }
 let mesh=Mesh{vertices:b.vertices,faces:b.faces,plateau_faces,plateau_area,area:total,levels,cell_count:cells.len()};
 validate(&mesh)?;Ok(mesh)
}
pub fn validate(m:&Mesh)->Result<(),String>{
 let mut tally=BTreeMap::<(usize,usize),(u32,i32)>::new();let mut adj=vec![vec![];m.vertices.len()];let mut volume=0.;
 for &f in &m.faces{let [a,b,c]=f.map(|i|m.vertices[i]);let u=[b[0]-a[0],b[1]-a[1],b[2]-a[2]];let v=[c[0]-a[0],c[1]-a[1],c[2]-a[2]];let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
 if n.iter().map(|v|v*v).sum::<f64>()<=1e-16{return Err("zero-area triangle".into())}
 volume+=a.iter().zip(n).map(|(v,n)|v*n).sum::<f64>()/6.;
 for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{let t=tally.entry((a.min(b),a.max(b))).or_default();t.0+=1;t.1+=if a<b{1}else{-1};adj[a].push(b);adj[b].push(a);}
 }
 if tally.values().any(|&(n,s)|n!=2||s!=0){return Err("not an outward closed welded two-manifold".into())}
 for i in 0..m.vertices.len() {let mut link=BTreeMap::<usize,Vec<usize>>::new();for f in m.faces.iter().filter(|f|f.contains(&i)){let rest:Vec<_>=f.iter().copied().filter(|&j|j!=i).collect();link.entry(rest[0]).or_default().push(rest[1]);link.entry(rest[1]).or_default().push(rest[0]);}if link.is_empty()||link.values().any(|v|v.len()!=2){return Err("nonmanifold vertex link".into())}let first=*link.keys().next().unwrap();let mut seen=BTreeSet::new();let mut stack=vec![first];while let Some(k)=stack.pop(){if seen.insert(k){stack.extend(&link[&k]);}}if seen.len()!=link.len(){return Err("disconnected vertex link".into())}}
 if m.vertices.len() as isize-tally.len()as isize+m.faces.len()as isize!=2||volume<=0.{return Err("invalid Euler characteristic or signed volume".into())}
 let mut seen=BTreeSet::new();let mut stack=vec![0];while let Some(i)=stack.pop(){if seen.insert(i){stack.extend(&adj[i]);}}
 if seen.len()!=m.vertices.len(){return Err("disconnected".into())}Ok(())
}
#[cfg(test)]
mod tests{
use super::*;
fn c()->Controls{Controls{seed:739,jitter:0.92,rotation:16.,scale:260.,offset:[0.,0.],levels:5,relief:18.,bevel:6.,depth:70.,texture:[640.,640.]}}
fn p()->Vec<P>{let p=[[-4.,6.6],[162.11509433962257,-1.2],[171.71509433962257,258.8372641509434],[5.4,252.33726415094338]];let lo=[-4.,-1.2];let hi=[171.71509433962257,258.8372641509434];p.into_iter().map(|q|std::array::from_fn(|k|(q[k]-lo[k])/(hi[k]-lo[k])*639.)).collect()}
#[test]fn actual_hero_profile(){let m=build(&p(),c()).unwrap();assert_eq!(m,build(&p(),c()).unwrap());assert!(m.levels.len()>=3);assert!(m.plateau_area/m.area>0.85);let mut altered=c();altered.seed=201;assert_ne!(m,build(&p(),altered).unwrap());println!("hero plate cells {}, levels {:?}, flat area {:0.2}%, V={} F={}",m.cell_count,m.levels,m.plateau_area/m.area*100.,m.vertices.len(),m.faces.len());}
#[test]fn same_cell_transform_and_plateau_elevations(){let c=c();let m=build(&p(),c).unwrap();let mut area_sum=0.;let mut exact=0;for f in &m.faces{let a=f.map(|i|m.vertices[i]);if (a[0][2]-a[1][2]).abs()<1e-10&&(a[1][2]-a[2][2]).abs()<1e-10&&a[0][2]>-c.depth+0.1{let uv=[a.iter().map(|p|p[0]).sum::<f64>()/3.,a.iter().map(|p|p[1]).sum::<f64>()/3.];let q=tex_to_site(uv,c);assert!(length(sub(uv,site_to_tex(q,c)))<1e-9);let x=q[0].floor() as i32;let y=q[1].floor() as i32;let nearest=(-2..=2).flat_map(|dx|(-2..=2).map(move|dy|(x+dx,y+dy))).min_by(|&(a,b),&(d,e)|length(sub(site(a,b,c),q)).total_cmp(&length(sub(site(d,e,c),q)))).unwrap();let v=c.relief*(level(nearest.0,nearest.1,c) as f64/(c.levels-1) as f64-0.5);if (v-a[0][2]).abs()<1e-9{exact+=1;let pp=a.map(|v|[v[0],v[1]]);area_sum+=area(&pp)}}}assert!(exact>=m.plateau_faces);assert!(area_sum>=m.plateau_area-1e-6);}
 #[test]fn warped_closed_terraces(){let m=build_warped(&p(),c(),16.,4.).unwrap();assert!(m.plateau_area/m.area>0.8);assert!(m.levels.len()>=3);assert_eq!(m,build_warped(&p(),c(),16.,4.).unwrap());assert_ne!(m,build(&p(),c()).unwrap());println!("Warped welded solid: cells {}, levels {:?}, flat plate area {:.2}%, V {} / F {}",m.cell_count,m.levels,m.plateau_area/m.area*100.,m.vertices.len(),m.faces.len());}
#[test]fn reject_unsafe(){let mut v=c();v.relief=50.;assert!(build(&p(),v).is_err());v=c();v.jitter=f64::NAN;assert!(build(&p(),v).is_err());let mut bad=p();bad.swap(1,2);assert!(build(&bad,c()).is_err());}
}
