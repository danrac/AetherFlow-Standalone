//! Geometry UV Placement: exact current triangle/corner charts, immutable
//! mesh/normal/lineage records; topology- and chart-bound selections.
use crate::{document::{Document,Time},geometry::{self,Evaluated,Geometry,invalid},media::CornerUvs,quad_model::{Face,Lineage,FACES},Result};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,Mutex,OnceLock}};
pub const FEATURE:&str="geometry-uv-placement-node.v1";
const MAX_TRIANGLES:usize=65_535;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Selection{All,Triangles{topology:String,faces:Vec<usize>},Island{topology:String,chart:String,seed_face:usize},CubeRoots{faces:Vec<Face>}}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Projection{Existing,PlanarXy,PlanarXz,PlanarYz}
impl Projection{pub const ALL:[Self;4]=[Self::Existing,Self::PlanarXy,Self::PlanarXz,Self::PlanarYz];pub fn label(self)->&'static str{match self{Self::Existing=>"Existing UV",Self::PlanarXy=>"Planar XY",Self::PlanarXz=>"Planar XZ",Self::PlanarYz=>"Planar YZ"}}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{pub selection:Selection,pub projection:Projection,pub preserve_aspect:bool,pub scale:[f64;2],pub offset:[f64;2],pub pivot:[f64;2],pub rotation_degrees:f64}
impl Default for Settings{fn default()->Self{Self{selection:Selection::All,projection:Projection::Existing,preserve_aspect:true,scale:[1.;2],offset:[0.;2],pivot:[0.5;2],rotation_degrees:0.}}}
fn digest_valid(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
impl Settings{
    pub fn validate(&self)->Result<()>{
        let valid=match &self.selection{
            Selection::All=>true,
            Selection::Triangles{topology,faces}=>digest_valid(topology)&&!faces.is_empty()&&faces.len()<=4096&&faces.windows(2).all(|f|f[0]<f[1])&&faces.iter().all(|i|*i<MAX_TRIANGLES),
            Selection::Island{topology,chart,seed_face}=>digest_valid(topology)&&digest_valid(chart)&&*seed_face<MAX_TRIANGLES,
            Selection::CubeRoots{faces}=>!faces.is_empty()&&faces.len()<=6&&faces.iter().enumerate().all(|(i,f)|!faces[..i].contains(f)),
        };
        if !valid||self.scale.iter().any(|v|!v.is_finite()||v.abs()<0.0001||v.abs()>64.)||self.offset.iter().chain(self.pivot.iter()).any(|v|!v.is_finite()||v.abs()>1024.)
            ||!self.rotation_degrees.is_finite()||self.rotation_degrees.abs()>3600.{return Err(invalid("UV Placement requires an exact selection witness and bounded nonzero UV scale/offset/pivot/rotation"));}
        Ok(())
    }
    fn affine(&self,uv:[f64;2])->[f64;2]{
        if self.scale==[1.;2]&&self.offset==[0.;2]&&self.rotation_degrees==0.{return uv;}
        let [x,y]=std::array::from_fn(|i|(uv[i]-self.pivot[i])*self.scale[i]);let (s,c)=self.rotation_degrees.to_radians().sin_cos();
        [x*c-y*s+self.pivot[0]+self.offset[0],x*s+y*c+self.pivot[1]+self.offset[1]]
    }
}
fn validate_mesh(g:&Evaluated)->Result<()>{
    let n=g.mesh.1.len();if n==0||n>MAX_TRIANGLES||g.uvs.len()!=n||g.normals.len()!=n||g.regions.len()!=n||(!g.lineage.is_empty()&&g.lineage.len()!=n)
        ||g.mesh.1.iter().any(|f|f.iter().any(|i|*i>=g.mesh.0.len()))||
        g.uvs.iter().flatten().flatten().flatten().any(|v|!v.is_finite()){
        return Err(invalid("UV Placement needs bounded actual indexed triangles and valid native corner records"));
    }Ok(())
}
fn sha<T:Serialize>(v:&T)->Result<String>{let bytes=serde_json::to_vec(v).map_err(|_|invalid("Cannot encode UV topology witness"))?;Ok(crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes)))}
pub fn topology(g:&Evaluated)->Result<String>{validate_mesh(g)?;sha(&(g.mesh.0.len(),&g.mesh.1,g.lineage.iter().map(|l|(l.root,&l.generated)).collect::<Vec<_>>()))}
pub fn chart(g:&Evaluated)->Result<String>{sha(&(topology(g)?,g.uvs.as_ref()))}
/// Exact UV chart islands: same indexed mesh edge and same UV at both endpoint
/// vertices. Mirrored/coincident but disconnected tiles remain independent.
pub fn islands(g:&Evaluated)->Result<Vec<Vec<usize>>>{
    validate_mesh(g)?;
    let mut edges=BTreeMap::<(usize,usize),Vec<(usize,[[f64;2];2])>>::new();
    for (i,f) in g.mesh.1.iter().enumerate(){if let Some(uv)=g.uvs[i]{
        for (a,b) in [(0,1),(1,2),(2,0)]{let (a,b)=if f[a]<f[b]{(a,b)}else{(b,a)};
            edges.entry((f[a],f[b])).or_default().push((i,[uv[a],uv[b]]));
        }
    }}
    let mut adjacent=vec![Vec::new();g.mesh.1.len()];for list in edges.values(){
        if let [(i,a),(j,b)]=list.as_slice(){if a==b&&i!=j&&(g.lineage.is_empty()||g.lineage[*i].root==g.lineage[*j].root){adjacent[*i].push(*j);adjacent[*j].push(*i);}}
    }
    let mut seen=vec![false;g.mesh.1.len()];let mut out=vec![];for seed in 0..seen.len(){
        if seen[seed]||g.uvs[seed].is_none(){continue;}seen[seed]=true;let mut stack=vec![seed];let mut rows=vec![];
        while let Some(i)=stack.pop(){rows.push(i);for &j in &adjacent[i]{if !seen[j]{seen[j]=true;stack.push(j);}}}
        rows.sort_unstable();out.push(rows);
    }Ok(out)
}
pub fn selected(g:&Evaluated,s:&Selection)->Result<Vec<usize>>{
    validate_mesh(g)?;
    let faces=match s{
        Selection::All=>(0..g.mesh.1.len()).collect(),
        Selection::Triangles{topology:expected,faces}=>{if topology(g)?!=*expected{return Err(invalid("UV triangle selection is stale; inspect and reselect the actual upstream topology"));}faces.clone()},
        Selection::Island{topology:expected,chart:expected_chart,seed_face}=>{
            if topology(g)?!=*expected||chart(g)?!=*expected_chart{return Err(invalid("UV island is stale; inspect and reselect the actual upstream chart and topology"));}
            islands(g)?.into_iter().find(|faces|faces.binary_search(seed_face).is_ok()).ok_or_else(||invalid("Selected triangle has no actual UV island"))?
        }
        Selection::CubeRoots{faces}=>{
            if g.lineage.len()!=g.mesh.1.len(){return Err(invalid("Root-face selection requires actual native Cube modeling lineage"));}
            g.lineage.iter().enumerate().filter_map(|(i,l)|faces.contains(&l.root).then_some(i)).collect()
        }
    };
    if faces.is_empty()||faces.iter().any(|i|*i>=g.mesh.1.len()){return Err(invalid("UV selection contains missing actual faces"));}Ok(faces)
}
/// Raw Cube native packet uses the *original* legacy primitive corner chart;
/// do not silently substitute the differently parameterized Quad recipe.
pub fn source_geometry(doc:&Document,source:&Geometry,raw_cube:bool,time:Time)->Result<Arc<Evaluated>>{
    if !raw_cube{return geometry::evaluate(doc,source,time);}
    let Geometry::Cube{source,steps}=source else{return Err(invalid("Raw UV input must be a native Cube"));};
    if !steps.is_empty(){return Err(invalid("Raw UV path cannot skip existing native model operations"));}
    let item=doc.assets.iter().find(|a|a.id==*source&&a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none())).ok_or_else(||invalid("Raw UV Cube source missing"))?;
    let(base,_)=crate::deformation::native_base(doc,source)?;
    let unit=item.size[0].min(item.size[1])*0.32;
    type BaseCache=Mutex<Vec<(Arc<Evaluated>,f64,Arc<Evaluated>)>>;static BASE:OnceLock<BaseCache>=OnceLock::new();
    let cache=BASE.get_or_init(Default::default);
    if let Some((_,_,g))=cache.lock().unwrap().iter().find(|(a,u,_)|Arc::ptr_eq(a,&base)&&*u==unit){return Ok(g.clone())}
    let mesh=Arc::new((base.mesh.0.iter().map(|v|v.map(|x|(f64::from(x)*unit)as f32)).collect(),base.mesh.1.clone()));
    let g=Arc::new(Evaluated{mesh,uvs:base.uvs.clone(),normals:base.normals.clone(),regions:base.regions.clone(),lineage:(0..12).map(|i|Lineage{root:FACES[i/2],generated:None}).collect(),side_tint:base.side_tint,center:base.center});
    let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base,unit,g.clone()));Ok(g)
}
fn projection(g:&Evaluated,faces:&[usize],mode:Projection,preserve_aspect:bool)->Result<BTreeMap<usize,[[f64;2];3]>>{
    let axes=match mode{Projection::PlanarXy=>[0,1],Projection::PlanarXz=>[0,2],Projection::PlanarYz=>[1,2],Projection::Existing=>return Ok(BTreeMap::new())};
    let coords=|i:usize|axes.map(|axis|f64::from(g.mesh.0[i][axis]));
    let points=faces.iter().flat_map(|i|g.mesh.1[*i].map(coords));
    let mut min=[f64::INFINITY;2];let mut max=[f64::NEG_INFINITY;2];for p in points{for i in 0..2{min[i]=min[i].min(p[i]);max[i]=max[i].max(p[i]);}}
    let ext=[max[0]-min[0],max[1]-min[1]];if ext.iter().any(|v|!v.is_finite()||*v<1e-9){return Err(invalid("Planar UV selection has zero extent along a projected axis"));}
    let denom=if preserve_aspect{[ext[0].max(ext[1]);2]}else{ext};
    let mut out=BTreeMap::new();for &i in faces{
        let uv=g.mesh.1[i].map(|j|{let p=coords(j);std::array::from_fn(|d|(p[d]-(min[d]+max[d])*0.5)/denom[d]+0.5)});
        let area=(uv[1][0]-uv[0][0])*(uv[2][1]-uv[0][1])-(uv[1][1]-uv[0][1])*(uv[2][0]-uv[0][0]);
        if area.abs()<1e-12{return Err(invalid("Planar UV would collapse an edge-on selected triangle; choose another axis or a coherent face selection"));}
        out.insert(i,uv);
    }Ok(out)
}
pub fn apply(base:&Arc<Evaluated>,settings:&Settings)->Result<Arc<Evaluated>>{
    settings.validate()?;
    type Cache=Mutex<Vec<(Arc<Evaluated>,Settings,Arc<Evaluated>)>>;static CACHE:OnceLock<Cache>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
    if let Some((_,_,v))=cache.lock().unwrap().iter().find(|(a,s,_)|Arc::ptr_eq(a,base)&&s==settings){return Ok(v.clone())}
    let faces=selected(base,&settings.selection)?;
    let projected=projection(base,&faces,settings.projection,settings.preserve_aspect)?;
    let mut uvs:CornerUvs=base.uvs.as_ref().clone();
    for i in faces{
        let source=if settings.projection==Projection::Existing{uvs[i].ok_or_else(||invalid("Selected face lacks existing UVs; use a valid planar projection"))?}else{projected[&i]};
        let placed=source.map(|v|settings.affine(v));
        if placed.iter().flatten().any(|v|!v.is_finite()||v.abs()>1e6){return Err(invalid("UV Placement exceeds bounded chart extent"));}
        uvs[i]=Some(placed);
    }
    if &uvs==base.uvs.as_ref(){return Ok(base.clone())}
    let out=Arc::new(Evaluated{mesh:base.mesh.clone(),uvs:Arc::new(uvs),normals:base.normals.clone(),regions:base.regions.clone(),lineage:base.lineage.clone(),side_tint:base.side_tint,center:base.center});
    let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base.clone(),settings.clone(),out.clone()));Ok(out)
}
pub fn inspection(g:&Evaluated)->Result<serde_json::Value>{
    let groups=islands(g)?;
    Ok(serde_json::json!({"topologySha":topology(g)?,"chartSha":chart(g)?,"triangleCount":g.mesh.1.len(),"islandCount":groups.len(),"islands":groups.iter().take(64).map(|f|serde_json::json!({"seedFace":f[0],"faceCount":f.len()})).collect::<Vec<_>>(),"cubeRootLineage":g.lineage.len()==g.mesh.1.len(),"scope":"Actual evaluated native mesh face IDs; stale topology or island witnesses refuse."}))
}
