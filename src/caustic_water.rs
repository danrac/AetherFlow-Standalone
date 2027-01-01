//! CPU admission and exact world packet for one open water height field.
//! No modification to the camera secondary BVH. The GPU forward photon
//! interface is a separate candidate and must use these actual triangles.
use std::collections::{BTreeMap,BTreeSet,VecDeque};
type V=[f64;3];
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f64{(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:V)->Option<V>{let l=dot(a,a).sqrt();(l.is_finite()&&l>1e-10).then(||a.map(|v|v/l))}
#[derive(Clone,Debug)]
pub struct WaterTriangle{pub original_face:u32,pub points:[V;3],pub normals:[V;3]}
#[derive(Clone,Debug)]
pub struct WaterField{pub triangles:Vec<WaterTriangle>,pub up:V,pub ior:f64}
const MAX_FACES:usize=4096;
const MAX_VERTICES:usize=4096;
fn orientation(a:[f64;2],b:[f64;2],c:[f64;2])->f64{(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])}
fn segments_hit(a:[f64;2],b:[f64;2],c:[f64;2],d:[f64;2])->bool{
 let e=1e-9;let boxes=(0..2).all(|i|a[i].min(b[i])<=c[i].max(d[i])+e&&c[i].min(d[i])<=a[i].max(b[i])+e);
 boxes&&orientation(a,b,c)*orientation(a,b,d)<=e&&orientation(c,d,a)*orientation(c,d,b)<=e
}
impl WaterField{
 /// Require a connected manifold open disk with a single simple projected
 /// boundary and every face consistently oriented in that projection.
 /// This refuses folds, arbitrary closed glass, self-crossing boundaries,
 /// nonmanifold vertices and unstable f32 geometry. Native vertex indices
 /// and triangle order are retained. Pass actual world transformed points.
 pub fn certify(vertices:&[V],faces:&[[usize;3]],normals:Option<&[[V;3]]>,ior:f64)->Result<Self,&'static str>{
  let err="Open-water interface requires a bounded, consistently wound, non-folded manifold height field";
  if faces.is_empty()||faces.len()>MAX_FACES||vertices.len()<3||vertices.len()>MAX_VERTICES||!(1.0..=2.0).contains(&ior)
    ||normals.is_some_and(|n|n.len()!=faces.len()){return Err(err);}
  // Certify the actual f32 transport geometry, not a high precision proxy.
  let vertices:Vec<V>=vertices.iter().map(|p|p.map(|v|f64::from(v as f32))).collect();
  if vertices.iter().flatten().any(|v|!v.is_finite()){return Err(err);}
  let mut sum=[0.;3];let mut seen=BTreeSet::new();let mut edges:BTreeMap<(usize,usize),Vec<(usize,usize,usize)>>=BTreeMap::new();
  let mut incident=vec![Vec::new();vertices.len()];let mut raw=Vec::new();
  for (i,&f) in faces.iter().enumerate(){
   if f.iter().any(|&v|v>=vertices.len())||f[0]==f[1]||f[1]==f[2]||f[0]==f[2]{return Err(err);}
   let mut unordered=f;unordered.sort_unstable();if !seen.insert(unordered){return Err(err);}
   let p=f.map(|v|vertices[v]);let n=cross(sub(p[1],p[0]),sub(p[2],p[0]));let g=unit(n).ok_or(err)?;
   for j in 0..3{sum[j]+=n[j];incident[f[j]].push(i);let a=f[j];let b=f[(j+1)%3];edges.entry((a.min(b),a.max(b))).or_default().push((a,b,i));}
   raw.push(g);
  }
  if incident.iter().any(Vec::is_empty)||vertices.len()+faces.len()!=edges.len()+1{return Err(err);}
  let up=unit(sum).ok_or(err)?;
  if raw.iter().any(|&n|dot(n,up)<=0.2){return Err(err);}
  let axis=if up[2].abs()>0.9{[0.,1.,0.]}else{[0.,0.,1.]};let u=unit(cross(axis,up)).ok_or(err)?;let v=cross(up,u);
  let projection:Vec<_>=vertices.iter().map(|&p|[dot(p,u),dot(p,v)]).collect();
  let mut boundary=BTreeMap::new();let mut adjacent=vec![Vec::new();faces.len()];
  for es in edges.values(){
   match es.as_slice(){
    &[(a,b,_) ]=>{if boundary.insert(a,b).is_some(){return Err(err);}},
    &[(a,b,i),(c,d,j)] if a==d&&b==c=>{adjacent[i].push(j);adjacent[j].push(i);},
    _=>return Err(err),
   }
  }
  if boundary.len()<3{return Err(err);}
  let mut all=BTreeSet::new();let mut q=VecDeque::from([0]);while let Some(i)=q.pop_front(){if all.insert(i){q.extend(adjacent[i].iter().copied());}}
  if all.len()!=faces.len(){return Err(err);}
  // Vertex fan must be one connected fan (a disk, not touching sheets).
  for (k,fan) in incident.iter().enumerate(){
   let mut linked=BTreeSet::new();let mut q=VecDeque::from([fan[0]]);
   while let Some(i)=q.pop_front(){if linked.insert(i){q.extend(adjacent[i].iter().copied().filter(|&j|faces[j].contains(&k)));}}
   if linked.len()!=fan.len(){return Err(err);}
  }
  let first=*boundary.keys().next().unwrap();let mut loop_ids=Vec::new();let mut cur=first;
  loop {if loop_ids.len()>=boundary.len(){return Err(err);}loop_ids.push(cur);cur=*boundary.get(&cur).ok_or(err)?;if cur==first{break;}}
  if loop_ids.len()!=boundary.len(){return Err(err);}
  for i in 0..loop_ids.len(){for j in i+2..loop_ids.len(){if i==0&&j+1==loop_ids.len(){continue;}
   let a=projection[loop_ids[i]];let b=projection[loop_ids[(i+1)%loop_ids.len()]];let c=projection[loop_ids[j]];let d=projection[loop_ids[(j+1)%loop_ids.len()]];
   if segments_hit(a,b,c,d){return Err(err);}
  }}
  let mut triangles=Vec::with_capacity(faces.len());
  for (i,&f) in faces.iter().enumerate(){
   let n=if let Some(ns)=normals{let mut n=[raw[i];3];for j in 0..3{let p=unit(ns[i][j]).ok_or(err)?;if dot(p,raw[i])<=0.2{return Err(err);}n[j]=p;}n}else{[raw[i];3]};
   triangles.push(WaterTriangle{original_face:i as u32,points:f.map(|j|vertices[j]),normals:n});
  }Ok(Self{triangles,up,ior})
 }
 /// Fixed, bounded f32 ABI for a dedicated photon-only BVH. 6 vec4 per
 /// triangle; IDs are stored as u32, all coordinates actual native world.
 pub fn packed_triangles(&self)->Vec<u32>{
  let mut out=Vec::with_capacity(self.triangles.len()*24);
  for t in &self.triangles{for (i,p) in t.points.into_iter().enumerate(){out.extend(p.map(|v|(v as f32).to_bits()));out.push(if i==0{t.original_face}else{0});}for n in t.normals{out.extend(n.map(|v|(v as f32).to_bits()));out.push(0);}}
  out
 }
 /// Conservative fully submerged witness for the real native cube vertices.
 /// Every point must be below the complete certified water height field,
 /// and its ray along the native upward axis must cross an actual face.
 /// The caller restricts authored water to a bounded rectangular height field.
 pub fn fully_submerged_points(&self,points:&[V])->bool{
  if points.is_empty(){return false;}
  let min_height=self.triangles.iter().flat_map(|t|t.points).map(|p|dot(p,self.up)).fold(f64::INFINITY,f64::min);
  points.iter().all(|&p|{
    dot(p,self.up)<min_height-0.05 && self.triangles.iter().any(|t|{
      let [a,b,c]=t.points;let e=sub(b,a);let f=sub(c,a);let h=cross(self.up,f);let det=dot(e,h);
      if det.abs()<1e-10{return false;}
      let d=sub(p,a);let u=dot(d,h)/det;let q=cross(d,e);let v=dot(self.up,q)/det;
      u>=-1e-8&&v>=-1e-8&&u+v<=1.+1e-8&&dot(f,q)/det>0.05
    })
  })
 }
 /// Physical air→water refraction through actual geometry normal; no
 /// fabricated underside or second interface. CPU reference for GPU gate.
 pub fn transmitted(incident:V,normal:V,ior:f64)->Option<(V,f64)>{
  let d=unit(incident)?;let n=unit(normal)?;let c=-dot(d,n);if c<=0.||!(1.0..=2.0).contains(&ior){return None;}
  let eta=1./ior;let c2=(1.-eta*eta*(1.-c*c)).sqrt();let out=unit(std::array::from_fn(|i|eta*d[i]+(eta*c-c2)*n[i]))?;
  let rs=(c-ior*c2)/(c+ior*c2);let rp=(ior*c-c2)/(ior*c+c2);
  Some((out,1.-0.5*(rs*rs+rp*rp)))
 }
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn actual_open_geometry_packet_moves_and_changes_normal(){
 let mut v=[[0.,0.,0.],[2.,0.,0.],[2.,2.,0.],[0.,2.,0.],[1.,1.,0.3]];let f=[[0,1,4],[1,2,4],[2,3,4],[3,0,4]];
 let a=WaterField::certify(&v,&f,None,1.333).unwrap();let normal=a.triangles[0].normals[0];
 let (ray,trans)=WaterField::transmitted([0.,0.,-1.],normal,1.333).unwrap();assert!(ray[1].abs()>0.01&&trans>0.95&&trans<=1.);
 v[4][2]=0.6;let b=WaterField::certify(&v,&f,None,1.333).unwrap();assert_ne!(a.packed_triangles(),b.packed_triangles());assert_ne!(normal,b.triangles[0].normals[0]);
 assert_eq!(b.packed_triangles().len(),4*24);
 }
 #[test]fn rejects_closed_folded_duplicate_nonmanifold_and_invalid_f32(){
 let mut v=[[0.,0.,0.],[2.,0.,0.],[2.,2.,0.],[0.,2.,0.],[1.,1.,0.3]];let f=[[0,1,4],[1,2,4],[2,3,4],[3,0,4]];
 let mut wrong=f.to_vec();wrong[1].swap(0,1);assert!(WaterField::certify(&v,&wrong,None,1.333).is_err());
 wrong=f.to_vec();wrong.push(f[0]);assert!(WaterField::certify(&v,&wrong,None,1.333).is_err());
 wrong=f.to_vec();wrong.extend([[0,3,2],[0,2,1]]);assert!(WaterField::certify(&v,&wrong,None,1.333).is_err());
 v[4]=[3.,3.,0.3];assert!(WaterField::certify(&v,&f,None,1.333).is_err());v[4][0]=1e50;assert!(WaterField::certify(&v,&f,None,1.333).is_err());
 }
}

// Native prepass hook. Selection is diagnostic and transient; no saved state,
// no GPU or ordinary secondary packet modification. Future GPU water scope
// consumes the same capture, never independently fabricated geometry.
use std::cell::RefCell;
thread_local!{static CAPTURE:RefCell<Option<(String,Option<WaterField>)>>=const{RefCell::new(None)};}
pub(crate) fn selected(id:&str)->bool{CAPTURE.with(|c|c.borrow().as_ref().is_some_and(|x|x.0==id))}
fn fail(id:&str,s:&str)->crate::Error{crate::error("CAUSTIC_WATER_REFUSED",id,s)}
pub(crate) fn capture_scope(id:&str,prepass:impl FnOnce()->crate::Result<()>)->crate::Result<WaterField>{
 if CAPTURE.with(|c|c.borrow().is_some()){return Err(fail(id,"Nested water capture unsupported"));}
 struct Reset;impl Drop for Reset{fn drop(&mut self){CAPTURE.with(|c|*c.borrow_mut()=None);}}
 CAPTURE.with(|c|*c.borrow_mut()=Some((id.into(),None)));let _reset=Reset;
 prepass()?;CAPTURE.with(|c|c.borrow_mut().as_mut().and_then(|x|x.1.take())).ok_or_else(||fail(id,"No active evaluated water mesh"))
}
pub(crate) fn from_world(layer:&crate::document::Layer,surface:Option<&crate::lighting::Surface>,is_mesh:bool,opacity:f64,vertices:&[V],faces:&[[usize;3]],normals:Option<&[[V;3]]>)->crate::Result<WaterField>{
 let id=&layer.id;let s=surface.ok_or_else(||fail(id,"Water requires authored native clear dielectric material"))?;
 if !is_mesh||opacity!=1.||s.transmission!=1.||s.transmission_roughness!=0.||s.color!=[1.;3]||s.texture.is_some()||!s.maps.is_empty()||s.object_field.is_some()||s.subsurface!=0.||s.metallic!=0.||!layer.masks.is_empty()||layer.effects.iter().any(|e|e.enabled){
   return Err(fail(id,"Water fixture requires opaque coverage of a clear, smooth-transmission native open mesh; normal maps/roughness unsupported in first tier"));
 }
 WaterField::certify(vertices,faces,normals,s.ior).map_err(|e|fail(id,e))
}
pub(crate) fn capture_world(layer:&crate::document::Layer,surface:Option<&crate::lighting::Surface>,is_mesh:bool,opacity:f64,vertices:&[V],faces:&[[usize;3]],normals:Option<&[[V;3]]>)->crate::Result<()>{
 let id=&layer.id;let water=from_world(layer,surface,is_mesh,opacity,vertices,faces,normals)?;
 CAPTURE.with(|c|{let mut c=c.borrow_mut();let (_,out)=c.as_mut().ok_or_else(||fail(id,"No selected water capture"))?;if out.is_some(){return Err(fail(id,"Multiple evaluated native instances of selected water unsupported"));}*out=Some(water);Ok(())})
}
/// Dedicated stackless BVH. No water triangles in the stock ray scene.
/// Header: node count, triangle start, count, reserved. Nodes: two vec4
/// bounds with escape and first, then count + padding. Leaf order stable.
pub fn water_bvh_words(field:&WaterField)->Vec<u32>{
 #[derive(Clone,Copy)]struct B{lo:[f32;3],hi:[f32;3]}
 fn bnds(t:&[WaterTriangle],ids:&[usize])->B{
  let mut b=B{lo:[f32::INFINITY;3],hi:[f32::NEG_INFINITY;3]};
  for &id in ids{for p in t[id].points{for k in 0..3{let x=p[k]as f32;b.lo[k]=b.lo[k].min(x);b.hi[k]=b.hi[k].max(x);}}}b
 }
 fn emit(t:&[WaterTriangle],ids:&mut[usize],first:usize,nodes:&mut Vec<[u32;12]>){
  let b=bnds(t,ids);let at=nodes.len();nodes.push([0;12]);
  let count=ids.len();let mut leaf_count=count;
  if count>8{let axis=(0..3).max_by(|&a,&b0|(b.hi[a]-b.lo[a]).total_cmp(&(b.hi[b0]-b.lo[b0]))).unwrap();
   let centroid=|i:usize|t[i].points.iter().map(|p|p[axis]).sum::<f64>();
   ids.sort_by(|&a,&b|centroid(a).total_cmp(&centroid(b)).then(a.cmp(&b)));let half=count/2;let(l,r)=ids.split_at_mut(half);
   emit(t,l,first,nodes);emit(t,r,first+half,nodes);leaf_count=0;
  }
  let mut n=[0;12];for k in 0..3{n[k]=b.lo[k].to_bits();n[4+k]=b.hi[k].to_bits();}n[3]=nodes.len()as u32;n[7]=first as u32;n[8]=leaf_count as u32;nodes[at]=n;
 }
 let mut ids:Vec<_>=(0..field.triangles.len()).collect();let mut nodes=Vec::new();emit(&field.triangles,&mut ids,0,&mut nodes);
 let mut words=vec![nodes.len()as u32,(4+nodes.len()*12)as u32,ids.len()as u32,0];words.extend(nodes.into_iter().flatten());
 let original=field.packed_triangles();for id in ids{words.extend_from_slice(&original[id*24..(id+1)*24]);}words
}

#[cfg(test)]
mod bvh_tests{
 use super::*;
 fn hit(p:[V;3],o:V,d:V)->Option<f64>{let a=p[0];let e=sub(p[1],a);let f=sub(p[2],a);let h=cross(d,f);let det=dot(e,h);if det.abs()<1e-9{return None;}let delta=sub(o,a);let u=dot(delta,h)/det;if !(0. ..=1.).contains(&u){return None}let q=cross(delta,e);let v=dot(d,q)/det;if v<0.||u+v>1.{return None}let x=dot(f,q)/det;(x>0.01).then_some(x)}
 fn nearest(field:&WaterField,o:V,d:V)->Option<(f64,u32)>{
  field.triangles.iter().filter_map(|t|hit(t.points,o,d).map(|x|(x,t.original_face))).min_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
 }
 fn packed_nearest(w:&[u32],o:V,d:V)->Option<(f64,u32)>{
  let vec=|at:usize|std::array::from_fn(|i|f64::from(f32::from_bits(w[at+i])));
  let count=w[0]as usize;let first=w[1]as usize;let mut node=0;let mut best:Option<(f64,u32)>=None;
  while node<count{
   let a=4+12*node;let lo:V=vec(a);let hi:V=vec(a+4);let mut near:f64=0.;let mut far=best.map_or(1e12,|x|x.0);
   for k in 0..3{if d[k]==0.{if o[k]<lo[k]||o[k]>hi[k]{near=f64::INFINITY;break;}}else{let x=(lo[k]-o[k])/d[k];let y=(hi[k]-o[k])/d[k];near=near.max(x.min(y));far=far.min(x.max(y));}}
   if near>far{node=w[a+3]as usize;continue;}
   for i in 0..w[a+8]as usize{let r=first+(w[a+7]as usize+i)*24;let p=[vec(r),vec(r+4),vec(r+8)];if let Some(x)=hit(p,o,d){let id=w[r+3];if best.is_none_or(|z|x<z.0||x==z.0&&id<z.1){best=Some((x,id));}}}
   node+=1;
  }best
 }
 #[test]fn stackless_native_world_packet_matches_brute_force_rays(){
  let n=16usize;let mut vertices=Vec::new();let mut faces=Vec::new();
  for y in 0..=n {for x in 0..=n{let u=x as f64/n as f64;let v=y as f64/n as f64;vertices.push([u*100.,v*100.,2.*((u*8.).sin()+(v*5.).cos())]);}}
  for y in 0..n{for x in 0..n{let a=y*(n+1)+x;let b=a+1;let c=a+n+2;let d=a+n+1;faces.extend([[a,b,c],[a,c,d]]);}}
  let field=WaterField::certify(&vertices,&faces,None,1.333).unwrap();let w=water_bvh_words(&field);assert_eq!(w[2],512);assert!(w[0]>1);assert_eq!(w[7],w[0]);assert_eq!(w.len(),w[1]as usize+512*24);
  let ids:BTreeSet<_>=(0..512).map(|i|w[w[1]as usize+i*24+3]).collect();assert_eq!(ids.len(),512);
  let mut hits=0;
  for i in 0..512{let x=((i*43)%113)as f64-5.+0.13;let y=((i*71)%113)as f64-5.+0.37;let d=unit([0.02,-0.03,-1.]).unwrap();let p=[x,y,30.];let a=nearest(&field,p,d);let b=packed_nearest(&w,p,d);assert_eq!(a,b,"beam {i}");hits+=usize::from(a.is_some());}
  assert!(hits>350);
 }
}
