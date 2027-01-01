//! Water caustic receiver packet extension. Each chart comes from an actual
//! opaque native packed ray triangle pair; one nearest hit can deposit into
//! exactly one chart. Reuses the existing water auxiliary buffer (header word
//! 3 previously reserved) rather than an additional storage binding.
type V=[f64;3];
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn dot(a:V,b:V)->f64{(0..3).map(|i|a[i]*b[i]).sum()}fn mul(a:V,b:f64)->V{a.map(|v|v*b)}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:V)->f64{dot(a,a).sqrt()}fn unit(a:V)->Option<V>{let l=len(a);(l.is_finite()&&l>1e-10).then(||mul(a,l.recip()))}
const RAY_WORDS:usize=40;pub const MAX_CHARTS:usize=7;pub const CHART_WORDS:usize=20;
#[derive(Clone,Copy,Debug)]pub struct FacePair{pub records:[u32;2],pub outward:V}
#[derive(Clone,Copy,Debug,PartialEq)]pub struct Chart{pub records:[u32;2],pub origin:V,pub u:V,pub v:V,pub outward:V,pub area:f64}
#[derive(Clone,Debug)]pub struct Atlas{pub charts:Vec<Chart>,pub side:u32,pub logical_sides:Vec<u32>}
fn point(w:&[u32],p:usize)->Option<V>{let a=std::array::from_fn(|i|f32::from_bits(w[p+i])as f64);a.iter().all(|v|v.is_finite()).then_some(a)}
fn corners(w:&[u32],p:usize)->Option<[V;3]>{Some([point(w,p)?,point(w,p+4)?,point(w,p+8)?])}
fn chart(a:[V;3],b:[V;3],outward:V,records:[u32;2])->Option<Chart>{
 let mut vertices=a.to_vec();for p in b{if !vertices.contains(&p){vertices.push(p);}}
 if vertices.len()!=4||a.iter().filter(|p|b.contains(p)).count()!=2{return None;}
 let n=unit(cross(sub(a[1],a[0]),sub(a[2],a[0])))?;
 let nb=unit(cross(sub(b[1],b[0]),sub(b[2],b[0])))?;let out=unit(outward)?;
 if dot(n,nb)<0.99999||dot(n,out).abs()<0.99999{return None;}
 for o in vertices.iter().copied(){let others:Vec<V>=vertices.iter().copied().filter(|&p|p!=o).collect();
  for i in 0..3{for j in i+1..3{let mut u=sub(others[i],o);let mut v=sub(others[j],o);let ul=len(u);let vl=len(v);
   if ul<=1e-3||vl<=1e-3||dot(u,v).abs()>1e-6*ul*vl{continue;}
   if len(sub(others[3-i-j],add(o,add(u,v))))>1e-5*ul.max(vl){continue;}
   let area=len(cross(u,v));if !(1e-5..=1e12).contains(&area){continue;}
   if dot(cross(u,v),out)<0.{std::mem::swap(&mut u,&mut v);}
   return Some(Chart{records,origin:o,u,v,outward:out,area});
  }}
 }None
}
impl Atlas{
 /// Validate only actual packed ray records. Outward hint must come from
 /// a certified native object face (e.g. closed cube center to face); never
 /// infer orientation from the incident emitter for grazing side receivers.
 pub fn from_native_packet(words:&[u32],pairs:&[FacePair],side:u32)->Result<Self,&'static str>{
  let fail="Unsupported native caustic receiver chart set";
  if pairs.is_empty()||pairs.len()>MAX_CHARTS||![128,256].contains(&side){return Err(fail);}
  let tri=*words.get(3).ok_or(fail)?as usize;let section=*words.get(tri.checked_add(3).ok_or(fail)?).ok_or(fail)?as usize;
  if section==0{return Err(fail);}
  let count=*words.get(section).ok_or(fail)?as usize;if count==0||count>65535{return Err(fail);}
  let first=section.checked_add(4).ok_or(fail)?;let end=first.checked_add(count.checked_mul(RAY_WORDS).ok_or(fail)?).ok_or(fail)?;
  if end>words.len(){return Err(fail);}
  let mut used=std::collections::BTreeSet::new();let mut charts=Vec::new();
  for p in pairs{let [a,b]=p.records.map(|r|r as usize);
   for r in [a,b]{if r<first||r>=end||(r-first)%RAY_WORDS!=0||f32::from_bits(words[r+27])!=0.||!used.insert(r){return Err(fail);}}
   let c=chart(corners(words,a).ok_or(fail)?,corners(words,b).ok_or(fail)?,p.outward,p.records).ok_or(fail)?;
   charts.push(c);
  }let logical_sides=vec![side;charts.len()];Ok(Self{charts,side,logical_sides})
 }
 /// Photon estimator bandwidth is based on actual certified chart world size
 /// and the finite physical emitter cell area. Maintain every emitted ray;
 /// avoid overspecifying texture cells far below the photon spacing.
 pub fn adaptive_bandwidth(&mut self,emitter_area:f64,grid:u32)->Result<(),&'static str>{
  if !emitter_area.is_finite()||emitter_area<=0.||grid==0{return Err("Invalid emitter sampling footprint");}
  let spacing=emitter_area.sqrt()/f64::from(grid);
  self.logical_sides=self.charts.iter().map(|c|{
   // Target ~1.5 photon cell footprints per chart sample, bounded by
   // the authored chart cap. A small face never receives a sparse 128² grid.
   (len(c.u).min(len(c.v))/(1.5*spacing)).floor().clamp(4.,f64::from(self.side)) as u32
  }).collect();Ok(())
 }
 pub fn flux_words(&self)->usize{self.charts.len()*self.side as usize*self.side as usize}
 pub fn lookup(&self,record:u32)->Option<usize>{self.charts.iter().position(|c|c.records.contains(&record))}
 /// Append bounded chart table to actual open-water BVH buffer. Header 3
 /// remains zero in every original single-chart packet.
 pub fn append_to_water_words(&self,words:&mut Vec<u32>)->Result<(),&'static str>{
  if words.len()<4||words[3]!=0{return Err("Invalid original water auxiliary packet");}
  let end=(words[1]as usize).checked_add((words[2]as usize).checked_mul(24).ok_or("Water size overflow")?).ok_or("Water size overflow")?;
  if end!=words.len(){return Err("Water triangle packet extent mismatch");}
  words[3]=u32::try_from(words.len()).map_err(|_|"Chart offset overflow")?;
  words.extend([self.charts.len()as u32,self.side,0,0]);
  for (idx,c) in self.charts.iter().enumerate(){
   words.extend([c.records[0],c.records[1],self.logical_sides[idx],0]);
   for (v,w) in [(c.origin,0.),(c.u,0.),(c.v,0.),(c.outward,c.area)]{words.extend([v[0]as f32,v[1]as f32,v[2]as f32,w as f32].map(f32::to_bits));}
  }Ok(())
 }
 /// Independent deterministic fixed-point splat proof. Energy is never
 /// counted twice: one record lookup, one chart, bounded weights.
 pub fn deposit(&self,flux:&mut[u32],record:u32,p:V,incident:V,power:u32)->bool{
  let Some(i)=self.lookup(record)else{return false};if flux.len()!=self.flux_words(){return false;}let c=self.charts[i];
  if dot(incident,c.outward)>=0.{return false;}
  let d=sub(p,c.origin);let uv=[dot(d,c.u)/dot(c.u,c.u),dot(d,c.v)/dot(c.v,c.v)];
  if uv.iter().any(|v|!(-1e-5..=1.00001).contains(v)){return false;}
  let side=self.logical_sides[i] as usize;let q=uv.map(|x|x.clamp(0.,1.)*side as f64-0.5);let lo=q.map(|x|x.floor()as i32);let f=q.map(|x|x-x.floor());let mut remaining=power;
  for y in 0..2{for x in 0..2{let at=[lo[0]+x,lo[1]+y];if at.iter().any(|&v|v<0||v>=side as i32){continue;}
    let weight=if x==0{1.-f[0]}else{f[0]}*if y==0{1.-f[1]}else{f[1]};
    let val=remaining.min((power as f64*weight).floor()as u32);remaining-=val;
    let offset=i*self.side as usize*self.side as usize+at[1]as usize*side+at[0]as usize;
    let Some(sum)=flux[offset].checked_add(val)else{return false};flux[offset]=sum;
  }}true
 }
}
#[cfg(test)]mod tests{
 use super::*;
 fn packet()->(Vec<u32>,[FacePair;2]){
  let section=16;let first=section+4;let mut w=vec![0;first+4*RAY_WORDS];w[3]=8;w[11]=section as u32;w[section]=4;
  let tris=[[[0.,0.,0.],[4.,0.,0.],[4.,4.,0.]],[[0.,0.,0.],[4.,4.,0.],[0.,4.,0.]],[[2.,1.,1.],[2.,3.,1.],[2.,3.,3.]],[[2.,1.,1.],[2.,3.,3.],[2.,1.,3.]]];
  for (i,t) in tris.iter().enumerate(){for(j,p)in t.iter().enumerate(){for k in 0..3{w[first+i*40+j*4+k]=(p[k]as f32).to_bits();}}}
  (w,[FacePair{records:[first as u32,(first+40)as u32],outward:[0.,0.,1.]},FacePair{records:[(first+80)as u32,(first+120)as u32],outward:[-1.,0.,0.]}])
 }
 #[test]fn separate_actual_record_charts_and_conserved_flux(){
  let (w,p)=packet();let a=Atlas::from_native_packet(&w,&p,128).unwrap();assert_eq!(a.charts[0].area,16.);assert_eq!(a.charts[1].area,4.);
  let mut f=vec![0;a.flux_words()];assert!(a.deposit(&mut f,p[0].records[1],[2.,2.,0.],[0.,0.,-1.],1024));
  assert!(a.deposit(&mut f,p[1].records[0],[2.,2.,2.],[1.,0.,0.],512));
  let q:Vec<u32>=f.chunks_exact(128*128).map(|x|x.iter().sum()).collect();assert_eq!(q,vec![1024,512]);
  assert!(!a.deposit(&mut f,p[1].records[0],[2.,2.,2.],[-1.,0.,0.],512));assert!(!a.deposit(&mut f,123456,[2.,2.,0.],[0.,0.,-1.],1000));
  let mut water=vec![0,4,0,0];a.append_to_water_words(&mut water).unwrap();assert_eq!(water[3],4);assert_eq!(water.len(),4+4+2*CHART_WORDS);
 }
 #[test]fn physical_chart_bandwidth_preserves_fixed_stride_and_flux(){
  let(w,p)=packet();let mut a=Atlas::from_native_packet(&w,&p,128).unwrap();
  a.adaptive_bandwidth(16.,128).unwrap();assert_eq!(a.logical_sides,[85,42]);
  let mut f=vec![0;a.flux_words()];assert!(a.deposit(&mut f,p[0].records[0],[2.,2.,0.],[0.,0.,-1.],1024));
  assert!(a.deposit(&mut f,p[1].records[1],[2.,2.,2.],[1.,0.,0.],512));
  assert_eq!(f.chunks_exact(128*128).map(|x|x.iter().sum::<u32>()).collect::<Vec<_>>(),vec![1024,512]);
  assert!(f[128*128+42*42..].iter().all(|v|*v==0));
 }
 #[test]fn rejects_aliasing_nonopaque_and_duplicate_record_selection(){
  let (mut w,p)=packet();assert!(Atlas::from_native_packet(&w,&[p[0],p[0]],128).is_err());let mut bad=p;bad[1].outward=[0.,0.,1.];assert!(Atlas::from_native_packet(&w,&bad,128).is_err());
  w[p[0].records[0]as usize+27]=1.0f32.to_bits();assert!(Atlas::from_native_packet(&w,&p,128).is_err());
 }
}
