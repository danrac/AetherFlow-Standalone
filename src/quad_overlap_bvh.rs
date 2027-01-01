//! Conservative deterministic dual-tree overlap visitor for the existing
//! f32 smoothed-shell certificate. No geometry, winding, or triangle
//! intersection predicate changes here.
use super::{P,Result,invalid};
type Bounds=(P,P);
const LEAF:usize=8;
const WORK_LIMIT:usize=8_000_000;
const LOCAL_LIMIT:usize=1_000_000;
#[derive(Clone,Copy)]
struct Node{bounds:Bounds,start:usize,end:usize,children:Option<(usize,usize)>}
impl Node{fn len(&self)->usize{self.end-self.start}}
#[derive(Clone,Copy,Debug,Default)]
pub(super) struct Stats{pub(super) work:usize,pub(super) exact:usize}
impl Stats{
 fn work(&mut self)->Result<()>{
   self.work+=1;
   if self.work>WORK_LIMIT{return Err(invalid("Smoothed cap intersection proof exceeds budget; reduce subdivision levels"));}
   Ok(())
 }
 fn exact(&mut self)->Result<()>{
   self.exact+=1;
   if self.exact>LOCAL_LIMIT{return Err(invalid("Smoothed cap intersection proof exceeds local pair budget; reduce subdivision levels"));}
   Ok(())
 }
}
fn overlap(a:Bounds,b:Bounds,eps:f64)->bool{
    // Exactly the original triangle broadphase inequalities. A union is
    // conservative because these finite additions/comparisons are monotone.
    !(0..3).any(|d|a.1[d]+eps<b.0[d]||b.1[d]+eps<a.0[d])
}
fn union(a:Bounds,b:Bounds)->Bounds{
    (std::array::from_fn(|d|a.0[d].min(b.0[d])),std::array::from_fn(|d|a.1[d].max(b.1[d])))
}
fn build(bounds:&[Bounds],order:&mut[usize],start:usize,nodes:&mut Vec<Node>)->usize{
    let b=order.iter().map(|&i|bounds[i]).reduce(union).expect("nonempty proof node");
    let at=nodes.len();let end=start+order.len();
    nodes.push(Node{bounds:b,start,end,children:None});
    if order.len()>LEAF{
        // Use centroid spread to split overlapping broad parent boxes into
        // spatially coherent children; indices break exact centroid ties.
        let c=|i:usize,d:usize|bounds[i].0[d]*0.5+bounds[i].1[d]*0.5;
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        for &i in order.iter(){for d in 0..3{lo[d]=lo[d].min(c(i,d));hi[d]=hi[d].max(c(i,d));}}
        let axis=(0..3).max_by(|&a,&b|(hi[a]-lo[a]).total_cmp(&(hi[b]-lo[b]))).unwrap();
        let mid=order.len()/2;
        order.select_nth_unstable_by(mid,|&a,&b|c(a,axis).total_cmp(&c(b,axis)).then(a.cmp(&b)));
        let (left,right)=order.split_at_mut(mid);
        let l=build(bounds,left,start,nodes);let r=build(bounds,right,start+mid,nodes);
        nodes[at].children=Some((l,r));
    }
    at
}
struct Visitor<'a,F>{
    bounds:&'a[Bounds],rank:&'a[usize],order:&'a[usize],nodes:&'a[Node],eps:f64,
    stats:Stats,visit:F,
}
impl<F:FnMut(usize,usize)->Result<()>> Visitor<'_,F>{
    fn face(&mut self,a:usize,b:usize)->Result<()>{
        debug_assert_ne!(a,b);
        self.stats.work()?;
        if overlap(self.bounds[a],self.bounds[b],self.eps){
            self.stats.exact()?;
            // Preserve the old input orientation of every pair, including
            // equal sweep coordinates and shared vertex/edge order.
            let (a,b)=if self.rank[a]<self.rank[b]{(a,b)}else{(b,a)};
            (self.visit)(a,b)?;
        }
        Ok(())
    }
    fn pair(&mut self,a:usize,b:usize)->Result<()>{
        self.stats.work()?;
        let x=self.nodes[a];let y=self.nodes[b];
        if !overlap(x.bounds,y.bounds,self.eps){return Ok(())}
        if a==b{
            if let Some((l,r))=x.children{
                self.pair(l,l)?;self.pair(l,r)?;self.pair(r,r)?;
            }else{
                for i in x.start..x.end{for j in i+1..x.end{self.face(self.order[i],self.order[j])?;}}
            }
            return Ok(());
        }
        // Nonidentical nodes are disjoint index subtrees by construction.
        // Split exactly one internal node, so every unordered pair appears
        // exactly once and no traversal-order early accept is possible.
        match (x.children,y.children){
            (None,None)=>for i in x.start..x.end{for j in y.start..y.end{self.face(self.order[i],self.order[j])?;}},
            (Some((l,r)),None)=>{self.pair(l,b)?;self.pair(r,b)?;},
            (None,Some((l,r)))=>{self.pair(a,l)?;self.pair(a,r)?;},
            (Some((xl,xr)),Some((yl,yr)))=>{
                if x.len()>=y.len(){self.pair(xl,b)?;self.pair(xr,b)?;}
                else{self.pair(a,yl)?;self.pair(a,yr)?;}
            }
        }
        Ok(())
    }
}
pub(super) fn overlaps(bounds:&[Bounds],legacy_order:&[usize],eps:f64,visit:impl FnMut(usize,usize)->Result<()>)->Result<Stats>{
    if bounds.is_empty(){return Ok(Stats::default())}
    if !eps.is_finite()||eps<0.||bounds.iter().any(|(l,h)|(0..3).any(|i|!l[i].is_finite()||!h[i].is_finite()||l[i]>h[i])){
        return Err(invalid("Smoothed cap contains nonfinite bounds"));
    }
    debug_assert_eq!(bounds.len(),legacy_order.len());
    let mut rank=vec![0;bounds.len()];for(i,&v)in legacy_order.iter().enumerate(){rank[v]=i;}
    let mut order=legacy_order.to_vec();let mut nodes=Vec::with_capacity(bounds.len().div_ceil(LEAF)*4);
    let root=build(bounds,&mut order,0,&mut nodes);
    let mut visitor=Visitor{bounds,rank:&rank,order:&order,nodes:&nodes,eps,stats:Stats::default(),visit};
    visitor.pair(root,root)?;
    Ok(visitor.stats)
}
#[cfg(test)]
mod tests{
 use super::*;
 use std::collections::BTreeSet;
 fn pair_set(bounds:&[Bounds],axis:usize,eps:f64){
  let mut order=(0..bounds.len()).collect::<Vec<_>>();order.sort_by(|&a,&b|bounds[a].0[axis].total_cmp(&bounds[b].0[axis]).then(a.cmp(&b)));
  let mut expected=BTreeSet::new();for(j,&a)in order.iter().enumerate(){for &b in &order[j+1..]{if bounds[b].0[axis]>bounds[a].1[axis]+eps{break}if overlap(bounds[a],bounds[b],eps){assert!(expected.insert((a,b)));}}}
  let mut found=BTreeSet::new();let stats=overlaps(bounds,&order,eps,|a,b|{assert!(found.insert((a,b)),"duplicate candidate");Ok(())}).unwrap();
  assert_eq!(expected,found);assert_eq!(stats.exact,found.len());
 }
 #[test]
 fn exact_sweep_overlap_pairs_ties_degenerate_and_random(){
  let mut rng=0x9e3779b97f4a7c15u64;let mut rnd=||{rng=rng.wrapping_mul(6364136223846793005).wrapping_add(1);(rng>>33)as f64/(u32::MAX>>1)as f64};
  for len in [1,8,9,31,256,1024]{
   let mut b=vec![];for i in 0..len{let lo=std::array::from_fn(|d|if i%7==0{d as f64}else{rnd()*10.});let hi=std::array::from_fn(|d|lo[d]+if i%5==0{0.}else{rnd()*1.5});b.push((lo,hi));}
   // Include exact touching and epsilon-only intervals.
   b.extend([([0.;3],[1.;3]),([1.;3],[2.;3]),([1.000000001;3],[2.;3])]);
   for axis in 0..3{for eps in [0.,1e-9,1e-5]{pair_set(&b,axis,eps);}}
  }
 }
 #[test]
 fn narrow_spatial_shell_avoids_quadratic_axis_overlap_and_keeps_local_budget(){
  let bounds=(0..20_000).map(|i|{let y=(i%200)as f64*2.;let z=(i/200)as f64*2.;([0.,y,z],[100.,y+0.5,z+0.5])}).collect::<Vec<_>>();
  let order=(0..bounds.len()).collect::<Vec<_>>();
  let stats=overlaps(&bounds,&order,1e-9,|_,_|panic!("disjoint boxes")).unwrap();
  assert_eq!(stats.exact,0);assert!(stats.work<1_000_000,"{stats:?}");
  let crowded=vec![([0.;3],[1.;3]);1500];let order=(0..crowded.len()).collect::<Vec<_>>();
  assert!(overlaps(&crowded,&order,0.,|_,_|Ok(())).unwrap_err().to_string().contains("local pair budget"));
 }
}
