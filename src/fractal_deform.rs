//! Exact texture-free object-space fractal displacement. Welded native vertices,
//! independent corner UV/normal records, actual f32 shell verification.
use crate::{geometry::{Evaluated,invalid},fractal_deform_kernel as kernel,procedural_geometry::Region,quad_model::Lineage,Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,HashSet,VecDeque},sync::{Arc,Weak,Mutex,OnceLock}};
pub const FEATURE:&str="native-fractal-deform.v1";
pub const MAX_TRIANGLES:usize=8192;
pub const HIGH_DETAIL_FEATURE:&str="native-fractal-deform-high-detail.v1";
pub const HIGH_DETAIL_TRIANGLES:usize=32768;
fn is_false(value:&bool)->bool{!*value}
type V=[f64;3];type UV=[f64;2];
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Family{Regular,Fbm,Ridged,Billow}
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Direction{Radial,X,Y,Z}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{pub seed:u32,pub frequency:f64,pub octaves:u8,pub lacunarity:f64,pub gain:f64,pub amount:f64,pub subdivisions:u8,pub family:Family,pub direction:Direction,#[serde(default,skip_serializing_if="is_false")]pub high_detail:bool}
impl Default for Settings{fn default()->Self{Self{seed:23,frequency:2.,octaves:3,lacunarity:2.,gain:0.5,amount:3.,subdivisions:2,family:Family::Fbm,direction:Direction::Radial,high_detail:false}}}
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|v|v*k)}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn norm(a:V)->f64{dot(a,a).sqrt()}
fn unit(a:V)->Result<V>{let n=norm(a);if !n.is_finite()||n<=1e-12{return Err(invalid("Fractal Deform degenerate normal"))}Ok(mul(a,n.recip()))}
impl Settings{
 pub fn validate(&self)->Result<()>{
  let count=if self.family==Family::Regular{1}else{self.octaves};
  if self.seed>65534||!(0.125..=16.).contains(&self.frequency)||!(1..=6).contains(&self.octaves)||!(1.0..=3.).contains(&self.lacunarity)||!(0.0..=1.0).contains(&self.gain)||!(-50.0..=50.).contains(&self.amount)||self.subdivisions>(if self.high_detail{4}else{3})||self.frequency*self.lacunarity.powi(i32::from(count)-1)>64.{
   return Err(invalid("Fractal Deform needs finite bounds, seed 0–65534, 1–6 octaves, frequency .125–16, highest octave ≤64, gain 0–1, amount ±50 px and 0–3 subdivisions (high detail allows 4)"));
  }Ok(())
 }

}
#[derive(Clone,Copy)]struct Corner{index:usize,uv:UV,normal:V}
#[derive(Clone)]struct Tri{c:[Corner;3],region:Region,lineage:Option<Lineage>}
fn middle(a:Corner,b:Corner,points:&mut Vec<V>,edges:&mut BTreeMap<(usize,usize),usize>)->Result<Corner>{
 let key=(a.index.min(b.index),a.index.max(b.index));let index=*edges.entry(key).or_insert_with(||{let i=points.len();points.push(mul(add(points[a.index],points[b.index]),0.5));i});
 Ok(Corner{index,uv:std::array::from_fn(|k|(a.uv[k]+b.uv[k])*0.5),normal:unit(add(a.normal,b.normal))?})
}
struct Prepared{points:Vec<V>,tris:Vec<Tri>,center:V,radius:f64}
struct TopologyEntry{source:Weak<Evaluated>,levels:u8,prepared:Arc<Prepared>,bytes:usize}
struct SampleEntry{source:Weak<Prepared>,signature:(u32,f64,u8,f64,f64,Family),samples:Arc<Vec<kernel::Sample>>,bytes:usize}
const PREPARED_BYTES:usize=32*1024*1024;
const SAMPLE_BYTES:usize=16*1024*1024;
static PREPARED:OnceLock<Mutex<VecDeque<TopologyEntry>>>=OnceLock::new();
static SAMPLES:OnceLock<Mutex<VecDeque<SampleEntry>>>=OnceLock::new();
fn prepare(base:&Arc<Evaluated>,s:&Settings)->Result<Arc<Prepared>>{
 let count=base.mesh.1.len().checked_mul(4usize.pow(u32::from(s.subdivisions))).ok_or_else(||invalid("Fractal Deform triangle budget exceeded"))?;
 let budget=if s.high_detail{HIGH_DETAIL_TRIANGLES}else{MAX_TRIANGLES};if count>budget{return Err(invalid(&format!("Fractal Deform exceeds {budget} triangles; enable High Detail or lower subdivisions/source resolution")));}
 let key=Arc::downgrade(base);let cache=PREPARED.get_or_init(Default::default);
 if let Ok(mut c)=cache.lock(){c.retain(|e|e.source.strong_count()>0);if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&e.source,&key)&&e.levels==s.subdivisions){let e=c.remove(i).unwrap();let p=e.prepared.clone();c.push_back(e);crate::profile_capture::count("3D Fractal Deform prepared topology hit",1);return Ok(p)}}
 crate::mesh_modifiers::certify_closed_shell(base)?;
 let has_lineage=base.lineage.len()==base.mesh.1.len();if !base.lineage.is_empty()&&!has_lineage{return Err(invalid("Fractal Deform source has incomplete face identity"))}
 let mut points:Vec<V>=base.mesh.0.iter().map(|v|v.map(f64::from)).collect();

 let mut tris=Vec::with_capacity(base.mesh.1.len());for (i,indices) in base.mesh.1.iter().enumerate(){
  let uv=base.uvs[i].ok_or_else(||invalid("Fractal Deform requires native corner UVs"))?;
  tris.push(Tri{c:std::array::from_fn(|j|Corner{index:indices[j],uv:uv[j],normal:base.normals[i][j]}),region:base.regions[i],lineage:base.lineage.get(i).cloned()});
 }
 for _ in 0..s.subdivisions{
  let mut edges=BTreeMap::new();let mut next=Vec::with_capacity(tris.len()*4);
  for t in tris{let [a,b,c]=t.c;let ab=middle(a,b,&mut points,&mut edges)?;let bc=middle(b,c,&mut points,&mut edges)?;let ca=middle(c,a,&mut points,&mut edges)?;
   for c in [[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]{next.push(Tri{c,region:t.region,lineage:t.lineage.clone()})}
  }tris=next;
 }
 let lo:V=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min));let hi:V=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max));let center=mul(add(lo,hi),0.5);
 let radius=norm(sub(hi,lo))*0.5;if !radius.is_finite()||radius<=1e-8{return Err(invalid("Fractal Deform needs a finite nondegenerate closed object"))}
 // Prove immutable index topology, UVs and connectedness once. The
 // actual edited f32 geometry (not rest-position rounding) is verified
 // separately every time, retaining previous valid-pose admission.
 certify_prepared_topology(&points,&tris)?;
 let prepared=Arc::new(Prepared{points,tris,center,radius});
 let bytes=prepared.points.len()*std::mem::size_of::<V>()+prepared.tris.len()*(std::mem::size_of::<Tri>()+384);
 if bytes<=PREPARED_BYTES{if let Ok(mut c)=cache.lock(){while !c.is_empty()&&(c.len()>=8||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>PREPARED_BYTES){c.pop_front();}c.push_back(TopologyEntry{source:key,levels:s.subdivisions,prepared:prepared.clone(),bytes});crate::profile_capture::count("3D Fractal Deform prepared topology retained bytes",c.iter().map(|e|e.bytes).sum::<usize>()as u64);}}
 crate::profile_capture::count("3D Fractal Deform prepared topology miss",1);Ok(prepared)
}
fn certify_prepared_topology(points:&[V],tris:&[Tri])->Result<()>{
 let fail=||invalid("Fractal Deform refined topology is not one connected closed oriented shell");
 if tris.is_empty()||points.len()>crate::procedural_geometry::MAX_VERTICES||tris.len()>crate::procedural_geometry::MAX_FACES{return Err(fail())}
 let mut edges=BTreeMap::<(usize,usize),(u8,i8)>::new();let mut faces=HashSet::new();let mut used=HashSet::new();let mut adjacency=vec![Vec::new();points.len()];
 for t in tris{let f=t.c.map(|c|c.index);if f.iter().any(|i|*i>=points.len())||f[0]==f[1]||f[1]==f[2]||f[0]==f[2]||t.c.iter().flat_map(|c|c.uv).any(|x|!x.is_finite()){return Err(fail())}
   let mut k=f;k.sort_unstable();if !faces.insert(k){return Err(fail())}
   for(a,b)in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{used.insert(a);let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};if e.0>2||(e.0==2&&e.1!=0){return Err(fail())}adjacency[a].push(b);adjacency[b].push(a);}
 }
 if edges.values().any(|e|*e!=(2,0))||used.len()!=points.len()||points.len()as i64-edges.len()as i64+tris.len()as i64!=2{return Err(fail())}
 let mut seen=vec![false;points.len()];let mut todo=vec![0];seen[0]=true;while let Some(i)=todo.pop(){for &j in &adjacency[i]{if !seen[j]{seen[j]=true;todo.push(j)}}}if seen.iter().any(|x|!*x){return Err(fail())}
 Ok(())
}
fn sampled(p:&Arc<Prepared>,s:&Settings)->Arc<Vec<kernel::Sample>>{
 let signature=(s.seed,s.frequency,s.octaves,s.lacunarity,s.gain,s.family);let key=Arc::downgrade(p);let cache=SAMPLES.get_or_init(Default::default);
 if let Ok(mut c)=cache.lock(){c.retain(|e|e.source.strong_count()>0);if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&e.source,&key)&&e.signature==signature){let e=c.remove(i).unwrap();let v=e.samples.clone();c.push_back(e);crate::profile_capture::count("3D Fractal Deform scalar sample cache hit",1);return v}}
 let v=Arc::new(kernel::samples(&p.points,p.center,p.radius,s,true));let bytes=v.len()*std::mem::size_of::<kernel::Sample>();
 if bytes<=SAMPLE_BYTES{if let Ok(mut c)=cache.lock(){while !c.is_empty()&&(c.len()>=16||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>SAMPLE_BYTES){c.pop_front();}c.push_back(SampleEntry{source:key,signature,samples:v.clone(),bytes});crate::profile_capture::count("3D Fractal Deform scalar samples retained bytes",c.iter().map(|e|e.bytes).sum::<usize>()as u64);}}
 crate::profile_capture::count("3D Fractal Deform scalar samples evaluated",v.len()as u64);v
}
pub(crate) fn apply(base:&Arc<Evaluated>,s:&Settings)->Result<Arc<Evaluated>>{apply_masked(base,s,None)}
pub(crate) fn apply_protected(base:&Arc<Evaluated>,s:&Settings,mask:([f64;2],[f64;2],f64))->Result<Arc<Evaluated>>{apply_masked(base,s,Some(mask))}
fn apply_masked(base:&Arc<Evaluated>,s:&Settings,mask:Option<([f64;2],[f64;2],f64)>)->Result<Arc<Evaluated>>{
 s.validate()?;if s.amount==0.{return Ok(base.clone())}
 let prepared=prepare(base,s)?;let values=sampled(&prepared,s);let old=&prepared.points;let tris=&prepared.tris;
 // Exact zero on the protected rectangular glyph envelope and C1
 // smoothstep outside. Apply the product-rule gradient in normalized
 // sampling coordinates before the native Jacobian transform.
 let masked=mask.map(|(lo,hi,falloff)|old.iter().zip(values.iter()).map(|(p,sample)|{
   let axis=|k:usize|{let (d,sign)=if p[k]<lo[k]{(lo[k]-p[k],-1.)}else if p[k]>hi[k]{(p[k]-hi[k],1.)}else{(0.,0.)};
     let t=(d/falloff).clamp(0.,1.);(t*t*(3.-2.*t),sign*6.*t*(1.-t)*prepared.radius/falloff)};
   let (x,dx)=axis(0);let(y,dy)=axis(1);let weight=x+y-x*y;
   let dw=[dx*(1.-y),dy*(1.-x),0.];
   kernel::Sample{value:sample.value*weight,gradient:std::array::from_fn(|k|sample.gradient[k]*weight+sample.value*dw[k])}
 }).collect::<Vec<_>>());
 let posed=kernel::poses(old,masked.as_deref().unwrap_or(&values),prepared.center,prepared.radius,s.amount,s.direction,true).map_err(invalid)?;
 let vertices=posed.iter().map(|p|p.position.map(|v|v as f32)).collect::<Vec<_>>();
 let mut faces=Vec::with_capacity(tris.len());let mut normals=Vec::with_capacity(tris.len());let mut uvs=Vec::with_capacity(tris.len());let mut regions=Vec::with_capacity(tris.len());let mut lineage=Vec::new();
 for t in tris{
  let f=t.c.map(|c|c.index);let [a,b,c]=f.map(|i|vertices[i].map(f64::from));let [x,y,z]=f.map(|i|old[i]);let n=cross(sub(b,a),sub(c,a));let prev=cross(sub(y,x),sub(z,x));
  let nn=dot(n,n);if !nn.is_finite()||nn<=0.||dot(n,prev)<=dot(prev,prev)*0.02{return Err(invalid("Fractal Deform f32 facet folds or nearly inverts; reduce amount/frequency or increase subdivisions"))}
  let transformed=t.c.map(|c|{let j=posed[c.index].jac;unit(add(add(mul(cross(j[1],j[2]),c.normal[0]),mul(cross(j[2],j[0]),c.normal[1])),mul(cross(j[0],j[1]),c.normal[2])))});
  let [a,b,c]=transformed;let shading=[a?,b?,c?];if shading.iter().any(|v|!dot(*v,*v).is_finite()||(dot(*v,*v)-1.).abs()>1e-9||dot(*v,n)<=0.){return Err(invalid("Fractal Deform transformed corner normal is invalid for the actual f32 face"))}
  normals.push(shading);faces.push(f);uvs.push(Some(t.c.map(|v|v.uv)));regions.push(t.region);if let Some(l)=&t.lineage{lineage.push(l.clone())}
 }
 let result=Arc::new(Evaluated{mesh:Arc::new((vertices,faces)),normals,uvs:Arc::new(uvs),regions,lineage,side_tint:base.side_tint,center:base.center});
 // Recheck the actual edited f32 shell embedding/positive volume on
 // EVERY pose. Immutable prepared topology already has exact incidence,
 // connectedness, Euler, corner UVs and lineage; normal facing/degeneracy
 // was checked above with precisely the same native tolerances.
 crate::quad_model::certify_smoothed_caps(&result)?;
 crate::profile_capture::count("3D Fractal Deform reused certified static topology",1);
 crate::profile_capture::count("3D analytic fractal deformed welded vertices",result.mesh.0.len() as u64);
 Ok(result)
}
