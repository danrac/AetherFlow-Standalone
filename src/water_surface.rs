//! Native open water geometry candidate kernel. It evaluates actual local
//! mesh positions, normals and UVs at arbitrary authored time. This is not
//! a texture or a fake dielectric shell. Native Geometry recipe evaluates this actual surface at composition time.
#[derive(Clone,Copy,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct Wave{
 pub amplitude:f64,pub wavelength:f64,pub direction_degrees:f64,pub speed:f64,pub phase:f64,
}
#[derive(Clone,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct Recipe{
 pub width:f64,pub height:f64,pub columns:u32,pub rows:u32,pub primary:Wave,pub secondary:Wave,
}
#[derive(Clone,Debug,PartialEq)]
pub struct Mesh{
 pub vertices:Vec<[f32;3]>,pub faces:Vec<[usize;3]>,pub normals:Vec<[[f64;3];3]>,pub uvs:Vec<[[f64;2];3]>,
}
impl Default for Recipe{
 fn default()->Self{Self{width:240.,height:180.,columns:32,rows:24,
 primary:Wave{amplitude:2.,wavelength:55.,direction_degrees:20.,speed:35.,phase:0.},
 secondary:Wave{amplitude:1.,wavelength:42.,direction_degrees:107.,speed:22.,phase:0.7}}}
}
impl Recipe{
 pub fn validate(&self)->Result<(),&'static str>{
  let err="Open water requires finite bounded dimensions, 4–44 grid segments, Nyquist-resolved waves and nonfolded slopes";
  if !(1. ..=10000.).contains(&self.width)||!(1. ..=10000.).contains(&self.height)||!(4..=44).contains(&self.columns)||!(4..=44).contains(&self.rows)||self.rows*self.columns*2>4096{return Err(err);}
  let dx=(self.width/self.columns as f64).max(self.height/self.rows as f64);
  let mut slope=0.;
  for w in [self.primary,self.secondary]{
   if !(0. ..=1000.).contains(&w.amplitude)||!(4.*dx..=100000.).contains(&w.wavelength)||!(-360. ..=360.).contains(&w.direction_degrees)||!(-2000. ..=2000.).contains(&w.speed)||!(-100. ..=100.).contains(&w.phase){return Err(err);}
   slope+=w.amplitude*std::f64::consts::TAU/w.wavelength;
  }
  if slope>0.75{return Err(err);}Ok(())
 }
 /// Analytic finite-time local position and slope; open native surface
 /// winding/normal follows the world-Y reflection in scene3d.
 pub fn mesh_at(&self,time:f64)->Result<Mesh,&'static str>{
  self.validate()?;if !time.is_finite()||time.abs()>86400.{return Err("Invalid water sample time");}
  let w=self.columns as usize;let h=self.rows as usize;let mut vertices=Vec::with_capacity((w+1)*(h+1));let mut uv=Vec::new();let mut norms=Vec::new();
  for j in 0..=h{for i in 0..=w{
   let u=i as f64/w as f64;let v=j as f64/h as f64;let x=(u-0.5)*self.width;let y=(v-0.5)*self.height;
   let mut z=0.;let mut dx=0.;let mut dy=0.;
   for a in [self.primary,self.secondary]{let(s,c)=a.direction_degrees.to_radians().sin_cos();let k=std::f64::consts::TAU/a.wavelength;let phase=k*(c*x+s*y-a.speed*time)+a.phase;let(sn,cs)=phase.sin_cos();z+=a.amplitude*sn;dx+=a.amplitude*k*c*cs;dy+=a.amplitude*k*s*cs;}
   // local clockwise XY winding has normal [dx,dy,-1]; native
   // cofactor normal transform/geometry reflection yields +Z world up.
   let n=[dx,dy,-1.];let l=(dx*dx+dy*dy+1.).sqrt();norms.push(n.map(|q|q/l));vertices.push([x as f32,y as f32,z as f32]);uv.push([u,v]);
  }}
  let mut faces=Vec::with_capacity(w*h*2);let mut normals=Vec::new();let mut uvs=Vec::new();
  for j in 0..h{for i in 0..w{let a=j*(w+1)+i;let b=a+1;let c=a+w+2;let d=a+w+1;
   for f in [[a,c,b],[a,d,c]]{faces.push(f);normals.push(f.map(|k|norms[k]));uvs.push(f.map(|k|uv[k]));}
  }}
  Ok(Mesh{vertices,faces,normals,uvs})
 }
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn stable_real_wave_geometry_positions_normals_uvs_and_time(){
  let r=Recipe::default();let a=r.mesh_at(0.).unwrap();let b=r.mesh_at(1./24.).unwrap();let c=r.mesh_at(0.).unwrap();
  assert_eq!(a,c);assert_eq!(a.faces,b.faces);assert_eq!(a.uvs,b.uvs);assert_ne!(a.vertices,b.vertices);assert_ne!(a.normals,b.normals);
  assert_eq!(a.faces.len(),1536);assert_eq!(a.vertices.len(),825);
  for (p,q) in a.vertices.iter().zip(b.vertices.iter()){assert_eq!(&p[..2],&q[..2]);}
  assert!(a.normals.iter().flatten().all(|n|n[2]< -0.79));
 }
 #[test]fn reject_aliasing_unsafe_slope_and_resource_excess(){
  let mut r=Recipe::default();r.primary.wavelength=2.;assert!(r.mesh_at(0.).is_err());r=Recipe::default();r.primary.amplitude=100.;assert!(r.mesh_at(0.).is_err());r=Recipe::default();r.columns=45;assert!(r.mesh_at(0.).is_err());assert!(Recipe::default().mesh_at(f64::NAN).is_err());
 }
}

/// Native immutable evaluated mesh, cached only by exact recipe and rational
/// composition time. A different frame or parameter never shares stale data.
pub const FEATURE:&str="native-water-surface.v1";
pub fn evaluate(r:&Recipe,time:crate::document::Time)->crate::Result<std::sync::Arc<crate::geometry::Evaluated>>{
 use std::sync::{Arc,Mutex,OnceLock};
 type Cache=Mutex<Vec<(Recipe,crate::document::Time,Arc<crate::geometry::Evaluated>)>>;
 static CACHE:OnceLock<Cache>=OnceLock::new();
 let time=time.validated()?;r.validate().map_err(crate::geometry::invalid)?;
 let cache=CACHE.get_or_init(Default::default);
 if let Some((_,_,m))=cache.lock().unwrap().iter().find(|(key,t,_)|key==r&&*t==time){return Ok(m.clone());}
 let m=r.mesh_at(time.seconds()).map_err(crate::geometry::invalid)?;let count=m.faces.len();
 let result=Arc::new(crate::geometry::Evaluated{lineage:vec![],mesh:Arc::new((m.vertices,m.faces)),normals:m.normals,uvs:Arc::new(m.uvs.into_iter().map(Some).collect()),regions:vec![crate::procedural_geometry::Region::Front;count],side_tint:[1.;3],center:[0.;2]});
 let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((r.clone(),time,result.clone()));Ok(result)
}
pub fn add(doc:&crate::document::Document,recipe:Recipe)->crate::Result<(crate::document::Document,String)>{
 crate::geometry::add_recipe(doc,crate::geometry::Geometry::WaterSurface(recipe))
}
