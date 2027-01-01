//! Bounded deterministic signed-distance remesh. Native indexed closed-shell
//! reconstruction, not subdivision: triangles are rebuilt from the zero set.
use crate::{document::{Document,Time},geometry::{self,Geometry,Evaluated},procedural_geometry::{self as kernel,Region},Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet,VecDeque},sync::{Arc,Mutex,OnceLock}};
const MAX_GRID:usize=100_000;
const MAX_WORK:usize=10_000_000;
pub const FEATURE:&str="geometry-remesh.v1";
pub const MIN_RESOLUTION:u8=8;pub const MAX_RESOLUTION:u8=40;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recipe{pub source:Box<Geometry>,pub resolution:u8}
impl Recipe{
 pub fn validate(&self)->Result<()>{
  if !(MIN_RESOLUTION..=MAX_RESOLUTION).contains(&self.resolution){return Err(bad("Remesh resolution must be 8–40 cells on the longest local axis"))}
  // Explicit first release: certified procedural closed sources only; never
  // recurse through arbitrary imported, already-remeshed or deformed assets.
  if !matches!(self.source.as_ref(),Geometry::Cube{..}|Geometry::Shape(_)|Geometry::Solid(_)|Geometry::StoneModifiers(_)|Geometry::CellTerraces(_)|Geometry::Boolean(_)){return Err(bad("Remesh needs a supported closed native geometry recipe"))}
  self.source.validate()
 }
}
fn bad(s:&str)->crate::Error{geometry::invalid(s)}
type P=[f64;3];
fn add(a:P,b:P)->P{std::array::from_fn(|i|a[i]+b[i])}fn sub(a:P,b:P)->P{std::array::from_fn(|i|a[i]-b[i])}fn mul(a:P,s:f64)->P{a.map(|v|v*s)}fn dot(a:P,b:P)->f64{(0..3).map(|i|a[i]*b[i]).sum()}fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}fn norm2(a:P)->f64{dot(a,a)}fn unit(a:P)->Result<P>{let n=norm2(a).sqrt();if !n.is_finite()||n<=1e-18{return Err(bad("Remesh creates degenerate surface"))}Ok(mul(a,1./n))}
// Every indexed edge has exactly two opposing incident faces and every
// vertex's adjacent faces form one fan; no point-contact nonmanifold seams.
fn closed_volume(v:&[[f32;3]],f:&[[usize;3]])->Result<(f64,i64)>{
 if v.len()<4||f.len()<4||v.len()>kernel::MAX_VERTICES||f.len()>kernel::MAX_FACES||v.iter().flatten().any(|x|!x.is_finite()){return Err(bad("Remesh needs finite bounded closed mesh"))}
 let mut edges=BTreeMap::<(usize,usize),Vec<(usize,bool)>>::new();let mut used=vec![Vec::new();v.len()];let mut unique=BTreeSet::new();let o=v[0].map(f64::from);let mut volume=0.;
 for (i,t) in f.iter().enumerate(){if t.iter().any(|k|*k>=v.len())||t[0]==t[1]||t[1]==t[2]||t[2]==t[0]{return Err(bad("Remesh source/output has invalid triangles"))}let mut key=*t;key.sort_unstable();if !unique.insert(key){return Err(bad("Remesh rejects duplicate faces"))}let p=t.map(|k|v[k].map(f64::from));if norm2(cross(sub(p[1],p[0]),sub(p[2],p[0])))<=1e-32{return Err(bad("Remesh rejects degenerate faces"))}volume+=dot(sub(p[0],o),cross(sub(p[1],o),sub(p[2],o)))/6.;for j in 0..3{let(a,b)=(t[j],t[(j+1)%3]);used[a].push(i);let e=edges.entry((a.min(b),a.max(b))).or_default();e.push((i,a<b));if e.len()>2{return Err(bad("Remesh rejects nonmanifold edges"))}}}
 if edges.values().any(|e|e.len()!=2||e[0].1==e[1].1)||used.iter().any(Vec::is_empty)||!volume.is_finite()||volume<=0.{return Err(bad("Remesh requires closed consistently outward winding"))}
 let mut adjacent=vec![Vec::new();f.len()];for e in edges.values(){adjacent[e[0].0].push(e[1].0);adjacent[e[1].0].push(e[0].0);}
 let reach=|seed:usize,allowed:&dyn Fn(usize)->bool|{let mut seen=BTreeSet::new();let mut queue=VecDeque::from([seed]);while let Some(i)=queue.pop_front(){if !seen.insert(i){continue;}for j in &adjacent[i]{if allowed(*j)&&!seen.contains(j){queue.push_back(*j)}}}seen.len()};
 if reach(0,&|_|true)!=f.len(){return Err(bad("First Remesh release requires a single connected shell; disconnected or collapsed pieces refused"))}
 for (i,incident) in used.iter().enumerate(){if reach(incident[0],&|j|f[j].contains(&i))!=incident.len(){return Err(bad("Remesh rejects nonmanifold vertex fans"))}}
 Ok((volume,v.len()as i64-edges.len()as i64+f.len()as i64))
}
// Closest triangle point regions; projected interior distance otherwise.
fn triangle_distance2(p:P,a:P,b:P,c:P)->f64{
 let ab=sub(b,a);let ac=sub(c,a);let ap=sub(p,a);let d1=dot(ab,ap);let d2=dot(ac,ap);if d1<=0.&&d2<=0.{return norm2(ap)}
 let bp=sub(p,b);let d3=dot(ab,bp);let d4=dot(ac,bp);if d3>=0.&&d4<=d3{return norm2(bp)}
 let vc=d1*d4-d3*d2;if vc<=0.&&d1>=0.&&d3<=0.{return norm2(sub(ap,mul(ab,d1/(d1-d3))))}
 let cp=sub(p,c);let d5=dot(ab,cp);let d6=dot(ac,cp);if d6>=0.&&d5<=d6{return norm2(cp)}
 let vb=d5*d2-d1*d6;if vb<=0.&&d2>=0.&&d6<=0.{return norm2(sub(ap,mul(ac,d2/(d2-d6))))}
 let va=d3*d6-d5*d4;if va<=0.&&(d4-d3)>=0.&&(d5-d6)>=0.{return norm2(sub(bp,mul(sub(c,b),(d4-d3)/((d4-d3)+(d5-d6)))))}
 let inv=1./(va+vb+vc);norm2(sub(ap,add(mul(ab,vb*inv),mul(ac,vc*inv))))
}
fn solid_angle(p:P,t:[P;3])->f64{let [a,b,c]=t.map(|x|sub(x,p));let l=[a,b,c].map(|x|norm2(x).sqrt());2.*dot(a,cross(b,c)).atan2(l[0]*l[1]*l[2]+dot(a,b)*l[2]+dot(b,c)*l[0]+dot(c,a)*l[1])}
const TETS:[[usize;4];6]=[[0,1,3,7],[0,3,2,7],[0,2,6,7],[0,6,4,7],[0,4,5,7],[0,5,1,7]];
pub(crate) fn rebuild(v:&[[f32;3]],f:&[[usize;3]],resolution:u8)->Result<kernel::Mesh>{
 if !(MIN_RESOLUTION..=MAX_RESOLUTION).contains(&resolution){return Err(bad("Invalid Remesh grid resolution"))}
 let (input_volume,input_euler)=closed_volume(v,f)?;
 let low:[f64;3]=std::array::from_fn(|i|v.iter().map(|p|f64::from(p[i])).fold(f64::INFINITY,f64::min));let hi:[f64;3]=std::array::from_fn(|i|v.iter().map(|p|f64::from(p[i])).fold(f64::NEG_INFINITY,f64::max));let extent=sub(hi,low);let span=extent.into_iter().fold(0.,f64::max);let h=span/f64::from(resolution);
 if !h.is_finite()||h<1e-5||extent.iter().any(|e|*e<1.5*h){return Err(bad("Remesh resolution cannot represent a thin or degenerate axis"))}
 // Shift the padded lattice away from common exact cube planes. All input
 // surfaces stay strictly inside the grid; boundary samples must be exterior.
 let origin=low.map(|x|x-1.371*h);let dims:[usize;3]=extent.map(|e|(e/h).ceil()as usize+4);let count=dims.iter().try_fold(1usize,|n,m|n.checked_mul(*m)).ok_or_else(||bad("Remesh grid overflow"))?;
 if count>MAX_GRID||count.checked_mul(f.len()).is_none_or(|w|w>MAX_WORK){return Err(bad("Remesh grid × source triangle budget exceeded; lower resolution or source complexity"))}
 let triangles:Vec<_>=f.iter().map(|t|t.map(|i|v[i].map(f64::from))).collect();let index=|x:usize,y:usize,z:usize|(z*dims[1]+y)*dims[0]+x;let point=|i:usize|{let x=i%dims[0];let y=i/dims[0]%dims[1];let z=i/(dims[0]*dims[1]);add(origin,mul([x as f64,y as f64,z as f64],h))};let mut field=Vec::with_capacity(count);
 for i in 0..count{let p=point(i);let mut d=f64::INFINITY;let mut winding=0.;for t in &triangles{d=d.min(triangle_distance2(p,t[0],t[1],t[2]));winding+=solid_angle(p,*t);}if !d.is_finite()||!winding.is_finite(){return Err(bad("Nonfinite Remesh signed field"))}let inside=winding.abs()>std::f64::consts::TAU;let x=i%dims[0];let y=i/dims[0]%dims[1];let z=i/(dims[0]*dims[1]);if inside&&(x==0||y==0||z==0||x+1==dims[0]||y+1==dims[1]||z+1==dims[2]){return Err(bad("Remesh grid boundary intersects input"))}field.push(d.sqrt().max(h*1e-7)*if inside{-1.}else{1.});}
 let mut vertices=Vec::<[f32;3]>::new();let mut faces=Vec::<[usize;3]>::new();let mut edges=BTreeMap::<(usize,usize),usize>::new();
 let mut crossing=|a:usize,b:usize|->Result<usize>{let key=(a.min(b),a.max(b));if let Some(i)=edges.get(&key){return Ok(*i)}if vertices.len()>=kernel::MAX_VERTICES{return Err(bad("Remesh exceeds native vertex limit"))}let (a,b)=key;let t=field[a]/(field[a]-field[b]);let p=add(point(a),mul(sub(point(b),point(a)),t)).map(|x|x as f32);let i=vertices.len();vertices.push(p);edges.insert(key,i);Ok(i)};
 // The crossing closure mutably owns vertices; orient using exact sampled
 // edge locations independently, then certify actual quantized output below.
 let intersection=|a:usize,b:usize|{let (a,b)=(a.min(b),a.max(b));add(point(a),mul(sub(point(b),point(a)),field[a]/(field[a]-field[b]))).map(|x|f64::from(x as f32))};
 for z in 0..dims[2]-1{for y in 0..dims[1]-1{for x in 0..dims[0]-1{let c:[usize;8]=std::array::from_fn(|k|index(x+(k&1),y+((k>>1)&1),z+((k>>2)&1)));for tet in TETS{let mut inside=Vec::new();let mut outside=Vec::new();for k in tet{let i=c[k];if field[i]<0.{inside.push(i)}else{outside.push(i)}}if inside.is_empty()||outside.is_empty(){continue}let mean=|s:&[usize]|mul(s.iter().map(|i|point(*i)).fold([0.;3],add),1./s.len()as f64);let outward=sub(mean(&outside),mean(&inside));let pairs=if inside.len()==1{vec![(inside[0],outside[0]),(inside[0],outside[1]),(inside[0],outside[2])]}else if outside.len()==1{vec![(inside[0],outside[0]),(inside[1],outside[0]),(inside[2],outside[0])]}else{vec![(inside[0],outside[0]),(inside[0],outside[1]),(inside[1],outside[1]),(inside[1],outside[0])]};let indices:Vec<_>=pairs.iter().map(|(a,b)|crossing(*a,*b)).collect::<Result<_>>()?;let points:Vec<_>=pairs.iter().map(|(a,b)|intersection(*a,*b)).collect();for i in 1..indices.len()-1{if faces.len()>=kernel::MAX_FACES{return Err(bad("Remesh exceeds native triangle limit; lower resolution"))}let mut t=[indices[0],indices[i],indices[i+1]];if dot(cross(sub(points[i],points[0]),sub(points[i+1],points[0])),outward)<0.{t.swap(1,2)}faces.push(t);}}}}}
 drop(crossing);
 let (volume,euler)=closed_volume(&vertices,&faces)?;if euler!=input_euler||(volume-input_volume).abs()/input_volume>0.2{return Err(bad("Remesh changed shell topology or volume too much; increase resolution"))}
 // Native smooth normals reconstructed from area-weighted faces; a corner
 // whose mean isn't in the face hemisphere uses its exact flat normal.
 let mut sums=vec![[0.;3];vertices.len()];let mut area=Vec::with_capacity(faces.len());for t in &faces{let p=t.map(|i|vertices[i].map(f64::from));let n=cross(sub(p[1],p[0]),sub(p[2],p[0]));area.push(n);for i in t{sums[*i]=add(sums[*i],n)}}
 let mut normals=Vec::with_capacity(faces.len());let mut uvs=Vec::with_capacity(faces.len());for (t,n) in faces.iter().zip(area){let flat=unit(n)?;normals.push(t.map(|i|unit(sums[i]).ok().filter(|v|dot(*v,n)>0.).unwrap_or(flat)));let axis=(0..3).max_by(|a,b|flat[*a].abs().total_cmp(&flat[*b].abs())).unwrap();let (u,w)=match axis{0=>(2,1),1=>(0,2),_=>(0,1)};uvs.push(t.map(|i|[(f64::from(vertices[i][u])-low[u])/extent[u],(f64::from(vertices[i][w])-low[w])/extent[w]]));}
 let regions=vec![Region::Side;faces.len()];let result=kernel::Mesh{vertices,faces,normals,uvs,regions};result.validate_shell(euler).map_err(|_|bad("Remesh output failed native closed shell certification"))?;Ok(result)
}
pub fn evaluate(doc:&Document,r:&Recipe,time:Time)->Result<Arc<Evaluated>>{
 r.validate()?;let source=geometry::evaluate(doc,&r.source,time)?;
 // Cache only immutable source mesh identity+resolution, not time/project
 // guesses. Source Arc held so allocator-address reuse cannot fake a hit.
 type Cache=Mutex<Vec<(Arc<crate::media::MeshGeometry>,u8,Arc<Evaluated>)>>;static CACHE:OnceLock<Cache>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);if let Some((_,_,m))=cache.lock().unwrap().iter().find(|(s,n,_)|Arc::ptr_eq(s,&source.mesh)&&*n==r.resolution){return Ok(m.clone())}
 let mesh=rebuild(&source.mesh.0,&source.mesh.1,r.resolution)?;let result=Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((mesh.vertices,mesh.faces)),uvs:Arc::new(mesh.uvs.into_iter().map(Some).collect()),regions:mesh.regions,normals:mesh.normals,side_tint:[1.;3],center:source.center});let mut c=cache.lock().unwrap();if c.len()>=2{c.remove(0);}c.push((source.mesh.clone(),r.resolution,result.clone()));Ok(result)
}
