//! Deterministic indexed marching tetrahedra for a bounded native scalar
//! density field. Coordinates are explicit in caller-provided mesh space.
//! No renderer, GPU readback or project mutation; first-tier kernel only.
use std::collections::{BTreeMap,BTreeSet};
pub const MAX_RESOLUTION:usize=64;
pub const MAX_TRIANGLES:usize=65_536;
#[derive(Debug,Clone,PartialEq)]
pub struct Mesh{pub positions:Vec<[f64;3]>,pub triangles:Vec<[usize;3]>,pub normals:Vec<[f64;3]>}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Controls{pub iso:f64,pub smoothing:u8}
fn sub(a:[f64;3],b:[f64;3])->[f64;3]{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dot(a:[f64;3],b:[f64;3])->f64{(0..3).map(|i|a[i]*b[i]).sum()}
pub fn extract(dims:[usize;3],min:[f64;3],max:[f64;3],density:&[f32],c:Controls)->Result<Mesh,&'static str>{
 if dims.iter().any(|&n|!(2..=MAX_RESOLUTION).contains(&n)) || density.len()!=dims.iter().product::<usize>() || density.iter().any(|&v| !v.is_finite()||v<0.||v>3.) || !c.iso.is_finite() || !(0.00001..=3.).contains(&c.iso)||c.smoothing>4 || (0..3).any(|i|!min[i].is_finite()||!max[i].is_finite()||min[i].abs()>1e5||max[i].abs()>1e5||!(0.001..=200000.).contains(&(max[i]-min[i]))) {return Err("Invalid density grid, bounds, threshold or smoothing");}
 let [nx,ny,nz]=dims;
 let idx=|x:usize,y:usize,z:usize|x+nx*(y+ny*z);
 let pos=|i:usize|{let p=[i%nx,(i/nx)%ny,i/(nx*ny)];std::array::from_fn(|k|min[k]+(max[k]-min[k])*p[k] as f64/(dims[k]-1) as f64)};
 let mut mesh=Mesh{positions:vec![],triangles:vec![],normals:vec![]};
 let mut edges:BTreeMap<(usize,usize),usize>=BTreeMap::new();
 // Six conforming tetrahedra sharing each cube's long diagonal; identical
 // split on shared cell faces. Exact-isovalue vertices use the grid ID key.
 const TETS:[[usize;4];6]=[[0,1,3,7],[0,3,2,7],[0,2,6,7],[0,6,4,7],[0,4,5,7],[0,5,1,7]];
 for z in 0..nz-1{for y in 0..ny-1{for x in 0..nx-1{
  let corners:[usize;8]=std::array::from_fn(|i|idx(x+(i&1),y+((i>>1)&1),z+((i>>2)&1)));
  if corners.iter().all(|&i|density[i] as f64>=c.iso)||corners.iter().all(|&i|(density[i] as f64)<c.iso){continue;}
  for tet in TETS{
   let ids=tet.map(|i|corners[i]);let mut inside=Vec::with_capacity(4);let mut outside=Vec::with_capacity(4);
   for i in ids{if density[i] as f64>=c.iso{inside.push(i)}else{outside.push(i)}}
   if inside.is_empty()||outside.is_empty(){continue;}
   let a=pos(inside[0]);let b=pos(outside[0]);let outward=sub(b,a);
   let mut edge=|i:usize,j:usize|{
    let (i,j)=if i<j{(i,j)}else{(j,i)};
    let u=density[i] as f64;let v=density[j] as f64;
    let t=((c.iso-u)/(v-u)).clamp(0.,1.);
    let key=if t==0.{(i,i)}else if t==1.{(j,j)}else{(i,j)};
    *edges.entry(key).or_insert_with(||{let a=pos(i);let b=pos(j);let vi=mesh.positions.len();mesh.positions.push(std::array::from_fn(|k|a[k]+t*(b[k]-a[k])));vi})
   };
   let mut tris=Vec::with_capacity(2);
   match inside.len(){
    1=>tris.push([edge(inside[0],outside[0]),edge(inside[0],outside[1]),edge(inside[0],outside[2])]),
    3=>tris.push([edge(outside[0],inside[0]),edge(outside[0],inside[1]),edge(outside[0],inside[2])]),
    2=>{let a=edge(inside[0],outside[0]);let b=edge(inside[0],outside[1]);let d=edge(inside[1],outside[0]);let e=edge(inside[1],outside[1]);tris.push([a,b,e]);tris.push([a,e,d]);}
    _=>unreachable!(),
   }
   for mut t in tris{if t[0]==t[1]||t[1]==t[2]||t[0]==t[2]{continue;}
    let [p,q,r]=t.map(|i|mesh.positions[i]);let n=cross(sub(q,p),sub(r,p));if dot(n,n)<=1e-24{continue;}
    if dot(n,outward)<0.{t.swap(1,2);}
    if mesh.triangles.len()>=MAX_TRIANGLES{return Err("Volume surface exceeds triangle budget; reduce resolution or change threshold");}
    mesh.triangles.push(t);
   }
  }
 }}}
 // Compact unused exact-threshold point intersections without changing topology.
 let mut used=vec![false;mesh.positions.len()];for t in &mesh.triangles{for &v in t{used[v]=true;}}
 let mut remap=vec![0;used.len()];let mut compact=Vec::new();
 for (i,&u) in used.iter().enumerate(){if u{remap[i]=compact.len();compact.push(mesh.positions[i]);}}
 for t in &mut mesh.triangles{for v in t{*v=remap[*v];}}mesh.positions=compact;
 // Limited 0.25-weight Laplacian smoothing; leave open-domain edge points
 // fixed. This is explicitly geometric smoothing, not sub-voxel fidelity.
 if c.smoothing>0{
  let mut adjacent=vec![BTreeSet::new();mesh.positions.len()];
  let mut counts=BTreeMap::<(usize,usize),usize>::new();
  for t in &mesh.triangles{for j in 0..3{let a=t[j];let b=t[(j+1)%3];adjacent[a].insert(b);adjacent[b].insert(a);*counts.entry((a.min(b),a.max(b))).or_default()+=1;}}
  let mut fixed=vec![false;mesh.positions.len()];for ((a,b),n) in counts{if n!=2{fixed[a]=true;fixed[b]=true;}}
  for _ in 0..c.smoothing{let old=mesh.positions.clone();for (i,p) in mesh.positions.iter_mut().enumerate(){if fixed[i]||adjacent[i].is_empty(){continue;}let mut sum=[0.;3];for &j in &adjacent[i]{for k in 0..3{sum[k]+=old[j][k];}}for k in 0..3{p[k]=0.75*old[i][k]+0.25*sum[k]/adjacent[i].len() as f64;}}}
 }
 mesh.normals=vec![[0.;3];mesh.positions.len()];
 for t in &mesh.triangles{let [p,q,r]=t.map(|i|mesh.positions[i]);let n=cross(sub(q,p),sub(r,p));for &i in t{for k in 0..3{mesh.normals[i][k]+=n[k];}}}
 for n in &mut mesh.normals{let len=dot(*n,*n).sqrt();if !len.is_finite()||len<=1e-15{return Err("Degenerate surface normal; change threshold/resolution");}for v in n{*v/=len;}}
 Ok(mesh)
}
#[cfg(test)]mod tests{
 use super::*;
 fn sphere(n:usize)->Vec<f32>{let mut v=Vec::new();for z in 0..n{for y in 0..n{for x in 0..n{let r=[x,y,z].map(|i|2.*i as f64/(n-1) as f64-1.);v.push((1.-dot(r,r)).max(0.) as f32);}}}v}
 #[test]fn sphere_indexed_closed_and_outward(){let n=20;let c=Controls{iso:0.43,smoothing:0};let m=extract([n;3],[-1.;3],[1.;3],&sphere(n),c).unwrap();assert!(m.triangles.len()>100);assert!(m.positions.len()<m.triangles.len());let mut edges=BTreeMap::<(usize,usize),(u32,i32)>::new();for f in &m.triangles{let [a,b,c]=f.map(|i|m.positions[i]);assert!(dot(cross(sub(b,a),sub(c,a)),a)>0.);for j in 0..3{let a=f[j];let b=f[(j+1)%3];let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}}assert!(edges.values().all(|&(n,w)|n==2&&w==0));assert!(m.positions.iter().zip(&m.normals).all(|(&p,&n)|dot(p,n)>0.));assert_eq!(m,extract([n;3],[-1.;3],[1.;3],&sphere(n),c).unwrap());}
 #[test]fn threshold_empty_and_smoothing(){let n=18;let f=sphere(n);let mut c=Controls{iso:0.2,smoothing:0};let a=extract([n;3],[-1.;3],[1.;3],&f,c).unwrap();c.iso=0.8;let b=extract([n;3],[-1.;3],[1.;3],&f,c).unwrap();let radius=|m:&Mesh|m.positions.iter().map(|&p|dot(p,p)).fold(0.,f64::max);assert!(radius(&a)>radius(&b));c.smoothing=2;let s=extract([n;3],[-1.;3],[1.;3],&f,c).unwrap();assert_eq!(s.triangles,b.triangles);assert_ne!(s.positions,b.positions);let e=extract([2;3],[0.;3],[1.;3],&[0.;8],c).unwrap();assert!(e.triangles.is_empty()&&e.positions.is_empty());}
 #[test]fn invalid_inputs_and_budget(){let c=Controls{iso:0.5,smoothing:0};assert!(extract([2;3],[0.;3],[0.;3],&[0.;8],c).is_err());assert!(extract([2;3],[0.;3],[1.;3],&[f32::NAN;8],c).is_err());assert!(extract([65;3],[0.;3],[1.;3],&[],c).is_err());let n=32;let x=(0..n*n*n).map(|i|if (i%n+(i/n)%n+i/(n*n))%2==0{1.}else{0.}).collect::<Vec<_>>();assert!(extract([n;3],[0.;3],[1.;3],&x,c).unwrap_err().contains("triangle budget"));}
}
