//! Phase 2 proof: conform a single shared planar tessellation to the exact
//! existing shader's continuously warped Voronoi field. Triangles are split
//! identically at shared edges, and each site clips the same affine image.
//! This is a topology and registration proof, not yet connected to the
//! plateau bevel/solid assembly. The input outline remains fixed.
use std::collections::{BTreeMap,BTreeSet};
type P=[f64;2];
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn add(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1]]}
fn mul(a:P,k:f64)->P{[a[0]*k,a[1]*k]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]}
fn cross(a:P,b:P)->f64{a[0]*b[1]-a[1]*b[0]}
fn length(a:P)->f64{dot(a,a).sqrt()}
fn mean(a:P,b:P)->P{mul(add(a,b),0.5)}
fn hash(x:i32,y:i32,seed:u32)->f64{let mut n=(x as i64 as u64).wrapping_mul(0x9e3779b97f4a7c15)^(y as i64 as u64).wrapping_mul(0xbf58476d1ce4e5b9)^u64::from(seed);n=(n^(n>>30)).wrapping_mul(0xbf58476d1ce4e5b9);n=(n^(n>>27)).wrapping_mul(0x94d049bb133111eb);n^=n>>31;((n>>32)as f64)/4294967296.}
fn noise(q:P,s:u32)->f64{let x=q[0].floor()as i32;let y=q[1].floor()as i32;let [a,b]=[q[0]-x as f64,q[1]-y as f64].map(|v|v*v*(3.-2.*v));let mix=|x:f64,y:f64,t:f64|x+(y-x)*t;mix(mix(hash(x,y,s),hash(x+1,y,s),a),mix(hash(x,y+1,s),hash(x+1,y+1,s),a),b)}
#[derive(Clone,Copy)]pub struct W{pub seed:u32,pub jitter:f64,pub scale:f64,pub warp:f64,pub ragged:f64,pub rotation:f64,pub texture:P}
fn site(x:i32,y:i32,w:W)->P{[x as f64+0.5+(hash(x,y,w.seed)-0.5)*w.jitter,y as f64+0.5+(hash(x,y,w.seed+19)-0.5)*w.jitter]}
fn transform(p:P,w:W)->P {let a=w.rotation.to_radians();let m=mul(w.texture,0.5);let d=sub(p,m);let q=mul(add([d[0]*a.cos()-d[1]*a.sin(),d[0]*a.sin()+d[1]*a.cos()],m),1./w.scale);add(add(q,mul([noise(mul(q,2.7),w.seed+231)-0.5,noise(mul(q,2.7),w.seed+577)-0.5],w.warp/w.scale)),mul([noise(mul(q,7.3),w.seed+931)-0.5,noise(mul(q,7.3),w.seed+1297)-0.5],w.ragged/w.scale))}
/// Each vertex has its original unwarped local coordinate and the actual
/// corresponding shader sample coordinate. Linear interpolation is a
/// controlled approximation with measured boundary registration error.
#[derive(Clone,Copy)]struct V{p:P,q:P}
fn clip(p:&[V],n:P,h:f64)->Vec<V>{let mut out=vec![];for (&a,&b)in p.iter().zip(p.iter().cycle().skip(1)).take(p.len()){let da=dot(a.q,n)-h;let db=dot(b.q,n)-h;if da<=1e-11{out.push(a)}if(da< -1e-11&&db>1e-11)||(da>1e-11&&db< -1e-11){let t=da/(da-db);out.push(V{p:add(a.p,mul(sub(b.p,a.p),t)),q:add(a.q,mul(sub(b.q,a.q),t))});}}out}
fn triangles(p:[P;3],level:u8,out:&mut Vec<[P;3]>){if level==0{out.push(p);return}let[a,b,c]=p;let ab=mean(a,b);let bc=mean(b,c);let ca=mean(c,a);for t in [[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]{triangles(t,level-1,out)}}
fn key(p:P)->(i64,i64){((p[0]*1e7).round()as i64,(p[1]*1e7).round()as i64)}
fn area(p:&[P])->f64{p.iter().zip(p.iter().cycle().skip(1)).take(p.len()).map(|(&a,&b)|cross(a,b)).sum::<f64>()*0.5}
type K=(i64,i64);type Cell=(i32,i32);
#[derive(Default)]struct Edges{pts:BTreeMap<K,P>,cells:BTreeMap<Cell,BTreeMap<(K,K),i32>>,area:f64}
impl Edges{
 fn add(&mut self,cell:Cell,p:&[V]){let ps:Vec<_>=p.iter().map(|v|v.p).collect();let a=area(&ps);if a<=1e-10{return}self.area+=a;let e=self.cells.entry(cell).or_default();for (&a,&b)in ps.iter().zip(ps.iter().cycle().skip(1)).take(ps.len()){let (ka,kb)=(key(a),key(b));if ka==kb{continue}self.pts.entry(ka).or_insert(a);self.pts.entry(kb).or_insert(b);*e.entry((ka.min(kb),ka.max(kb))).or_default()+=if ka<kb{1}else{-1};}}
 fn loops(&self)->Result<BTreeMap<Cell,Vec<P>>,String>{let mut out=BTreeMap::new();for (&id,e)in &self.cells{let mut next=BTreeMap::new();for (&(a,b),&v)in e{let edge=if v==1{Some((a,b))}else if v== -1{Some((b,a))}else if v==0{None}else{return Err("nonmanifold triangulated patch".into())};if let Some((a,b))=edge{if next.insert(a,b).is_some(){return Err("multiple boundary successors".into())}}}if next.is_empty(){continue}let start=*next.keys().next().unwrap();let mut p=vec![];let mut seen=BTreeSet::new();let mut cur=start;loop{if !seen.insert(cur){if cur==start{break}else{return Err("boundary cycle failed".into())}}p.push(self.pts[&cur]);cur=*next.get(&cur).ok_or("open boundary")?;}if seen.len()!=next.len(){return Err("disconnected cell or hole; lower warp".into())}out.insert(id,p);}Ok(out)}
}
pub fn build(profile:&[P],w:W,subdiv:u8)->Result<BTreeMap<Cell,Vec<P>>,String>{
 if !(0.0..=24.0).contains(&w.warp)||(w.warp+w.ragged)/w.scale>0.09||!(0.0..=6.0).contains(&w.ragged)||!(1..=6).contains(&subdiv){return Err("warp ratio/budget rejected".into())}
 let mut tris=vec![];for i in 1..profile.len()-1{triangles([profile[0],profile[i],profile[i+1]],subdiv,&mut tris)}
 let mut edges=Edges::default();
 for p in tris {let t=p.map(|p|V{p,q:transform(p,w)});if cross(sub(t[1].q,t[0].q),sub(t[2].q,t[0].q))<=1e-12{return Err("warp fold".into())}
 let center=mul(t.iter().map(|v|v.q).fold([0.;2],add),1./3.);let ix=center[0].floor()as i32;let iy=center[1].floor()as i32;
 // At chosen subdivision each triangle is short relative to the unit site
 // grid. Search expanded candidate window, then exact site halfspace clipping.
 for y in iy-2..=iy+2{for x in ix-2..=ix+2{let a=site(x,y,w);let mut q=t.to_vec();for dy in -2..=2{for dx in -2..=2{if dx==0&&dy==0{continue}let b=site(x+dx,y+dy,w);q=clip(&q,sub(b,a),(dot(b,b)-dot(a,a))*0.5);if q.is_empty(){break}}if q.is_empty(){break}}if q.len()>=3{edges.add((x,y),&q);}}}
 }
 if(edges.area-area(profile)).abs()>area(profile)*1e-6{return Err(format!("area partition {} vs {}",edges.area,area(profile)))}
 let cells=edges.loops()?;let mut unique=BTreeMap::<(K,K),Vec<Cell>>::new();for(&id,p)in &cells{for (&a,&b)in p.iter().zip(p.iter().cycle().skip(1)).take(p.len()){let(ka,kb)=(key(a),key(b));unique.entry((ka.min(kb),ka.max(kb))).or_default().push(id);}}
 let mut max_error:f64=0.;let mut interior=0;for((ka,kb),owners)in unique{if owners.len()==1{let a=edges.pts[&ka];let b=edges.pts[&kb];if !(0..profile.len()).any(|i|{let p=profile[i];let d=sub(profile[(i+1)%profile.len()],p);cross(d,sub(a,p)).abs()<1e-5&&cross(d,sub(b,p)).abs()<1e-5}){return Err("open interior seam or T-junction".into())}}else if owners.len()==2{let ia=owners[0];let ib=owners[1];let(a,b)=(site(ia.0,ia.1,w),site(ib.0,ib.1,w));let n=sub(b,a);let h=(dot(b,b)-dot(a,a))*0.5;for p in [edges.pts[&ka],edges.pts[&kb],mean(edges.pts[&ka],edges.pts[&kb])]{let d=(dot(transform(p,w),n)-h).abs()/length(n)*w.scale;max_error=max_error.max(d)}interior+=1}else{return Err("nonmanifold shared boundary".into())}}
 if max_error>0.5{return Err(format!("warp registration exceeds half texel: {max_error}"))}
 println!("warp {} px + jagged {} px, {} cell loops, {} shared boundary segments, max shader bisector error {:.4}px, profile area exact",w.warp,w.ragged,cells.len(),interior,max_error);Ok(cells)
}
#[cfg(test)] #[test] fn warped_layout(){let p=[[-4.,6.6],[162.11509433962257,-1.2],[171.71509433962257,258.8372641509434],[5.4,252.33726415094338]];let lo=[-4.,-1.2];let hi=[171.71509433962257,258.8372641509434];let p:Vec<P>=p.into_iter().map(|q|std::array::from_fn(|k|(q[k]-lo[k])/(hi[k]-lo[k])*639.)).collect();let w=W{seed:739,jitter:0.92,scale:260.,warp:16.,ragged:4.,rotation:16.,texture:[640.,640.]};let a=build(&p,w,6).unwrap();let b=build(&p,w,6).unwrap();assert_eq!(a,b);assert!(a.values().any(|p|p.len()>16));}
