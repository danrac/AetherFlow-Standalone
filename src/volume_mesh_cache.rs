//! Candidate bounded in-RAM field + indexed mesh dependency cache.
//! Per-evaluator object, no global mutable project identity. Source graph ID
//! and full canonical dependency digest must be supplied by production owner.
use std::{collections::VecDeque,sync::Arc};
use crate::{fog_density_cpu::{Fog,Grid},volume_meshing::{Mesh,Controls,extract}};
#[derive(Clone,Debug,PartialEq)]
pub struct FieldKey{pub source_id:String,pub recipe_digest:[u8;32],pub fog:Fog}
#[derive(Clone,Debug,PartialEq)]
pub struct MeshKey{pub field:FieldKey,pub n:usize,pub bounds:[[f64;3];2],pub c:Controls,pub orientation_digest:[u8;32]}
pub struct Cache{fields:VecDeque<(FieldKey,Arc<Grid>,usize)>,meshes:VecDeque<(MeshKey,Arc<Mesh>,usize)>,budget:usize,bytes:usize}
impl Cache{
 pub fn new(budget:usize)->Self{Self{fields:VecDeque::new(),meshes:VecDeque::new(),budget,bytes:0}}
 pub fn retained_bytes(&self)->usize{self.bytes}
 fn reserve(&mut self,n:usize){while self.bytes.saturating_add(n)>self.budget{if let Some((_,_,b))=self.meshes.pop_front(){self.bytes-=b;}else if let Some((_,_,b))=self.fields.pop_front(){self.bytes-=b;}else{break;}}}
 pub fn field(&mut self,key:&FieldKey)->Result<Arc<Grid>,&'static str>{
  if let Some(i)=self.fields.iter().position(|(k,_,_)|k==key){let x=self.fields.remove(i).unwrap();let v=x.1.clone();self.fields.push_back(x);return Ok(v);}
  let v=Arc::new(key.fog.native_grid()?);let n=v.density.len()*std::mem::size_of::<f32>();self.reserve(n);
  if n<=self.budget{self.bytes+=n;self.fields.push_back((key.clone(),v.clone(),n));}Ok(v)
 }
 pub fn mesh(&mut self,key:&MeshKey)->Result<Arc<Mesh>,&'static str>{
  if let Some(i)=self.meshes.iter().position(|(k,_,_)|k==key){let x=self.meshes.remove(i).unwrap();let v=x.1.clone();self.meshes.push_back(x);return Ok(v);}
  let f=self.field(&key.field)?;let d=f.resample(key.n)?;let v=Arc::new(extract([key.n;3],key.bounds[0],key.bounds[1],&d,key.c)?);
  let n=(v.positions.len()+v.normals.len())*std::mem::size_of::<[f64;3]>()+v.triangles.len()*std::mem::size_of::<[usize;3]>();self.reserve(n);
  if n<=self.budget{self.bytes+=n;self.meshes.push_back((key.clone(),v.clone(),n));}Ok(v)
 }
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn separate_field_and_mesh_exact_keys_and_pressure(){
 let fog=Fog{seed:37,grid:0,tick:0,evolution:1.,scale:0.22,wind:0.04,buoyancy:1.,shear:0.7,swirl:1.,width:0.075,source:0.65};let k=FieldKey{source_id:"volume-a".into(),recipe_digest:[1;32],fog};
 let mut c=Cache::new(12*1024*1024);let f=c.field(&k).unwrap();assert!(Arc::ptr_eq(&f,&c.field(&k).unwrap()));let mut m=MeshKey{field:k.clone(),n:20,bounds:[[-1.;3],[1.;3]],c:Controls{iso:0.42,smoothing:0},orientation_digest:[0;32]};let a=c.mesh(&m).unwrap();assert!(Arc::ptr_eq(&a,&c.mesh(&m).unwrap()));m.c.iso=0.45;let b=c.mesh(&m).unwrap();assert!(!Arc::ptr_eq(&a,&b));assert!(Arc::ptr_eq(&f,&c.field(&k).unwrap()));m.field.fog.tick=1;assert!(!Arc::ptr_eq(&f,&c.field(&m.field).unwrap()));m.orientation_digest=[2;32];assert!(!Arc::ptr_eq(&b,&c.mesh(&m).unwrap()));assert!(c.retained_bytes()<=c.budget);
 let mut pressure=Cache::new(64);let f=pressure.field(&k).unwrap();assert_eq!(pressure.retained_bytes(),0);assert!(!Arc::ptr_eq(&f,&pressure.field(&k).unwrap()));
 }
}
