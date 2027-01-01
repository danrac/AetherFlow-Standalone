//! Exact shared native AABB/tree for qualified direct opaque Boolean shadow acceleration.
use crate::parenting3d as mat;
use std::ops::Range;
#[path="local_shadow.rs"]
pub(crate) mod local_shadow;

#[derive(Clone,Copy,Debug,PartialEq)]
struct Aabb{lo:[f64;3],hi:[f64;3]}
impl Aabb{
    fn empty()->Self{Self{lo:[f64::INFINITY;3],hi:[f64::NEG_INFINITY;3]}}
    fn point(mut self,p:[f64;3])->Self{for i in 0..3{self.lo[i]=self.lo[i].min(p[i]);self.hi[i]=self.hi[i].max(p[i]);}self}
    fn union(self,b:Self)->Self{self.point(b.lo).point(b.hi)}
    fn area(self)->f64{let d=std::array::from_fn::<_,3,_>(|i|(self.hi[i]-self.lo[i]).max(0.));2.*(d[0]*d[1]+d[0]*d[2]+d[1]*d[2])}
    fn pad(mut self,p:f64)->Self{for i in 0..3{self.lo[i]-=p;self.hi[i]+=p;}self}
    fn transformed(self,m:mat::Matrix,pad:f64)->Self{let mut b=Self::empty();for mask in 0..8{b=b.point(mat::point(m,std::array::from_fn(|i|if mask&(1<<i)==0{self.lo[i]}else{self.hi[i]})));}b.pad(pad)}
    fn intersects(self,o:[f64;3],d:[f64;3],limit:f64,pad:f64)->bool{
        let mut lo=0f64;let mut hi=limit;
        for i in 0..3{let a=self.lo[i]-pad;let b=self.hi[i]+pad;
            if d[i]==0.{if o[i]<a||o[i]>b{return false;}}
            else{let x=(a-o[i])/d[i];let y=(b-o[i])/d[i];lo=lo.max(x.min(y));hi=hi.min(x.max(y));if hi<lo{return false;}}
        }true
    }
}
#[derive(Clone,Debug)]
struct Node{bounds:Aabb,parent:Option<usize>,children:Option<(usize,usize)>,range:Range<usize>}
#[derive(Clone,Debug)]
struct Tree{nodes:Vec<Node>,order:Vec<usize>,build_quality:f64,refits:u8}
impl Tree{
    fn build(bounds:&[Aabb],leaf:usize)->Self{
        let mut t=Self{nodes:Vec::new(),order:(0..bounds.len()).collect(),build_quality:0.,refits:0};
        if !bounds.is_empty(){t.emit(bounds,0..bounds.len(),leaf,None);t.build_quality=t.quality();}
        t
    }
    fn emit(&mut self,bounds:&[Aabb],range:Range<usize>,leaf:usize,parent:Option<usize>)->usize{
        let b=self.order[range.clone()].iter().fold(Aabb::empty(),|b,i|b.union(bounds[*i]));let n=self.nodes.len();
        self.nodes.push(Node{bounds:b,parent,children:None,range:range.clone()});
        if range.len()>leaf{
            let axis=(0..3).max_by(|a,bx|(b.hi[*a]-b.lo[*a]).total_cmp(&(b.hi[*bx]-b.lo[*bx]))).unwrap();
            self.order[range.clone()].sort_by(|a,b|((bounds[*a].lo[axis]+bounds[*a].hi[axis])).total_cmp(&(bounds[*b].lo[axis]+bounds[*b].hi[axis])).then(a.cmp(b)));
            let mid=range.start+range.len()/2;let l=self.emit(bounds,range.start..mid,leaf,Some(n));let r=self.emit(bounds,mid..range.end,leaf,Some(n));self.nodes[n].children=Some((l,r));
        }n
    }
    fn quality(&self)->f64{self.nodes.iter().map(|n|n.bounds.area()).sum::<f64>().max(1e-30)}
    fn refit(&self,bounds:&[Aabb])->Option<(Self,usize)>{
        if self.order.len()!=bounds.len()||self.refits>=24{return None;}
        let mut t=self.clone();let mut dirty=vec![false;t.nodes.len()];let mut changed=0;
        for i in 0..t.nodes.len(){if t.nodes[i].children.is_none(){
            let b=t.order[t.nodes[i].range.clone()].iter().fold(Aabb::empty(),|b,j|b.union(bounds[*j]));
            if b!=t.nodes[i].bounds{t.nodes[i].bounds=b;dirty[i]=true;changed+=1;let mut p=t.nodes[i].parent;while let Some(j)=p{dirty[j]=true;p=t.nodes[j].parent;}}
        }}
        if changed==0{return Some((t,0));}
        for i in (0..t.nodes.len()).rev(){if dirty[i]{if let Some((l,r))=t.nodes[i].children{t.nodes[i].bounds=t.nodes[l].bounds.union(t.nodes[r].bounds);changed+=1;}}}
        if t.quality()>t.build_quality*1.30{return None;}t.refits+=1;Some((t,changed))
    }
    fn candidates(&self,o:[f64;3],d:[f64;3],limit:f64,pad:f64,f:&mut impl FnMut(usize)){
        if self.nodes.is_empty(){return;}let mut stack=vec![0];
        while let Some(i)=stack.pop(){let n=&self.nodes[i];if !n.bounds.intersects(o,d,limit,pad){continue;}
            if let Some((l,r))=n.children{stack.push(r);stack.push(l);}else{for &j in &self.order[n.range.clone()]{f(j);}}
        }
    }
    fn bytes(&self)->usize{self.nodes.capacity()*std::mem::size_of::<Node>()+self.order.capacity()*std::mem::size_of::<usize>()}
    fn pack(&self,w:&mut Vec<u32>){
        w.extend([self.nodes.len()as u32,self.order.len()as u32]);
        for n in &self.nodes{
            w.extend(n.bounds.lo.map(|x|(x as f32).to_bits()));w.extend(n.bounds.hi.map(|x|(x as f32).to_bits()));
            w.extend([n.children.map_or(u32::MAX,|x|x.0 as u32),n.children.map_or(u32::MAX,|x|x.1 as u32),n.range.start as u32,n.range.len()as u32]);
        }w.extend(self.order.iter().map(|x|*x as u32));
    }
}
