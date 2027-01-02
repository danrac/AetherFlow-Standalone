//! First-tier analytic fog evaluator for Volume to Mesh. Matches the authored
//! fog shader formula and native 24-Hz clock/grid; not an advection simulator.
//! CPU/GPU floating-point parity needs a native readback oracle before release.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Fog{pub seed:u32,pub grid:u8,pub tick:u32,pub evolution:f32,pub scale:f32,pub wind:f32,pub buoyancy:f32,pub shear:f32,pub swirl:f32,pub width:f32,pub source:f32}
fn mix(a:f32,b:f32,t:f32)->f32{a+(b-a)*t}
fn smooth(a:f32,b:f32,x:f32)->f32{let t=((x-a)/(b-a)).clamp(0.,1.);t*t*(3.-2.*t)}
fn hash(v:[i32;3],seed:u32)->f32{
 let mut n=(v[0] as u32).wrapping_mul(73856093)^(v[1] as u32).wrapping_mul(19349663)^(v[2] as u32).wrapping_mul(83492791)^seed.wrapping_mul(2654435761);
 n=(n^(n>>16)).wrapping_mul(2246822519);n=(n^(n>>13)).wrapping_mul(3266489917);n^=n>>16;(n&16777215)as f32/16777215.
}
fn noise(v:[f32;3],seed:u32)->f32{let b=v.map(|x|x.floor()as i32);let f=std::array::from_fn::<_,3,_>(|i|v[i]-b[i]as f32);let t=f.map(|x|x*x*(3.-2.*x));let h=|x,y,z|hash([b[0]+x,b[1]+y,b[2]+z],seed);
 let a=mix(h(0,0,0),h(1,0,0),t[0]);let c=mix(h(0,1,0),h(1,1,0),t[0]);let d=mix(h(0,0,1),h(1,0,1),t[0]);let e=mix(h(0,1,1),h(1,1,1),t[0]);mix(mix(a,c,t[1]),mix(d,e,t[1]),t[2])}
fn half_quantize(v:f32)->f32{
 if v<=0.{return 0.}
 // Binary16 normalized step, with nearest-even conversion and native
 // subnormal spacing. Fog is bounded to [0,3], so no overflow.
 let e=(v.log2().floor()as i32).max(-14);let step=2f32.powi(e-10);(v/step).round_ties_even()*step
}
impl Fog{
 pub fn native_dimensions(self)->Result<usize,&'static str>{
 if self.grid>2||self.tick>172800||self.seed>65535||!(0. ..=3.).contains(&self.evolution)||!(0.06..=0.8).contains(&self.scale)||!(-1. ..=1.).contains(&self.wind)||!(0. ..=3.).contains(&self.buoyancy)||!(0. ..=2.).contains(&self.shear)||!(0. ..=4.).contains(&self.swirl)||!(0.02..=0.45).contains(&self.width)||!(0. ..=2.).contains(&self.source){return Err("Invalid analytic fog controls");}Ok(32*(usize::from(self.grid)+1))
 }
 pub fn analytic(self,x:[f32;3])->f32{
 let time=self.tick as f32/24.*self.evolution;
 let q=[(x[0]-self.wind*time)/self.scale,(x[1]+self.buoyancy*time*0.02)/self.scale,x[2]/self.scale];
 let a=noise(q,self.seed);let b=noise(q.map(|v|v*2.01),self.seed+1);let c=noise(q.map(|v|v*4.03),self.seed+2);
 let f=mix(a,0.57*a+0.29*b+0.14*c,(self.shear*0.5).clamp(0.,1.));
 let broken=mix(1.,smooth(0.12,0.85,f),(self.swirl*0.25).clamp(0.,1.));
 let boundary=x.map(|v|v.min(1.-v));let edge=smooth(0.,0.02f32.max(self.width*0.5),boundary[0].min(boundary[1]).min(boundary[2]));
 (self.source*broken*edge).clamp(0.,3.)
 }
 pub fn native_grid(self)->Result<Grid,&'static str>{
 let n=self.native_dimensions()?;let mut density=Vec::with_capacity(n*n*n);for z in 0..n{for y in 0..n{for x in 0..n{density.push(half_quantize(self.analytic([x,y,z].map(|v|(v as f32+0.5)/n as f32))));}}}Ok(Grid{n,density})
 }
}
#[derive(Debug,Clone,PartialEq)]
pub struct Grid{pub n:usize,pub density:Vec<f32>}
impl Grid{
 // Mirror native normalized 3D texture sampling with clamp-to-edge,
 // evaluating real stored voxel centers rather than inventing geometry.
 pub fn sample(&self,q:[f32;3])->f32{
 if q.iter().any(|&v|!(0. ..=1.).contains(&v)){return 0.}
 let x=q.map(|v|v*self.n as f32-0.5);let b=x.map(|v|v.floor()as i32);let f=std::array::from_fn::<_,3,_>(|i|x[i]-b[i]as f32);
 let h=|i:i32,j:i32,k:i32|{let p=[b[0]+i,b[1]+j,b[2]+k].map(|v|v.clamp(0,self.n as i32-1)as usize);self.density[p[0]+self.n*(p[1]+self.n*p[2])]};
 mix(mix(mix(h(0,0,0),h(1,0,0),f[0]),mix(h(0,1,0),h(1,1,0),f[0]),f[1]),mix(mix(h(0,0,1),h(1,0,1),f[0]),mix(h(0,1,1),h(1,1,1),f[0]),f[1]),f[2])
 }
 pub fn resample(&self,n:usize)->Result<Vec<f32>,&'static str>{if !(2..=64).contains(&n){return Err("Mesh resolution out of bounds");}let mut v=Vec::with_capacity(n*n*n);for z in 0..n{for y in 0..n{for x in 0..n{v.push(self.sample([x,y,z].map(|v|v as f32/(n-1)as f32)));}}}Ok(v)}
}
#[cfg(test)]mod tests{use super::*;
 fn fog()->Fog{Fog{seed:37,grid:0,tick:0,evolution:1.,scale:0.22,wind:0.04,buoyancy:1.,shear:0.7,swirl:1.,width:0.075,source:0.65}}
 #[test]fn actual_fog_grid_clock_and_zero_source(){let f=fog();let a=f.native_grid().unwrap();assert_eq!(a.n,32);assert_eq!(a,f.native_grid().unwrap());assert!(a.density.iter().all(|v|(0. ..=0.65+0.001).contains(v)));assert!(a.density.iter().any(|&v|v>0.2));let mut b=f;b.tick=48;assert_ne!(a,b.native_grid().unwrap());b.source=0.;assert!(b.native_grid().unwrap().density.iter().all(|&v|v==0.));assert_eq!(a.sample([-0.001,0.5,0.5]),0.);let q=[(4.5/32.),(6.5/32.),(8.5/32.)];assert_eq!(a.sample(q),a.density[4+32*(6+32*8)]);}
 #[test]fn half_known(){assert_eq!(half_quantize(1.),1.);assert_eq!(half_quantize(1.+1./2048.),1.);assert_eq!(half_quantize(1.+3./2048.),1.+2./1024.);assert_eq!(half_quantize(2f32.powi(-24)),2f32.powi(-24));}
}
