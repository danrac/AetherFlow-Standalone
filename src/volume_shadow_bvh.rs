//! Conservative stackless blocker broad phase for native volume rays.
//! Geometry is the actual evaluated native opaque caster list. Bound padding
//! only visits extra candidates; exact Möller–Trumbore predicate is unchanged.
pub const MAX_TRIANGLES:usize=32768;
pub struct Packed{pub nodes:usize,pub values:Vec<f64>}
type Triangle=[[f64;3];3];
pub fn pack(tris:&[Triangle])->Result<Packed,&'static str>{
 if tris.len()>MAX_TRIANGLES{return Err("Too many native volume blocker triangles (32768)");}
 if tris.is_empty(){return Ok(Packed{nodes:0,values:Vec::new()});}
 let vertices:Vec<[[f32;3];3]>=tris.iter().map(|t|t.map(|p|p.map(|v|v as f32))).collect();
 if vertices.iter().flatten().flatten().any(|v|!v.is_finite()||v.abs()>1.0e9){return Err("Nonfinite or out-of-domain native volume blocker");}
 fn emit(v:&[[[f32;3];3]],ids:&mut[usize],first:usize,nodes:&mut Vec<[f64;12]>){
  let(mut lo,mut hi)=([f32::INFINITY;3],[f32::NEG_INFINITY;3]);
  for &id in ids.iter(){for p in v[id]{for k in 0..3{lo[k]=lo[k].min(p[k]);hi[k]=hi[k].max(p[k]);}}}
  for k in 0..3{let pad=lo[k].abs().max(hi[k].abs())*1e-6+1e-4;lo[k]-=pad;hi[k]+=pad;}
  let at=nodes.len();nodes.push([0.;12]);let mut count=ids.len();
  if count>8{let axis=(0..3).max_by(|&a,&b|(hi[a]-lo[a]).total_cmp(&(hi[b]-lo[b]))).unwrap();
   let centroid=|i:usize|v[i].iter().map(|p|f64::from(p[axis])).sum::<f64>();
   ids.sort_by(|&a,&b|centroid(a).total_cmp(&centroid(b)).then(a.cmp(&b)));let n=count/2;let(l,r)=ids.split_at_mut(n);emit(v,l,first,nodes);emit(v,r,first+n,nodes);count=0;
  }
  let mut n=[0.;12];for k in 0..3{n[k]=f64::from(lo[k]);n[k+4]=f64::from(hi[k]);}n[3]=nodes.len()as f64;n[7]=first as f64;n[8]=count as f64;nodes[at]=n;
 }
 let mut order:Vec<_>=(0..tris.len()).collect();let mut nodes=Vec::new();emit(&vertices,&mut order,0,&mut nodes);
 let count=nodes.len();let mut values:Vec<_>=nodes.into_iter().flatten().collect();for i in order{for p in vertices[i]{values.extend(p.map(f64::from));values.push(0.);}}
 Ok(Packed{nodes:count,values})
}
#[cfg(test)]mod tests{use super::*;
 type P=[f32;3];
 fn sub(a:P,b:P)->P{std::array::from_fn(|i|a[i]-b[i])}
 fn dot(a:P,b:P)->f32{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
 fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
 fn nearest(t:[P;3],eye:P,ray:P,hit:f32)->f32{
  let e=sub(t[1],t[0]);let f=sub(t[2],t[0]);let h=cross(ray,f);let det=dot(e,h);if det.abs()<0.00001{return hit;}
  let s=sub(eye,t[0]);let u=dot(s,h)/det;let q=cross(s,e);let v=dot(ray,q)/det;let d=dot(f,q)/det;
  if u>=0.&&v>=0.&&u+v<=1.&&d>0.&&d<hit{d}else{hit}
 }
 fn traverse(p:&Packed,eye:P,ray:P,mut hit:f32)->f32{
  let mut node=0;while node<p.nodes{let r=&p.values[node*12..node*12+12];
   let mut enter=0.0f32;let mut exit=hit;let mut missed=false;
   for i in 0..3{let lo=r[i]as f32;let hi=r[4+i]as f32;
    if ray[i]==0.{if eye[i]<lo||eye[i]>hi{missed=true;break;}}
    else{let a=(lo-eye[i])/ray[i];let b=(hi-eye[i])/ray[i];enter=enter.max(a.min(b));exit=exit.min(a.max(b));}}
   if missed||enter>exit {node=r[3]as usize;continue;}
   for i in r[7]as usize..r[7]as usize+r[8]as usize{
    let o=(p.nodes+i)*12;let t=std::array::from_fn(|k|std::array::from_fn(|j|p.values[o+k*4+j]as f32));hit=nearest(t,eye,ray,hit);
   }node+=1;
  }hit
 }
 #[test]fn stackless_native_bvh_nearest_matches_original_predicate(){
  let tris:Vec<Triangle>=(0..513).map(|i|{let x=(i%29)as f64;let y=(i/29)as f64;let z=(i%4)as f64+1.;[[x,y,z],[x+0.97,y,z],[x,y+0.97,z]]}).collect();
  let p=pack(&tris).unwrap();
  for i in 0..777{
   let eye=[(i%29)as f32+0.21,(i/29%18)as f32+0.18,-1.];
   let ray=if i%3==0{[0.,0.,1.]}else{[0.03*((i%5)as f32-2.),0.02*((i%7)as f32-3.),1.]};
   let direct=tris.iter().fold(100.,|hit,t|nearest(t.map(|p|p.map(|v|v as f32)),eye,ray,hit));
   assert_eq!(direct.to_bits(),traverse(&p,eye,ray,100.).to_bits());
  }
  assert!(pack(&[[[1.0e38,0.,0.];3]]).is_err());
 }
 #[test]fn bounded_actual_packet_contains_every_triangle_and_escape(){
  let tris:Vec<_>=(0..513).map(|i|{let x=i as f64;[[x,0.,1.],[x+0.3,0.,1.],[x,0.3,1.]]}).collect();
  let p=pack(&tris).unwrap();assert!(p.nodes>1);assert_eq!(p.values[3],p.nodes as f64);assert_eq!(p.values.len(),(p.nodes+tris.len())*12);
  let mut ids:Vec<_>=p.values[p.nodes*12..].chunks_exact(12).map(|t|t[0]as usize).collect();ids.sort_unstable();assert_eq!(ids,(0..513).collect::<Vec<_>>());
  assert!(pack(&[[[f64::NAN,0.,0.];3]]).is_err());assert_eq!(pack(&[]).unwrap().nodes,0);
 }
}
