//! Isolated direct still-Image displacement prototype. No material atlas,
//! no shader graph calls or GPU inside native geometry validation. Object-space
//! planar raw scalar samples, a continuous height shear, fixed native topology.
use crate::{document::{Document,Time},geometry::{Evaluated,invalid},media::{self,Raster},Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,VecDeque},sync::{Arc,Weak,Mutex,OnceLock}};
type V=[f64;3];
pub const FEATURE:&str="native-still-texture-displace.v1";
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Projection{XY,XZ,YZ}
impl Projection{fn axes(self)->[usize;3]{match self{Self::XY=>[0,1,2],Self::XZ=>[0,2,1],Self::YZ=>[1,2,0]}}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{pub asset:String,pub projection:Projection,pub amount:f64,pub midlevel:f64,pub scale:[f64;2],pub offset:[f64;2],pub repeat:bool,pub subdivisions:u8}
impl Default for Settings{fn default()->Self{Self{asset:String::new(),projection:Projection::XY,amount:3.,midlevel:0.5,scale:[1.;2],offset:[0.;2],repeat:false,subdivisions:2}}}
impl Settings{
 pub(crate) fn validate(&self)->Result<()>{if self.asset.is_empty(){return Err(invalid("Texture Displace has no native still Image source"))}self.validate_controls()}
 pub(crate) fn validate_controls(&self)->Result<()>{if self.subdivisions>4||!(-50.0..=50.).contains(&self.amount)||!(0. ..=1.).contains(&self.midlevel)||self.scale.iter().any(|x|!(0.125..=16.).contains(x))||self.offset.iter().any(|x|!(-100. ..=100.).contains(x)){return Err(invalid("Texture Displace needs still Image and finite amount/midlevel/projection settings"))}Ok(())}
}
pub(crate) fn source_item<'a>(doc:&'a Document,s:&Settings)->Result<&'a crate::document::ProjectItem>{
 s.validate()?;let item=doc.assets.iter().find(|a|a.id==s.asset&&a.kind=="image"&&a.path.is_some()).ok_or_else(||invalid("Texture Displace requires an existing still Image project source"))?;
 let ext=std::path::Path::new(item.path.as_ref().unwrap()).extension().and_then(|x|x.to_str()).unwrap_or("").to_ascii_lowercase();
 // First tier bounded actual still PNG/TIFF/EXR only, never video/comps.
 if !matches!(ext.as_str(),"png"|"tif"|"tiff"|"exr")||item.size.iter().any(|x|!x.is_finite()||*x<1.||*x>4096.){return Err(invalid("Texture Displace first tier supports bounded PNG/TIFF/EXR still sources up to 4096 pixels per axis"))}
 Ok(item)
}
pub(crate) fn source_identity(doc:&Document,s:&Settings)->Result<String>{
 let item=source_item(doc,s)?;media::gpu_source_cache_key(std::path::Path::new(item.path.as_ref().unwrap()))
}
fn resolve(doc:&Document,s:&Settings,identity:&str)->Result<(Arc<Raster>,bool)>{
 let item=source_item(doc,s)?;
 let path=std::path::Path::new(item.path.as_ref().unwrap());
 let exr=path.extension().and_then(|x|x.to_str()).is_some_and(|x|x.eq_ignore_ascii_case("exr"));
 if media::gpu_source_cache_key(path)?!=identity{return Err(invalid("Texture Displace still source changed before decode"))}
 crate::profile_capture::count("3D Texture Displace still decode request",1);
 let raster=media::raster(item,Time::new(0,1).unwrap())?;
 if media::gpu_source_cache_key(path)?!=identity{return Err(invalid("Texture Displace still source changed during decode"))}
 if raster.width==0||raster.height==0||raster.width>4096||raster.height>4096{return Err(invalid("Texture Displace actual still extent exceeds 4096"))}
 Ok((raster,exr))
}
fn red(r:&Raster,idx:usize,exr:bool)->Result<f64>{
 // Same raw numeric convention as mesh_texture::data_pixels, but read
 // only queried texels and do not allocate a full extra RGBA map.
 let x=if let Some(p)=&r.linear{let mut x=p[idx][0];if !exr{x=if x<=0.0031308{12.92*x}else{1.055*x.powf(1./2.4)-0.055};}x}else{r.rgba[idx*4]as f32/255.};
 if !x.is_finite()||!(-2e-6..=1.+2e-6).contains(&x){return Err(invalid("Texture Displace sampled Height outside normalized raw 0–1"))}Ok(x.clamp(0.,1.)as f64)
}
#[derive(Clone,Copy,Debug)]
struct Sample{height:f64,gradient:[f64;2]}
fn sample(r:&Raster,exr:bool,uv:[f64;2],repeat:bool)->Result<Sample>{
 let w=i64::from(r.width);let h=i64::from(r.height);
 let phase=|x:f64|if repeat{x.rem_euclid(1.)}else{x.clamp(0.,1.)};
 let x=phase(uv[0])*w as f64-0.5;let y=(1.-phase(uv[1]))*h as f64-0.5;
 let ix=x.floor()as i64;let iy=y.floor()as i64;let tx=x-ix as f64;let ty=y-iy as f64;
 let addr=|i:i64,n:i64|if repeat{i.rem_euclid(n)}else{i.clamp(0,n-1)};
 let at=|x,y|red(r,(addr(y,h)*w+addr(x,w))as usize,exr);
 let a=at(ix,iy)?;let b=at(ix+1,iy)?;let c=at(ix,iy+1)?;let d=at(ix+1,iy+1)?;
 let height=(a*(1.-tx)+b*tx)*(1.-ty)+(c*(1.-tx)+d*tx)*ty;
 let mut gradient=[((b-a)*(1.-ty)+(d-c)*ty)*w as f64,-((c-a)*(1.-tx)+(d-b)*tx)*h as f64];
 if !repeat{for k in 0..2{if !(0. ..=1.).contains(&uv[k]){gradient[k]=0.;}}}
 Ok(Sample{height,gradient})
}
#[derive(Clone,Copy)]struct Corner{index:usize,uv:[f64;2],normal:V}
#[derive(Clone)]struct Tri{c:[Corner;3],region:crate::procedural_geometry::Region,lineage:Option<crate::quad_model::Lineage>}
fn midpoint(a:Corner,b:Corner,points:&mut Vec<V>,edges:&mut BTreeMap<(usize,usize),usize>)->Result<Corner>{
 let key=(a.index.min(b.index),a.index.max(b.index));let i=*edges.entry(key).or_insert_with(||{let i=points.len();points.push(std::array::from_fn(|k|(points[a.index][k]+points[b.index][k])*0.5));i});
 Ok(Corner{index:i,uv:std::array::from_fn(|k|(a.uv[k]+b.uv[k])*0.5),normal:unit(std::array::from_fn(|k|a.normal[k]+b.normal[k]))?})
}
struct TopologyEntry{base:Weak<Evaluated>,level:u8,prepared:Arc<Evaluated>,bytes:usize}
static TOPOLOGY:OnceLock<Mutex<VecDeque<TopologyEntry>>>=OnceLock::new();
fn refine(base:&Arc<Evaluated>,level:u8)->Result<Arc<Evaluated>>{
 let count=base.mesh.1.len().checked_mul(4usize.pow(u32::from(level))).ok_or_else(||invalid("Texture Displace triangle count overflow"))?;
 if count>32768{return Err(invalid("Texture Displace exceeds 32,768 triangles per native mesh; reduce subdivisions or source resolution"))}
 if level==0{crate::mesh_modifiers::certify_closed_shell(base)?;return Ok(base.clone())}
 let key=Arc::downgrade(base);let cache=TOPOLOGY.get_or_init(Default::default);
 if let Ok(mut c)=cache.lock(){c.retain(|e|e.base.strong_count()>0);if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&e.base,&key)&&e.level==level){let e=c.remove(i).unwrap();let out=e.prepared.clone();c.push_back(e);return Ok(out)}}
 crate::mesh_modifiers::certify_closed_shell(base)?;
 if !base.lineage.is_empty()&&base.lineage.len()!=base.mesh.1.len(){return Err(invalid("Texture Displace requires complete geometry lineage"))}
 let mut points=base.mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();let mut tris=Vec::with_capacity(base.mesh.1.len());
 for(i,f)in base.mesh.1.iter().enumerate(){let uv=base.uvs[i].ok_or_else(||invalid("Texture Displace requires native corner UV records"))?;
  tris.push(Tri{c:std::array::from_fn(|k|Corner{index:f[k],uv:uv[k],normal:base.normals[i][k]}),region:base.regions[i],lineage:base.lineage.get(i).cloned()});}
 for _ in 0..level{let mut edges=BTreeMap::new();let mut next=Vec::with_capacity(tris.len()*4);for t in tris{let[a,b,c]=t.c;
  let ab=midpoint(a,b,&mut points,&mut edges)?;let bc=midpoint(b,c,&mut points,&mut edges)?;let ca=midpoint(c,a,&mut points,&mut edges)?;
  for corner in [[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]{next.push(Tri{c:corner,region:t.region,lineage:t.lineage.clone()})}
 }tris=next;}
 let result=Arc::new(Evaluated{mesh:Arc::new((points.iter().map(|x|x.map(|v|v as f32)).collect(),tris.iter().map(|t|t.c.map(|c|c.index)).collect())),normals:tris.iter().map(|t|t.c.map(|c|c.normal)).collect(),uvs:Arc::new(tris.iter().map(|t|Some(t.c.map(|c|c.uv))).collect()),regions:tris.iter().map(|t|t.region).collect(),lineage:tris.iter().filter_map(|t|t.lineage.clone()).collect(),side_tint:base.side_tint,center:base.center});
 crate::mesh_modifiers::certify_closed_shell(&result)?;
 let bytes=result.mesh.0.len()*12+result.mesh.1.len()*384;const CAP:usize=32*1024*1024;
 if bytes<=CAP{if let Ok(mut c)=cache.lock(){while !c.is_empty()&&(c.len()>=6||c.iter().map(|e|e.bytes).sum::<usize>()+bytes>CAP){c.pop_front();}c.push_back(TopologyEntry{base:key,level,prepared:result.clone(),bytes});}}
 Ok(result)
}
#[derive(Clone,PartialEq)]
struct Key{projection:Projection,scale:[f64;2],offset:[f64;2],repeat:bool,exr:bool}
struct Entry{mesh:Weak<Evaluated>,identity:String,key:Key,values:Arc<Vec<Sample>>,bytes:usize}
static SAMPLES:OnceLock<Mutex<VecDeque<Entry>>>=OnceLock::new();
fn sample_values(base:&Arc<Evaluated>,r:&Raster,exr:bool,s:&Settings)->Result<Arc<Vec<Sample>>>{
 let [u,v,_]=s.projection.axes();let axes=[u,v];let p=&base.mesh.0;
 let lo:[f64;2]=axes.map(|k|p.iter().map(|x|f64::from(x[k])).fold(f64::INFINITY,f64::min));let hi:[f64;2]=axes.map(|k|p.iter().map(|x|f64::from(x[k])).fold(f64::NEG_INFINITY,f64::max));let span=[hi[0]-lo[0],hi[1]-lo[1]];
 if span.iter().any(|x|!x.is_finite()||*x<=1e-8){return Err(invalid("Texture Displace projection has degenerate local bounds"))}
 let values:Arc<Vec<Sample>>=Arc::new(p.iter().map(|point|{
   let uv=std::array::from_fn(|k|((f64::from(point[axes[k]])-lo[k])/span[k]-0.5)*s.scale[k]+0.5+s.offset[k]);
   let mut x=sample(r,exr,uv,s.repeat)?;for k in 0..2{x.gradient[k]*=s.scale[k]/span[k];}Ok(x)
 }).collect::<Result<Vec<_>>>()?);
 Ok(values)
}
fn sampled(doc:&Document,base:&Arc<Evaluated>,identity:&str,s:&Settings)->Result<Arc<Vec<Sample>>>{
 let item=source_item(doc,s)?;let exr=std::path::Path::new(item.path.as_ref().unwrap()).extension().and_then(|x|x.to_str()).is_some_and(|x|x.eq_ignore_ascii_case("exr"));
 let key=Key{projection:s.projection,scale:s.scale,offset:s.offset,repeat:s.repeat,exr};let mesh=Arc::downgrade(base);
 let cache=SAMPLES.get_or_init(Default::default);
 if let Ok(mut c)=cache.lock(){c.retain(|x|x.mesh.strong_count()>0);if let Some(i)=c.iter().position(|x|Weak::ptr_eq(&x.mesh,&mesh)&&x.identity==identity&&x.key==key){let e=c.remove(i).unwrap();let out=e.values.clone();c.push_back(e);crate::profile_capture::count("3D Texture Displace scalar sample cache hit",1);return Ok(out)}}
 let(r,exr)=resolve(doc,s,identity)?;
 let values=sample_values(base,&r,exr,s)?;
 let bytes=values.len()*std::mem::size_of::<Sample>();const CAP:usize=8*1024*1024;
 if bytes<=CAP{if let Ok(mut c)=cache.lock(){while !c.is_empty()&&(c.len()>=8||c.iter().map(|x|x.bytes).sum::<usize>()+bytes>CAP){c.pop_front();}c.push_back(Entry{mesh,identity:identity.into(),key,values:values.clone(),bytes});}}
 Ok(values)
}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn unit(a:V)->Result<V>{let l=dot(a,a).sqrt();if !l.is_finite()||l<=1e-12{return Err(invalid("Texture Displace produced degenerate normal"))}Ok(a.map(|x|x/l))}
pub(crate) fn apply(doc:&Document,base:&Arc<Evaluated>,identity:&str,s:&Settings)->Result<Arc<Evaluated>>{
 s.validate()?;if s.amount==0.{return Ok(base.clone())}
 let prepared=refine(base,s.subdivisions)?;let values=sampled(doc,&prepared,identity,s)?;
 pose(&prepared,&values,s)
}
fn pose(base:&Arc<Evaluated>,values:&[Sample],s:&Settings)->Result<Arc<Evaluated>>{
 let [u,v,z]=s.projection.axes();
 // A continuous graph shear along the projection normal is invertible in
 // ideal arithmetic; actual triangulated f32 geometry is certified below.
 let mut vertices=base.mesh.0.clone();for (p,x) in vertices.iter_mut().zip(values.iter()){p[z]=(f64::from(p[z])+s.amount*(x.height-s.midlevel))as f32;}
 let mut normals=Vec::with_capacity(base.normals.len());
 for(f,n)in base.mesh.1.iter().zip(&base.normals){
   let mut out=[[0.;3];3];for k in 0..3{let mut p=n[k];let x=values[f[k]];p[u]-=s.amount*x.gradient[0]*p[z];p[v]-=s.amount*x.gradient[1]*p[z];out[k]=unit(p)?;}normals.push(out);
 }
 let result=Arc::new(Evaluated{mesh:Arc::new((vertices,base.mesh.1.clone())),normals,uvs:base.uvs.clone(),regions:base.regions.clone(),lineage:base.lineage.clone(),side_tint:base.side_tint,center:base.center});
 crate::mesh_modifiers::certify_closed_shell(&result)?;Ok(result)
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn raw_texel_and_shear_keep_native_topology_and_corner_streams(){
  // Known raw 8-bit values; no sRGB decoding into a scalar 128→.216.
  let mut rgba=Vec::new();for y in 0..8{for x in 0..8{let v=(x*32+y*2)as u8;rgba.extend_from_slice(&[v,v,v,255]);}}
  let raster=Arc::new(Raster{width:8,height:8,rgba,linear:None});
  let at0=sample(&raster,false,[(4.5/8.),1.-(3.5/8.)],false).unwrap();
  assert!((at0.height-f64::from(134f32/255.)).abs()<1e-10);
  let(d,_)=crate::starter::default_cube().unwrap();let source=d.composition().layers.iter().find(|l|l.scene_3d&&l.source.is_some()&&l.light.is_none()).unwrap().source.clone().unwrap();
  let recipe=crate::geometry::Geometry::Cube{source,steps:vec![]};
  let base=crate::geometry::evaluate(&d,&recipe,Time::new(0,1).unwrap()).unwrap();
  let s=Settings{asset:"fixture".into(),projection:Projection::XY,amount:0.5,midlevel:0.5,scale:[1.;2],offset:[0.;2],repeat:false,subdivisions:0};
  let values=sample_values(&base,&raster,false,&s).unwrap();let a=pose(&base,&values,&s).unwrap();assert_eq!(a.mesh.1,base.mesh.1);assert_eq!(a.uvs,base.uvs);assert_eq!(a.regions,base.regions);assert_eq!(a.lineage,base.lineage);
  assert_ne!(a.mesh.0,base.mesh.0);for(p,q)in a.mesh.0.iter().zip(&base.mesh.0){assert_eq!(p[..2],q[..2]);}
  let repeat=pose(&base,&values,&s).unwrap();assert_eq!(a.mesh,repeat.mesh);assert_eq!(a.normals,repeat.normals);
  let zero=apply(&d,&base,"fixture-not-read-at-zero",&Settings{amount:0.,..s}).unwrap();assert!(Arc::ptr_eq(&zero,&base));
 }
}
