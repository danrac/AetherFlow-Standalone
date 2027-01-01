// Independent f32 CPU reference for the bounded stock GPU Pitting family.
// Coordinates are in jitter lattice cells; native shader host maps pixels.
pub const DEFAULT:[f32;8]=[0.52,0.26,0.60,0.55,0.45,0.45,0.65,0.20];
fn hash(site:[i32;2],salt:i32,seed:u32,period:i32)->f32{
 let [x,y]=if period>0{site.map(|v|v.rem_euclid(period))}else{site};
 let mut h=seed^(x as u32).wrapping_mul(0x9e3779b1)^(y as u32).wrapping_mul(0x85ebca77)^(salt as u32).wrapping_mul(0xc2b2ae3d);
 h=(h^(h>>16)).wrapping_mul(0x7feb352d);h=(h^(h>>15)).wrapping_mul(0x846ca68b);((h^(h>>16))>>8)as f32/16777216.
}
pub fn pitting(mut q:[f32;2],seed:u32,period:i32,phase:f32,params:[f32;8])->f32{
 let [density,size,size_var,shape_var,rough,softness,softness_var,depth_var]=params;
 if density<=0.{return 1.}
 if period>0{q=q.map(|v|v-(v/period as f32).floor()*period as f32);}
 let base=q.map(|v|v.floor() as i32);let mut height=1.0f32;
 for y in -1..=1{for x in -1..=1{
  let site=[base[0]+x,base[1]+y];let h=|salt|hash(site,salt,seed,period);
  if h(0)>=density{continue;}
  let center=[site[0] as f32+h(1)*0.84+0.08,site[1] as f32+h(2)*0.84+0.08];
  let delta=[q[0]-center[0],q[1]-center[1]];let radius=(size*(1.+(h(3)-0.5)*size_var)).clamp(0.025,0.43);let aspect=1.+0.5*shape_var*h(4);
  if delta[0]*delta[0]+delta[1]*delta[1]>radius*radius*aspect*aspect*1.5625{continue;}
  let (sin,cos)=(h(5)*std::f32::consts::TAU).sin_cos();
  let v=[(cos*delta[0]+sin*delta[1])/aspect,(cos*delta[1]-sin*delta[0])*aspect];
  let angle=if v==[0.,0.]{0.}else{v[1].atan2(v[0])};
  let rim=1.+rough*(0.12*(3.*angle+h(6)*std::f32::consts::TAU+phase).sin()+0.08*(5.*angle+h(7)*std::f32::consts::TAU-phase).sin()+0.05*(9.*angle+h(8)*std::f32::consts::TAU+phase).sin());
  let r=(v[0]*v[0]+v[1]*v[1]).sqrt()/(radius*rim);if r>=1.{continue;}
  let falloff=(softness+(h(9)-0.5)*softness_var).clamp(0.015,1.);let core=depth_var*h(10);
  let t=((r-(1.-falloff))/falloff).clamp(0.,1.);let k=t*t*(3.-2.*t);
  height=height.min(core+(1.-core)*k);
 }}
 height
}
pub fn sample(params:[f32;8],seed:u32,phase:f32,side:usize)->Vec<f32>{(0..side*side).map(|i|pitting([((i%side)as f32+0.5)/side as f32*16.,((i/side)as f32+0.5)/side as f32*16.],seed,16,phase,params)).collect()}
#[test]
fn deterministic_sparse_background_and_controls_change_only_intended_profile(){
 let a=sample(DEFAULT,17,0.,256);assert_eq!(a,sample(DEFAULT,17,0.,256));assert_ne!(a,sample(DEFAULT,18,0.,256));
 assert!(a.iter().all(|&v|v.is_finite()&&(0. ..=1.).contains(&v)));
 let white=a.iter().filter(|&&v|v==1.).count();let dark=a.iter().filter(|&&v|v<0.25).count();let gradients=a.iter().filter(|&&v|v>0.25&&v<0.98).count();
 assert!(white>a.len()*3/4&&white<a.len()*98/100,"white {white}");assert!(dark>500&&gradients>500,"dark {dark} gradient {gradients}");
 let mut p=DEFAULT;p[0]=0.;assert!(sample(p,17,0.,256).iter().all(|&v|v==1.));p[0]=1.;let b=sample(p,17,0.,256);assert!(a.iter().zip(&b).all(|(a,b)|b<=a));assert!(b.iter().filter(|&&v|v<1.).count()>a.len()/6);
 let mut p=DEFAULT;p[1]=0.4;assert!(a.iter().zip(sample(p,17,0.,256)).all(|(a,b)|b<=*a+0.000001));
 let mut p=DEFAULT;p[4]=0.;assert_ne!(sample(p,17,0.,256),a);
 let mut p=DEFAULT;p[5]=0.;p[6]=0.;let sharp=sample(p,17,0.,256);p[5]=1.;let soft=sample(p,17,0.,256);
 assert!(sharp.iter().zip(soft).all(|(s,t)|*s<=t+0.000001));assert_ne!(sample(DEFAULT,17,0.4,256),a);
 eprintln!("Pitting 256² reference: white {white}, deep {dark}, graded {gradients}");
}
#[test]
fn tiling_stencil_and_extremes_are_periodic_and_finite(){
 for seed in [0,17,9999]{for period in [1,5,16]{for i in 0..128{
  let q=[(i%16) as f32/16.*period as f32,(i/16)as f32/8.*period as f32];let p=[1.,0.43,1.,1.,1.,0.,1.,1.];
  let a=pitting(q,seed,period,1.2,p);let b=pitting([q[0]+period as f32,q[1]-period as f32],seed,period,1.2,p);assert!(a.is_finite()&&(a-b).abs()<0.00001,"{q:?} {a} {b}");
 }}}
}
