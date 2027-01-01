//! Independent scalar f64 witness for the default soft-linear, tiled Marble
//! field. Native GPU proof additionally covers all authored controls.
#[derive(Clone,Copy)]pub struct Params{
 pub cells:i32,pub frequency:f64,pub direction:f64,pub distortion:f64,pub width:f64,pub softness:f64,pub variation:f64,pub seed:u32,pub evolution:f64,
}
impl Default for Params{fn default()->Self{Self{cells:6,frequency:1.,direction:35.,distortion:1.45,width:0.2,softness:0.48,variation:0.6,seed:17,evolution:0.}}}
fn hash(x:i32,y:i32,z:i32,seed:u32)->f64{
 let mut h=seed^(x as u32).wrapping_mul(0x9e3779b1)^(y as u32).wrapping_mul(0x85ebca77)^(z as u32).wrapping_mul(0xc2b2ae3d);
 h=(h^(h>>16)).wrapping_mul(0x7feb352d);h=(h^(h>>15)).wrapping_mul(0x846ca68b);
 ((h^(h>>16))>>8)as f64/16777216.
}
fn smooth(a:f64,b:f64,x:f64)->f64{let t=((x-a)/(b-a)).clamp(0.,1.);t*t*(3.-2.*t)}
fn noise(x:f64,y:f64,z:f64,seed:u32,period:i32)->f64{
 let r=period as f64;let x=x.rem_euclid(r)+0.5;let y=y.rem_euclid(r)+0.5;let ix=x.floor()as i32;let iy=y.floor()as i32;let iz=z.floor()as i32;
 let w=|t:f64|[0.5*(1.-t)*(1.-t),0.5+(1.-t)*t,0.5*t*t];let a=w(x.fract());let b=w(y.fract());let f=z-iz as f64;
 let mut s=0.;for j in 0..3{for i in 0..3{let px=(ix+i as i32-1).rem_euclid(period);let py=(iy+j as i32-1).rem_euclid(period);
 s+=a[i]*b[j]*((1.-f)*hash(px,py,iz,seed)+f*hash(px,py,iz+1,seed));}}
 (0.5+(s-0.5)*1.4246753).clamp(0.,1.)-0.5
}
pub fn at(p:Params,uv:[f64;2])->f64{
 let (s,c)=p.direction.to_radians().sin_cos();let normal=[-s,c];let mut harmonic=normal.map(|v|(v*p.frequency*p.cells as f64).round());
 if harmonic==[0.;2]{let axis=if normal[0].abs()>normal[1].abs(){0}else{1};harmonic[axis]=normal[axis].signum();}
 let mut phase=uv[0].rem_euclid(1.)*harmonic[0]+uv[1].rem_euclid(1.)*harmonic[1];
 let(mut warp,mut mineral,mut sum,mut depth,mut amp)=(0.,0.,0.,1.,1.);
 for i in 0..6{let period=(p.cells as f64/depth as f64).round().clamp(1.,4096.)as i32;let q=uv.map(|v|v*period as f64);let z=p.evolution+i as f64*7.31;
 warp+=amp*noise(q[0],q[1],z,p.seed+i,period);mineral+=amp*noise(q[0]+13.7,q[1]+9.3,z+3.1,(p.seed+i)^170,period);
 sum+=amp;depth*=0.56;amp*=0.7;}
 warp/=sum;mineral/=sum;
 phase+=hash(7,12,0,p.seed)+warp*p.distortion*3.5;
 let dis=((phase+0.5).rem_euclid(1.)-0.5).abs()*2.;
 let span=(p.width*(1.+2.2*mineral*p.variation)).clamp(0.005,0.9);let trans=(span*p.softness).max(0.001);
 let principal=smooth(span-trans,span,dis);
 let sat_dis=((phase+0.75+mineral*0.4).rem_euclid(1.)-0.5).abs()*2.;
 let sat=(1.-smooth(span*0.08,span*0.35,sat_dis))*smooth(-0.16,0.15,mineral)*p.variation*0.36;
 let body=(1.-p.variation*(0.12-mineral*0.18)).clamp(0.,1.);
 (principal*body*(1.-sat)).clamp(0.,1.)
}
pub fn sample(p:Params,n:usize)->Vec<f64>{(0..n*n).map(|i|at(p,[((i%n)as f64+0.5)/n as f64,((i/n)as f64+0.5)/n as f64])).collect()}
#[test]fn marble_fixed_seed_has_pale_body_and_dark_veins(){
 let p=Params::default();let a=sample(p,128);assert_eq!(a,sample(p,128));
 let dark=a.iter().filter(|&&v|v<0.15).count();let pale=a.iter().filter(|&&v|v>0.80).count();
 assert!(dark>600&&dark<6500&&pale>5000,"dark {dark} pale {pale}");
 assert_ne!(a,sample(Params{seed:18,..p},128));assert_ne!(a,sample(Params{evolution:0.3,..p},128));
}
#[test]fn marble_seam_and_independent_controls(){
 let p=Params::default();for y in 0..37{for x in 0..31{let uv=[x as f64/31.,y as f64/37.];let a=at(p,uv);assert!((a-at(p,[uv[0]+1.,uv[1]])).abs()<1e-8);assert!((a-at(p,[uv[0],uv[1]-1.])).abs()<1e-8);}}
 let a=sample(Params{variation:0.,..p},128);let wide=sample(Params{variation:0.,width:0.4,..p},128);assert!(wide.iter().zip(&a).all(|(w,a)|*w<=a+1e-8));
 let straight=sample(Params{distortion:0.,variation:0.,..p},128);assert_ne!(straight,a);
 let sharp=sample(Params{variation:0.,softness:0.,..p},128);let soft=sample(Params{variation:0.,softness:1.,..p},128);assert!(sharp.iter().zip(&soft).all(|(s,t)|s<=&(t+1e-8)));
}
