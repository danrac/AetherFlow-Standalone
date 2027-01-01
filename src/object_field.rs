//! One seam-free analytic 3D field; source-normalized object coordinates.
//! CPU reference uses f32 like WGSL. The same scalar drives material
//! variation and (in a later topology-aware caller) actual displacement.
use serde::{Deserialize, Serialize};
use crate::{error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct Field {
    pub seed: u32,
    /// Lattice cells per unit of centered source coordinate (radius=1).
    pub frequency: f32,
    /// Linear RGB multiplier varies from 1-contrast to 1+contrast.
    pub color_contrast: f32,
    /// Signed additive variation about authored roughness, clamped 0..1.
    pub roughness_contrast: f32,
    /// Signed apparent height in world scene-pixels, for shading only.
    pub bump: f32,
    /// Peak-to-peak actual displacement in world scene pixels. Zero leaves
    /// the exact original mesh; geometry consumes value-0.5 on welded nodes.
    #[serde(default,skip_serializing_if="is_zero")]
    pub displacement: f64,
}
fn is_zero(x:&f64)->bool{*x==0.}
impl Default for Field {
    fn default() -> Self {
        Self {seed: 0,frequency: 8.,color_contrast: 0.25,roughness_contrast: 0.2,bump: 1.,displacement:0.}
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample { pub value: f32, pub gradient: [f32;3] }

impl Field {
    pub fn validate(&self) -> Result<()> {
        if self.seed>65534 || !(0.125..=64.).contains(&self.frequency)
            || !(0. ..=1.).contains(&self.color_contrast)
            || !(0. ..=1.).contains(&self.roughness_contrast)
            || !(-20. ..=20.).contains(&self.bump) || !(-100. ..=100.).contains(&self.displacement) {
            return Err(error("INVALID_VALUE","objectField","Seed 0..65534, frequency .125..64, color/roughness contrasts 0..1, bump ±20, displacement ±100 scene pixels required"));
        }
        Ok(())
    }
    // Marker is an exactly representable negative float, never an atlas address.
    pub(crate) fn unpack(marker:f32,p:[f32;4])->Option<Self>{
        if !(-65535. ..=-1.).contains(&marker)||marker.fract()!=0.{return None;}
        let field=Self{seed:(-marker-1.) as u32,frequency:p[0],color_contrast:p[1],roughness_contrast:p[2],bump:p[3],displacement:0.};
        field.validate().ok().map(|_|field)
    }
    pub fn marker(&self) -> f32 { -(self.seed as f32+1.) }
    pub fn params(&self) -> [f32;4] { [self.frequency,self.color_contrast,self.roughness_contrast,self.bump] }
    pub fn value(&self,p:[f32;3])->f32{self.sample_impl::<false>(p).value}
    pub fn sample(&self,p:[f32;3])->Sample{self.sample_impl::<true>(p)}
    fn sample_impl<const GRADIENT:bool>(&self, p:[f32;3]) -> Sample {
        let q=p.map(|x|x*self.frequency);
        let cell=q.map(|x|x.floor() as i32);
        let f=std::array::from_fn::<_,3,_>(|i|q[i]-cell[i] as f32);
        let smooth=f.map(|x|x*x*(3.-2.*x));
        let deriv=f.map(|x|6.*x*(1.-x)*self.frequency);
        let mut value=0.; let mut gradient=[0.;3];
        for mask in 0..8 {
            let high=std::array::from_fn::<_,3,_>(|i|(mask&(1<<i))!=0);
            let c=std::array::from_fn(|i|cell[i]+i32::from(high[i]));
            let h=lattice(c,self.seed);
            let w=std::array::from_fn::<_,3,_>(|i|if high[i]{smooth[i]}else{1.-smooth[i]});
            value+=h*w[0]*w[1]*w[2];
            if GRADIENT{for i in 0..3 {
                let d=if high[i]{deriv[i]}else{-deriv[i]};
                gradient[i]+=h*d*w[(i+1)%3]*w[(i+2)%3];
            }}
        }
        Sample {value,gradient}
    }
    pub fn multiplier(&self, s:Sample) -> f64 { (1.+(2.*s.value-1.)*self.color_contrast) as f64 }
    pub fn roughness(&self, base:f64,s:Sample)->f64 { (base+(2.*s.value-1.) as f64*self.roughness_contrast as f64).clamp(0.,1.) }
    pub fn signed_height(&self,p:[f32;3])->f32{2.*self.value(p)-1.}
    /// Convert source gradient into a world-surface tangent covector using
    /// the triangle metric (not a normal matrix shortcut). This works
    /// under nonuniform scale, rotation, parent affine and mirrored axes.
    pub fn perturb(&self,n:[f64;3],world:[[f64;3];3],local:[[f32;3];3],s:Sample)->[f64;3]{
        let e=|i:usize| std::array::from_fn::<_,3,_>(|k|world[i][k]-world[0][k]);
        let (a,b)=(e(1),e(2));
        let dot=|x:[f64;3],y:[f64;3]|x.iter().zip(y).map(|(p,q)|p*q).sum::<f64>();
        let (aa,ab,bb)=(dot(a,a),dot(a,b),dot(b,b));
        let det=aa*bb-ab*ab;
        let unit=|x:[f64;3]| {let m=dot(x,x).sqrt().max(1e-12);x.map(|v|v/m)};
        let n=unit(n);
        if det<=1e-12 || self.bump==0. { return n; }
        let d=|i:usize| (0..3).map(|k|((local[i][k]-local[0][k])*s.gradient[k]) as f64).sum::<f64>();
        let da=d(1);let db=d(2);
        let u=(da*bb-db*ab)/det; let v=(db*aa-da*ab)/det;
        let g=std::array::from_fn(|i|u*a[i]+v*b[i]);
        let normal_component=dot(g,n);
        unit(std::array::from_fn(|i|n[i]-2.*self.bump as f64*(g[i]-n[i]*normal_component)))
    }
}
fn lattice(cell:[i32;3],seed:u32)->f32{
    let mut h=seed ^ (cell[0] as u32).wrapping_mul(0x9e3779b9) ^ (cell[1] as u32).wrapping_mul(0x85ebca6b) ^ (cell[2] as u32).wrapping_mul(0xc2b2ae35);
    h ^= h>>16; h=h.wrapping_mul(0x7feb352d);h^=h>>15;h=h.wrapping_mul(0x846ca68b);h^=h>>16;
    ((h>>8) as f32) * (1./16777215.)
}
pub fn normalized(p:[f32;3],center:[f64;3],radius:f64)->[f32;3]{
    std::array::from_fn(|i|((p[i] as f64-center[i])/radius) as f32)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn derivative_matches_centered_finite_difference_and_is_continuous(){
        let field=Field::default(); field.validate().unwrap();
        for p in [[0.17,-0.28,0.34],[-0.00001,0.25,-0.125],[0.,0.,0.]]{
            let s=field.sample(p);
            assert_eq!(field.value(p).to_bits(),s.value.to_bits());
            assert!((0. ..=1.).contains(&s.value));
            for i in 0..3{
                let mut a=p;let mut b=p;a[i]-=1e-4;b[i]+=1e-4;
                let d=(field.sample(b).value-field.sample(a).value)/2e-4;
                assert!((d-s.gradient[i]).abs()<0.06,"axis {i}: {d} vs {}",s.gradient[i]);
            }
        }
    }
    #[test] fn source_is_not_world_and_nonuniform_bump_is_finite(){
        let f=Field::default();let p=[0.17,-0.28,0.34];let s=f.sample(p);
        assert_ne!(s.value,f.sample([p[0],p[1],p[2]+0.1]).value);
        let a=f.perturb([0.,0.,1.],[[0.,0.,0.],[4.,0.,0.],[0.,8.,0.]],[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],s);
        assert!(a.iter().all(|v|v.is_finite()));
        assert!((a.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-12);
        let b=f.perturb([0.,0.,1.],[[100.,50.,3.],[104.,50.,3.],[100.,58.,3.]],[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],s);
        assert_eq!(a,b);
    }
}
