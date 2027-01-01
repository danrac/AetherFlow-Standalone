//! Prepared split-normal incidence for closed displaced meshes. Independent
//! fan gathers retain the original face/corner accumulation order exactly;
//! topology identity, not position proximity, defines the smoothing boundary.
use std::collections::BTreeMap;
pub(crate) type V=[f64;3];
#[derive(Debug)]
pub(crate) struct Fans{corner_fans:Vec<[usize;3]>,offsets:Vec<usize>,incident:Vec<usize>}
fn normalize(a:V)->V{let l=a.into_iter().zip(a).map(|(x,y)|x*y).sum::<f64>().sqrt();if l>1e-12{a.map(|x|x/l)}else{[0.;3]}}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn chunks<T:Send,F:Fn(usize,&mut T)+Sync>(out:&mut[T],parallel:bool,fill:F){
 let n=out.len();let jobs=if parallel&&n>=2048{std::thread::available_parallelism().map_or(1,|v|v.get()).min(4)}else{1};
 if jobs<=1{for(i,p)in out.iter_mut().enumerate(){fill(i,p)}return}
 let stride=n.div_ceil(jobs);std::thread::scope(|scope|{for(c,part)in out.chunks_mut(stride).enumerate(){let fill=&fill;scope.spawn(move||{for(i,p)in part.iter_mut().enumerate(){fill(c*stride+i,p)}});}});
}
impl Fans{
 pub(crate) fn new(faces:&[[usize;3]],groups:&[u8])->Self{
  assert_eq!(faces.len(),groups.len());let mut ids=BTreeMap::new();let mut lists=Vec::<Vec<usize>>::new();let mut corner_fans=Vec::with_capacity(faces.len());
  for(i,(f,&g))in faces.iter().zip(groups).enumerate(){corner_fans.push(f.map(|v|{let id=*ids.entry((v,g)).or_insert_with(||{let k=lists.len();lists.push(Vec::new());k});lists[id].push(i);id}));}
  let mut offsets=Vec::with_capacity(lists.len()+1);let mut incident=Vec::with_capacity(faces.len()*3);offsets.push(0);
  for l in lists{incident.extend(l);offsets.push(incident.len())}Self{corner_fans,offsets,incident}
 }
 pub(crate) fn bytes(&self)->usize{self.corner_fans.capacity()*std::mem::size_of::<[usize;3]>()+(self.offsets.capacity()+self.incident.capacity())*std::mem::size_of::<usize>()}
 pub(crate) fn face_vectors(faces:&[[usize;3]],vertices:&[V],parallel:bool)->Vec<V>{
  let mut normals=vec![[0.;3];faces.len()];chunks(&mut normals,parallel,|i,n|{let[a,b,c]=faces[i].map(|v|vertices[v]);*n=cross(sub(b,a),sub(c,a))});normals
 }
 pub(crate) fn gather(&self,normals:&[V],parallel:bool)->Vec<[V;3]>{
  assert_eq!(normals.len(),self.corner_fans.len());let mut fans=vec![[0.;3];self.offsets.len()-1];
  chunks(&mut fans,parallel,|i,out|{let mut sum=[0.;3];for &j in &self.incident[self.offsets[i]..self.offsets[i+1]]{for k in 0..3{sum[k]+=normals[j][k];}}*out=normalize(sum)});
  let mut corners=vec![[[0.;3];3];self.corner_fans.len()];chunks(&mut corners,parallel,|i,out|*out=self.corner_fans[i].map(|v|fans[v]));corners
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn reference(faces:&[[usize;3]],groups:&[u8],normals:&[V])->Vec<[V;3]>{
  let mut sums=BTreeMap::<(usize,u8),V>::new();for((f,&g),n)in faces.iter().zip(groups).zip(normals){for &i in f{let q=sums.entry((i,g)).or_insert([0.;3]);for k in 0..3{q[k]+=n[k];}}}
  faces.iter().zip(groups).map(|(f,&g)|f.map(|i|normalize(sums[&(i,g)]))).collect()
 }
 #[test]fn exact_split_normals_parallel_and_legacy(){let n=64;let vertices=(0..=n*n).map(|i|{let x=(i%n)as f64;let y=(i/n)as f64;[x,y,(x*0.2).sin()*(y*0.4).cos()]}).collect::<Vec<_>>();
 let faces=(0..n*(n-1)).filter(|i|i%n<n-1).flat_map(|i|[[i,i+1,i+n],[i+1,i+n+1,i+n]]).collect::<Vec<_>>();let groups=faces.iter().map(|f|u8::from((f[0]%n)<n/2)).collect::<Vec<_>>();let plan=Fans::new(&faces,&groups);
 let a=Fans::face_vectors(&faces,&vertices,false);let b=Fans::face_vectors(&faces,&vertices,true);assert_eq!(a,b);let r=reference(&faces,&groups,&a);assert_eq!(r,plan.gather(&a,false));assert_eq!(r,plan.gather(&b,true));assert!(plan.bytes()>0);}
}
