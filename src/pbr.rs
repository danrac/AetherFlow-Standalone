//! GGX distribution, separable Smith masking and Schlick Fresnel; local BRDF only.
use crate::lighting::Surface;
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt().max(1e-12);
    v.map(|v| v / len)
}
/// Normal-incidence dielectric reflectance. This is the same F0 used by
/// direct and reflected PBR rays, not an additional material multiplier.
pub fn dielectric_f0(ior:f64)->f64 {((ior-1.)/(ior+1.)).powi(2)}
pub fn ior_from_dielectric_f0(f0:f64)->f64 {
    let root=f0.clamp(0.,0.25).sqrt();
    ((1.+root)/(1.-root)).clamp(1.,3.)
}
pub fn fresnel(s: &Surface, color: [f64; 3], cosine: f64) -> [f64; 3] {
    let dielectric = dielectric_f0(s.ior);
    std::array::from_fn(|i| {
        let f0 = dielectric * (1. - s.metallic) + color[i] * s.metallic;
        f0 + (1. - f0) * (1. - cosine.clamp(0., 1.)).powi(5)
    })
}
pub fn direct(
    s: &Surface,
    color: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    light: [f64; 3],
) -> [f64; 3] {
    let n = unit(normal);
    let v = unit(view);
    let l = unit(light);
    let nv = dot(n, v).max(0.);
    let nl = dot(n, l).max(0.);
    if nv <= 0. || nl <= 0. {
        return [0.; 3];
    }
    let h = unit(std::array::from_fn(|i| v[i] + l[i]));
    let nh = dot(n, h).max(0.);
    let vh = dot(v, h).max(0.);
    let a2 = s.roughness.max(0.08).powi(4);
    let d = a2 / (std::f64::consts::PI * (nh * nh * (a2 - 1.) + 1.).powi(2));
    let g = |x: f64| 2. * x / (x + (a2 + (1. - a2) * x * x).sqrt());
    let spec = d * g(nv) * g(nl) / (4. * nv * nl).max(1e-12);
    let f = fresnel(s, color, vh);
    std::array::from_fn(|i| {
        ((1. - f[i]) * (1. - s.metallic) * color[i] / std::f64::consts::PI + f[i] * spec) * nl
    })
}
pub fn indirect(
    s: &Surface,
    color: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    diffuse: [f64; 3],
    reflection: [f64; 3],
) -> [f64; 3] {
    let f = fresnel(s, color, dot(unit(normal), unit(view)).abs());
    std::array::from_fn(|i| {
        (1. - f[i]) * (1. - s.metallic) * color[i] * diffuse[i] + f[i] * reflection[i]
    })
}

fn cross(a:[f64;3],b:[f64;3])->[f64;3] {
    [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
}

/// A single reflection ray drawn from the isotropic GGX visible-normal
/// distribution. For separable Smith masking, BRDF * NoL / pdf simplifies to
/// F(VoH) * G1(NoL), bounded by unit energy for physically bounded F0.
/// This shares the local BRDF's roughness floor and Fresnel response.
pub(crate) fn sample_ggx_reflection(
    s:&Surface,color:[f64;3],normal:[f64;3],view:[f64;3],u1:f64,u2:f64
)->Option<([f64;3],[f64;3])> {
    let v=unit(view);
    let mut n=unit(normal);
    if dot(n,v)<0. { n=n.map(|x|-x); }
    let helper=if n[2].abs()>0.9 {[0.,1.,0.]}else{[0.,0.,1.]};
    let t=unit(cross(helper,n));let b=cross(n,t);
    let local=[dot(v,t),dot(v,b),dot(v,n).max(1e-8)];
    let alpha=s.roughness.max(0.08).powi(2);
    let vh=unit([alpha*local[0],alpha*local[1],local[2]]);
    let lensq=vh[0]*vh[0]+vh[1]*vh[1];
    let t1=if lensq>1e-12 {[-vh[1]/lensq.sqrt(),vh[0]/lensq.sqrt(),0.]}else{[1.,0.,0.]};
    let t2=cross(vh,t1);
    let r=u1.sqrt();let phi=std::f64::consts::TAU*u2;
    let a=r*phi.cos();let mut b2=r*phi.sin();
    let blend=0.5*(1.+vh[2]);
    b2=(1.-blend)*(1.-a*a).max(0.).sqrt()+blend*b2;
    let c=(1.-a*a-b2*b2).max(0.).sqrt();
    let nh:[f64;3]=std::array::from_fn(|i|a*t1[i]+b2*t2[i]+c*vh[i]);
    let local_h=unit([alpha*nh[0],alpha*nh[1],nh[2].max(0.)]);
    let h=unit(std::array::from_fn(|i|local_h[0]*t[i]+local_h[1]*b[i]+local_h[2]*n[i]));
    let voh=dot(v,h).max(0.);
    let l=unit(std::array::from_fn(|i|2.*voh*h[i]-v[i]));
    let nl=dot(n,l);
    if nl<=0. {return None;}
    let a2=alpha*alpha;
    let g1=2.*nl/(nl+(a2+(1.-a2)*nl*nl).sqrt());
    Some((l,fresnel(s,color.map(|c|c.clamp(0.,1.)),voh).map(|f|f*g1)))
}
pub(crate) fn ray_phase(point:[f64;3])->f64 {
    let cell=point.map(|v|v.floor() as i32 as u32);
    let mut h=cell[0].wrapping_mul(73856093)^cell[1].wrapping_mul(19349663)^cell[2].wrapping_mul(83492791);
    h^=h>>16;h=h.wrapping_mul(0x7feb352d);h^=h>>15;
    (h&0x00ffffff) as f64/16777216.
}

#[cfg(test)]
mod reflection_sampling_tests {
    use super::*;
    #[test]
    fn artist_reflectivity_is_exactly_the_existing_ior_control(){
        for ior in [1.,1.25,1.5,2.,2.5,3.] {
            let f0=dielectric_f0(ior);
            assert!((ior_from_dielectric_f0(f0)-ior).abs()<1e-12);
        }
        assert!((dielectric_f0(1.5)-0.04).abs()<1e-12);
    }
    #[test]
    fn visible_ggx_lobe_is_bounded_and_material_controls_spread_and_energy(){
        let estimate=|s:&Surface| {
            let mut energy=[0.;3];let mut radius=0.;
            for i in 0..4096 {
                if let Some((l,w))=sample_ggx_reflection(s,[0.83,0.7,0.52],[0.,0.,1.],[0.,0.,1.],
                    (i as f64+0.5)/4096.,(i as f64*0.61803398875).fract()) {
                    assert!(w.iter().all(|v|*v>=0. && *v<=1.0000001));
                    radius+=1.-l[2];
                    for j in 0..3 {energy[j]+=w[j]/4096.;}
                }
            }
            (radius/4096.,energy)
        };
        let metal=Surface{metallic:1.,roughness:0.08,..Default::default()};
        let rough=Surface{roughness:0.65,..metal.clone()};
        let dielectric=Surface{metallic:0.,ior:1.5,..rough.clone()};
        let glassier=Surface{ior:2.1,..dielectric.clone()};
        let a=estimate(&metal);let b=estimate(&rough);let c=estimate(&dielectric);let d=estimate(&glassier);
        eprintln!("GGX radius polished={} rough={}, metal energy={:?}, diel={:?}, higher IOR={:?}",a.0,b.0,b.1,c.1,d.1);
        assert!(b.0>a.0*10.);
        assert!(b.1[0]>c.1[0]*5.);
        assert!(d.1[0]>c.1[0]);
        let diffuse=indirect(&metal,[1.;3],[0.,0.,1.],[0.,0.,1.],[1.;3],[0.;3]);
        assert_eq!(diffuse,[0.;3]);
    }
}
