//! Native closed cell-terrace source, based on one straight convex Shape.
//! Bounded shared warped partition with exact planar closure. Shader and
//! geometry share authored warp, seed, scale, rotation and jitter.
use crate::{document::{Document,Time},geometry::Evaluated,procedural_geometry::Region,Result};
use serde::{Deserialize,Serialize};
use std::sync::{Arc,Mutex,OnceLock};
#[path="terrace_kernel.rs"] mod kernel;
pub const FEATURE:&str="cell-terrace-geometry.v1";
fn bad(s:&str)->crate::Error{crate::error("INVALID_GEOMETRY","cellTerraces",s)}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recipe {
 pub shape:String,pub depth:f64,pub seed:u32,pub jitter:f64,pub rotation:f64,pub cell_scale:f64,pub offset:[f64;2],pub levels:u32,
 pub relief:f64,pub bevel:f64,pub texture_size:[u32;2],
 // Explicit co-registered warp; nonzero offset not yet admitted with warp.
 pub edge_warp:f64,
 #[serde(default)] pub edge_raggedness:f64,
}
impl Recipe {
 fn controls(&self)->kernel::Controls{kernel::Controls{seed:self.seed,jitter:self.jitter,rotation:self.rotation,scale:self.cell_scale,offset:self.offset,levels:self.levels,relief:self.relief,bevel:self.bevel,depth:self.depth,texture:self.texture_size.map(f64::from)}}
 pub fn validate(&self)->Result<()> {if self.shape.is_empty()||!self.edge_warp.is_finite()||!(0.0..=24.).contains(&self.edge_warp)||!self.edge_raggedness.is_finite()||!(0.0..=6.).contains(&self.edge_raggedness)||(self.edge_warp+self.edge_raggedness)/self.cell_scale>0.09||((self.edge_warp!=0.||self.edge_raggedness!=0.)&&self.offset!=[0.;2])||!kernel::validate_controls(self.controls()){return Err(bad("Use a bounded static convex profile, valid positive signed Height range, 2–16 levels and bounded matching fracture warp (zero offset for warped cells)"))}Ok(())}
}
type Cache=Mutex<Vec<(Recipe,crate::document::PathGeometryV1,[f64;2],Arc<Evaluated>)>>;
static CACHE:OnceLock<Cache>=OnceLock::new();
pub fn evaluate(doc:&Document,r:&Recipe,_time:Time)->Result<Arc<Evaluated>>{
 r.validate()?;let source=doc.assets.iter().find(|a|a.id==r.shape&&a.kind=="shape").ok_or_else(||bad("Link one existing editable Shape"))?;
 let p=source.path_geometry.as_ref().filter(|p|p.closed&&p.geometry_modifiers.is_empty()).ok_or_else(||bad("Use a static straight Shape contour"))?;
 let cache=CACHE.get_or_init(Default::default);if let Some((_,_,_,value))=cache.lock().unwrap().iter().find(|(rec,profile,size,_)|rec==r&&profile==p&&*size==source.size){return Ok(value.clone())}
 let path=p.as_path().map_err(|_|bad("Invalid profile"))?;
 if !(3..=8).contains(&path.cubics.len()){return Err(bad("Use 3–8 straight convex profile corners"))}
 let mut points=Vec::new();
 for c in &path.cubics{
 let d=[c.p3[0]-c.p0[0],c.p3[1]-c.p0[1]];let len=d[0]*d[0]+d[1]*d[1];
 if !len.is_finite()||len<1e-10{return Err(bad("Collapsed profile edge"))}
 let mut old=-1e-8;
 for q in [c.p1,c.p2]{let a=[q[0]-c.p0[0],q[1]-c.p0[1]];let t=(a[0]*d[0]+a[1]*d[1])/len;if (a[0]*d[1]-a[1]*d[0]).abs()>len*1e-8||t<old||t>1.+1e-8{return Err(bad("No curves or reversing handles in planar cell terrace tier"))}old=t;}
 points.push(c.p0);
 }
 let lo:[f64;2]=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min));
 let hi:[f64;2]=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max));
 if (0..2).any(|k|!(0.1..=10000.).contains(&(hi[k]-lo[k]))){return Err(bad("Invalid profile extent"))}
 let tex=r.texture_size.map(f64::from);let span=tex.map(|v|v-1.);
 // Profile points are authored y-down. Cell coordinates are the raw output
 // shader gid in pixel coordinates, not normalized 3D object-radius coordinates.
 let mut profile:Vec<_>=points.into_iter().map(|p|std::array::from_fn::<_,2,_>(|k|(p[k]-lo[k])/(hi[k]-lo[k])*span[k])).collect();
 let area=profile.iter().zip(profile.iter().cycle().skip(1)).take(profile.len()).map(|(a,b)|a[0]*b[1]-a[1]*b[0]).sum::<f64>();
 if area<0.{profile.reverse()}
 let m=kernel::build_warped(&profile,r.controls(),r.edge_warp,r.edge_raggedness).map_err(|s|bad(&s))?;
 // Transform top coordinates to native source-local XY with y-up. The
 // reflected Y basis requires reversing winding for all three-dimensional faces.
 let vertices:Vec<[f32;3]>=m.vertices.iter().map(|p|[(lo[0]+p[0]/span[0]*(hi[0]-lo[0])) as f32,(-lo[1]-p[1]/span[1]*(hi[1]-lo[1])) as f32,p[2]as f32]).collect();
 let mut faces=m.faces;for f in &mut faces{f.swap(1,2)}
 let mut normals=Vec::new();let mut uvs=Vec::new();let mut regions=Vec::new();
 for f in &faces {
 let [a,b,c]=f.map(|i|vertices[i].map(f64::from));let u=std::array::from_fn::<_,3,_>(|k|b[k]-a[k]);let v=std::array::from_fn::<_,3,_>(|k|c[k]-a[k]);let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];let l=n.iter().map(|v|v*v).sum::<f64>().sqrt();if !l.is_finite()||l<=1e-8{return Err(bad("Degenerate physical triangle after native transform"))}let n=n.map(|v|v/l);normals.push([n;3]);
 // A top triangle is positively oriented in physical native space, even for
 // nearly vertical bevels. Its exact UV maps q to shader sample coordinate q
 // because the renderer uses u*width-.5 and (1-v)*height-.5.
 let region=if n[2]>1e-9{Region::Front}else if n[2]< -1e-9{Region::Back}else{Region::Side};regions.push(region);
 uvs.push(Some(f.map(|i|{let p=m.vertices[i];match region{
 Region::Front|Region::Back=>[(p[0]+0.5)/tex[0],1.-(p[1]+0.5)/tex[1]],
 Region::Side=>{let along=if n[0].abs()>n[1].abs(){(p[1]+0.5)/tex[1]}else{(p[0]+0.5)/tex[0]};[along,(p[2]+r.depth)/(r.depth+r.relief*0.5)]},
 }})));
 }
 let result=Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((vertices,faces)),uvs:Arc::new(uvs),regions,normals,side_tint:[1.;3],center:[source.size[0]*0.5,-source.size[1]*0.5]});
 let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((r.clone(),p.clone(),source.size,result.clone()));Ok(result)
}
