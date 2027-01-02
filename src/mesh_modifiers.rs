//! Ordered native post-model mesh operations. The input is the actual
//! evaluated welded shell, not a rebuilt convex hull or raster approximation.
use crate::{document::{Document,Time},geometry::{self,Evaluated,Geometry,invalid},procedural_geometry::{self,Mesh,Region,MAX_FACES,MAX_VERTICES},quad_model::{Face,Lineage},stone_modifiers::Step,Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="mesh-fracture-stack.v1";
pub const CUT_LIP_POST_FEATURE:&str="rectilinear-cut-lip-post-stack.v1";
pub const BEVEL_FEATURE:&str="mesh-local-edge-bevel.v1";
pub const BEVEL_CUSTOM_FEATURE:&str="mesh-local-edge-bevel-profile.v1";
type V=[f64;3];type UV=[f64;2];
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",deny_unknown_fields)]
pub enum Operation{Chip{step:Step},Bevel{step:Step},Smooth{levels:u8,smoothing:f64,crease:f64},Fractal{settings:crate::fractal_deform::Settings},TextureDisplace{settings:crate::texture_displace::Settings},UvPlacement{settings:crate::geometry_uv::Settings,raw_cube:bool}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Stack{pub source:Box<Geometry>,pub steps:Vec<Operation>}
impl Stack{
 pub fn append(source:Geometry,op:Operation)->Result<Geometry>{
  let mut stack=if let Geometry::MeshModifiers(s)=source{s}else{Self{source:Box::new(source),steps:vec![]}};
  stack.steps.push(op);stack.validate()?;Ok(Geometry::MeshModifiers(stack))
 }
 pub fn validate(&self)->Result<()>{
  if self.steps.is_empty()||self.steps.len()>8||matches!(self.source.as_ref(),Geometry::MeshModifiers(_)){return Err(invalid("Use 1–8 ordered mesh operations on one native recipe"))}
  if let Some(first)=self.steps.iter().position(|op|matches!(op,Operation::UvPlacement{..})){
    if first==0{self.source.validate()?;}else{Self{source:self.source.clone(),steps:self.steps[..first].to_vec()}.validate()?;}
    for (i,op) in self.steps.iter().enumerate().skip(first){
      let Operation::UvPlacement{settings,raw_cube}=op else{return Err(invalid("UV Placement must follow native geometry modeling"));};
      if *raw_cube&&(i!=0||!matches!(self.source.as_ref(),Geometry::Cube{steps,..} if steps.is_empty())){return Err(invalid("Raw Cube UV source must be unmodified"));}
      settings.validate()?;
    }return Ok(())
  }
  if matches!(self.source.as_ref(),Geometry::Boolean(r) if r.settings.rectilinear){
    self.source.validate()?;
    let Operation::Bevel{step:Step::EdgeBevel{segments,profile:None,..}}=&self.steps[0] else{return Err(invalid("Rectilinear cut-lip needs native Edge Bevel without custom profile"))};
    if !(1..=5).contains(segments){return Err(invalid("Rectilinear cut-lip resolution 1–5 segments"))}
    if let Operation::Bevel{step}=&self.steps[0]{step.validate()?;}
    let mut ids=BTreeSet::new();
    if let Operation::Bevel{step}=&self.steps[0]{ids.insert(step.id());}
    for (i,op) in self.steps.iter().enumerate().skip(1){match op{
      Operation::Chip{step:step@Step::FractureChip{..}}=>{if !ids.insert(step.id()){return Err(invalid("Duplicate cut-lip/chip identity"))}step.validate()?;}
      Operation::Fractal{settings} if i+1==self.steps.len()=>settings.validate()?,
      _=>return Err(invalid("Protected cut-lip supports exterior Fracture/Chip, followed by optional terminal Fractal Deform"))
    }}
    return Ok(())
  }
  if !matches!(self.source.as_ref(),Geometry::Cube{..}|Geometry::Deform(_)|Geometry::StoneModifiers(_))&&!(self.steps.len()==1&&matches!(&self.steps[0],Operation::Fractal{..}|Operation::TextureDisplace{..})&&matches!(self.source.as_ref(),Geometry::Shape(_)|Geometry::Solid(_))){return Err(invalid("Mesh modifier requires an eligible native closed Cube or profile modeling recipe"))}
  self.source.validate()?;
  let mut ids=BTreeSet::new();
  for (i,op) in self.steps.iter().enumerate(){match op{
    Operation::Chip{step}=>{if !matches!(step,Step::FractureChip{..})||!ids.insert(step.id()){return Err(invalid("Mesh Chip requires unique native Fracture/Chip controls"))}step.validate()?;}
    Operation::Bevel{step}=>{
        let Step::EdgeBevel{width,segments,profile,..}=step else{return Err(invalid("Mesh Edge Bevel requires genuine native bevel controls"))};
        let terminal=self.steps.len()-usize::from(matches!(self.steps.last(),Some(Operation::Fractal{..}|Operation::TextureDisplace{..})));
        let suffix=i+1==terminal||i+2==terminal&&matches!(self.steps[i+1],Operation::Smooth{..});
        if !matches!(self.source.as_ref(),Geometry::Cube{..})||!self.steps[..i].iter().any(|op|matches!(op,Operation::Chip{..}))||self.steps[..i].iter().any(|op|matches!(op,Operation::Bevel{..}|Operation::Smooth{..}))||!suffix||!ids.insert(step.id())||profile.as_ref().is_some_and(|p|p.is_empty()||*segments<2)||!(1..=5).contains(segments)||!(0.1..=100.).contains(width){return Err(invalid("Mesh Edge Bevel supports an actual native Cube Chip chain, Resolution 1–5 (custom Profile 2–5), then optional terminal Smooth; earlier Smooth is unsupported"))}
    }
    Operation::Smooth{levels,smoothing,crease}=>if !(1..=6).contains(levels)||![smoothing,crease].into_iter().all(|v|(0.0..=1.0).contains(v)){return Err(invalid("Invalid mesh Smooth controls"))},
    Operation::Fractal{settings}=>{if i+1!=self.steps.len(){return Err(invalid("Fractal Deform must be terminal in the native mesh stack"))}settings.validate()?;}
    Operation::UvPlacement{..}=>unreachable!(),
    Operation::TextureDisplace{settings}=>{if i+1!=self.steps.len(){return Err(invalid("Texture Displace must be terminal in the native mesh stack"))}settings.validate()?;}
  }}Ok(())
 }
}
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|x|x*k)}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:V)->Result<V>{let n=dot(a,a).sqrt();if n<=1e-12||!n.is_finite(){return Err(invalid("Mesh Chip encountered a degenerate normal"))}Ok(mul(a,1./n))}
fn mix<const N:usize>(a:[f64;N],b:[f64;N],t:f64)->[f64;N]{std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)}
fn bounds(p:&[V])->(V,V){(std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::INFINITY,f64::min)),std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::NEG_INFINITY,f64::max)))}
fn random(s:&mut u64)->f64{*s=s.wrapping_add(0x9e3779b97f4a7c15);let mut z=*s;z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);z^=z>>31;(z>>11)as f64/(1u64<<53)as f64}
fn root(n:V)->Face{let a=(0..3).max_by(|&a,&b|n[a].abs().total_cmp(&n[b].abs())).unwrap();match(a,n[a]>=0.){(0,true)=>Face::Right,(0,false)=>Face::Left,(1,true)=>Face::Top,(1,false)=>Face::Bottom,(2,true)=>Face::Front,_=>Face::Back}}
pub(crate) fn certify_closed_shell(g:&Evaluated)->Result<()>{
 let mesh=Mesh{vertices:g.mesh.0.clone(),faces:g.mesh.1.clone(),normals:g.normals.clone(),uvs:g.uvs.iter().map(|v|v.ok_or_else(||invalid("Mesh Chip needs native corner UVs"))).collect::<Result<Vec<_>>>()?,regions:g.regions.clone()};
 mesh.validate_closed_prism().map_err(|_|invalid("Mesh Chip requires one closed welded outward shell"))?;
 // Euler/edge incidence alone need not imply a single component.
 let mut adjacency=vec![Vec::new();mesh.vertices.len()];
 for f in &mesh.faces{for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{adjacency[a].push(b);adjacency[b].push(a);}}
 let mut seen=vec![false;adjacency.len()];let mut todo=vec![0];seen[0]=true;
 while let Some(i)=todo.pop(){for &j in &adjacency[i]{if !seen[j]{seen[j]=true;todo.push(j);}}}
 if seen.iter().any(|v|!*v){return Err(invalid("Mesh Chip requires a single connected shell; disconnected pieces are unsupported"))}
 crate::quad_model::certify_smoothed_caps(g).map_err(|e|invalid(&format!("Mesh modifier geometric safety: {}",e.message)))
}
#[derive(Clone,Copy)]struct Corner{i:usize,uv:UV,normal:V}
#[derive(Clone)]struct Tri{c:[Corner;3],region:Region,lineage:Option<Lineage>}
fn clip(base:&Evaluated,n:V,h:f64,step:&str,cut:u8,span:f64)->Result<Evaluated>{
 let mut points=base.mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();
 let eps=span*1e-9;let dist=points.iter().map(|p|dot(*p,n)-h).collect::<Vec<_>>();
 if !dist.iter().any(|d|*d>eps)||!dist.iter().any(|d|*d< -eps){return Err(invalid("Mesh Chip plane must remove a real bounded piece"))}
 let mut edges=BTreeMap::<(usize,usize),usize>::new();let mut triangles=vec![];
 let has_lineage=base.lineage.len()==base.mesh.1.len();if !base.lineage.is_empty()&&!has_lineage{return Err(invalid("Incomplete source face ancestry"))}
 for (k,f) in base.mesh.1.iter().enumerate(){
  let uv=base.uvs[k].ok_or_else(||invalid("Missing source native corner UV"))?;
  let old=std::array::from_fn::<Corner,3,_>(|j|Corner{i:f[j],uv:uv[j],normal:base.normals[k][j]});
  let mut p=vec![];
  for (&a,&b) in old.iter().zip(old.iter().cycle().skip(1)).take(3){
    let da=dist[a.i];let db=dist[b.i];let keep_a=da<=eps;let keep_b=db<=eps;
    if keep_a{p.push(a)}
    if keep_a!=keep_b{
      let t=(da/(da-db)).clamp(0.,1.);
      let i=if da.abs()<=eps{a.i}else if db.abs()<=eps{b.i}else{
       let key=(a.i.min(b.i),a.i.max(b.i));*edges.entry(key).or_insert_with(||{let i=points.len();let (a,b,t)=if a.i<=b.i{(a.i,b.i,t)}else{(b.i,a.i,1.-t)};let q=mix(points[a],points[b],t);points.push(sub(q,mul(n,dot(q,n)-h)));i})
      };
      let c=if i==a.i{a}else if i==b.i{b}else{Corner{i,uv:mix(a.uv,b.uv,t),normal:unit(mix(a.normal,b.normal,t))?}};
      if p.last().is_none_or(|v: &Corner|v.i!=i){p.push(c)}
    }
  }
  p.dedup_by_key(|v|v.i);if p.len()>1&&p[0].i==p.last().unwrap().i{p.pop();}
  if p.len()<3{continue}
  for j in 1..p.len()-1{triangles.push(Tri{c:[p[0],p[j],p[j+1]],region:base.regions[k],lineage:base.lineage.get(k).cloned()});}
 }
 // A cut must produce actual simple boundaries. Opposite side incidence
 // is retained by exact shared edge indices; no tolerance welding.
 let mut uses=BTreeMap::<(usize,usize),Vec<(usize,usize)>>::new();
 for t in &triangles{let q=t.c.map(|c|c.i);for(a,b)in[(q[0],q[1]),(q[1],q[2]),(q[2],q[0])]{uses.entry((a.min(b),a.max(b))).or_default().push((a,b));}}
 let mut next=BTreeMap::new();let mut incoming=BTreeSet::new();
 for x in uses.values(){match x.as_slice(){[(a,b)]=>{
    if (dot(points[*a],n)-h).abs()>eps*8.||(dot(points[*b],n)-h).abs()>eps*8.||next.insert(*b,*a).is_some()||!incoming.insert(*a){return Err(invalid("Mesh Chip has ambiguous cut contour"))}
 },[(a,b),(c,d)]if a==d&&b==c=>{},_=>return Err(invalid("Mesh Chip side shell is not manifold"))}}
 if next.len()<3||next.len()>2048||next.keys().any(|i|!incoming.contains(i)){return Err(invalid("Mesh Chip needs one bounded closed cut contour"))}
 // Disjoint positive-oriented lobes may share one cutting plane.
 // Holes/nested contours are not filled as solids: orientation and final
 // exact f32 intersection / connected Euler shell proof refuse those.
 let mut todo=next.keys().copied().collect::<BTreeSet<_>>();let mut loops=vec![];
 while let Some(&start)=todo.iter().next(){
    if loops.len()>=16{return Err(invalid("Mesh Chip cut exceeds 16 disjoint contours"))}
    todo.remove(&start);let mut ring=vec![start];let mut p=next[&start];
    while p!=start{if !todo.remove(&p)||!next.contains_key(&p){return Err(invalid("Mesh Chip cut loop is invalid"))}ring.push(p);p=next[&p];}
    if ring.len()<3{return Err(invalid("Mesh Chip collapsed contour"))}loops.push(ring);
 }
 let axis=if n[0].abs()<0.8{[1.,0.,0.]}else{[0.,1.,0.]};let u=unit(cross(axis,n))?;let v=cross(n,u);let o=points[loops[0][0]];
 let mut projected=vec![];
 for ring in &loops{
  let uv=ring.iter().map(|&i|{let p=sub(points[i],o);[dot(p,u),dot(p,v)]}).collect::<Vec<_>>();
  let area=uv.iter().zip(uv.iter().cycle().skip(1)).take(uv.len()).map(|(a,b)|a[0]*b[1]-a[1]*b[0]).sum::<f64>();if area<=eps*eps{return Err(invalid("Mesh Chip holes or invalid cap orientation are unsupported"))}
  projected.push(uv);
 }
 // A nested positive ring would be overlapping cap material, never repair
 // it by arbitrarily deleting a contour or remeshing the source.
 fn inside(p:UV,ring:&[UV])->bool{let mut inside=false;for(a,b)in ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len()){if (a[1]>p[1])!=(b[1]>p[1])&&p[0]<(b[0]-a[0])*(p[1]-a[1])/(b[1]-a[1])+a[0]{inside=!inside}}inside}
 for i in 0..projected.len(){for j in i+1..projected.len(){if inside(projected[i][0],&projected[j])||inside(projected[j][0],&projected[i]){return Err(invalid("Mesh Chip nested cut contours are unsupported"))}}}
 for (ring,uv) in loops.iter().zip(projected){
  let cap=procedural_geometry::triangulate(&uv).map_err(|_|invalid("Mesh Chip cut contour triangulation refused"))?;
  for t in cap{triangles.push(Tri{c:t.map(|j|Corner{i:ring[j],uv:uv[j].map(|v|v/span),normal:n}),region:Region::Side,lineage:has_lineage.then(||Lineage{root:root(n),generated:Some((step.into(),cut))})});}
 }
 if triangles.len()>MAX_FACES-1||points.len()>MAX_VERTICES{return Err(invalid("Mesh Chip exceeds native vertex/triangle budget"))}
 // Remove unreferenced original vertices only; retain exact shared indices.
 let used=triangles.iter().flat_map(|t|t.c.iter().map(|c|c.i)).collect::<BTreeSet<_>>();let mut remap=BTreeMap::new();let mut mesh=Mesh::empty();
 for i in used{remap.insert(i,mesh.vertices.len());mesh.vertices.push(points[i].map(|v|v as f32));}
 let mut lineage=vec![];
 for t in triangles{let f=t.c.map(|c|remap[&c.i]);mesh.push(f,t.c.map(|c|c.normal),t.c.map(|c|c.uv),t.region);if let Some(l)=t.lineage{lineage.push(l)}}
 let g=Evaluated{mesh:Arc::new((mesh.vertices,mesh.faces)),uvs:Arc::new(mesh.uvs.into_iter().map(Some).collect()),normals:mesh.normals,regions:mesh.regions,lineage,side_tint:base.side_tint,center:base.center};
 certify_closed_shell(&g)?;Ok(g)
}
pub fn apply_chip(base:&Arc<Evaluated>,step:&Step)->Result<Arc<Evaluated>>{apply_chip_guarded(base,step,&[])}
fn apply_chip_guarded(base:&Arc<Evaluated>,step:&Step,protected:&[V])->Result<Arc<Evaluated>>{
 let Step::FractureChip{id,seed,count,depth,scale,irregularity,front_only,focus,bypass}=step else{return Err(invalid("Expected native Fracture/Chip controls"))};step.validate()?;
 if *bypass{return Ok(base.clone())}
 certify_closed_shell(base)?;
 let p=base.mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();let(lo,hi)=bounds(&p);let ext=sub(hi,lo);let span=dot(ext,ext).sqrt().max(1.);if *depth>ext.into_iter().fold(f64::INFINITY,f64::min)*0.36{return Err(invalid("Chip depth exceeds 36% of shortest solid dimension"))}
 let mut rng=u64::from(*seed);let mut candidates=vec![];
 for z in if *front_only{vec![1.]}else{vec![-1.,1.]}{for x in [-1.,1.]{for y in [-1.,1.]{
  let n=unit([x*(1.+irregularity*(random(&mut rng)-0.5)*1.3),y*(1.+irregularity*(random(&mut rng)-0.5)*1.3),z*scale*(1.+irregularity*(random(&mut rng)-0.5)*1.3)])?;
  let (i,support)=p.iter().enumerate().map(|(i,p)|(i,dot(*p,n))).max_by(|a,b|a.1.total_cmp(&b.1).then_with(||b.0.cmp(&a.0))).unwrap();let v=p[i];
  let rank=if let Some(q)=focus{(0..2).map(|k|((v[k]-lo[k])/ext[k]*2.-1.-q[k]).powi(2)).sum::<f64>()+random(&mut rng)*0.04}else{random(&mut rng)};
  candidates.push((rank,i,n,support));
 }}}
 candidates.sort_by(|a,b|a.0.total_cmp(&b.0));
 let mut seen=BTreeSet::new();candidates.retain(|c|seen.insert(c.1));if candidates.len()<usize::from(*count){return Err(invalid("More chips than distinct native support corners; reduce count"))}
 let mut g=base.clone();
 for (index,(_,_,n,support)) in candidates.into_iter().take(usize::from(*count)).enumerate(){
  let current=g.mesh.0.iter().map(|p|dot(p.map(f64::from),n)).fold(f64::NEG_INFINITY,f64::max);if (current-support).abs()>span*1e-5{return Err(invalid("Mesh Chip corners overlap; reduce depth/count or choose another focus"))}
  let d=*depth*(1.+*irregularity*(random(&mut rng)-0.5)*0.65);
  if protected.iter().any(|p|dot(*p,n)>=current-d-span*1e-7){return Err(invalid("Exterior Chip would contact protected recessed glyph geometry; reduce depth/count or change focus"))}
  g=Arc::new(clip(&g,n,current-d,id,index as u8,span)?);
 }
 Ok(g)
}
pub fn evaluate(doc:&Document,s:&Stack,time:Time)->Result<Arc<Evaluated>>{
 s.validate()?;
 if let Some(first)=s.steps.iter().position(|op|matches!(op,Operation::UvPlacement{..})){
    let Operation::UvPlacement{raw_cube,..}=&s.steps[first] else{unreachable!()};
    let mut value=if first==0{crate::geometry_uv::source_geometry(doc,&s.source,*raw_cube,time)?}else{evaluate(doc,&Stack{source:s.source.clone(),steps:s.steps[..first].to_vec()},time)?};
    for op in &s.steps[first..]{let Operation::UvPlacement{settings,..}=op else{unreachable!()};value=crate::geometry_uv::apply(&value,settings)?;}
    return Ok(value)
 }
 if let Geometry::Boolean(r)=s.source.as_ref(){if r.settings.rectilinear{
    if let Operation::Bevel{step:Step::EdgeBevel{id,width,segments,bypass,..}}=&s.steps[0]{
        if s.steps.len()==1{
            if *bypass{return geometry::evaluate(doc,&s.source,time)}
            return crate::boolean_geometry::bevel_cut_lips(doc,r,time,id,*width,*segments)
        }
        // The actual native recessed shell, with external slabs and all
        // interior glyph walls/floor/lip protected before any post operation.
        let base=if *bypass{geometry::evaluate(doc,&s.source,time)?}else{crate::boolean_geometry::bevel_cut_lips(doc,r,time,id,*width,*segments)?};
        certify_closed_shell(&base)?;
        let points=base.mesh.0.iter().map(|v|v.map(f64::from)).collect::<Vec<_>>();let(lo,hi)=bounds(&points);
        let eps=dot(sub(hi,lo),sub(hi,lo)).sqrt().max(1.)*1e-6;
        let mut protected=BTreeSet::new();
        for f in &base.mesh.1{
            if (0..3).any(|k|[lo[k],hi[k]].iter().any(|b|f.iter().all(|&i|(points[i][k]-b).abs()<=eps))){continue}
            protected.extend(f.iter().copied());
        }
        if protected.is_empty(){return Err(invalid("No protected recessed glyph surfaces found"))}
        let protected=protected.into_iter().map(|i|points[i]).collect::<Vec<_>>();
        let (glyph_lo,glyph_hi)=bounds(&protected);let mask=([glyph_lo[0]-eps,glyph_lo[1]-eps],[glyph_hi[0]+eps,glyph_hi[1]+eps],(width*4.).max(1.));
        // Cache only the exact immutable chip prefix, so editing the
        // terminal Fractal amount does not rebuild shell clipping/topology.
        let chip_count=s.steps.len()-usize::from(matches!(s.steps.last(),Some(Operation::Fractal{..})));
        let prefix=&s.steps[1..chip_count];
        type PrefixCache=Mutex<Vec<(Arc<Evaluated>,Vec<Operation>,Arc<Evaluated>)>>;
        static PREFIX:OnceLock<PrefixCache>=OnceLock::new();
        let cache=PREFIX.get_or_init(Default::default);
        let hit=cache.lock().unwrap().iter().find(|(a,p,_)|Arc::ptr_eq(a,&base)&&p.as_slice()==prefix).map(|(_,_,v)|v.clone());
        let current=if let Some(v)=hit{crate::profile_capture::count("3D protected cut-lip chip prefix hit",1);v}else{
            let mut value=base.clone();
            for op in prefix{let Operation::Chip{step}=op else{return Err(invalid("Unqualified cut-lip post operation"))};value=apply_chip_guarded(&value,step,&protected)?;}
            let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((base,prefix.to_vec(),value.clone()));value
        };
        if let Some(Operation::Fractal{settings})=s.steps.last(){return crate::fractal_deform::apply_protected(&current,settings,mask)}
        return Ok(current)
    }
 }}
 let base=geometry::evaluate(doc,&s.source,time)?;
 let section=s.steps.iter().find_map(|op|match op{Operation::Bevel{step:Step::EdgeBevel{profile:Some(id),segments,bypass:false,..}}=>Some(crate::stone_modifiers::sample_bevel_profile(doc,id,*segments)),_=>None}).transpose()?;
 let texture_key=if let Some(settings)=s.steps.iter().find_map(|op|if let Operation::TextureDisplace{settings}=op{Some(settings)}else{None}){crate::texture_displace::source_item(doc,settings)?;if settings.amount==0.{None}else{Some(crate::texture_displace::source_identity(doc,settings)?)}}else{None};
 type Cache=Mutex<Vec<(Arc<Evaluated>,Vec<Operation>,Option<crate::stone_modifiers::BevelProfileSample>,Option<String>,Arc<Evaluated>)>>;static CACHE:OnceLock<Cache>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
 if let Some((_,_,_,_,v))=cache.lock().unwrap().iter().find(|(a,ops,profile,t,_)|Arc::ptr_eq(a,&base)&&ops==&s.steps&&profile==&section&&t==&texture_key){return Ok(v.clone())}
 let mut current=base.clone();
 let mut i=0;while i<s.steps.len(){current=match &s.steps[i]{
  Operation::Chip{step:Step::FractureChip{bypass:true,..}}=>current,
  Operation::Chip{step}=>apply_chip(&current,step)?,
  Operation::Bevel{step:Step::EdgeBevel{id,width,segments,bypass,..}}=>{
   if *bypass{current}else{
    let smooth=if let Some(Operation::Smooth{levels,smoothing,crease})=s.steps.get(i+1){i+=1;Some((*levels,*smoothing,*crease))}else{None};
    Arc::new(crate::quad_model::bevel_evaluated(&current,id,*width,*segments,section.as_ref().map(|s|s.points.as_slice()),smooth)?)
   }
  }
  Operation::Bevel{..}=>return Err(invalid("Invalid native Mesh Edge Bevel controls")),
  Operation::Smooth{levels,smoothing,crease}=>Arc::new(crate::quad_model::smooth_evaluated(&current,*levels,*smoothing,*crease)?),
  Operation::Fractal{settings}=>crate::fractal_deform::apply(&current,settings)?,
  Operation::UvPlacement{..}=>unreachable!(),
  Operation::TextureDisplace{settings}=>if settings.amount==0.{current}else{let identity=texture_key.as_ref().ok_or_else(||invalid("Missing Texture Displace image samples"))?;crate::texture_displace::apply(doc,&current,identity,settings)?}
 };i+=1;}
 let mut c=cache.lock().unwrap();if c.len()>=4{c.remove(0);}c.push((base,s.steps.clone(),section,texture_key,current.clone()));Ok(current)
}

pub(crate) fn uses_uv_placement(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::UvPlacement{..}))||uses_uv_placement(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_uv_placement(geometry)),
 Geometry::Remesh(r)=>uses_uv_placement(&r.source),
 Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().chain(r.extras.iter()).any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_uv_placement(g))),_=>false}}

pub(crate) fn uses_mesh_bevel(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::Bevel{..}))||uses_mesh_bevel(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_mesh_bevel(geometry)),
 Geometry::Remesh(r)=>uses_mesh_bevel(&r.source),Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_mesh_bevel(g))),_=>false}}

pub(crate) fn uses_mesh_custom_bevel(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::Bevel{step}if step.bevel_profile().is_some()))||uses_mesh_custom_bevel(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_mesh_custom_bevel(geometry)),
 Geometry::Remesh(r)=>uses_mesh_custom_bevel(&r.source),Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_mesh_custom_bevel(g))),_=>false}}

pub(crate) fn uses_fractal(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::Fractal{..}))||uses_fractal(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_fractal(geometry)),
 Geometry::Remesh(r)=>uses_fractal(&r.source),Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_fractal(g))),_=>false}}

pub(crate) fn uses_fractal_high_detail(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::Fractal{settings}if settings.high_detail))||uses_fractal_high_detail(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_fractal_high_detail(geometry)),
 Geometry::Remesh(r)=>uses_fractal_high_detail(&r.source),Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_fractal_high_detail(g))),_=>false}}

pub(crate) fn uses_texture_displace(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,Operation::TextureDisplace{..}))||uses_texture_displace(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_texture_displace(geometry)),
 Geometry::Remesh(r)=>uses_texture_displace(&r.source),Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_texture_displace(g))),_=>false}}

pub(crate) fn uses_cut_lip_post(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(s)=>matches!(s.source.as_ref(),Geometry::Boolean(r)if r.settings.rectilinear)&&s.steps.len()>1||uses_cut_lip_post(&s.source),
 Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_cut_lip_post(geometry)),
 Geometry::Remesh(r)=>uses_cut_lip_post(&r.source),
 Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().chain(r.extras.iter()).any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_cut_lip_post(g))),_=>false}}
