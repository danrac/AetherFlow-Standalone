//! Stand-alone CPU geometry spike. Link to pinned upstream meshoptimizer v1.0.
//! No production renderer hook: a geometric candidate is NOT yet a validated
//! artist LOD. Preserve source original for all parked/shaded/final requests.
use std::{collections::{BTreeSet, HashMap, HashSet, VecDeque}, mem::size_of,
    sync::{Arc, mpsc}, thread};

const VERSION:&str="meshoptimizer-1.0-73583c3/AF-attribute-spike-v1";
const FACE_LIMIT:usize=65_536;
const VERT_LIMIT:usize=100_000;
const CORNER_LIMIT:usize=FACE_LIMIT*3;
const CACHE_LIMIT:usize=64*1024*1024;
const ENTRY_LIMIT:usize=16;
const MIN_FACES:usize=128;
#[link(name="meshoptimizer",kind="static")]
unsafe extern "C" {
    fn meshopt_simplifyWithAttributes(destination:*mut u32,indices:*const u32,index_count:usize,
        vertex_positions:*const f32,vertex_count:usize,vertex_positions_stride:usize,
        vertex_attributes:*const f32,vertex_attributes_stride:usize,attribute_weights:*const f32,
        attribute_count:usize,vertex_lock:*const u8,target_index_count:usize,target_error:f32,
        options:u32,result_error:*mut f32)->usize;
}
#[derive(Clone,Debug,PartialEq)]
pub struct Source {
    pub vertices:Vec<[f32;3]>,
    pub faces:Vec<[usize;3]>,
    pub normals:Vec<Option<[[f64;3];3]>>,
    pub uvs:Vec<Option<[[f64;2];3]>>,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Eligibility {
    pub immutable_rigid:bool,
    pub single_material:bool,
    pub opaque:bool,
    pub displacement:bool,
    pub alpha_or_mask:bool,
    pub optical:bool,
}
impl Eligibility{
    fn supported(self)->bool{
        self.immutable_rigid&&self.single_material&&self.opaque&&!self.displacement&&!self.alpha_or_mask&&!self.optical
    }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq,Hash)]
pub struct Settings {
    // Integer parameters make exact settings/cache identity straightforward.
    pub target_percent:u8,
    pub error_ppm:u32,
}
impl Default for Settings{
    fn default()->Self{Self{target_percent:50,error_ppm:2_500}}
}
impl Settings{
    fn valid(self)->bool{(25..=75).contains(&self.target_percent)&&(1..=5000).contains(&self.error_ppm)}
}
#[derive(Clone,Debug)]
pub struct Candidate{
    pub mesh:Source,
    pub normalized_error:f32,
    pub original_aabb:([f32;3],[f32;3]),
    pub source_face_count:usize,
}
fn bounds(vertices:&[[f32;3]])->([f32;3],[f32;3]){
    let mut lo=[f32::INFINITY;3];let mut hi=[f32::NEG_INFINITY;3];
    for p in vertices{for i in 0..3{lo[i]=lo[i].min(p[i]);hi[i]=hi[i].max(p[i]);}}
    (lo,hi)
}
fn bits(x:f32)->u32{if x==0.{0}else{x.to_bits()}}
fn bits64(x:f64)->u64{if x==0.{0}else{x.to_bits()}}
fn edge(a:u32,b:u32)->(u32,u32){(a.min(b),a.max(b))}
fn sub(a:[f64;3],b:[f64;3])->[f64;3]{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dot(a:[f64;3],b:[f64;3])->f64{(0..3).map(|i|a[i]*b[i]).sum()}
fn area(a:[f32;3],b:[f32;3],c:[f32;3])->f64{
    let n=cross(sub(b.map(f64::from),a.map(f64::from)),sub(c.map(f64::from),a.map(f64::from)));
    dot(n,n)
}
#[derive(Debug,Eq,PartialEq)]
struct Topology{
    boundary:BTreeSet<(u32,u32)>,
    euler:i64,
}
/// Strict single connected orientable physical surface, complete valid
/// vertex links. Edge incidence alone would miss bow-tie vertices.
fn topology(indices:&[u32],vertex_count:usize)->Option<Topology>{
    if indices.is_empty()||indices.len()%3!=0||indices.iter().any(|x|*x as usize>=vertex_count){return None}
    let mut edges=HashMap::<(u32,u32),(u8,i8)>::new();
    let mut links=vec![Vec::<(u32,u32)>::new();vertex_count];
    let mut seen=HashSet::new();
    for t in indices.chunks_exact(3){
        let [a,b,c]=[t[0],t[1],t[2]];
        if a==b||b==c||a==c{return None}
        let mut key=[a,b,c];key.sort_unstable();if !seen.insert(key){return None}
        for (a,b,c) in [(a,b,c),(b,c,a),(c,a,b)]{
            let e=edges.entry(edge(a,b)).or_default();
            e.0+=1;e.1+=if a<b{1}else{-1};
            if e.0>2||(e.0==2&&e.1!=0){return None}
            links[a as usize].push((b,c));
        }
    }
    let boundary:BTreeSet<_>=edges.iter().filter_map(|(e,n)|(n.0==1).then_some(*e)).collect();
    let mut nverts=0usize;
    for link in &links{
        if link.is_empty(){continue}
        nverts+=1;
        let mut adjacent=HashMap::<u32,Vec<u32>>::new();
        for (a,b) in link{adjacent.entry(*a).or_default().push(*b);adjacent.entry(*b).or_default().push(*a);}
        let endpoints=adjacent.values().filter(|a|a.len()==1).count();
        if !matches!(endpoints,0|2)||adjacent.values().any(|a|a.is_empty()||a.len()>2){return None}
        let mut todo=vec![link[0].0];let mut reached=HashSet::new();
        while let Some(v)=todo.pop(){if reached.insert(v){todo.extend(&adjacent[&v]);}}
        if reached.len()!=adjacent.len(){return None}
    }
    // Single-component initial eligibility avoids disconnected shell loss.
    let mut todo=vec![indices[0]];let mut reached=HashSet::new();
    while let Some(v)=todo.pop(){if reached.insert(v){for &(a,b) in &links[v as usize]{todo.push(a);todo.push(b);}}}
    if reached.len()!=nverts{return None}
    Some(Topology{boundary,euler:nverts as i64-edges.len() as i64+(indices.len()/3) as i64})
}
fn border_edges(indices:&[u32])->Option<BTreeSet<(u32,u32)>>{
    let mut edges=HashMap::<(u32,u32),(u8,i8)>::new();
    for t in indices.chunks_exact(3){
        for (a,b) in [(t[0],t[1]),(t[1],t[2]),(t[2],t[0])]{
            if a==b{return None}
            let e=edges.entry(edge(a,b)).or_default();e.0+=1;e.1+=if a<b{1}else{-1};
            if e.0>2||(e.0==2&&e.1!=0){return None}
        }
    }
    Some(edges.into_iter().filter_map(|(e,n)|(n.0==1).then_some(e)).collect())
}
#[derive(Clone,Copy)]
struct Vertex{
    physical:u32,position:[f32;3],
    normal:[f64;3],uv:[f64;2],
}
#[derive(Hash,Eq,PartialEq)]
struct Key(u32,[u64;3],[u64;2]);

/// Make exact position/normal/UV wedges for meshoptimizer's single index
/// buffer. Preserve full original f64 corner attrs for reconstruction;
/// only simplification metric uses f32. Reject mixed/missing corners and
/// non-manifold physical geometry, not merely the split graphics topology.
pub fn generate(source:&Source,eligibility:Eligibility,settings:Settings)->Option<Candidate>{
    if !eligibility.supported()||!settings.valid()||source.faces.len()<MIN_FACES
        ||source.faces.len()>FACE_LIMIT||source.vertices.len()>VERT_LIMIT||
        source.vertices.is_empty()||source.normals.len()!=source.faces.len()||source.uvs.len()!=source.faces.len()
        ||source.vertices.iter().flatten().any(|x|!x.is_finite()||x.abs()>1e9){return None}
    let all_normals=source.normals.iter().all(Option::is_some);
    let all_uvs=source.uvs.iter().all(Option::is_some);
    // For an imported artist mesh, explicit complete normals and UVs are
    // required by this spike. Do not erase authored normals or guess maps.
    if !all_normals||!all_uvs{return None}
    let original_aabb=bounds(&source.vertices);
    let extent=(0..3).map(|i|original_aabb.1[i]-original_aabb.0[i]).fold(0.,f32::max);
    if !extent.is_finite()||extent<=1e-8{return None}
    let mut canonical=HashMap::<[u32;3],u32>::new();
    let mut physical_positions=Vec::new();
    let physical_ids:Vec<u32>=source.vertices.iter().map(|p|{
        let key=p.map(bits);
        *canonical.entry(key).or_insert_with(||{let i=physical_positions.len() as u32;physical_positions.push(*p);i})
    }).collect();
    let mut physical_indices=Vec::with_capacity(source.faces.len()*3);
    let mut vertices:Vec<Vertex>=Vec::new();
    let mut wedges=HashMap::<Key,u32>::new();
    let mut indices=Vec::with_capacity(source.faces.len()*3);
    for (f,t) in source.faces.iter().enumerate(){
        if t.iter().any(|j|*j>=source.vertices.len()){return None}
        let pp=t.map(|j|source.vertices[j]);
        if !area(pp[0],pp[1],pp[2]).is_finite()||area(pp[0],pp[1],pp[2])<=0.{return None}
        let normals=source.normals[f]?;
        let uvs=source.uvs[f]?;
        for c in 0..3{
            let phys=physical_ids[t[c]];let n=normals[c];let uv=uvs[c];
            if n.iter().chain(uv.iter()).any(|x|!x.is_finite())
                ||(dot(n,n)-1.).abs()>1e-4||uv.iter().any(|x|x.abs()>1024.){return None}
            let k=Key(phys,n.map(bits64),uv.map(bits64));
            let i=*wedges.entry(k).or_insert_with(||{
                let i=vertices.len() as u32;
                vertices.push(Vertex{physical:phys,position:pp[c],normal:n,uv});i
            });
            indices.push(i);physical_indices.push(phys);
        }
    }
    if vertices.len()>CORNER_LIMIT{return None}
    let before=topology(&physical_indices,physical_positions.len())?;
    let wedge_borders=border_edges(&indices)?;
    let mut wedge_count=vec![0usize;physical_positions.len()];
    for v in &vertices{wedge_count[v.physical as usize]+=1;}
    let boundary_verts:HashSet<u32>=wedge_borders.iter().flat_map(|(a,b)|[*a,*b]).collect();
    let locks:Vec<u8>=vertices.iter().enumerate().map(|(i,v)|u8::from(
        wedge_count[v.physical as usize]>1 || boundary_verts.contains(&(i as u32)) ||
        (0..3).any(|j|original_aabb.0[j]<original_aabb.1[j] && (v.position[j]==original_aabb.0[j]||v.position[j]==original_aabb.1[j]))
    )).collect();
    let positions:Vec<[f32;3]>=vertices.iter().map(|v|v.position).collect();
    let attrs:Vec<[f32;5]>=vertices.iter().map(|v|[v.normal[0] as f32,v.normal[1] as f32,v.normal[2] as f32,
        v.uv[0] as f32,v.uv[1] as f32]).collect();
    let weights=[1.,1.,1.,1.,1.];
    let mut output=vec![0u32;indices.len()];
    let target=(source.faces.len()*settings.target_percent as usize/100).max(4)*3;
    let tolerance=settings.error_ppm as f32*1e-6;
    let mut error=0f32;
    // Pinned v1.0 ABI: inputs and output storage are valid and bounded,
    // indices validated, attribute_count five, strides measured bytes,
    // use LockBorder only. No permissive, prune, sloppy, vertex-update.
    let count=unsafe{meshopt_simplifyWithAttributes(output.as_mut_ptr(),indices.as_ptr(),indices.len(),
        positions.as_ptr().cast(),positions.len(),size_of::<[f32;3]>(),attrs.as_ptr().cast(),size_of::<[f32;5]>(),
        weights.as_ptr(),5,locks.as_ptr(),target,tolerance,1,&mut error)};
    if count==0||count%3!=0||count>indices.len()||count*100>indices.len()*90
        ||!error.is_finite()||error<0.||error>tolerance{return None}
    output.truncate(count);
    if output.iter().any(|i|*i as usize>=vertices.len()){return None}
    let used:HashSet<u32>=output.iter().copied().collect();
    if locks.iter().enumerate().any(|(i,l)|*l!=0&&!used.contains(&(i as u32))){return None}
    if border_edges(&output)?!=wedge_borders{return None}
    let physical_after:Vec<_>=output.iter().map(|i|vertices[*i as usize].physical).collect();
    if topology(&physical_after,physical_positions.len())?!=before{return None}
    let mut mesh=Source{vertices:vec![],faces:vec![],normals:vec![],uvs:vec![]};
    let mut remap=HashMap::<u32,usize>::new();
    for t in output.chunks_exact(3){
        let v=[vertices[t[0] as usize],vertices[t[1] as usize],vertices[t[2] as usize]];
        if area(v[0].position,v[1].position,v[2].position)<=0.{return None}
        let face=std::array::from_fn(|i|*remap.entry(v[i].physical).or_insert_with(||{
            let idx=mesh.vertices.len();mesh.vertices.push(v[i].position);idx
        }));
        mesh.faces.push(face);
        mesh.normals.push(Some(v.map(|v|v.normal)));
        mesh.uvs.push(Some(v.map(|v|v.uv)));
    }
    if bounds(&mesh.vertices)!=original_aabb{return None}
    Some(Candidate{mesh,normalized_error:error,original_aabb,source_face_count:source.faces.len()})
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Tier {Original,Reduced}
/// Conservative screen-error policy. Caller must calculate *full viewport*
/// projected AABB diameter using original bounds and account for anisotropic
/// transforms/near clipping. Error is the simplifier estimate, not a formal
/// Hausdorff guarantee. Native visual qualification is a separate hard gate.
pub fn choose(previous:Tier,layout_motion_eligible:bool,diameter_px:f64,error:f32,qualified:bool)->Tier{
    if !layout_motion_eligible||!qualified||!diameter_px.is_finite()||diameter_px<0.||!error.is_finite()||error<0.{return Tier::Original}
    let (diameter,budget)=if previous==Tier::Reduced{(220.,0.8)}else{(160.,0.5)};
    if diameter_px<=diameter&&diameter_px*f64::from(error)<=budget{Tier::Reduced}else{Tier::Original}
}
fn bytes(m:&Source)->usize{
    m.vertices.capacity()*size_of::<[f32;3]>()+m.faces.capacity()*size_of::<[usize;3]>()
        +m.normals.capacity()*size_of::<Option<[[f64;3];3]>>() +m.uvs.capacity()*size_of::<Option<[[f64;2];3]>>()
}
struct Entry{
    original:Arc<Source>,
    source_generation:u64,
    settings:Settings,
    result:Option<Arc<Candidate>>,
    bytes:usize,
}
struct Job{
    original:Arc<Source>,source_generation:u64,settings:Settings,
    epoch:u64,receiver:mpsc::Receiver<Option<Candidate>>,
}
#[derive(Default)]
pub struct Cache{
    entries:VecDeque<Entry>,bytes:usize,epoch:u64,pending:Option<Job>,
}
impl Cache{
    pub fn version()->&'static str{VERSION}
    /// Exactly one outstanding CPU generation job total. No camera-event
    /// backlog; miss returns original immediately. Negative results cached
    /// as well. Clear invalidates epoch, but doesn't start a second worker
    /// while old worker is still running. No disk writes or network.
    pub fn request(&mut self,source:&Arc<Source>,source_generation:u64,settings:Settings,eligible:Eligibility)
        ->Option<Arc<Candidate>>
    {
        if let Some(job)=self.pending.as_ref(){
            match job.receiver.try_recv(){
                Ok(result)=>{
                    let job=self.pending.take().unwrap();
                    if job.epoch==self.epoch{
                        let result=result.map(Arc::new);
                        let b=bytes(&job.original)+result.as_ref().map_or(0,|r|bytes(&r.mesh));
                        if b<=CACHE_LIMIT{
                            while self.entries.len()>=ENTRY_LIMIT||self.bytes+b>CACHE_LIMIT{
                                let Some(old)=self.entries.pop_front()else{break};self.bytes-=old.bytes;
                            }
                            self.bytes+=b;self.entries.push_back(Entry{original:job.original,
                                source_generation:job.source_generation,settings:job.settings,result,bytes:b});
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;}
                Err(mpsc::TryRecvError::Empty)=>{}
            }
        }
        if !eligible.supported()||!settings.valid()||bytes(source)>CACHE_LIMIT/2{return None}
        if let Some(i)=self.entries.iter().position(|e|Arc::ptr_eq(&e.original,source)
            &&e.source_generation==source_generation&&e.settings==settings){
            let e=self.entries.remove(i).unwrap();let r=e.result.clone();self.entries.push_back(e);return r
        }
        if self.pending.is_none(){
            let owner=source.clone();let (tx,rx)=mpsc::sync_channel(1);
            let ok=thread::Builder::new().name("aetherflow-lod-spike".into()).spawn(move||{
                let _=tx.send(generate(&owner,eligible,settings));
            });
            if ok.is_ok(){self.pending=Some(Job{original:source.clone(),source_generation,settings,epoch:self.epoch,receiver:rx});}
        }
        None
    }
    pub fn clear(&mut self){self.epoch=self.epoch.wrapping_add(1);self.entries.clear();self.bytes=0}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn eligible()->Eligibility{Eligibility{immutable_rigid:true,single_material:true,opaque:true,
        displacement:false,alpha_or_mask:false,optical:false}}
    // Subdivided open planar surface with affine UV; preserve border and
    // demonstrate real topological geometric simplification, not face dropping.
    fn grid(n:usize)->Source{
        let mut m=Source{vertices:vec![],faces:vec![],normals:vec![],uvs:vec![]};
        for y in 0..=n{for x in 0..=n{m.vertices.push([x as f32/n as f32,y as f32/n as f32,0.])}}
        for y in 0..n{for x in 0..n{
            let a=y*(n+1)+x;let b=a+1;let c=a+n+1;let d=c+1;
            for t in [[a,b,c],[b,d,c]]{
                m.faces.push(t);m.normals.push(Some([[0.,0.,1.];3]));
                m.uvs.push(Some(t.map(|i|[m.vertices[i][0] as f64,m.vertices[i][1] as f64])));
            }
        }}
        m
    }
    #[test]fn actual_simplification_affine_uv_plane(){
        let source=grid(24);
        let c=generate(&source,eligible(),Settings::default()).expect("real meshopt reduction");
        eprintln!("affine mapped grid: {} → {} triangles, {} → {} vertices, normalized error {}",source.faces.len(),c.mesh.faces.len(),source.vertices.len(),c.mesh.vertices.len(),c.normalized_error);
        assert!(c.mesh.faces.len()*100<=source.faces.len()*90);
        assert_eq!(bounds(&c.mesh.vertices),bounds(&source.vertices));
        let mut surface_area=0.;
        for (i,t) in c.mesh.faces.iter().enumerate(){
            let p=t.map(|j|c.mesh.vertices[j]);
            let n=cross(sub(p[1].map(f64::from),p[0].map(f64::from)),sub(p[2].map(f64::from),p[0].map(f64::from)));
            assert!(n[2]>0.);surface_area+=n[2]*0.5;
            assert_eq!(c.mesh.normals[i],Some([[0.,0.,1.];3]));
            assert_eq!(c.mesh.uvs[i],Some(p.map(|p|[p[0] as f64,p[1] as f64])));
        }
        assert!((surface_area-1.).abs()<1e-6);
        assert_eq!(source.faces.len(),24*24*2);
        assert!(certify(&source,&c),"independent geometric witness");
    }
    fn cylinder(around:usize,height:usize)->Source{
        let mut m=Source{vertices:vec![],faces:vec![],normals:vec![],uvs:vec![]};
        for y in 0..=height{for x in 0..around{
            let t=std::f64::consts::TAU*x as f64/around as f64;
            m.vertices.push([t.cos() as f32,y as f32/height as f32,t.sin() as f32]);
        }}
        for y in 0..height{for x in 0..around{
            // Separate UV wedges at the periodic seam, same physical vertex.
            let a=y*around+x;let b=y*around+(x+1)%around;let c=a+around;let d=b+around;
            let uv0=[x as f64/around as f64,y as f64/height as f64];
            let uv1=[(x+1) as f64/around as f64,uv0[1]];
            let uv2=[uv0[0],(y+1) as f64/height as f64];
            let uv3=[uv1[0],uv2[1]];
            for (t,uv) in [([a,c,b],[uv0,uv2,uv1]),([b,c,d],[uv1,uv2,uv3])]{
                m.faces.push(t);m.uvs.push(Some(uv));
                m.normals.push(Some(t.map(|i|{
                    let k=i%around;let a=std::f64::consts::TAU*k as f64/around as f64;
                    [a.cos(),0.,a.sin()]
                })));
            }
        }}
        m
    }
    #[test]fn periodic_uv_seam_retained_or_candidate_refused(){
        let source=cylinder(32,12);
        if let Some(c)=generate(&source,eligible(),Settings::default()){
            eprintln!("curved periodic UV cylinder: {} → {} triangles, {} → {} vertices, normalized error {}",source.faces.len(),c.mesh.faces.len(),source.vertices.len(),c.mesh.vertices.len(),c.normalized_error);
            assert!(c.mesh.faces.len()<source.faces.len());
            assert!(certify(&source,&c),"independent cylinder witness");
            // Exact seam vertices and both u=0 and u=1 wedge values.
            for y in 0..=12{
                let position=source.vertices[y*32];
                let mut seam=[false;2];
                for (f,t) in c.mesh.faces.iter().enumerate(){for j in 0..3{
                    if c.mesh.vertices[t[j]]==position{
                        let uv=c.mesh.uvs[f].unwrap()[j];
                        if uv[0]==0.{seam[0]=true}
                        if uv[0]==1.{seam[1]=true}
                    }
                }}
                assert_eq!(seam,[true,true]);
            }
        } else {eprintln!("curved periodic UV cylinder: refused by conservative topology/error gate");} // refusal is valid for this conservative topology/error policy.
    }
    #[test]fn shared_async_cache_uses_same_candidate_and_invalidates_generation(){
        let src=Arc::new(grid(24));let mut cache=Cache::default();let s=Settings::default();
        let wait=|cache:&mut Cache,generation:u64|{
            let start=std::time::Instant::now();
            loop{
                if let Some(c)=cache.request(&src,generation,s,eligible()){break c}
                assert!(start.elapsed()<std::time::Duration::from_secs(15),"LOD CPU job failed");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        assert!(cache.request(&src,1,s,eligible()).is_none());
        let a=wait(&mut cache,1);let b=wait(&mut cache,1);
        assert!(Arc::ptr_eq(&a,&b));
        cache.clear();let c=wait(&mut cache,2);
        assert!(!Arc::ptr_eq(&a,&c));
    }
    #[test]fn rejects_optical_displacement_missing_attrs_and_nonmanifold(){
        let source=grid(16);let mut e=eligible();e.optical=true;
        assert!(generate(&source,e,Settings::default()).is_none());
        e=eligible();e.displacement=true;assert!(generate(&source,e,Settings::default()).is_none());
        let mut bad=source.clone();bad.uvs[0]=None;assert!(generate(&bad,eligible(),Settings::default()).is_none());
        let mut bad=source.clone();bad.faces[1]=bad.faces[0];assert!(generate(&bad,eligible(),Settings::default()).is_none());
    }
    #[test]fn no_qualification_no_lod_and_hysteresis(){
        assert_eq!(choose(Tier::Original,true,100.,0.002,false),Tier::Original);
        assert_eq!(choose(Tier::Original,true,150.,0.002,true),Tier::Reduced);
        assert_eq!(choose(Tier::Reduced,true,190.,0.002,true),Tier::Reduced);
        assert_eq!(choose(Tier::Reduced,true,250.,0.002,true),Tier::Original);
        assert_eq!(choose(Tier::Reduced,false,100.,0.002,true),Tier::Original);
    }
}

// Geometry-only independent sampled oracle used during asynchronous cache
// construction, NOT a production pixel renderer. Six axial and eight
// diagonal views. A candidate may still be refused by held-out GPU tests.
#[derive(Clone,Copy)]
struct Witness{depth:f64,normal:[f64;3],uv:[f64;2]}
const GRID:usize=96;
const VIEW_SAMPLE_LIMIT:usize=3_000_000;
fn normalized(v:[f64;3])->Option<[f64;3]>{
    let l=dot(v,v).sqrt();(l>1e-12&&l.is_finite()).then(||v.map(|x|x/l))
}
fn witnesses(mesh:&Source,aabb:([f32;3],[f32;3]),direction:[f64;3])->Option<Vec<Option<Witness>>>{
    let direction=normalized(direction)?;
    let up=if direction[1].abs()>0.9{[1.,0.,0.]}else{[0.,1.,0.]};
    let right=normalized(cross(up,direction))?;
    let up=cross(direction,right);
    let center: [f64;3]=std::array::from_fn(|i|(aabb.0[i] as f64+aabb.1[i] as f64)*0.5);
    let extent=(0..3).map(|i|f64::from(aabb.1[i])-f64::from(aabb.0[i])).fold(0.,f64::max);
    if extent<=0.{return None}
    let scale=(GRID-4)as f64/(extent*3f64.sqrt());
    let p=|q:[f32;3]|{
        let q=sub(q.map(f64::from),center);
        [GRID as f64*0.5+scale*dot(right,q),GRID as f64*0.5+scale*dot(up,q),dot(direction,q)/extent]
    };
    let points:Vec<_>=mesh.vertices.iter().map(|v|p(*v)).collect();
    let mut out=vec![None;GRID*GRID];let mut samples=0usize;
    let orient=|a:[f64;3],b:[f64;3],x:f64,y:f64|(b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]);
    for (i,face) in mesh.faces.iter().enumerate(){
        let [a,b,c]=face.map(|j|points[j]);
        let area=orient(a,b,c[0],c[1]);
        if area.abs()<1e-9{continue}
        let low=|a:f64,b:f64,c:f64|a.min(b).min(c).floor().clamp(0.,(GRID-1)as f64)as usize;
        let high=|a:f64,b:f64,c:f64|a.max(b).max(c).ceil().clamp(0.,(GRID-1)as f64)as usize;
        let n=mesh.normals[i]?;let uv=mesh.uvs[i]?;
        for y in low(a[1],b[1],c[1])..=high(a[1],b[1],c[1]){
            for x in low(a[0],b[0],c[0])..=high(a[0],b[0],c[0]){
                samples+=1;if samples>VIEW_SAMPLE_LIMIT{return None}
                let x0=x as f64+0.5;let y0=y as f64+0.5;
                let w=[orient(b,c,x0,y0)/area,orient(c,a,x0,y0)/area,orient(a,b,x0,y0)/area];
                if w.iter().any(|x|*x < -1e-10){continue}
                let depth=a[2]*w[0]+b[2]*w[1]+c[2]*w[2];
                if out[y*GRID+x].as_ref().is_some_and(|old:&Witness|old.depth>=depth){continue}
                let normal=normalized(std::array::from_fn(|j|(0..3).map(|k|n[k][j]*w[k]).sum()))?;
                let uv=std::array::from_fn(|j|(0..3).map(|k|uv[k][j]*w[k]).sum());
                out[y*GRID+x]=Some(Witness{depth,normal,uv});
            }
        }
    }
    Some(out)
}
fn certify(original:&Source,candidate:&Candidate)->bool{
    let aabb=candidate.original_aabb;
    let mut dirs=vec![[1.,0.,0.],[-1.,0.,0.],[0.,1.,0.],[0.,-1.,0.],[0.,0.,1.],[0.,0.,-1.]];
    for x in [-1.,1.]{for y in [-1.,1.]{for z in [-1.,1.]{dirs.push([x,y,z]);}}}
    let mut hits=0;
    for dir in dirs{
        let Some(a)=witnesses(original,aabb,dir)else{return false};
        let Some(b)=witnesses(&candidate.mesh,aabb,dir)else{return false};
        let mut differences=0;let mut covered=0;
        for (i,(a0,b0)) in a.iter().zip(&b).enumerate(){
            if a0.is_some()||b0.is_some(){covered+=1}
            match (a0,b0){
                (Some(a),Some(b))=>{
                    hits+=1;
                    if (a.depth-b.depth).abs()>0.005||dot(a.normal,b.normal)<0.9902680687
                        ||(0..2).any(|j|(a.uv[j]-b.uv[j]).abs()>0.012){return false}
                }
                (None,None)=>{}
                _=>{
                    differences+=1;
                    // A changed coverage sample must be within one sampled
                    // cell of the other silhouette (no disappearing islands).
                    let other=if a0.is_some(){&b}else{&a};
                    let (x,y)=(i%GRID,i/GRID);
                    if !(y.saturating_sub(1)..=(y+1).min(GRID-1)).any(|yy|
                        (x.saturating_sub(1)..=(x+1).min(GRID-1)).any(|xx|other[yy*GRID+xx].is_some())){
                        return false
                    }
                }
            }
        }
        if differences*100>covered.max(1)*2{return false}
    }
    hits>0
}

// Actual native source selection adapter. Only a preview Layout work-copy
// explicitly annotated by Studio is admitted. Cache owns source Arc and
// derived mesh/normal/UV Arcs; all ordinary and MoGraph draws use same key.
use crate::{document::{Document,Layer,ProjectItem},media::{MeshGeometry,CornerNormals,CornerUvs}};
#[derive(Clone,PartialEq,Eq)]
struct TextureIdentity{
    path:String,bytes:u64,modified:std::time::SystemTime,
}
fn texture_key(item:Option<&ProjectItem>)->Option<Option<TextureIdentity>>{
    let Some(item)=item else{return Some(None)};
    let path=item.path.as_ref()?;
    let meta=std::fs::metadata(path).ok()?;
    Some(Some(TextureIdentity{path:path.clone(),bytes:meta.len(),modified:meta.modified().ok()?}))
}
pub(crate) struct NativeLod{
    pub mesh:Arc<MeshGeometry>,
    pub normals:Arc<CornerNormals>,
    // UVs retained for future actual textured preview. Layout does not sample
    // them; no reduced face index ever reaches Shaded or optical passes.
    _uvs:Arc<CornerUvs>,
    error:f32,
    bytes:usize,
}
struct NativeEntry{
    source:Arc<MeshGeometry>,texture:Option<TextureIdentity>,result:Option<Arc<NativeLod>>,bytes:usize,
}
struct NativeJob{
    source:Arc<MeshGeometry>,texture:Option<TextureIdentity>,epoch:u64,
    receiver:mpsc::Receiver<Option<Arc<NativeLod>>>,
}
#[derive(Default)]
struct NativeCache{
    entries:VecDeque<NativeEntry>,
    bytes:usize,
    pending:Option<NativeJob>,
    epoch:u64,
    choices:VecDeque<(String,String,String,std::sync::Weak<MeshGeometry>,Tier)>,
}
static NATIVE_CACHE:std::sync::OnceLock<std::sync::Mutex<NativeCache>>=std::sync::OnceLock::new();
fn native_cache()->&'static std::sync::Mutex<NativeCache>{NATIVE_CACHE.get_or_init(Default::default)}
pub(crate) fn purge(){
    if let Ok(mut c)=native_cache().lock(){c.epoch=c.epoch.wrapping_add(1);c.entries.clear();c.choices.clear();c.bytes=0;}
}
fn source_bytes(source:&MeshGeometry)->usize{
    source.0.capacity()*size_of::<[f32;3]>()+source.1.capacity()*size_of::<[usize;3]>()
}
/// Do not inspect the neutral Layout shader for eligibility: it intentionally
/// hides authored material optics/displacement. The authored surface route
/// must see actual assigned maps and transparency.
pub(crate) fn select(doc:&Document,layer:&Layer,item:&ProjectItem,occurrence:&str,
    source:&Arc<MeshGeometry>,diameter_px:f64,screen_error_scale:f64,opacity:f64)->Option<Arc<NativeLod>>
{
    if !crate::scene_render_settings::layout_motion_lod_active(doc)||opacity!=1.
        ||item.primitive.is_some()||source.1.len()<MIN_FACES||source.1.len()>FACE_LIMIT
        ||!diameter_px.is_finite()||!screen_error_scale.is_finite()||diameter_px>96.
        ||!crate::scene_render_settings::layout_geometry(doc,layer)
        ||item.color_linear[3]!=1.{return None}
    let surface=crate::lighting::authored_surface(doc,&layer.id)?;
    // Imported normals must already be active on the Layout shader; otherwise
    // changing triangulation would alter flat normal shading.
    if !surface.enabled||!surface.imported_normals||surface.transmission!=0.||
        surface.transmission_roughness!=0.||surface.subsurface!=0.||
        surface.maps.displacement!=0.||surface.maps.height.is_some()||
        !surface.maps.workflow.is_empty()||!surface.maps.recipes.is_empty()||
        surface.mapping.has_transparent_border()||surface.mapping.scale.iter().any(|v|v.abs()>1.){return None}
    let texture=match surface.texture.as_ref(){
        Some(id)=>Some(doc.assets.iter().find(|a|a.id==*id&&a.kind=="image")?),
        None=>None,
    };
    let key=texture_key(texture)?;
    let mut cache=native_cache().try_lock().ok()?;
    if let Some(job)=cache.pending.as_ref(){
        match job.receiver.try_recv(){
            Ok(result)=>{
                let job=cache.pending.take()?;
                if job.epoch==cache.epoch{
                    let bytes=source_bytes(&job.source)+result.as_ref().map_or(0,|r|r.bytes);
                    if bytes<=CACHE_LIMIT{
                        while cache.entries.len()>=ENTRY_LIMIT||cache.bytes+bytes>CACHE_LIMIT{
                            let Some(old)=cache.entries.pop_front()else{break};cache.bytes-=old.bytes;
                        }
                        cache.bytes+=bytes;cache.entries.push_back(NativeEntry{source:job.source,texture:job.texture,result,bytes});
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected)=>{cache.pending=None;}
            Err(mpsc::TryRecvError::Empty)=>{}
        }
    }
    // Generation request only below entry threshold. Use one bounded CPU
    // worker, no backlog, and continue drawing original while it runs.
    if let Some(i)=cache.entries.iter().position(|e|Arc::ptr_eq(&e.source,source)&&e.texture==key){
        let entry=cache.entries.remove(i)?;
        let candidate=entry.result.clone();cache.entries.push_back(entry);
        let pos=cache.choices.iter().position(|(d,c,l,m,_)|*d==doc.document_id&&*c==doc.composition().id
            &&l==occurrence&&m.upgrade().is_some_and(|m|Arc::ptr_eq(&m,source)));
        let previous=pos.and_then(|p|cache.choices.remove(p)).map_or(Tier::Original,|x|x.4);
        let Some(candidate)=candidate else{return None};
        // Extra conservative bounds against actual projected source size and
        // transform-scale error; certification isn't a universal guarantee.
        // Representative oracle checked same geometry at 96 cells.
        let limit=if previous==Tier::Reduced{(96.,0.8)}else{(64.,0.5)};
        let tier=if diameter_px<=limit.0 && screen_error_scale*f64::from(candidate.error)<=limit.1{
            Tier::Reduced
        }else{Tier::Original};
        if cache.choices.len()>=1024{cache.choices.pop_front();}
        cache.choices.push_back((doc.document_id.clone(),doc.composition().id.clone(),occurrence.into(),Arc::downgrade(source),tier));
        if tier==Tier::Reduced{
            crate::profile_capture::count("3D Layout LOD reduced faces",candidate.mesh.1.len() as u64);
            crate::profile_capture::count("3D Layout LOD source faces",source.1.len() as u64);
            return Some(candidate)
        }
        return None
    }
    if diameter_px>64.||cache.pending.is_some()||source_bytes(source)>CACHE_LIMIT/4{return None}
    let path=item.path.clone()?;
    let owner=source.clone();let texture=texture.cloned();let job_key=key.clone();
    let (tx,rx)=mpsc::sync_channel(1);
    let expected_epoch=cache.epoch;
    let ok=thread::Builder::new().name("aetherflow-lod".into()).spawn(move||{
        let result=(||{
            let (mesh,normals,uvs)=crate::media::mesh_lod_inputs(std::path::Path::new(&path)).ok()?;
            if !Arc::ptr_eq(&owner,&mesh){return None}
            if texture_key(texture.as_ref())?!=job_key{return None}
            if let Some(texture)=&texture{
                // Existing verified raw still alpha proof; async avoids
                // re-decoding material assets on the viewport render path.
                if !crate::mesh_texture::opaque_direct_still_for_secondary(texture,&||false).ok()?{return None}
            }
            if texture_key(texture.as_ref())?!=job_key{return None}
            let source=Source{vertices:mesh.0.clone(),faces:mesh.1.clone(),normals:(*normals).clone(),uvs:(*uvs).clone()};
            let eligible=Eligibility{immutable_rigid:true,single_material:true,opaque:true,
                displacement:false,alpha_or_mask:false,optical:false};
            let c=generate(&source,eligible,Settings::default())?;
            if !certify(&source,&c){return None}
            let bytes=bytes(&c.mesh);
            Some(Arc::new(NativeLod{mesh:Arc::new((c.mesh.vertices,c.mesh.faces)),normals:Arc::new(c.mesh.normals),
                _uvs:Arc::new(c.mesh.uvs),error:c.normalized_error,bytes}))
        })();
        let _=tx.send(result);
    });
    if ok.is_ok(){cache.pending=Some(NativeJob{source:source.clone(),texture:key,epoch:expected_epoch,receiver:rx});}
    None
}

#[cfg(test)]
mod native_acceptance{
    use super::*;
    use crate::{document::Time,editor,lighting,media,mograph3d,primitives,render,scene_render_settings as settings};
    #[test]
    #[ignore="native GPU, actual OBJ and mapped MoGraph; coordinated lease only"]
    fn native_layout_motion_lod_import_and_mograph(){
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-lod-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let run=||{
            // Deterministic independently authored UV grid source. Artist
            // curved import/held-out angles and checker Shaded evidence are
            // additional acceptance requirements, not implied by this test.
            let n=24usize;let mut obj=String::new();
            for y in 0..=n{for x in 0..=n{obj.push_str(&format!("v {} {} 0\n",x as f64/n as f64,y as f64/n as f64));}}
            for y in 0..=n{for x in 0..=n{obj.push_str(&format!("vt {} {}\n",x as f64/n as f64,y as f64/n as f64));}}
            obj.push_str("vn 0 0 1\n");
            for y in 0..n{for x in 0..n{
                let a=y*(n+1)+x+1;let b=a+1;let c=a+n+1;let d=c+1;
                obj.push_str(&format!("f {a}/{a}/1 {b}/{b}/1 {c}/{c}/1\nf {b}/{b}/1 {d}/{d}/1 {c}/{c}/1\n"));
            }}
            let path=root.join("mapped-grid.obj");std::fs::write(&path,obj).unwrap();
            let png=root.join("checker.png");
            let img=image::RgbImage::from_fn(32,32,|x,y|if (x/4+y/4)%2==0{image::Rgb([255,30,20])}else{image::Rgb([20,220,60])});
            img.save(&png).unwrap();
            let mut d=editor::blank();
            d.composition_mut().width=640;d.composition_mut().height=360;
            d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();
            let (mut d,src)=primitives::add(&d,"cube").unwrap();
            let layer=d.composition_mut().layers.iter_mut().find(|l|l.id==src).unwrap();
            layer.visible=false;let id=layer.source.clone().unwrap();
            let tr=layer.object_transform.as_mut().unwrap();tr.position=[0.,0.,0.];
            tr.rotation=[0.;3];tr.scale=[0.10;3];
            *d.assets.iter_mut().find(|a|a.id==id).unwrap()=media::import(&path,&root,id.clone()).unwrap();
            let texture_id=editor::unique_layer_id(&d);
            d.assets.push(media::import(&png,&root,texture_id.clone()).unwrap());
            editor::feature(&mut d,"media-sources.v1");
            let light=lighting::light(&d);
            lighting::set(&mut d,&src,lighting::Surface{enabled:true,imported_normals:true,
                texture:Some(texture_id),..Default::default()},light).unwrap();
            let (mut d,owner)=mograph3d::create(&d,&src).unwrap();
            let control=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
            control.object_transform.as_mut().unwrap().position=[200.,170.,0.];
            control.modifiers[1].copies=3;
            control.modifiers[1].values.insert("x".into(),80.);
            d.validate().unwrap();
            assert!(settings::layout_scene(&d));
            let authored=d.serialize().unwrap();let t=Time::new(0,1).unwrap();
            let final_before=render::at_time_gpu_cancelable(&d,t,&||false).unwrap().readback_image().unwrap();
            let mut parked=d.clone();settings::request_layout_viewport(&mut parked);
            let mut moving=parked.clone();settings::request_layout_motion_lod(&mut moving,1.);
            let preview=|doc:&Document|render::at_time_gpu_preview_cancelable(doc,t,1,&||false).unwrap().readback_image().unwrap();
            let original=preview(&parked);assert!(original.pixels.iter().any(|p|p[3]>0.));
            let start=std::time::Instant::now();let mut reduced=None;
            loop{
                let capture=crate::profile_capture::begin();let image=preview(&moving);let r=capture.finish_report();
                let count=|name:&str|r.counters.iter().find(|c|c.label==name).map_or(0,|c|c.sum);
                let faces=count("3D Layout LOD reduced faces");
                if faces>0{
                    assert!(faces<count("3D Layout LOD source faces"));
                    assert!(count("3D Layout LOD source faces")>=2*1152,"shared native MoGraph source must serve multiple occurrences");
                    reduced=Some(image);break;
                }
                if start.elapsed()>std::time::Duration::from_secs(20){break}
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let reduced=reduced.expect("actual certified LOD used by GPU preview");
            assert_eq!(reduced.pixels.len(),original.pixels.len());
            let mut changed=0;
            for (a,b) in reduced.pixels.iter().zip(&original.pixels){
                if (a[3]-b[3]).abs()>1e-5{changed+=1;}
                assert!(a.iter().zip(b).all(|(a,b)|(a-b).abs()<0.012),"flat mapped grid visual parity");
            }
            assert_eq!(changed,0,"planar grid coverage");
            assert_eq!(preview(&parked).pixels,original.pixels);
            let final_after=render::at_time_gpu_cancelable(&moving,t,&||false).unwrap().readback_image().unwrap();
            assert_eq!(final_before.pixels,final_after.pixels);
            assert_eq!(d.serialize().unwrap(),authored);
        };
        run();purge();let _=std::fs::remove_dir_all(&root);
    }
}
