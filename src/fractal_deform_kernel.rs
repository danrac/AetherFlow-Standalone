//! Clean-room prepared scalar displacement kernel. Topology and authored
//! sampling are independent of the amount/pose edit; no GPU or image atlas.
//! Each vertex is transformed once from the immutable source. Exact old f64
//! operation ordering is retained; parallel chunks are independent.
use crate::{fractal_deform::{Direction,Family,Settings},object_field::Field};
pub(crate) type V=[f64;3];
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|v|v*k)}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
#[derive(Clone,Copy,Debug,PartialEq)]pub(crate) struct Sample{pub value:f64,pub gradient:V}
#[derive(Clone,Copy,Debug,PartialEq)]pub(crate) struct VertexPose{pub position:V,pub jac:[[f64;3];3]}
pub(crate) fn sample_field(s:&Settings,p:V)->Sample{
 let mut amplitude=1.;let mut frequency=s.frequency;let mut total=0.;let mut value=0.;let mut grad=[0.;3];
 let count=if s.family==Family::Regular{1}else{s.octaves};
 for octave in 0..count{
  let field=Field{seed:(s.seed+u32::from(octave)*977)%65535,frequency:frequency as f32,..Default::default()};
  let sample=field.sample(p.map(|v|v as f32));
  let x=2.*f64::from(sample.value)-1.;let dx=mul(sample.gradient.map(f64::from),2.);
  let (v,g)=match s.family{Family::Regular|Family::Fbm=>(x,dx),Family::Ridged=>(1.-2.*x.abs(),mul(dx,-2.*x.signum())),Family::Billow=>(2.*x.abs()-1.,mul(dx,2.*x.signum()))};
  value+=amplitude*v;grad=add(grad,mul(g,amplitude));total+=amplitude;
  amplitude*=s.gain;frequency*=s.lacunarity;
 }
 Sample{value:value/total,gradient:mul(grad,total.recip())}
}
fn independent_workers(n:usize)->usize{
    // A small mesh stays serial; don't monopolize render workers for large
    // geometry. CPU ownership/lifetime is scoped to the native operation.
    if n<2048{1}else{std::thread::available_parallelism().map_or(1,|n|n.get()).min(4).min(n.div_ceil(2048))}
}
/// Raw scalar source may later be sampled from an actual numeric image;
/// this slice uses the exact existing native analytic object Field.
pub(crate) fn samples(points:&[V],center:V,radius:f64,s:&Settings,parallel:bool)->Vec<Sample>{
 let workers=if parallel{independent_workers(points.len())}else{1};
 let mut out=vec![Sample{value:0.,gradient:[0.;3]};points.len()];
 let chunk=|points:&[V],out:&mut[Sample]|for (&p,slot) in points.iter().zip(out){*slot=sample_field(s,mul(sub(p,center),radius.recip()));};
 if workers==1{chunk(points,&mut out)}else{
    let size=points.len().div_ceil(workers);
    std::thread::scope(|scope|for (src,dst) in points.chunks(size).zip(out.chunks_mut(size)){let run=&chunk;scope.spawn(move||run(src,dst));});
 }out
}
/// Pre-sampled scalar/gradient positions only. Existing caller keeps
/// original welded topology and performs actual shell validity proof.
pub(crate) fn poses(points:&[V],samples:&[Sample],center:V,radius:f64,amount:f64,direction:Direction,parallel:bool)->Result<Vec<VertexPose>,&'static str>{
 if points.len()!=samples.len(){return Err("Fractal Deform source/sample count mismatch")}
 let workers=if parallel{independent_workers(points.len())}else{1};
 let axis=match direction{Direction::Radial=>None,Direction::X=>Some([1.,0.,0.]),Direction::Y=>Some([0.,1.,0.]),Direction::Z=>Some([0.,0.,1.])};
 let mut out=vec![VertexPose{position:[0.;3],jac:[[0.;3];3]};points.len()];
 let run=|points:&[V],samples:&[Sample],out:&mut[VertexPose]|->Result<(),&'static str>{
  for ((&p,s),out) in points.iter().zip(samples).zip(out){
   let d=sub(p,center);let len=dot(d,d).sqrt();let value=s.value;let height=amount*value;let grad=mul(s.gradient,amount/radius);
   let u=match axis{Some(a)=>a,None=>{if len<=1e-9||amount.abs()>len*0.4{return Err("Radial Fractal Deform amount exceeds 40% of the shortest shell radius")}mul(d,len.recip())}};
   let basis:[[f64;3];3]=std::array::from_fn(|k|std::array::from_fn(|j|if k==j {1.} else {0.}));
   let cols:[V;3]=std::array::from_fn(|k|{let mut col=add(basis[k],mul(u,grad[k]));if axis.is_none(){col=add(col,mul(sub(basis[k],mul(u,u[k])),height/len));}col});
   if dot(cols[0],cross(cols[1],cols[2]))<=0.02{return Err("Fractal Deform would locally fold; reduce amount/frequency")}
   *out=VertexPose{position:add(p,mul(u,height)),jac:cols};
  }Ok(())
 };
 if workers==1{run(points,samples,&mut out)?}else{
  let size=points.len().div_ceil(workers);
  std::thread::scope(|scope|->Result<(),&'static str>{let mut jobs=Vec::new();for ((p,s),dst) in points.chunks(size).zip(samples.chunks(size)).zip(out.chunks_mut(size)){let f=&run;jobs.push(scope.spawn(move||f(p,s,dst)));}for job in jobs{job.join().map_err(|_|"Fractal Deform vertex worker panicked")??;}Ok(())})?;
 }
 Ok(out)
}
