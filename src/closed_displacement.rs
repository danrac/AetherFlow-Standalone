//! Explicit native closed-primitive normal displacement. Source topology and
//! UV charts remain independent: every dyadic edge point shares one indexed
//! world vertex. Hard edges are pinned/tapered; smooth chart seams reconcile
//! distinct height samples at the same geometric point. No imported/live recipes.
use crate::{error,Result,media::{MeshGeometry,CornerUvs},primitives::Primitive};
use std::{collections::{BTreeMap,BTreeSet,VecDeque},sync::{Arc,Weak,Mutex,OnceLock}};

pub(crate) const FEATURE:&str="closed-normal-displacement.v1";
pub(crate) const BEVEL_FEATURE:&str="beveled-normal-displacement.v1";
pub(crate) const STONE_CAP_FEATURE:&str="chip-stone-front-cap-height.v1";
const MAX_FACES:usize=16384;
type V=[f64;3];
type Uv=[f64;2];
type Key=[(usize,u16);3];
fn fail(message:&str)->crate::Error{error("UNSUPPORTED_DISPLACEMENT","closedSurfaceNormal",message)}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn length(a:V)->f64{dot(a,a).sqrt()}
fn normalize(a:V)->V{let l=length(a);if l>1e-12 {a.map(|x|x/l)}else{[0.;3]}}
fn bevel(p:&Primitive)->Option<(f64,f64)>{
    match p.geometry.as_ref(){
        Some(crate::geometry::Geometry::Solid(s))=>match s.form{
            crate::profile_solid::Form::Bevel{depth,width}|crate::profile_solid::Form::RoundedBevel{depth,width,..}=>Some((depth,width)),_=>None,
        },_=>None,
    }
}
pub(crate) fn is_bevel(p:&Primitive)->bool {bevel(p).is_some()}
fn rounded_form(p:&Primitive)->Option<crate::profile_solid::Form>{
    match p.geometry.as_ref(){
        Some(crate::geometry::Geometry::Solid(s)) if matches!(s.form,crate::profile_solid::Form::RoundedBevel{..})=>Some(s.form),
        _=>None,
    }
}
fn legacy_bevel(p:&Primitive)->bool{is_bevel(p)&&rounded_form(p).is_none()}
fn fine(p:&Primitive)->bool{
    matches!(p.geometry.as_ref(),Some(crate::geometry::Geometry::Solid(s)) if s.fine_relief)
}
fn sharp_edge(p:&Primitive)->bool{matches!(p.geometry.as_ref(),Some(crate::geometry::Geometry::Solid(s)) if s.edge_relief&&s.fine_relief&&matches!(s.form,crate::profile_solid::Form::RoundedBevel{..}))}
fn edge_detail(p:&Primitive,coarse:bool)->Option<u8>{
    if !sharp_edge(p){return None}
    let Some(crate::geometry::Geometry::Solid(s))=&p.geometry else{unreachable!()};
    let levels=s.linear_levels.unwrap_or([2,2]);
    Some(if coarse{0}else if crate::scene_render_settings::preview_detail_active(){levels[0]}else{levels[1]})
}
// The native convex StoneModifiers evaluator has exact source lineage.
// Admit only the Profile extrusion followed by planar chip and/or one
// ordinary bevel. Other terminal geometry fields and arbitrary meshes
// never inherit this certificate.
fn stone_cap_depth(p:&Primitive)->Option<f64>{
    let crate::geometry::Geometry::StoneModifiers(s)=p.geometry.as_ref()? else{return None};
    let crate::stone_modifiers::Source::Profile{depth,..}=&s.source else{return None};
    let mut active=false;
    for op in &s.steps{match op{
        crate::stone_modifiers::Step::FractureChip{bypass,..}=>active|=!*bypass,
        crate::stone_modifiers::Step::EdgeBevel{segments:1,profile:None,bypass,..}=>active|=!*bypass,
        _=>return None,
    }}
    active.then_some(*depth)
}
pub(crate) fn is_stone_cap(p:&Primitive)->bool{stone_cap_depth(p).is_some()}
pub(crate) fn uses_local_units(p:&Primitive)->bool{is_bevel(p)||is_stone_cap(p)}
// Independently certify the evaluated convex welded shell and find its
// real surviving front cap and precise cap/side boundary. Planar group
// IDs represent actual supporting planes, not render triangles.
struct StoneCap{groups:Vec<u8>,charts:Vec<BevelChart>,planes:Vec<(V,f64)>,edges:Vec<[V;2]>,front:f64,tol:f64}
fn stone_cap_certificate(mesh:&MeshGeometry)->Result<StoneCap>{
    if mesh.1.is_empty()||mesh.1.len()>512||mesh.0.len()>320{return Err(fail("Chip stone Height needs a bounded certified native convex shell (512 source faces)"));}
    let points=mesh.0.iter().map(|p|p.map(f64::from)).collect::<Vec<_>>();
    let lo:V=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::INFINITY,f64::min));
    let hi:V=std::array::from_fn(|k|points.iter().map(|p|p[k]).fold(f64::NEG_INFINITY,f64::max));
    let span=length(sub(hi,lo));let tol=span*2e-6;let front=hi[2];
    if !span.is_finite()||hi[2]-lo[2]<=tol*20.{return Err(fail("Chip stone Height needs a finite intact thickness"));}
    let mut planes=vec![([0.,0.,1.],front)];let mut groups=Vec::new();let mut uses=BTreeMap::<(usize,usize),Vec<u8>>::new();
    for f in &mesh.1{
        let[a,b,c]=f.map(|i|points[i]);let n=normalize(cross(sub(b,a),sub(c,a)));let h=dot(a,n);
        if length(n)<0.99||points.iter().any(|p|dot(*p,n)>h+tol){return Err(fail("Chip stone Height source lost convex supporting planes"));}
        let g=if n[2]>1.-1e-7&&[a,b,c].iter().all(|p|(p[2]-front).abs()<=tol){0}else{
            let i=if let Some(i)=planes.iter().enumerate().skip(1).find(|(_, (q,t))|dot(*q,n)>1.-1e-7&&(*t-h).abs()<=tol).map(|(i,_)|i){i}else{planes.push((n,h));planes.len()-1};
            if i>=72{return Err(fail("Chip stone Height plane budget exceeded"));}i as u8
        };
        groups.push(g);
        for(a,b)in[(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{uses.entry((a.min(b),a.max(b))).or_default().push(g);}
    }
    let mut edges=Vec::new();for((a,b),g)in uses{
        if g.len()!=2{return Err(fail("Chip stone Height source is not welded"));}
        if (g[0]==0)!=(g[1]==0){edges.push([points[a],points[b]]);}
    }
    if edges.len()<3||groups.iter().all(|g|*g!=0){return Err(fail("Chip stone Height needs a surviving planar front cap"));}
    let charts=planes.iter().map(|&(normal,_)|BevelChart{normal,edges:vec![]}).collect();
    Ok(StoneCap{groups,charts,planes,edges,front,tol})
}
impl StoneCap{
    // At each front node, the negative-Z ray must stay inside every
    // non-front supporting plane. Affine halfspaces guarantee the entire
    // linearly interpolated displaced triangular graph stays contained.
    fn safe_inward_depth(&self,p:V)->f64{
        self.planes.iter().skip(1).filter(|(n,_)|n[2]< -1e-9).map(|(n,h)|((*h-dot(*n,p)-self.tol)/(-n[2])).max(0.)).fold(f64::INFINITY,f64::min)
    }
}
pub(crate) fn supported(p:&Primitive)->bool {
    (p.geometry.is_none()&&matches!(p.kind.as_str(),"cube"|"sphere"|"cylinder")&&(8..=64).contains(&p.segments))
        || (p.kind=="geometry"&&(bevel(p).is_some()||is_stone_cap(p)))
}
/// Only exact certified hard or rounded native convex profile lofts admitted.
/// Straight edges must remain straight, even when edited after admission.
pub(crate) fn supported_item(doc:&crate::document::Document,item:&crate::document::ProjectItem)->bool{
    let Some(p)=item.primitive.as_ref().filter(|p|supported(p))else{return false};
    if is_stone_cap(p){return crate::geometry::evaluate(doc,p.geometry.as_ref().unwrap(),crate::document::Time::new(0,1).unwrap()).is_ok_and(|g|validate_source(p,&g.mesh,&g.uvs).is_ok());}
    let Some(crate::geometry::Geometry::Solid(s))=p.geometry.as_ref()else{return true};
    let Some(path)=doc.assets.iter().find(|a|a.id==s.shape&&a.kind=="shape")
        .and_then(|a|a.path_geometry.as_ref()).filter(|g|g.closed&&g.geometry_modifiers.is_empty())else{return false};
    let Ok(path)=path.as_path()else{return false};
    if !(4..=8).contains(&path.cubics.len()){return false}
    let straight=path.cubics.iter().all(|c|{
        let v=[c.p3[0]-c.p0[0],c.p3[1]-c.p0[1]];
        let l=v[0].hypot(v[1]);if l<1e-6{return false}
        let params=[c.p1,c.p2].map(|q|{
            let w=[q[0]-c.p0[0],q[1]-c.p0[1]];
            let t=(w[0]*v[0]+w[1]*v[1])/(l*l);
            ((w[0]*v[1]-w[1]*v[0]).abs()<=l*l*1e-8&&(-1e-8..=1.+1e-8).contains(&t),t)
        });
        params[0].0&&params[1].0&&params[0].1<=params[1].1+1e-8
    });
    if !straight{return false}
    // The exact evaluated native loft must certify convex charts even after
    // editing the shared Shape. This cache is already native recipe-owned.
    crate::geometry::evaluate(doc,p.geometry.as_ref().unwrap(),crate::document::Time::new(0,1).unwrap())
        .is_ok_and(|g|validate_source(p,&g.mesh,&g.uvs).is_ok())
}
fn rounded_cap(p:&Primitive)->bool {fine(p)&&rounded_form(p).is_some()}
fn curvature_limit(width:f64,corner_radius:f64,lens:V)->f64{
    let lo=lens.iter().copied().fold(f64::INFINITY,f64::min);
    let hi=lens.iter().copied().fold(0.,f64::max);
    width.min(corner_radius-width)*lo*lo/hi.max(1e-9)*0.4
}
pub(crate) fn amount_limit(p:&Primitive,lens:V,unit:f64)->f64{
    let lo=lens.iter().copied().fold(f64::INFINITY,f64::min);
    if let Some(crate::profile_solid::Form::RoundedBevel{depth,width,corner_radius,..})=rounded_form(p){
        if rounded_cap(p){return (depth*lo*0.6).max(curvature_limit(width,corner_radius,lens))/unit}
        let hi=lens.iter().copied().fold(0.,f64::max);
        // Conservative transformed radius-of-curvature bound for smooth
        // convex normal offsets (actual signed height uses half amount).
        let radius=width.min(corner_radius-width);
        return radius*lo*lo/hi.max(1e-9)*0.4/unit
    }
    if let Some(depth)=stone_cap_depth(p){return depth*lo*0.4/unit}
    if let Some((_depth,width))=bevel(p){return width*lo*0.8/unit}
    lo*if p.kind=="cube"{0.8}else{0.2}
}
pub(crate) fn valid_scale(p:&Primitive,lens:V,amount:f64)->bool{
    let lo=lens.iter().copied().fold(f64::INFINITY,f64::min);
    let hi=lens.iter().copied().fold(0.,f64::max);
    let ratio_limit=if uses_local_units(p){2.}else if p.kind=="cube"{1000.}else{4.};
    lens.iter().all(|v|v.is_finite()&&*v>1e-9)&&hi/lo<=ratio_limit&&amount.is_finite()&&amount.abs()<=amount_limit(p,lens,1.)
}
pub(crate) fn validate_source(p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs)->Result<()> {
    if !supported(p)||mesh.1.is_empty()||mesh.1.len()>MAX_FACES||mesh.1.len()!=uvs.len()
        ||uvs.iter().any(|u|u.is_none_or(|v|v.iter().flatten().any(|x|!x.is_finite()))) {
        return Err(fail("Only certified native cube, sphere, cylinder and static convex Bevel Profile sources with complete face UVs are admitted"));
    }
    validate_topology(p,mesh)
}
pub(crate) fn validate_topology(p:&Primitive,mesh:&MeshGeometry)->Result<()>{
    if !supported(p)||mesh.1.is_empty()||mesh.1.len()>MAX_FACES{return Err(fail("Unsupported native closed primitive topology"))}
    // Check closed two-manifold indexed topology. Exact native geometry is
    // known; no welding arbitrary imported positions or accepting holes.
    let mut edges=BTreeMap::<(usize,usize),(u8,i8)>::new();
    for f in &mesh.1 {
        if f.iter().any(|&i|i>=mesh.0.len())||f[0]==f[1]||f[1]==f[2]||f[2]==f[0]{return Err(fail("Degenerate primitive topology"))}
        for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])] {
            let e=edges.entry((a.min(b),a.max(b))).or_default();e.0=e.0.saturating_add(1);e.1=e.1.saturating_add(if a<b{1}else{-1});
        }
    }
    if edges.values().any(|&(n,orientation)|n!=2||orientation!=0){return Err(fail("Primitive must be a closed consistently wound two-manifold"))}
    if is_stone_cap(p){stone_cap_certificate(mesh)?;}
    if legacy_bevel(p){bevel_charts(mesh)?;}
    if let Some(form)=rounded_form(p){
        validate_rounded_topology(mesh,form)?;
    }
    Ok(())
}

/// Rounded geometry has a separate certificate; old hard-chart
/// adjacency/taper must not be bypassed for arbitrary geometry.
fn validate_rounded_topology(mesh:&MeshGeometry,form:crate::profile_solid::Form)->Result<Vec<V>>{
    let crate::profile_solid::Form::RoundedBevel{depth,width,corner_radius,segments,corner_segments}=form else{return Err(fail("Not rounded bevel"))};
    form.validate().map_err(|_|fail("Invalid rounded bevel form"))?;
    let s=segments as usize;let c=corner_segments as usize;let rings=2*s+2;
    if mesh.0.len()%rings!=0{return Err(fail("Rounded bevel ring mismatch"))}
    let n=mesh.0.len()/rings;
    if n%(c+1)!=0||!(4..=8).contains(&(n/(c+1)))||mesh.1.len()!=2*n*(rings-1)+2*(n-2){
        return Err(fail("Rounded bevel requires exact welded analytic native rings"))
    }
    let scale=mesh.0.iter().map(|p|length(p.map(f64::from))).fold(1.,f64::max);
    let tol=scale*3e-6;
    for row in 0..rings{
        let theta=std::f64::consts::FRAC_PI_2*(if row<=s{row}else{rings-1-row}) as f64/s as f64;
        let z=if row<=s{-depth+width*(1.-theta.cos())}else{-width*(1.-theta.cos())};
        if mesh.0[row*n..(row+1)*n].iter().any(|p|(f64::from(p[2])-z).abs()>tol){
            return Err(fail("Unexpected rounded shoulder coordinate"))
        }
    }
    // Exact face ordering emitted by native loft, plus outward support
    // half-space and nondegenerate geometry checks. Cap rows share indices.
    let band_faces=2*n*(rings-1);
    for (i,f) in mesh.1.iter().enumerate(){
        if i<band_faces{
            let quad=i/2;let row=quad/n;let j=quad%n;let k=(j+1)%n;
            let a=[row*n+j,row*n+k,(row+1)*n+k,(row+1)*n+j];
            let expected=if i%2==0{[a[0],a[1],a[2]]}else{[a[0],a[2],a[3]]};
            if *f!=expected{return Err(fail("Unexpected rounded strip topology"))}
        }else{
            let cap=(i-band_faces)%2;
            if f.iter().any(|&v|v/n!=(rings-1)*cap){return Err(fail("Unexpected rounded cap topology"))}
        }
        let [a,b,c]=f.map(|i|mesh.0[i].map(f64::from));
        let n=normalize(cross(sub(b,a),sub(c,a)));
        if length(n)<0.99||mesh.0.iter().any(|p|dot(sub(p.map(f64::from),a),n)>tol){
            return Err(fail("Rounded shell is not convex and outward"))
        }
    }
    // Certified expected ring geometry: rounded contour arcs share one
    // center through shoulder offsets, so each ring vertex differs from
    // the corresponding outer vertex by analytic inset along its normal.
    let normals=crate::profile_solid::rounded_indexed_normals(&mesh.0,form).map_err(|_|fail("Invalid rounded normals"))?;
    for row in 0..rings{
        let theta=std::f64::consts::FRAC_PI_2*(if row<=s{row}else{rings-1-row}) as f64/s as f64;
        let inset=width*(1.-theta.sin());
        for i in 0..n{
            let outer=mesh.0[s*n+i].map(f64::from);let q=mesh.0[row*n+i].map(f64::from);let normal=normals[s*n+i];
            if (0..2).any(|k|(q[k]-(outer[k]-inset*normal[k])).abs()>tol*2.){
                return Err(fail("Rounded shoulder rings do not preserve certified outline"))
            }
        }
    }
    // Verify outline arc radius and angular sampling against reconstructed
    // tangent normals. Native construction guarantees edge fit; verify the
    // evaluated mesh has the same explicit geometry before admitting relief.
    for g in 0..n/(c+1){
        let i=g*(c+1);let a=mesh.0[s*n+i].map(f64::from);let na=normals[s*n+i];
        let center=[a[0]-corner_radius*na[0],a[1]-corner_radius*na[1]];
        for j in i..=i+c{
            let q=mesh.0[s*n+j].map(f64::from);let n=normals[s*n+j];
            if (0..2).any(|k|(q[k]-(center[k]+corner_radius*n[k])).abs()>tol*2.){
                return Err(fail("Rounded outline arc radius mismatch"))
            }
        }
    }
    Ok(normals)
}

#[derive(Clone)]
struct BevelChart {normal:V, edges:Vec<[V;2]>}
/// ProfileSolid::loft emits three strips of ordered quad pairs, followed
/// by alternating back/front cap triangles. Certify this topology and
/// every planar supporting face before any refinement.
fn bevel_charts(mesh:&MeshGeometry)->Result<(Vec<u8>,Vec<BevelChart>)>{
    let n=mesh.0.len()/4;
    if !(4..=8).contains(&n)||mesh.0.len()!=4*n||mesh.1.len()!=6*n+2*(n-2){
        return Err(fail("Bevel relief needs the native four-ring, straight convex 4–8 corner profile"));
    }
    let mut groups=Vec::new();
    for (i,f) in mesh.1.iter().enumerate(){
        let g=if i<6*n{
            let q=i/2;let row=q/n;let j=q%n;let k=(j+1)%n;
            let a=[row*n+j,row*n+k,(row+1)*n+k,(row+1)*n+j];
            let expected=if i%2==0{[a[0],a[1],a[2]]}else{[a[0],a[2],a[3]]};
            if *f!=expected{return Err(fail("Unexpected native bevel strip topology"))}
            q
        }else{
            let cap=(i-6*n)%2;
            if f.iter().any(|&x|x/n!=3*cap){return Err(fail("Unexpected native bevel cap topology"))}
            3*n+cap
        };
        groups.push(g as u8);
    }
    let point=|i:usize|mesh.0[i].map(f64::from);
    let scale=mesh.0.iter().map(|v|length(v.map(f64::from))).fold(1.,f64::max);
    let mut charts=Vec::new();
    for g in 0..3*n+2{
        let fs=mesh.1.iter().zip(&groups).filter(|(_,id)|**id as usize==g).map(|(f,_)|f).collect::<Vec<_>>();
        let [a,b,c]=fs[0].map(point);let normal=normalize(cross(sub(b,a),sub(c,a)));
        if length(normal)<0.99||mesh.0.iter().any(|v|dot(sub(v.map(f64::from),a),normal)>scale*2e-6){
            return Err(fail("Bevel support plane is not convex and consistently outward"));
        }
        let mut es=BTreeMap::<(usize,usize),usize>::new();
        for f in fs{
            if f.iter().any(|&i|dot(sub(point(i),a),normal).abs()>scale*2e-6){
                return Err(fail("Bevel chart is nonplanar"));
            }
            for (i,j) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{*es.entry((i.min(j),i.max(j))).or_default()+=1;}
        }
        charts.push(BevelChart{normal,edges:es.into_iter().filter(|(_,v)|*v==1).map(|((i,j),_)|[point(i),point(j)]).collect()});
    }
    // Reject acute adjacent charts: world anisotropy <=2 thereafter keeps
    // conservative edge-local height cones disjoint at these hard seams.
    for (i,a) in charts.iter().enumerate(){for b in &charts[..i]{
        let adjacent=a.edges.iter().any(|e|b.edges.iter().any(|f|e==f));
        if adjacent&&dot(a.normal,b.normal).abs()>0.94{return Err(fail("Bevel corners too acute or nearly coplanar for certified relief"))}
    }}
    Ok((groups,charts))
}
fn edge_distance(p:V,[a,b]:[V;2])->f64{
    let e=sub(b,a);let t=(dot(sub(p,a),e)/dot(e,e)).clamp(0.,1.);
    length(sub(p,std::array::from_fn(|i|a[i]+e[i]*t)))
}
#[derive(Clone)]
struct Node {key:Key,local:V,world:V,groups:BTreeSet<u8>, samples:BTreeMap<[i64;2],usize>,cap_distance:Option<f64>}
#[derive(Clone)]
pub(crate) struct Plan {
    nodes:Vec<Node>,
    faces:Vec<[usize;3]>,
    groups:Vec<u8>,
    // Shared immutable split-fan topology; never recompute smoothing groups on pose edits.
    normal_fans:Option<Arc<crate::normal_fans::Fans>>,
    pub uvs:CornerUvs,
    pub query_uvs:Vec<Uv>,
    query_faces:Vec<[usize;3]>,
    // Geometry-only queries retain the original face for source-corner
    // interpolation; UV paths keep this empty.
    source_faces:Vec<usize>,
    basis:[V;3],
    amount:f64,
    kind:String,
    bevel_width:Option<f64>,
    bevel_charts:Vec<BevelChart>,
    rounded_normals:Vec<V>,
    cap_shoulder_amount:Option<f64>,
    // Opt-in: minimum clearance over every incident planar cap triangle.
    // A triangle with any extra cap offset remains entirely outside the
    // certified curved shoulder lateral reach, even after interpolation.
    edge_clearance:Option<Vec<Option<f64>>>,
    denom:u16,
    analytic:bool,
}
#[derive(Clone)]
pub(crate) struct Displaced {
    pub vertices:Vec<V>,pub faces:Vec<[usize;3]>,pub uvs:CornerUvs,
    pub normals:Vec<[V;3]>,pub heights:Vec<[f32;3]>,
    /// Actual normalized signed scalar offset after welding and hard rim taper, only requested by residual Bump.
    pub realized_height:Option<Vec<[f32;3]>>,
    /// Undeformed centered source coordinates for analytic field shading.
    /// Absent for the exact legacy UV route.
    pub field_points:Option<Vec<[f32;3]>>,
    /// Per-refined-face undeformed source projection normals. Height uses
    /// exactly these normals; lighting still uses displaced world normals.
    pub projection_normals:Option<Vec<[[f64;3];3]>>,
}
type Bary=[u16;3];
type BaryTri=[Bary;3];
fn vertex_key(face:[usize;3],weights:Bary)->Key{
    let mut k=[(usize::MAX,0);3];let mut n=0;
    for i in 0..3{if weights[i]!=0{k[n]=(face[i],weights[i]);n+=1;}}
    k[..n].sort_unstable();k
}
fn middle(a:Bary,b:Bary)->Bary{std::array::from_fn(|i|((u32::from(a[i])+u32::from(b[i]))/2)as u16)}
fn base_tris(denom:u16,levels:u32)->Vec<BaryTri>{
    let mut tris=vec![[[denom,0,0],[0,denom,0],[0,0,denom]]];
    for _ in 0..levels{
        let mut next=Vec::with_capacity(tris.len()*4);
        for [a,b,c] in tris{let ab=middle(a,b);let bc=middle(b,c);let ca=middle(c,a);
            next.extend([[a,ab,ca],[ab,b,bc],[ca,bc,c],[ab,bc,ca]]);}
        tris=next;
    }tris
}
/// Add a bounded near-uniform staggered grid in the certified flat front
/// cap. Each new vertex is an exact barycentric source sample (16-bit
/// denominator); original cap rim nodes and every shoulder triangle remain
/// intact. Constrained interior edge flips later remove the original ear
/// triangulation diagonals without changing source or UV identities.
fn dense_cap_tris(mesh:&MeshGeometry,n:usize,front:usize,denom:u16,levels:u32,coarse:bool,budget:usize,edge_width:Option<(f64,u8)>)->Result<Vec<Vec<BaryTri>>>{
    let mut tris=vec![base_tris(denom,levels);mesh.1.len()];
    let front_faces=mesh.1.iter().enumerate().filter(|(_,f)|f.iter().all(|&i|i>=front)).map(|(i,_)|i).collect::<Vec<_>>();
    if front_faces.is_empty(){return Err(fail("Missing native front cap"))}
    let cap=&mesh.0[front..front+n];
    let lo=std::array::from_fn::<_,2,_>(|k|cap.iter().map(|v|f64::from(v[k])).fold(f64::INFINITY,f64::min));
    let hi=std::array::from_fn::<_,2,_>(|k|cap.iter().map(|v|f64::from(v[k])).fold(f64::NEG_INFINITY,f64::max));
    let span=(0..2).map(|k|hi[k]-lo[k]).fold(0.,f64::max);
    // In worst case the budget might leave little room after the original
    // shoulder bands. Choose one deterministic grid pitch up front rather
    // than filling a corner and stopping mid-grid.
    let base=tris.iter().map(Vec::len).sum::<usize>();
    let available=budget.saturating_sub(base)/2;
    if available<16{return Ok(tris)}
    let resolution=if coarse{8.}else{38.};
    let pitch=(span/resolution).max(((hi[0]-lo[0])*(hi[1]-lo[1])/available as f64).sqrt()*1.10);
    let cross2=|a:[f64;2],b:[f64;2],c:[f64;2]|(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]);
    let bpos=|f:[usize;3],w:Bary|->V{std::array::from_fn(|k|(0..3).map(|i|f64::from(mesh.0[f[i]][k])*f64::from(w[i])/f64::from(denom)).sum())};
    // Legacy takes the exact original single grid pass. The new mode
    // uses two bounded, deterministic staggered grids. Extra density is
    // concentrated at the front rim, where actual physical relief needs
    // samples to resolve near-edge signed slopes. Geometry-only topology
    // remains cacheable independent of Height frame/source/amount.
    let (edges,zone,passes)=if let Some((width,detail))=edge_width{
        let edges=(0..n).map(|i|[cap[i].map(f64::from),cap[(i+1)%n].map(f64::from)]).collect::<Vec<_>>();
        let perimeter=edges.iter().map(|[a,b]|length(sub(*b,*a))).sum::<f64>();
        let area=(0..n).map(|i|{let a=cap[i];let b=cap[(i+1)%n];f64::from(a[0])*f64::from(b[1])-f64::from(b[0])*f64::from(a[1])}).sum::<f64>().abs()*0.5;
        let zone=(width*1.25).min(span*0.25);
        let band_area=(perimeter*zone).min(area*0.8);
        let cap_budget=(available/4usize.pow(u32::from(2-detail))).max(16).min(available);
        let rim_budget=cap_budget*65/100;let inner_budget=cap_budget-rim_budget;
        let rim_pitch=(span/if coarse{24.}else{28.*2f64.powi(i32::from(detail))}).max((band_area/rim_budget.max(1)as f64).sqrt()*1.10);
        let inner_pitch=pitch.max(((area-band_area)/inner_budget.max(1)as f64).sqrt()*1.10);
        (edges,zone,vec![(rim_pitch,Some(true),rim_budget),(inner_pitch,Some(false),inner_budget)])
    }else{(vec![],0.,vec![(pitch,None,available)])};
    let mut additions=0;
    for (pitch,band,allotment) in passes{
    let limit=(additions+allotment).min(available);
    let mut row=0usize;let mut y=lo[1]+pitch*0.48;
    while y<hi[1]&&additions<limit{
        let mut x=lo[0]+pitch*if row%2==0{0.43}else{0.91};
        while x<hi[0]&&additions<limit{
            let q=[x,y];
            if let Some(is_rim)=band{
                let q3=[x,y,f64::from(cap[0][2])];
                let (d,edge_len)=edges.iter().map(|&e|(edge_distance(q3,e),length(sub(e[1],e[0]))))
                    .min_by(|a,b|a.0.total_cmp(&b.0)).unwrap();
                // Existing boundary nodes are exact dyadic shoulder welds.
                // Do not place a new interior grid vertex almost directly
                // on a long fixed rim segment. The clearance floor is local
                // to that segment's actual dyadic length, not a new global
                // relief taper; useful cap interior samples remain.
                let rim_guard=(pitch*0.12).max(edge_len/(1usize<<levels)as f64*0.04);
                if d<rim_guard||(d<zone)!=is_rim{x+=pitch;continue}
            }
            for &fi in &front_faces{
                let f=mesh.1[fi];let [a,b,c]=f.map(|i|[f64::from(mesh.0[i][0]),f64::from(mesh.0[i][1])]);let det=cross2(a,b,c);
                let w=[cross2(q,b,c)/det,cross2(a,q,c)/det,cross2(a,b,q)/det];
                if w.iter().any(|&v|v<=1e-8){continue}
                let b=(w[1]*f64::from(denom)).round()as u16;let c=(w[2]*f64::from(denom)).round()as u16;
                if b==0||c==0||u32::from(b)+u32::from(c)>=u32::from(denom){break}
                let new=[denom-b-c,b,c];let pos=bpos(f,new);let as2=|v:Bary|[f64::from(v[1]),f64::from(v[2])];let t=as2(new);
                for j in 0..tris[fi].len(){let [a,b,c]=tris[fi][j];let aa=as2(a);let bb=as2(b);let cc=as2(c);
                    if cross2(aa,bb,t)<=0.||cross2(bb,cc,t)<=0.||cross2(cc,aa,t)<=0.{continue}
                    // Avoid inserting an almost-collocated point into an
                    // edge. This avoids numerical slivers before local
                    // constrained quality optimization.
                    let d=[[a,b],[b,c],[c,a]].into_iter().map(|e|edge_distance(pos,e.map(|v|bpos(f,v)))).fold(f64::INFINITY,f64::min);
                    if d<pitch*0.05{break}
                    tris[fi][j]=[a,b,new];tris[fi].extend([[b,c,new],[c,a,new]]);additions+=1;break;
                }
                break
            }
            x+=pitch;
        }
        row+=1;y+=pitch;
    }
    }
    Ok(tris)
}
fn shoulder_amount(p:&Primitive,lens:V,amount:f64)->Option<f64>{
    if !rounded_cap(p){return None}
    let Some(crate::profile_solid::Form::RoundedBevel{width,corner_radius,..})=rounded_form(p)else{unreachable!()};
    Some(amount.signum()*amount.abs().min(curvature_limit(width,corner_radius,lens)))
}
fn group(kind:&str,p:[V;3])->u8{
    if kind=="sphere"{return 0}
    if kind=="cylinder"{if p.iter().all(|v|(v[1]-1.).abs()<1e-6){return 1}
        if p.iter().all(|v|(v[1]+1.).abs()<1e-6){return 2}return 0}
    for axis in 0..3 {if p.iter().all(|v|(v[axis]-1.).abs()<1e-6){return 1+axis as u8*2}
        if p.iter().all(|v|(v[axis]+1.).abs()<1e-6){return 2+axis as u8*2}}
    unreachable!("certified cube face")
}
struct TopologyEntry{kind:String,segments:u32,bevel_width:Option<f64>,rounded:Option<crate::profile_solid::Form>,fine:bool,edge_relief:Option<u8>,coarse:bool,analytic:bool,stone_detail:Option<u8>,mesh:MeshGeometry,uvs:CornerUvs,plan:Plan,bytes:usize}
static TOPOLOGIES:OnceLock<Mutex<VecDeque<TopologyEntry>>>=OnceLock::new();
const TOPOLOGY_BYTES:usize=24*1024*1024;
impl Plan {
    pub(crate) fn new(p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs,world:&[V],basis:[V;3],amount:f64)->Result<Self>{
        Self::new_with_detail(p,mesh,uvs,world,basis,amount,false)
    }
    pub(crate) fn new_with_detail(p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs,world:&[V],basis:[V;3],amount:f64,coarse:bool)->Result<Self>{
        Self::new_impl(p,mesh,uvs,world,basis,amount,coarse,false,None)
    }
    fn new_field(p:&Primitive,mesh:&MeshGeometry,world:&[V],basis:[V;3],amount:f64,coarse:bool)->Result<Self>{
        Self::new_impl(p,mesh,&Vec::new(),world,basis,amount,coarse,true,None)
    }
    pub(crate) fn new_with_stone_detail(p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs,world:&[V],basis:[V;3],amount:f64,coarse:bool,detail:Option<u8>)->Result<Self>{
        Self::new_impl(p,mesh,uvs,world,basis,amount,coarse,false,detail)
    }
    fn new_field_detail(p:&Primitive,mesh:&MeshGeometry,world:&[V],basis:[V;3],amount:f64,coarse:bool,detail:Option<u8>)->Result<Self>{
        Self::new_impl(p,mesh,&Vec::new(),world,basis,amount,coarse,true,detail)
    }
    fn new_impl(p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs,world:&[V],basis:[V;3],amount:f64,coarse:bool,analytic:bool,stone_detail:Option<u8>)->Result<Self>{
        let stone_detail=if is_stone_cap(p){stone_detail}else{None};
        if stone_detail.is_some_and(|n|n>4){return Err(fail("Chip cap subdivisions must be 0–4"));}
        let lens=basis.map(length);
        // Avoid singular / exceptionally anisotropic transforms and shear.
        // Cube face interiors allow a thin slab aspect ratio and relief
        // of up to 40% of its shortest radius; opposing faces cannot meet.
        // Curved primitives use the stricter 10% bound and <=4 anisotropy.
        if !supported(p)||world.len()!=mesh.0.len()||world.iter().flatten().any(|v|!v.is_finite())
            ||!valid_scale(p,lens,amount)
            ||[(0,1),(1,2),(0,2)].iter().any(|&(a,b)|dot(basis[a],basis[b]).abs()>lens[a]*lens[b]*1e-6) {
            return Err(fail("Closed relief requires finite orthogonal transforms and bounded height (cube shortest radius, curved shortest radius, Bevel Profile width)"));
        }
        let cache=TOPOLOGIES.get_or_init(Default::default);
        if let Ok(mut c)=cache.lock(){
            if let Some(i)=c.iter().position(|e|e.kind==p.kind&&e.segments==p.segments&&e.bevel_width==bevel(p).map(|(_,w)|w)&&e.rounded==rounded_form(p)&&e.fine==fine(p)&&e.edge_relief==edge_detail(p,coarse)&&e.coarse==coarse&&e.analytic==analytic&&e.stone_detail==stone_detail
                &&&e.mesh==mesh&&&e.uvs==uvs){
                let e=c.remove(i).unwrap();let mut plan=e.plan.clone();c.push_back(e);
                plan.basis=basis;plan.amount=amount;plan.cap_shoulder_amount=shoulder_amount(p,lens,amount);
                for node in &mut plan.nodes{
                    node.world=std::array::from_fn(|axis|node.key.iter().filter(|(_,w)|*w!=0)
                        .map(|&(v,w)|world[v][axis]*f64::from(w)/f64::from(plan.denom)).sum());
                }
                crate::profile_capture::count("3D closed local topology cache hit",1);
                return Ok(plan)
            }
        }
        if analytic{validate_topology(p,mesh)?;}else{validate_source(p,mesh,uvs)?;}
        crate::profile_capture::count("3D closed local topology cache miss",1);
        let rounded=rounded_form(p);
        let stone=if is_stone_cap(p){Some(stone_cap_certificate(mesh)?)}else{None};
        let (bevel_groups,bevel_charts)=if legacy_bevel(p){bevel_charts(mesh)?}else if let Some(s)=&stone{(s.groups.clone(),s.charts.clone())}else{(vec![],vec![])};
        let rounded_normals=if let Some(form)=rounded{validate_rounded_topology(mesh,form)?}else{vec![]};
        let mut levels=if stone.is_some(){if let Some(n)=stone_detail{u32::from(if coarse{n.saturating_sub(1)}else{n})}else if coarse{1}else{3}}else if rounded.is_some(){if coarse{1}else{3}}else if coarse{match p.kind.as_str(){"cube"|"geometry"=>2,"cylinder"=>1,_=>0}}else if fine(p){5}else if p.kind=="cube"||is_bevel(p){4}else{3};
        let budget=if stone.is_some(){if stone_detail.is_some(){32768}else{8192}}else if rounded.is_some(){8192}else if fine(p)&&mesh.0.len()==16{32768}else{MAX_FACES};
        if stone_detail.is_some()&&mesh.1.len().saturating_mul(4usize.pow(levels))>budget{return Err(fail("Chip cap requested subdivisions exceed 32,768 per-object actual triangles; reduce source or detail"));}
        while mesh.1.len().saturating_mul(4usize.pow(levels))>budget {levels-=1;}
        let dense=rounded_cap(p);
        let denom=if dense{32768u16}else{1u16<<levels};
        let ring=if dense{let Some(crate::profile_solid::Form::RoundedBevel{segments,..})=rounded else{unreachable!()};mesh.0.len()/(2*usize::from(segments)+2)}else{0};
        let front=mesh.0.len()-ring;
        let cap_edges=if dense{(0..ring).map(|i|[mesh.0[front+i].map(f64::from),mesh.0[front+(i+1)%ring].map(f64::from)]).collect::<Vec<_>>()}else{vec![]};
        let dense_tris=if dense{Some(dense_cap_tris(mesh,ring,front,denom,levels,coarse,budget,edge_detail(p,coarse).and_then(|level|bevel(p).map(|(_,w)|(w,level))))?)}else{None};
        let mut out=Self{nodes:Vec::new(),faces:Vec::new(),groups:Vec::new(),normal_fans:None,uvs:Vec::new(),query_uvs:Vec::new(),
            query_faces:Vec::new(),source_faces:Vec::new(),basis,amount,kind:if stone.is_some(){"stoneCapGeometry".into()}else if rounded.is_some(){"roundedGeometry".into()}else{p.kind.clone()},bevel_width:bevel(p).map(|(_,w)|w),bevel_charts,rounded_normals,cap_shoulder_amount:shoulder_amount(p,lens,amount),edge_clearance:None,denom,analytic};
        let mut lookup=BTreeMap::<Key,usize>::new();
        for (face_index,face) in mesh.1.iter().enumerate() {
            let uv=if analytic{None}else{uvs[face_index]};
            let g=if rounded.is_some(){0}else if legacy_bevel(p)||stone.is_some(){bevel_groups[face_index]}else{group(&p.kind,face.map(|i|mesh.0[i].map(f64::from)))};
            let tris=dense_tris.as_ref().map_or_else(||base_tris(denom,levels),|t|t[face_index].clone());
            for corners in tris{
                let mut indices=[0;3];let mut q=[0;3];let mut tex=[[0.;2];3];
                for (j,w) in corners.into_iter().enumerate(){
                    let mut key=[(usize::MAX,0);3];
                    let mut n=0;
                    for i in 0..3{if w[i]!=0{key[n]=(face[i],w[i]);n+=1;}}
                    key[..n].sort_unstable();
                    let i=*lookup.entry(key).or_insert_with(||{
                        let local:V=std::array::from_fn(|axis|key.iter().take(n).map(|&(v,w)|f64::from(mesh.0[v][axis])*f64::from(w)/f64::from(denom)).sum());
                        let pos=std::array::from_fn(|axis|key.iter().take(n).map(|&(v,w)|world[v][axis]*f64::from(w)/f64::from(denom)).sum());
                        let cap_distance=if let Some(s)=&stone{
                            if (local[2]-s.front).abs()<=s.tol{Some(s.edges.iter().map(|&e|edge_distance(local,e)).fold(f64::INFINITY,f64::min))}else{None}
                        }else if dense&&key.iter().take(n).all(|(i,_)|*i>=front){Some(cap_edges.iter().map(|&e|edge_distance(local,e)).fold(f64::INFINITY,f64::min))}else{None};
                        let i=out.nodes.len();out.nodes.push(Node{key,local,world:pos,groups:BTreeSet::new(), samples:BTreeMap::new(),cap_distance});i
                    });
                    let node=&mut out.nodes[i];node.groups.insert(g);
                    indices[j]=i;
                    if let Some(uv)=uv{
                        let t:Uv=std::array::from_fn(|axis|(0..3).map(|k|uv[k][axis]*f64::from(w[k])/f64::from(denom)).sum());
                        // UV height path retains chart-specific queries.
                        let key=t.map(|x|(x*1e10).round() as i64);
                        let qi=*node.samples.entry(key).or_insert_with(||{let k=out.query_uvs.len();out.query_uvs.push(t);k});
                        q[j]=qi;tex[j]=t;
                    }
                }
                out.faces.push(indices);out.groups.push(g);out.uvs.push(uv.map(|_|tex));if !analytic{out.query_faces.push(q);}else{out.source_faces.push(face_index);}
            }
        }
        if let Some(s)=&stone{
            // Shared plane-edge vertices are fixed and all other side
            // groups remain fixed. Retain local support clearance rather
            // than a pose-dependent cache value.
            out.edge_clearance=Some(out.nodes.iter().map(|n|if n.groups.len()==1&&n.groups.contains(&0){Some(s.safe_inward_depth(n.local))}else{None}).collect());
            let count=out.faces.iter().zip(&out.groups).filter(|(_,g)|**g==0).count();
            crate::profile_capture::count("3D chip stone planar height cap refined faces",count as u64);
        }
        if dense{
            out.improve_cap_triangles(false)?;
            if sharp_edge(p){
                // Repair planar interior topology before any Height query.
                // The old non-edge dense-cap path and every shoulder vertex
                // retain their exact legacy triangulation.
                out.improve_cap_triangles(true)?;
                let removed=out.repair_cap_slivers()?;
                if removed>0{out.improve_cap_triangles(false)?;}
                crate::profile_capture::count("3D rounded cap sliver interior vertices removed",removed as u64);
                let mut clearance=out.nodes.iter().map(|n|n.cap_distance).collect::<Vec<_>>();
                for f in &out.faces{
                    if f.iter().all(|&i|out.nodes[i].cap_distance.is_some()){
                        let d=f.iter().map(|&i|out.nodes[i].cap_distance.unwrap()).fold(f64::INFINITY,f64::min);
                        for &i in f{clearance[i]=clearance[i].map(|v|v.min(d));}
                    }
                }
                out.edge_clearance=Some(clearance);
            }
            let count=out.faces.iter().filter(|f|f.iter().all(|&i|out.nodes[i].cap_distance.is_some())).count();
            crate::profile_capture::count("3D rounded dense front cap faces",count as u64);
            // Explicit global manifold/winding certificate after variable
            // edge refinement, independently of source certificate.
            let mut edges=BTreeMap::<(usize,usize),(u8,i8)>::new();
            for f in &out.faces{for (a,b) in [(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{let e=edges.entry((a.min(b),a.max(b))).or_default();e.0=e.0.saturating_add(1);e.1+=if a<b{1}else{-1};}}
            if out.faces.len()>budget||edges.values().any(|&(n,s)|n!=2||s!=0){return Err(fail("Dense front cap exceeds mesh budget or is not welded"));}
        }
        let fans=Arc::new(crate::normal_fans::Fans::new(&out.faces,&out.groups));
        let fan_bytes=fans.bytes();out.normal_fans=Some(fans);
        let bytes=out.nodes.len().saturating_mul(192).saturating_add(fan_bytes)
            .saturating_add(out.query_uvs.len().saturating_mul(144))
            .saturating_add(out.faces.len().saturating_mul(120))
            .saturating_add(out.source_faces.len().saturating_mul(std::mem::size_of::<usize>()))
            .saturating_add(out.edge_clearance.as_ref().map_or(0,|v|v.len()*std::mem::size_of::<Option<f64>>()))
            .saturating_add(mesh.0.len().saturating_mul(12)+mesh.1.len().saturating_mul(80));
        if bytes<=TOPOLOGY_BYTES{
            if let Ok(mut c)=cache.lock(){
                while !c.is_empty()&&(c.len()>=8||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>TOPOLOGY_BYTES){c.pop_front();}
                c.push_back(TopologyEntry{kind:p.kind.clone(),segments:p.segments,bevel_width:bevel(p).map(|(_,w)|w),rounded,fine:fine(p),edge_relief:edge_detail(p,coarse),coarse,analytic,stone_detail,mesh:mesh.clone(),uvs:uvs.clone(),plan:out.clone(),bytes});
                crate::profile_capture::count("3D closed local topology cache retained bytes",c.iter().map(|e|e.bytes).sum::<usize>() as u64);
            }
        }
        Ok(out)
    }
    /// Deterministic constrained local quality optimization on the flat
    /// cap only. Original source barycentric vertex identity stays intact;
    /// flip shared interior diagonals only when both replacement triangles
    /// stay outward and improve the worst aspect ratio. No new vertices,
    /// rim edits or geometric approximations. Cap UVs are planar; retain the
    /// exact existing cap-corner query when a triangle receives a new vertex.
    fn improve_cap_triangles(&mut self,delaunay:bool)->Result<()> {
        self.normal_fans=None;
        let is_cap=|f:[usize;3]|f.iter().all(|&i|self.nodes[i].cap_distance.is_some());
        let mut slots=BTreeMap::<usize,(Uv,usize)>::new();
        let cap_faces=self.faces.iter().enumerate().filter(|(_,f)|is_cap(**f)).map(|(i,_)|i).collect::<Vec<_>>();
        if !self.analytic{
            for &i in &cap_faces{let uv=self.uvs[i].ok_or_else(||fail("Dense cap needs source UVs"))?;let q=self.query_faces[i];for j in 0..3{
                if let Some((old,_))=slots.insert(self.faces[i][j],(uv[j],q[j])){
                    if (0..2).any(|k|(old[k]-uv[j][k]).abs()>1e-8){return Err(fail("Dense cap has discontinuous planar UV chart"));}
                }
            }}
        }
        let quality=|f:[usize;3]|{let [a,b,c]=f.map(|i|self.nodes[i].local);let e=sub(b,a);let g=sub(c,b);let h=sub(a,c);
            cross(e,sub(c,a))[2]/(dot(e,e)+dot(g,g)+dot(h,h)).max(1e-30)};
        for _ in 0..32{
            let mut edges=BTreeMap::<(usize,usize),Vec<(usize,usize,usize,usize)>>::new();
            for &i in &cap_faces{let [a,b,c]=self.faces[i];for (a,b,c) in [(a,b,c),(b,c,a),(c,a,b)]{edges.entry((a.min(b),a.max(b))).or_default().push((i,a,b,c));}}
            let mut used=BTreeSet::new();let mut changed=0;
            for e in edges.values(){if e.len()!=2{continue}
                let (i,a,b,c)=e[0];let (j,bb,aa,d)=e[1];
                if a!=aa||b!=bb||c==d||used.contains(&i)||used.contains(&j)||edges.contains_key(&(c.min(d),c.max(d))){continue}
                let u=[c,d,b];let v=[d,c,a];let before=quality(self.faces[i]).min(quality(self.faces[j]));let after=quality(u).min(quality(v));
                if after<=1e-13{continue}
                if delaunay{
                    // A constrained Delaunay edge flip can improve the
                    // global point-set tessellation even where the old
                    // local worst-aspect heuristic gets stuck. Translate
                    // to the fourth vertex; refuse near-cocircular flips.
                    let [pa,pb,pc,pd]=[a,b,c,d].map(|idx|self.nodes[idx].local);
                    let x=sub(pa,pd);let y=sub(pb,pd);let z=sub(pc,pd);
                    let det=dot(x,x)*(y[0]*z[1]-y[1]*z[0])-dot(y,y)*(x[0]*z[1]-x[1]*z[0])+dot(z,z)*(x[0]*y[1]-x[1]*y[0]);
                    let scale=dot(x,x).max(dot(y,y)).max(dot(z,z)).max(1e-20);
                    if det<=scale*scale*1e-12{continue}
                }else if after<=before*1.015{continue}
                self.faces[i]=u;self.faces[j]=v;used.insert(i);used.insert(j);changed+=1;
                if !self.analytic{for (fi,face) in [(i,u),(j,v)]{self.uvs[fi]=Some(face.map(|idx|slots[&idx].0));self.query_faces[fi]=face.map(|idx|slots[&idx].1);}}
            }
            if changed==0{break}
        }
        Ok(())
    }
    /// Remove only genuinely pathological interior cap samples. Delaunay
    /// cannot eliminate a near-collinear triple if one sample lies almost
    /// on a fixed boundary or another sample. A constrained planar edge
    /// collapse with the exact link condition removes that interior node,
    /// without moving any remaining point, source UV or welded rim. This
    /// occurs before sampling Height, so animation cannot change topology.
    /// Refuse topology which still violates the actual 3:1 height test;
    /// never relax that test or extrapolate beyond the shoulder margin.
    fn repair_cap_slivers(&mut self)->Result<usize>{
        self.normal_fans=None;
        let is_cap=|f:[usize;3]|f.iter().all(|&i|self.nodes[i].cap_distance.is_some());
        let cap=self.faces.iter().map(|f|is_cap(*f)).collect::<Vec<_>>();
        let mut locked=vec![false;self.nodes.len()];
        for (i,f) in self.faces.iter().enumerate(){if !cap[i]{for &v in f{locked[v]=true;}}}
        let mut slots=BTreeMap::<usize,(Uv,usize)>::new();
        if !self.analytic{
            for (i,f) in self.faces.iter().enumerate(){if cap[i]{
                let t=self.uvs[i].ok_or_else(||fail("Cap quality repair requires planar UV"))?;
                for j in 0..3{if let Some((old,_))=slots.insert(f[j],(t[j],self.query_faces[i][j])){
                    if (0..2).any(|k|(old[k]-t[j][k]).abs()>1e-8){return Err(fail("Cap quality repair found discontinuous UV"));}
                }}
            }}
        }
        let mut alive=vec![true;self.faces.len()];let mut removed=0usize;
        // Conservative, approximately 30:1 / 40:1 bad-face aspect threshold.
        // Collapsing only slivers preserves the authored sample density
        // elsewhere. Bounded repeated local repair is cached with topology.
        const BAD:f64=0.015;
        const MAX_REPAIR:usize=96;
        for _ in 0..MAX_REPAIR{
            let quality=|f:[usize;3]|{
                let [a,b,c]=f.map(|i|self.nodes[i].local);
                let u=sub(b,a);let v=sub(c,b);let w=sub(a,c);
                cross(u,sub(c,a))[2]/(dot(u,u)+dot(v,v)+dot(w,w)).max(1e-30)
            };
            let mut incident=vec![Vec::<usize>::new();self.nodes.len()];
            let mut neighbors=vec![BTreeSet::<usize>::new();self.nodes.len()];
            let mut bad=Vec::<(f64,usize)>::new();
            for (i,&f) in self.faces.iter().enumerate(){
                if !alive[i]||!cap[i]{continue}
                let q=quality(f);if q<BAD{bad.push((q,i));}
                for j in 0..3{let a=f[j];let b=f[(j+1)%3];let c=f[(j+2)%3];incident[a].push(i);neighbors[a].insert(b);neighbors[a].insert(c);}
            }
            if bad.is_empty(){break}
            bad.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            // Repair the worst candidate with a valid local replacement.
            // An interior-to-boundary collapse is allowed only if the
            // boundary vertex stays fixed and all adjacent triangles remain
            // outward. Edge link condition prevents holes/duplicate fans.
            let mut choice=None;
            for &(_,fi) in bad.iter().take(64){
                let mut best:Option<(f64,usize,usize)>=None;
                for &u in &self.faces[fi]{
                    if locked[u]||incident[u].is_empty(){continue}
                    let before=incident[u].iter().map(|&i|quality(self.faces[i])).fold(f64::INFINITY,f64::min);
                    for &v in &neighbors[u]{
                        let shared=incident[u].iter().filter(|&&i|self.faces[i].contains(&v)).copied().collect::<Vec<_>>();
                        if shared.len()!=2{continue}
                        let opposite=shared.iter().flat_map(|&i|self.faces[i]).filter(|&i|i!=u&&i!=v).collect::<BTreeSet<_>>();
                        if opposite.len()!=2||neighbors[u].intersection(&neighbors[v]).copied().collect::<BTreeSet<_>>()!=opposite{continue}
                        let mut after=f64::INFINITY;let mut count=0usize;
                        for &i in &incident[u]{
                            if self.faces[i].contains(&v){continue}
                            let f=self.faces[i].map(|x|if x==u{v}else{x});
                            let q=quality(f);after=after.min(q);count+=1;
                        }
                        if count==0||after<=1e-12||after<=before*1.05{continue}
                        if best.is_none_or(|(q,_,_)|after>q){best=Some((after,u,v));}
                    }
                }
                if let Some(x)=best{choice=Some(x);break}
            }
            let Some((_,u,v))=choice else{break};
            // The immutable quality/adjacency borrows end before mutation.
            for &i in &incident[u]{
                if self.faces[i].contains(&v){alive[i]=false;continue}
                self.faces[i]=self.faces[i].map(|x|if x==u{v}else{x});
                if !self.analytic{
                    self.uvs[i]=Some(self.faces[i].map(|idx|slots[&idx].0));
                    self.query_faces[i]=self.faces[i].map(|idx|slots[&idx].1);
                }
            }
            removed+=1;
        }
        if removed>0{
            // Compact every face/corner stream together. Unused nodes
            // cannot be left in triplanar per-node sample averaging.
            let keep_indices=alive.iter().enumerate().filter_map(|(i,&v)|v.then_some(i)).collect::<Vec<_>>();
            self.faces=keep_indices.iter().map(|&i|self.faces[i]).collect();
            self.groups=keep_indices.iter().map(|&i|self.groups[i]).collect();
            self.uvs=keep_indices.iter().map(|&i|self.uvs[i]).collect();
            if self.analytic{self.source_faces=keep_indices.iter().map(|&i|self.source_faces[i]).collect();}
            else{self.query_faces=keep_indices.iter().map(|&i|self.query_faces[i]).collect();}
            let mut used=vec![false;self.nodes.len()];
            for f in &self.faces{for &v in f{used[v]=true;}}
            let mut remap=vec![usize::MAX;self.nodes.len()];let mut compact=Vec::with_capacity(self.nodes.len()-removed);
            for (i,n) in self.nodes.drain(..).enumerate(){if used[i]{remap[i]=compact.len();compact.push(n);}}
            self.nodes=compact;
            for f in &mut self.faces{*f=f.map(|i|remap[i]);}
            if !self.analytic{
                let mut used=vec![false;self.query_uvs.len()];
                for n in &self.nodes{for &i in n.samples.values(){used[i]=true;}}
                let mut remap=vec![usize::MAX;self.query_uvs.len()];let mut uv=vec![];
                for (i,p) in self.query_uvs.drain(..).enumerate(){if used[i]{remap[i]=uv.len();uv.push(p);}}
                self.query_uvs=uv;
                for n in &mut self.nodes{for i in n.samples.values_mut(){*i=remap[*i];}}
                for f in &mut self.query_faces{*f=f.map(|i|remap[i]);}
            }
        }
        Ok(removed)
    }
    pub(crate) fn finish(self,samples:&[f32])->Result<Displaced>{
        self.finish_with_residual(samples,false)
    }
    pub(crate) fn finish_with_residual(self,samples:&[f32],record:bool)->Result<Displaced>{
        if record&&self.kind!="cube"{return Err(fail("Residual Bump first tier requires actual native closed Cube relief"));}

        if self.analytic||samples.len()!=self.query_uvs.len()||samples.iter().any(|h|!h.is_finite()||!(-2e-6..=1.+2e-6).contains(h)){
            return Err(fail("Height query returned nonfinite or out-of-range scalar data"))
        }
        // Convex bilinear f32 sums of an all-white source can exceed one
        // by an ulp; retain only roundoff-scale tolerance, never admit
        // truly invalid height, and keep the welded equal samples bounded.
        let node_heights=self.nodes.iter().map(|node|node.samples.values().map(|&i|f64::from(samples[i].clamp(0.,1.))).sum::<f64>()/node.samples.len() as f64).collect::<Vec<_>>();
        let heights=self.query_faces.iter().map(|f|f.map(|i|samples[i].clamp(0.,1.))).collect();
        self.finish_nodes(&node_heights,heights,None,record)
    }
    fn finish_field(self,mesh:&MeshGeometry,field:crate::object_field::Field,cancelled:&dyn Fn()->bool)->Result<Displaced>{
        if !self.analytic{return Err(fail("Analytic field requires geometry-only topology"))}
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        for p in &mesh.0{for i in 0..3{lo[i]=lo[i].min(p[i] as f64);hi[i]=hi[i].max(p[i] as f64);}}
        let radius=(0..3).map(|i|(hi[i]-lo[i])*0.5).fold(0.,f64::max).max(1e-9);
        let center=std::array::from_fn::<_,3,_>(|i|(lo[i]+hi[i])*0.5);
        let points=self.nodes.iter().map(|node|std::array::from_fn(|i|((node.local[i]-center[i])/radius) as f32)).collect::<Vec<_>>();
        let samples=sample_field_cached(field,&points,cancelled)?;
        let node_heights=samples.iter().map(|x|f64::from(*x)).collect::<Vec<_>>();
        let heights=self.faces.iter().map(|f|f.map(|i|samples[i])).collect();
        self.finish_nodes(&node_heights,heights,Some(points),false)
    }
    fn triplanar_queries(&self,mesh:&MeshGeometry,source_normals:&[[V;3]])->Result<TriplanarQueries>{
        if !self.analytic||source_normals.len()!=mesh.1.len()||self.source_faces.len()!=self.faces.len(){
            return Err(fail("Triplanar relief requires exact undeformed source corner normals"));
        }
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        for p in &mesh.0{for i in 0..3{lo[i]=lo[i].min(p[i] as f64);hi[i]=hi[i].max(p[i] as f64);}}
        let radius=(0..3).map(|i|(hi[i]-lo[i])*0.5).fold(0.,f64::max).max(1e-9);
        let center=std::array::from_fn::<_,3,_>(|i|(lo[i]+hi[i])*0.5);
        let points=self.nodes.iter().map(|node|std::array::from_fn(|i|((node.local[i]-center[i])/radius) as f32)).collect::<Vec<_>>();
        let mut per_node=vec![BTreeMap::<u32,usize>::new();self.nodes.len()];
        let mut uvs=Vec::new();let mut blend=Vec::new();let mut corners=Vec::with_capacity(self.faces.len());
        // Each original corner goes through the same 24-bit source-normal
        // encoding as the existing unrefined native triplanar packet.
        let source=source_normals.iter().map(|face|face.map(|v|crate::triplanar::unpack_normal(crate::triplanar::pack_normal(v.map(|x|x as f32))))).collect::<Vec<_>>();
        for (&fi,face) in self.source_faces.iter().zip(&self.faces){
            let mut normals=[[0.;3];3];let original=mesh.1[fi];
            for (j,&ni) in face.iter().enumerate(){
                let node=&self.nodes[ni];
                let cap=self.cap_shoulder_amount.is_some()&&face.iter().all(|&i|self.nodes[i].cap_distance.is_some());
                let mut n=if cap{[0.,0.,1.]}else{[0f32;3]};
                for &(vertex,w) in &node.key{if cap{break}
                    if w==0{continue;}
                    let oi=original.iter().position(|v|*v==vertex).ok_or_else(||fail("Invalid refined triplanar corner identity"))?;
                    let weight=f32::from(w)/f32::from(self.denom);
                    for k in 0..3{n[k]+=source[fi][oi][k]*weight;}
                }
                let packed=crate::triplanar::pack_normal(n);
                let n=crate::triplanar::unpack_normal(packed);normals[j]=n.map(f64::from);
                // At a hard edge distinct original chart normals may project
                // different image values. Deduplicate exact orientations,
                // then average each distinct sample ONCE at the welded node.
                // The existing hard-edge taper remains zero at these nodes.
                per_node[ni].entry(packed as u32).or_insert_with(||{
                    let i=blend.len();
                    blend.push(crate::triplanar::weights(n));
                    uvs.extend(crate::triplanar::project(points[ni],n));
                    i
                });
            }
            corners.push(normals);
        }
        if uvs.is_empty(){return Err(fail("No projected Height query"));}
        Ok(TriplanarQueries{points,corners,uvs,blend,per_node})
    }
    fn finish_triplanar(self,q:TriplanarQueries,samples:&[f32])->Result<Displaced>{
        self.finish_triplanar_residual(q,samples,false)
    }
    fn finish_triplanar_residual(self,q:TriplanarQueries,samples:&[f32],record:bool)->Result<Displaced>{
        if record&&self.kind!="cube"{return Err(fail("Triplanar residual Bump first tier requires a native Cube"));}

        if samples.len()!=q.uvs.len()||samples.iter().any(|v|!v.is_finite()||!(-2e-6..=1.+2e-6).contains(v)){
            return Err(fail("Projected Height query returned invalid scalar data"));
        }
        let values=q.blend.iter().enumerate().map(|(i,w)|{
            (samples[i*3].clamp(0.,1.)*w[0]+samples[i*3+1].clamp(0.,1.)*w[1]+samples[i*3+2].clamp(0.,1.)*w[2]).clamp(0.,1.)
        }).collect::<Vec<_>>();
        let node_heights=q.per_node.iter().map(|node|node.values().map(|&i|f64::from(values[i])).sum::<f64>()/node.len() as f64).collect::<Vec<_>>();
        let heights=self.faces.iter().map(|f|f.map(|i|node_heights[i] as f32)).collect();
        let mut result=self.finish_nodes(&node_heights,heights,Some(q.points),record)?;
        result.projection_normals=Some(q.corners);
        Ok(result)
    }
    fn finish_nodes(self,node_heights:&[f64],heights:Vec<[f32;3]>,field_points:Option<Vec<[f32;3]>>,record:bool)->Result<Displaced>{
        let sign=dot(self.basis[0],cross(self.basis[1],self.basis[2])).signum();
        let mut vertices=Vec::with_capacity(self.nodes.len());
        let mut realized=record.then(||Vec::with_capacity(self.nodes.len()));
        let edge_limits=match (&self.edge_clearance,self.cap_shoulder_amount){
            (Some(clearance),Some(shoulder))=>{
                // Remain beyond lateral reach after actual renderer f32 world
                // conversion even when the certified object is translated.
                let f32_margin=32.*f64::from(f32::EPSILON)*self.nodes.iter().flat_map(|n|n.world).map(f64::abs).fold(1.,f64::max);
                let min_scale=self.basis.map(length).into_iter().fold(f64::INFINITY,f64::min);
                let margin=shoulder.abs()*0.5+f32_margin;
                let mut limits=clearance.iter().map(|d|d.map_or(0.,|d|(d*min_scale-margin).max(0.)*2.)).collect::<Vec<_>>();
                // Incident-face safety can create sharply different bounds
                // across a sliver or an unusually long neighbor. Compute a
                // conservative lower, 2:1 edge-Lipschitz envelope (multi-
                // source shortest path) without widening any local bound.
                // Actual sample-driven triangle gradient remains checked
                // by the unchanged 3:1 gate below.
                let mut graph=vec![Vec::<(usize,f64)>::new();self.nodes.len()];
                for f in &self.faces{
                    if f.iter().all(|&i|clearance[i].is_some()){
                        // A 2:1 edge-length bound alone does not bound
                        // the perpendicular gradient across skinny cap
                        // triangles. Their shortest altitude is a safe
                        // scale for a common vertex-difference bound.
                        let [a,b,c]=f.map(|i|self.nodes[i].world);
                        let longest=length(sub(a,b)).max(length(sub(b,c))).max(length(sub(c,a)));
                        let altitude=length(cross(sub(b,a),sub(c,a)))/longest.max(1e-20);
                        for j in 0..3{let a=f[j];let b=f[(j+1)%3];let w=altitude.min(2.*length(sub(self.nodes[a].world,self.nodes[b].world)));graph[a].push((b,w));graph[b].push((a,w));}
                    }
                }
                let mut queue=std::collections::BinaryHeap::new();
                for (i,&v) in limits.iter().enumerate(){if clearance[i].is_some(){queue.push(std::cmp::Reverse((v.to_bits(),i)));}}
                while let Some(std::cmp::Reverse((bits,i)))=queue.pop(){
                    if limits[i].to_bits()!=bits{continue}
                    for &(j,d) in &graph[i]{let candidate=limits[i]+d;if candidate<limits[j]{limits[j]=candidate;queue.push(std::cmp::Reverse((candidate.to_bits(),j)));}}
                }
                Some(limits)
            },_=>None
        };
        let stone_f32_margin=if self.kind=="stoneCapGeometry"{64.*f64::from(f32::EPSILON)*self.nodes.iter().flat_map(|n|n.world).map(f64::abs).fold(1.,f64::max)}else{0.};
        for (index,node) in self.nodes.iter().enumerate(){
            let g=*node.groups.first().unwrap();
            let mut weight:f64=if node.groups.len()>1{0.}else{1.};
            let mut max_weight:f64=1.;
            let n=match self.kind.as_str(){
                "roundedGeometry"=>{
                    // All curved joins share one source vertex and normal.
                    // Interpolate the indexed analytic source field over
                    // each true dyadic triangle; no pinned hard rims.
                    normalize(std::array::from_fn(|axis|node.key.iter().filter(|(_,w)|*w!=0)
                        .map(|&(i,w)|self.rounded_normals[i][axis]*f64::from(w)/f64::from(self.denom)).sum()))
                },
                "stoneCapGeometry"=>{
                    let chart=&self.bevel_charts[g as usize];
                    if g!=0||node.cap_distance.is_none(){weight=0.;}else{
                        let d=node.cap_distance.unwrap()*self.basis.map(length).into_iter().fold(f64::INFINITY,f64::min);
                        weight=weight.min((d/(self.amount.abs().max(1e-9)*1.5)).clamp(0.,1.));
                    }chart.normal
                },
                "geometry"=>{
                    let chart=&self.bevel_charts[g as usize];
                    let d=chart.edges.iter().map(|&e|edge_distance(node.local,e)).fold(f64::INFINITY,f64::min);
                    // Preserve machined edges exactly, fade only close to
                    // chart boundaries. Height cones use world minimum scale
                    // and an additional conservative bound independent of UV.
                    let min_scale=self.basis.map(length).into_iter().fold(f64::INFINITY,f64::min);
                    weight=weight.min((d/(0.5*self.bevel_width.unwrap())).clamp(0.,1.));
                    max_weight=(0.08*d*min_scale/(self.amount.abs()*0.5).max(1e-12)).clamp(0.,1.);
                    chart.normal
                },
                "sphere"=>node.local,
                "cylinder" if g==0=>{
                    // Side/cap junction is a true hard corner. Fade over
                    // one quarter of radius, not a detached side wall.
                    weight*=((1.-node.local[1].abs())*4.).clamp(0.,1.);
                    [node.local[0],0.,node.local[2]]
                },
                "cylinder"=>{
                    weight*=((1.-node.local[0].hypot(node.local[2]))*4.).clamp(0.,1.);
                    [0.,if g==1{1.}else{-1.},0.]
                },
                _=>{
                    let axis=((g-1)/2) as usize;
                    for i in 0..3{if i!=axis{weight=weight.min(((1.-node.local[i].abs())*6.).clamp(0.,1.));}}
                    std::array::from_fn(|i|if i==axis{if g%2==1{1.}else{-1.}}else{0.})
                }
            };
            // Smoothstep taper preserves the unmodified hard rim and its
            // slope while retaining relief through each surface interior.
            weight=(weight*weight*(3.-2.*weight)).min(max_weight);
            // True outward world-space inverse-transpose, not reflected
            // winding normal: determinant sign is required under Y reflection.
            let n=crate::lighting::transform_normal(n,self.basis).map(|v|v*sign);
            let h=node_heights[index];
            let amount=if let Some(shoulder)=self.cap_shoulder_amount{
                if let Some(distance)=node.cap_distance{
                    // Extra cap relief is strictly supported beyond the
                    // lateral reach of ANY certified shoulder offset. Its
                    // normal is the flat cap normal, and under orthogonal
                    // transforms the cap remains a single-valued graph.
                    let d=distance*self.basis.map(length).into_iter().fold(f64::INFINITY,f64::min);
                    let margin=shoulder.abs()*0.5;
                    let taper=((d-margin)/(self.amount.abs().max(1e-9)*1.5)).clamp(0.,1.);
                    shoulder+(self.amount-shoulder)*(taper*taper*(3.-2.*taper))
                }else{shoulder}
            }else{self.amount};
            if let (Some(clearances),Some(limits),Some(shoulder))=(&self.edge_clearance,&edge_limits,self.cap_shoulder_amount){
                if clearances[index].is_some(){
                    // Local sampled signed displacement (not the global
                    // amount-controlled blanket taper). All incident faces
                    // must be strictly outside the certified shoulder reach.
                    // The 2:1 clearance envelope preserves extra height
                    // only where genuine physical support exists, reserves
                    // slope headroom and leaves the existing 3:1 actual
                    // triangle slope/fold checks fully authoritative.
                    let limit=limits[index];
                    let extra=((h-0.5)*(self.amount-shoulder)*weight).clamp(-limit,limit);
                    let dz=(h-0.5)*shoulder*weight+extra;
                    vertices.push(std::array::from_fn(|i|node.world[i]+dz*n[i]));
                    continue
                }
            }
            if self.kind=="stoneCapGeometry"{
                let cap=(self.edge_clearance.as_ref().and_then(|v|v[index]).unwrap_or(0.)*length(self.basis[2])-stone_f32_margin).max(0.);
                let dz=((h-0.5)*amount*weight).max(-cap);
                vertices.push(std::array::from_fn(|i|node.world[i]+dz*n[i]));
                continue
            }
            // Only certified cube uses this optional witness. Preserve
            // exact original vertex formula/order and record actual welded
            // sample with the actual applied taper, not raw chart values.
            if let Some(v)=realized.as_mut(){v.push(((h-0.5)*weight) as f32);}
            // Legacy formula/order remains exactly unchanged.
            vertices.push(std::array::from_fn(|i|node.world[i]+(h-0.5)*amount*weight*n[i]));
        }
        let normals=crate::normal_fans::Fans::face_vectors(&self.faces,&vertices,true);
        for ((f,&g),&n) in self.faces.iter().zip(&self.groups).zip(&normals){
            let [a,b,c]=f.map(|i|self.nodes[i].world);let base=cross(sub(b,a),sub(c,a));
            if self.kind=="stoneCapGeometry"{
                let [a,b,c]=f.map(|i|vertices[i].map(|v|f64::from(v as f32)));let stored=cross(sub(b,a),sub(c,a));
                if dot(stored,base)<=length(base).powi(2)*1e-6{return Err(fail("Chip stone Height would fold in the exact native f32 world coordinates"));}
            }
            if (self.cap_shoulder_amount.is_some()&&f.iter().all(|&i|self.nodes[i].cap_distance.is_some()))||(self.kind=="stoneCapGeometry"&&g==0){
                // Height graph orientation and maximum slope (3:1 in
                // world metric). The entire cap lies within 30% thickness;
                // the unmodified opposite cap/shoulder remains separated.
                if dot(n,base)<length(n)*length(base)/10f64.sqrt(){return Err(fail(&format!("Dense cap height slope exceeds 3:1 at cap triangle {:?}; reduce amount or band-limit Height",f.map(|i|self.nodes[i].local))));}
            }
            if !dot(n,base).is_finite()||dot(n,base)<=length(base).powi(2)*1e-6 {
                return Err(fail("Relief would fold a triangle; reduce amount or height variation"));
            }
        }
        let fans=self.normal_fans.unwrap_or_else(||Arc::new(crate::normal_fans::Fans::new(&self.faces,&self.groups)));
        let shading=fans.gather(&normals,true);
        let realized_height=realized.map(|v|self.faces.iter().map(|f|f.map(|i|v[i])).collect());
        Ok(Displaced{vertices,faces:self.faces,uvs:self.uvs,normals:shading,heights,realized_height,field_points,projection_normals:None})
    }
}

struct TriplanarQueries{
    points:Vec<[f32;3]>,
    corners:Vec<[V;3]>,
    uvs:Vec<Uv>,
    blend:Vec<[f32;3]>,
    per_node:Vec<BTreeMap<u32,usize>>,
}
/// Independent source-corner payload. Reuse geometry-only topology and
/// compact numeric image queries; never bake an image into a UV chart.
pub(crate) fn cpu_triplanar_relief(p:&Primitive,mesh:&MeshGeometry,normals:&[[V;3]],world:&[V],basis:[V;3],amount:f64,coarse:bool,stone_detail:Option<u8>,
    texture:&crate::mesh_texture::Texture,cancelled:&dyn Fn()->bool,record:bool)->Result<Displaced>{
    let plan=Plan::new_field_detail(p,mesh,world,basis,amount,coarse,stone_detail)?;
    let q=plan.triplanar_queries(mesh,normals)?;
    let mut samples=Vec::with_capacity(q.uvs.len());
    for (i,&uv) in q.uvs.iter().enumerate(){
        if i%256==0&&cancelled(){return Err(error("CANCELLED","triplanarHeight","projected height query cancelled"));}
        samples.push(texture.sample_numeric_lod(uv,0.)[3]);
    }
    plan.finish_triplanar_residual(q,&samples,record)
}
struct TriWorldEntry {
    texture:Weak<Texture>,mapping:Mapping,kind:String,segments:u32,bevel_width:Option<f64>,rounded:Option<crate::profile_solid::Form>,fine:bool,edge_relief:Option<u8>,coarse:bool,stone_detail:Option<u8>,
    mesh:MeshGeometry,source_normals:Vec<[V;3]>,base:Vec<V>,basis:[V;3],amount:f64,relief:Displaced,bytes:usize,
}
static TRI_WORLDS:OnceLock<Mutex<VecDeque<TriWorldEntry>>>=OnceLock::new();
const TRI_WORLD_BYTES:usize=32*1024*1024;
pub(crate) fn resident_triplanar_relief(p:&Primitive,mesh:&MeshGeometry,normals:&[[V;3]],world:&[V],basis:[V;3],amount:f64,coarse:bool,stone_detail:Option<u8>,
    maps:&crate::mesh_texture::GpuMaterialMaps,cancelled:&dyn Fn()->bool,record:bool)->Result<Displaced>{
    if cancelled(){return Err(error("CANCELLED","triplanarHeight","relief build cancelled"));}
    let cache=TRI_WORLDS.get_or_init(Default::default);let key=Arc::downgrade(&maps.texture);
    if let Ok(mut c)=cache.lock(){
        c.retain(|e|e.texture.strong_count()>0);
        if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&e.texture,&key)&&e.mapping==maps.mapping
            &&e.kind==p.kind&&e.segments==p.segments&&e.bevel_width==bevel(p).map(|(_,w)|w)&&e.rounded==rounded_form(p)&&e.fine==fine(p)&&e.edge_relief==edge_detail(p,coarse)&&e.coarse==coarse&&e.stone_detail==stone_detail.filter(|_|is_stone_cap(p))
            &&&e.mesh==mesh&&e.source_normals==normals&&e.base==world&&e.basis==basis&&e.amount==amount&&e.relief.realized_height.is_some()==record){
            let e=c.remove(i).unwrap();let result=e.relief.clone();c.push_back(e);
            crate::profile_capture::count("3D triplanar world relief cache hit",1);
            crate::profile_capture::count("3D triplanar world relief reused faces",result.faces.len() as u64);
            return Ok(result);
        }
    }
    let plan=Plan::new_field_detail(p,mesh,world,basis,amount,coarse,stone_detail)?;
    let q=plan.triplanar_queries(mesh,normals)?;
    crate::profile_capture::count("3D triplanar welded height nodes",q.points.len() as u64);
    crate::profile_capture::count("3D triplanar projected height queries",q.uvs.len() as u64);
    // Cache contains raw numeric samples only, separately keyed by the
    // opt-in Mapping projection tag + full projected query sequence.
    let samples=sample_cached(&maps.texture,&maps.mapping,&q.uvs,cancelled)?;
    let relief=plan.finish_triplanar_residual(q,&samples,record)?;
    if cancelled(){return Err(error("CANCELLED","triplanarHeight","relief build cancelled"));}
    let bytes=world.len().saturating_mul(24+12).saturating_add(mesh.1.len().saturating_mul(24+72))
        .saturating_add(relief.vertices.len().saturating_mul(24+12))
        .saturating_add(relief.faces.len().saturating_mul(24+72+56+12+72+if record{12}else{0}));
    if bytes<=TRI_WORLD_BYTES{
        if let Ok(mut c)=cache.lock(){
            while !c.is_empty()&&(c.len()>=16||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>TRI_WORLD_BYTES){c.pop_front();}
            c.push_back(TriWorldEntry{texture:key,mapping:maps.mapping.clone(),kind:p.kind.clone(),segments:p.segments,
                bevel_width:bevel(p).map(|(_,w)|w),rounded:rounded_form(p),fine:fine(p),edge_relief:edge_detail(p,coarse),coarse,stone_detail:stone_detail.filter(|_|is_stone_cap(p)),mesh:mesh.clone(),source_normals:normals.to_vec(),base:world.to_vec(),basis,amount,relief:relief.clone(),bytes});
            crate::profile_capture::count("3D triplanar world relief cache retained bytes",c.iter().map(|e|e.bytes).sum::<usize>() as u64);
        }
    }
    Ok(relief)
}

// World geometry is camera-independent. Retain bounded exact generated
// meshes and local height samples, never a project ID or per-frame guess.
// A Weak texture witness cannot identify a newly uploaded image by accident.
type Texture=crate::gpu_mesh_textures::GpuMeshTexture;
type Mapping=crate::mesh_texture::Mapping;
struct HeightEntry { texture:Weak<Texture>, mapping:Mapping,uv:Vec<Uv>,samples:Arc<Vec<f32>>,bytes:usize }
struct WorldEntry {
    texture:Weak<Texture>,mapping:Mapping,kind:String,segments:u32,bevel_source:Option<(f64,MeshGeometry,CornerUvs)>,rounded:Option<crate::profile_solid::Form>,fine:bool,edge_relief:Option<u8>,coarse:bool,stone_detail:Option<u8>,
    base:Vec<V>,basis:[V;3],amount:f64,relief:Displaced,bytes:usize,
}
static HEIGHTS:OnceLock<Mutex<VecDeque<HeightEntry>>>=OnceLock::new();
static WORLDS:OnceLock<Mutex<VecDeque<WorldEntry>>>=OnceLock::new();
const HEIGHT_BYTES:usize=16*1024*1024;
const WORLD_BYTES:usize=48*1024*1024;
fn sample_cached(texture:&Arc<Texture>,mapping:&Mapping,uv:&[Uv],cancelled:&dyn Fn()->bool)->Result<Arc<Vec<f32>>>{
    if cancelled(){return Err(error("CANCELLED","closedSurfaceNormal","height query cancelled"))}
    let cache=HEIGHTS.get_or_init(Default::default);
    let key=Arc::downgrade(texture);
    if let Ok(mut c)=cache.lock(){
        c.retain(|e|e.texture.strong_count()>0);
        if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&key,&e.texture)&&&e.mapping==mapping&&e.uv==uv){
            let e=c.remove(i).unwrap();let v=e.samples.clone();c.push_back(e);
            crate::profile_capture::count("3D closed local height sample cache hit",1);return Ok(v)
        }
    }
    let scope=crate::profile_capture::scope("3D / closed height GPU compact query");
    let v=Arc::new(crate::gpu_material_maps::sample_height_vertices(texture,mapping,uv,cancelled)?);
    drop(scope);
    crate::profile_capture::count("3D closed local height queried",uv.len() as u64);
    let bytes=uv.len().saturating_mul(std::mem::size_of::<Uv>()+4);
    if bytes<=HEIGHT_BYTES&&!cancelled(){
        if let Ok(mut c)=cache.lock(){
            while !c.is_empty()&&(c.len()>=16||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>HEIGHT_BYTES){c.pop_front();}
            c.push_back(HeightEntry{texture:key,mapping:mapping.clone(),uv:uv.to_vec(),samples:v.clone(),bytes});
        }
    }
    Ok(v)
}
pub(crate) fn resident_relief(
    p:&Primitive,mesh:&MeshGeometry,uvs:&CornerUvs,world:&[V],basis:[V;3],amount:f64,coarse:bool,stone_detail:Option<u8>,
    maps:&crate::mesh_texture::GpuMaterialMaps,cancelled:&dyn Fn()->bool,record_residual:bool,
)->Result<Displaced>{
    if cancelled(){return Err(error("CANCELLED","closedSurfaceNormal","relief build cancelled"))}
    let cache=WORLDS.get_or_init(Default::default);let key=Arc::downgrade(&maps.texture);
    if let Ok(mut c)=cache.lock(){
        c.retain(|e|e.texture.strong_count()>0);
        if let Some(i)=c.iter().position(|e|Weak::ptr_eq(&e.texture,&key)&&e.mapping==maps.mapping&&e.kind==p.kind
                &&e.segments==p.segments&&e.coarse==coarse&&e.rounded==rounded_form(p)
                && match (&e.bevel_source,bevel(p).or_else(||stone_cap_depth(p).map(|d|(d,-d)))) {
                    (None,None)=>true,(Some((w,m,u)),Some((_,width)))=>*w==width&&m==mesh&&u==uvs,_=>false,
                }&&e.fine==fine(p)&&e.edge_relief==edge_detail(p,coarse)&&e.stone_detail==stone_detail.filter(|_|is_stone_cap(p))&&e.base==world&&e.basis==basis&&e.amount==amount&&e.relief.realized_height.is_some()==record_residual){
            let e=c.remove(i).unwrap();let v=e.relief.clone();c.push_back(e);
            crate::profile_capture::count("3D closed world relief cache hit",1);
            crate::profile_capture::count("3D closed world relief reused faces",v.faces.len() as u64);
            return Ok(v)
        }
    }
    let scope=crate::profile_capture::scope("3D / closed relief topology and normals build");
    let plan=Plan::new_with_stone_detail(p,mesh,uvs,world,basis,amount,coarse,stone_detail)?;
    let samples=sample_cached(&maps.texture,&maps.mapping,&plan.query_uvs,cancelled)?;
    let relief=plan.finish_with_residual(&samples,record_residual)?;drop(scope);
    if cancelled(){return Err(error("CANCELLED","closedSurfaceNormal","relief build cancelled"))}
    crate::profile_capture::count("3D closed world relief built faces",relief.faces.len() as u64);
    // Bound retained generated host arrays (including per-face normals/UVs).
    let bytes=world.len().saturating_mul(24).saturating_add(relief.vertices.len().saturating_mul(24))
        .saturating_add(relief.faces.len().saturating_mul(24+72+56+12+if record_residual{12}else{0}));
    if bytes<=WORLD_BYTES&&!cancelled(){
        if let Ok(mut c)=cache.lock(){
            while !c.is_empty()&&(c.len()>=32||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>WORLD_BYTES){c.pop_front();}
            c.push_back(WorldEntry{texture:key,mapping:maps.mapping.clone(),kind:p.kind.clone(),segments:p.segments,
                bevel_source:bevel(p).or_else(||stone_cap_depth(p).map(|d|(d,-d))).map(|(_,w)|(w,mesh.clone(),uvs.clone())),rounded:rounded_form(p),fine:fine(p),edge_relief:edge_detail(p,coarse),coarse,stone_detail:stone_detail.filter(|_|is_stone_cap(p)),base:world.to_vec(),basis,amount,relief:relief.clone(),bytes});
            crate::profile_capture::count("3D closed world relief cache retained bytes",c.iter().map(|e|e.bytes).sum::<usize>() as u64);
        }
    }
    Ok(relief)
}

// Analytic heights depend only on immutable normalized welded positions,
// lattice seed and frequency. Color, roughness, bump and camera pose do
// not invalidate them. Geometry amount invalidates only the world result.
struct FieldHeightEntry{seed:u32,frequency:f32,points:Vec<[f32;3]>,samples:Arc<Vec<f32>>,bytes:usize}
struct FieldWorldEntry{seed:u32,frequency:f32,kind:String,segments:u32,bevel_source:Option<(f64,MeshGeometry)>,rounded:Option<crate::profile_solid::Form>,fine:bool,edge_relief:Option<u8>,coarse:bool,base:Vec<V>,basis:[V;3],amount:f64,relief:Displaced,bytes:usize}
const FIELD_HEIGHT_BYTES:usize=8*1024*1024;
const FIELD_WORLD_BYTES:usize=24*1024*1024;
static FIELD_HEIGHTS:OnceLock<Mutex<VecDeque<FieldHeightEntry>>>=OnceLock::new();
static FIELD_WORLDS:OnceLock<Mutex<VecDeque<FieldWorldEntry>>>=OnceLock::new();
fn sample_field_cached(field:crate::object_field::Field,points:&[[f32;3]],cancelled:&dyn Fn()->bool)->Result<Arc<Vec<f32>>>{
    if cancelled(){return Err(error("CANCELLED","objectField","field query cancelled"))}
    let cache=FIELD_HEIGHTS.get_or_init(Default::default);
    if let Ok(mut c)=cache.lock(){
        if let Some(i)=c.iter().position(|e|e.seed==field.seed&&e.frequency==field.frequency&&e.points==points){
            let e=c.remove(i).unwrap();let v=e.samples.clone();c.push_back(e);
            crate::profile_capture::count("3D object-field local sample cache hit",1);return Ok(v)
        }
    }
    let _scope=crate::profile_capture::scope("3D / object-field unique welded local height samples");
    let mut samples=Vec::with_capacity(points.len());
    for (i,p) in points.iter().enumerate(){
        if i%256==0&&cancelled(){return Err(error("CANCELLED","objectField","field query cancelled"))}
        samples.push(field.value(*p).clamp(0.,1.));
    }
    let samples=Arc::new(samples);
    crate::profile_capture::count("3D object-field unique height sampled",points.len() as u64);
    let bytes=points.len().saturating_mul(16);
    if bytes<=FIELD_HEIGHT_BYTES&&!cancelled(){if let Ok(mut c)=cache.lock(){
        while !c.is_empty()&&(c.len()>=16||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>FIELD_HEIGHT_BYTES){c.pop_front();}
        c.push_back(FieldHeightEntry{seed:field.seed,frequency:field.frequency,points:points.to_vec(),samples:samples.clone(),bytes});
    }}
    Ok(samples)
}
pub(crate) fn field_relief(
    p:&Primitive,mesh:&MeshGeometry,world:&[V],basis:[V;3],field:crate::object_field::Field,coarse:bool,cancelled:&dyn Fn()->bool,
)->Result<Displaced>{
    if is_stone_cap(p){return Err(fail("Chip stone cap supports actual Height image input; use native Fractal Deform for analytic object field"))}
    field.validate()?;
    if cancelled(){return Err(error("CANCELLED","objectField","field relief cancelled"))}
    let amount=field.displacement;
    let cache=FIELD_WORLDS.get_or_init(Default::default);
    if let Ok(mut c)=cache.lock(){
        if let Some(i)=c.iter().position(|e|e.seed==field.seed&&e.frequency==field.frequency&&e.kind==p.kind&&e.segments==p.segments&&e.rounded==rounded_form(p)
            &&match (&e.bevel_source,bevel(p)){(None,None)=>true,(Some((w,m)),Some((_,width)))=>*w==width&&m==mesh,_=>false}
            &&e.fine==fine(p)&&e.edge_relief==edge_detail(p,coarse)&&e.coarse==coarse&&e.base==world&&e.basis==basis&&e.amount==amount){
            let e=c.remove(i).unwrap();let v=e.relief.clone();c.push_back(e);
            crate::profile_capture::count("3D object-field world relief cache hit",1);return Ok(v)
        }
    }
    let _scope=crate::profile_capture::scope("3D / object-field relief topology and normals");
    let relief=Plan::new_field(p,mesh,world,basis,amount,coarse)?.finish_field(mesh,field,cancelled)?;
    if cancelled(){return Err(error("CANCELLED","objectField","field relief cancelled"))}
    let bytes=world.len().saturating_mul(24).saturating_add(relief.vertices.len().saturating_mul(36))
        .saturating_add(relief.faces.len().saturating_mul(24+72+56+12));
    if bytes<=FIELD_WORLD_BYTES{if let Ok(mut c)=cache.lock(){
        while !c.is_empty()&&(c.len()>=32||c.iter().map(|e|e.bytes).sum::<usize>().saturating_add(bytes)>FIELD_WORLD_BYTES){c.pop_front();}
        c.push_back(FieldWorldEntry{seed:field.seed,frequency:field.frequency,kind:p.kind.clone(),segments:p.segments,bevel_source:bevel(p).map(|(_,w)|(w,mesh.clone())),rounded:rounded_form(p),fine:fine(p),edge_relief:edge_detail(p,coarse),coarse,base:world.to_vec(),basis,amount,relief:relief.clone(),bytes});
    }}
    Ok(relief)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn primitive(kind:&str,segments:u32)->Primitive{Primitive{version:1,kind:kind.into(),segments,source:None,geometry:None}}
    fn affine(v:V,b:[V;3],origin:V)->V{std::array::from_fn(|i|origin[i]+(0..3).map(|k|v[k]*b[k][i]).sum::<f64>())}
    fn world(mesh:&MeshGeometry,b:[V;3],p:V)->Vec<V>{mesh.0.iter().map(|v|affine(v.map(f64::from),b,p)).collect()}
    fn watertight(faces:&[[usize;3]]){
        let mut count=BTreeMap::<(usize,usize),(u8,i8)>::new();
        for [a,b,c] in faces.iter().copied(){for (u,v) in [(a,b),(b,c),(c,a)]{let q=count.entry((u.min(v),u.max(v))).or_default();q.0+=1;q.1+=if u<v{1}else{-1};}}
        assert!(count.values().all(|&(n,s)|n==2&&s==0));
    }
    #[test]
    fn closed_relief_cube_all_faces_pinned_edges_and_thin_slab(){
        let p=primitive("cube",32);let mesh=crate::primitives::geometry(&p).unwrap();let uv=crate::primitives::texture_coordinates(&p).unwrap();
        let b=[[10.,0.,0.],[0.,-14.,0.],[0.,0.,1.]];let base=world(&mesh,b,[33.,55.,17.]);
        let plan=Plan::new(&p,&mesh,&uv,&base,b,0.7).unwrap();let nodes=plan.nodes.clone();let samples=vec![1.;plan.query_uvs.len()];
        let r=plan.finish(&samples).unwrap();assert_eq!(r.faces.len(),3072);watertight(&r.faces);
        let mut interior=BTreeSet::new();let mut hard=0;
        for (n,v) in nodes.iter().zip(r.vertices){
            if n.groups.len()>1{assert_eq!(n.world,v);hard+=1;}
            else if n.local.iter().filter(|&&x|x.abs()==1.).count()==1{
                let g=*n.groups.first().unwrap();let axis=((g-1)/2) as usize;
                let outward=if g%2==1{1.}else{-1.};let delta=sub(v,n.world);
                assert!(dot(delta,b[axis])*outward>0.);
                assert!(delta.iter().enumerate().all(|(i,x)|i==axis||x.abs()<1e-12));interior.insert(g);
            }
        }
        assert_eq!(interior.len(),6);assert!(hard>=8);
    }
    #[test]
    fn residual_witness_is_actual_welded_taper_and_legacy_mesh_stays_exact(){
        let p=primitive("cube",32);let mesh=crate::primitives::geometry(&p).unwrap();let uv=crate::primitives::texture_coordinates(&p).unwrap();
        let b=[[10.,0.,0.],[0.,-14.,0.],[0.,0.,10.]];let base=world(&mesh,b,[33.,55.,17.]);let amount=0.7;
        let plan=Plan::new(&p,&mesh,&uv,&base,b,amount).unwrap();let nodes=plan.nodes.clone();let samples=plan.query_uvs.iter().map(|q|(q[0]*0.4+q[1]*0.2+0.1)as f32).collect::<Vec<_>>();
        let actual=plan.finish_with_residual(&samples,true).unwrap();let old=Plan::new(&p,&mesh,&uv,&base,b,amount).unwrap().finish(&samples).unwrap();
        assert_eq!(actual.vertices,old.vertices);assert_eq!(actual.faces,old.faces);assert_eq!(actual.normals,old.normals);assert!(old.realized_height.is_none());
        let realized=actual.realized_height.unwrap();let mut pinned=0;let mut changed=0;let mut seen=BTreeMap::new();
        for (i,f) in actual.faces.iter().enumerate(){for j in 0..3{
            let ni=f[j];let n=&nodes[ni];let g=*n.groups.first().unwrap();let axis=((g-1)/2)as usize;
            let outward=if g%2==1{1.}else{-1.};let world_normal=normalize(b[axis]);let delta=sub(actual.vertices[ni],n.world);
            let measured=dot(delta,world_normal)*outward/amount;let witness=f64::from(realized[i][j]);assert!((measured-witness).abs()<1e-7);
            if let Some(prev)=seen.insert(ni,realized[i][j]){assert_eq!(prev,realized[i][j]);}
            if n.groups.len()>1{assert_eq!(witness,0.);pinned+=1;}else if witness.abs()>1e-4{changed+=1;}
        }}assert!(pinned>8&&changed>8);watertight(&actual.faces);
    }
    #[test]
    fn closed_relief_smooth_seams_and_rigid_rotation_oracle(){
        for kind in ["cube","sphere","cylinder"]{
            let p=primitive(kind,32);let mesh=crate::primitives::geometry(&p).unwrap();let uv=crate::primitives::texture_coordinates(&p).unwrap();
            let base_b=[[1.,0.,0.],[0.,-1.,0.],[0.,0.,1.]];
            let base=world(&mesh,base_b,[0.;3]);let amount=if kind=="cube"{0.35}else{0.12};
            let plan=Plan::new(&p,&mesh,&uv,&base,base_b,amount).unwrap();let original=plan.nodes.clone();
            let samples=plan.query_uvs.iter().map(|uv|(uv[0]*0.65+uv[1]*0.35) as f32).collect::<Vec<_>>();
            if kind!="cube"{assert!(original.iter().any(|n|n.samples.len()>1),"UV seam/pole witness");}
            let relief=plan.finish(&samples).unwrap();watertight(&relief.faces);
            assert!(relief.vertices.iter().zip(&original).any(|(v,n)|length(sub(*v,n.world))>0.02));
            let angle=0.71f64;let (sin,cos)=angle.sin_cos();
            let rotate=[[cos,0.,-sin],[0.,1.,0.],[sin,0.,cos]];
            let shift=[123.,72.,-19.];
            let turned_b=base_b.map(|v|affine(v,rotate,[0.;3]));
            let turned=world(&mesh,turned_b,shift);
            let plan=Plan::new(&p,&mesh,&uv,&turned,turned_b,amount).unwrap();
            let actual=plan.finish(&samples).unwrap();
            assert_eq!(actual.faces,relief.faces);assert_eq!(actual.uvs,relief.uvs);
            assert!(actual.vertices.iter().zip(relief.vertices).all(|(a,v)|length(sub(*a,affine(v,rotate,shift)))<1e-9));
            // Source geometry unchanged. No duplicated edges, no cracks even
            // when the two seam UVs sample conspicuously different heights.
            assert!(actual.faces.len()<=MAX_FACES);
        }
    }
    #[test]
    fn triplanar_height_reconciles_distinct_chart_samples_and_preserves_source_projection(){
        let p=primitive("cube",32);let mesh=crate::primitives::geometry(&p).unwrap();
        let source=crate::primitives::shading_normals(&p,&mesh,[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]);
        let b=[[80.,0.,0.],[0.,-80.,0.],[0.,0.,80.]];let base=world(&mesh,b,[0.;3]);
        let plan=Plan::new_field(&p,&mesh,&base,b,12.,false).unwrap();let q=plan.triplanar_queries(&mesh,&source).unwrap();
        assert!(plan.query_uvs.is_empty()&&q.per_node.iter().any(|n|n.len()>1));
        assert_eq!(q.uvs.len(),q.blend.len()*3);
        for (face,normals) in plan.faces.iter().zip(&q.corners){
            for (&index,&normal) in face.iter().zip(normals){
                let packed=crate::triplanar::pack_normal(normal.map(|x|x as f32)) as u32;
                let query=q.per_node[index][&packed];
                let n=crate::triplanar::unpack_normal(packed as f32);
                assert_eq!(q.blend[query],crate::triplanar::weights(n));
                assert_eq!(&q.uvs[query*3..query*3+3],&crate::triplanar::project(q.points[index],n));
            }
        }
        let nodes=plan.nodes.clone();let expected_normals=q.corners.clone();
        let samples=q.uvs.iter().map(|uv|(0.1+0.5*uv[0]+0.35*uv[1]) as f32).collect::<Vec<_>>();
        let relief=plan.finish_triplanar(q,&samples).unwrap();watertight(&relief.faces);
        assert_eq!(relief.projection_normals.as_ref(),Some(&expected_normals));
        assert!(relief.uvs.iter().all(Option::is_none));
        let mut heights=BTreeMap::new();
        for (face,h) in relief.faces.iter().zip(&relief.heights){
            for (&i,&value) in face.iter().zip(h){if let Some(old)=heights.insert(i,value){assert_eq!(old,value);}}
        }
        for (i,n) in nodes.iter().enumerate(){if n.groups.len()>1{assert_eq!(n.world,relief.vertices[i]);}}
        assert!(relief.vertices.iter().zip(&nodes).any(|(v,n)|length(sub(*v,n.world))>0.01));
        let (sin,cos)=0.71f64.sin_cos();let rotate=[[cos,0.,-sin],[0.,1.,0.],[sin,0.,cos]];
        let shift=[123.,72.,-19.];let turned_b=b.map(|v|affine(v,rotate,[0.;3]));let turned=world(&mesh,turned_b,shift);
        let plan=Plan::new_field(&p,&mesh,&turned,turned_b,12.,false).unwrap();let q=plan.triplanar_queries(&mesh,&source).unwrap();
        let result=plan.finish_triplanar(q,&samples).unwrap();
        assert_eq!(result.faces,relief.faces);assert_eq!(result.projection_normals,relief.projection_normals);
        assert_eq!(result.heights,relief.heights);assert_eq!(result.field_points,relief.field_points);
        assert!(result.vertices.iter().zip(&relief.vertices).all(|(a,b)|length(sub(*a,affine(*b,rotate,shift)))<1e-9));
    }
    #[test]
    fn analytic_field_welded_geometry_matches_scalar_and_rigid_pose_without_uv(){
        for kind in ["cube","sphere","cylinder"] {
            let p=primitive(kind,32);let mesh=crate::primitives::geometry(&p).unwrap();
            let b=[[80.,0.,0.],[0.,-80.,0.],[0.,0.,80.]];
            let base=world(&mesh,b,[0.;3]);
            let field=crate::object_field::Field{seed:19,frequency:3.,displacement:if kind=="cube"{25.}else{5.},..Default::default()};
            let plan=Plan::new_field(&p,&mesh,&base,b,field.displacement,false).unwrap();
            assert!(plan.query_uvs.is_empty()&&plan.query_faces.is_empty());
            assert!(plan.nodes.iter().all(|n|n.samples.is_empty()));
            let nodes=plan.nodes.clone();
            let full=plan.finish_field(&mesh,field,&||false).unwrap();
            watertight(&full.faces);
            let points=full.field_points.as_ref().unwrap();assert_eq!(points.len(),full.vertices.len());
            assert!(full.uvs.iter().all(Option::is_none));
            for (face,heights) in full.faces.iter().zip(&full.heights){
                assert_eq!(face.map(|i|field.value(points[i]).clamp(0.,1.)),*heights);
            }
            assert!(full.vertices.iter().zip(&nodes).any(|(v,n)|length(sub(*v,n.world))>0.05));
            let angle=0.49f64;let (sin,cos)=angle.sin_cos();
            let rotate=[[cos,0.,-sin],[0.,1.,0.],[sin,0.,cos]];let shift=[123.,72.,-19.];
            let turned_b=b.map(|v|affine(v,rotate,[0.;3]));let turned=world(&mesh,turned_b,shift);
            let moved=field_relief(&p,&mesh,&turned,turned_b,field,false,&||false).unwrap();
            assert_eq!(moved.faces,full.faces);assert_eq!(moved.field_points,full.field_points);
            assert_eq!(moved.heights,full.heights);
            assert!(moved.vertices.iter().zip(full.vertices).all(|(a,v)|length(sub(*a,affine(v,rotate,shift)))<1e-9));
            if kind=="cube"{
                let coarse=field_relief(&p,&mesh,&base,b,field,true,&||false).unwrap();
                watertight(&coarse.faces);assert_eq!(coarse.faces.len(),192);assert_eq!(full.faces.len(),3072);
            }
        }
    }

    #[test]
    fn closed_relief_refuses_scale_shear_missing_uv_and_unsafe_amount(){
        let p=primitive("sphere",64);let mesh=crate::primitives::geometry(&p).unwrap();let uv=crate::primitives::texture_coordinates(&p).unwrap();
        let b=[[1.,0.,0.],[0.,-1.,0.],[0.,0.,1.]];
        let base=world(&mesh,b,[0.;3]);
        assert!(Plan::new(&p,&mesh,&uv,&base,b,0.21).is_err());
        let mut uv_bad=(*uv).clone();uv_bad[0]=None;
        assert!(Plan::new(&p,&mesh,&uv_bad,&base,b,0.1).is_err());
        let shear=[[1.,0.,0.],[0.4,-1.,0.],[0.,0.,1.]];
        assert!(Plan::new(&p,&mesh,&uv,&base,shear,0.1).is_err());
        let plan=Plan::new(&p,&mesh,&uv,&base,b,0.1).unwrap();let n=plan.query_uvs.len();
        assert!(plan.finish(&vec![f32::NAN;n]).is_err());
        let p=primitive("cube",32);let mesh=crate::primitives::geometry(&p).unwrap();let uv=crate::primitives::texture_coordinates(&p).unwrap();let base=world(&mesh,b,[0.;3]);
        let plan=Plan::new(&p,&mesh,&uv,&base,b,0.1).unwrap();let n=plan.query_uvs.len();
        let r=plan.finish(&vec![1.+f32::EPSILON;n]).unwrap();assert!(r.heights.iter().flatten().all(|x|*x==1.));
        let plan=Plan::new(&p,&mesh,&uv,&base,b,0.1).unwrap();assert!(plan.finish(&vec![1.01;n]).is_err());
    }
    #[test]
    fn closed_bevel_profile_native_welded_charts_and_rigid_oracle(){
        let mut d=crate::editor::blank();
        let points=[[0.,0.],[240.,0.],[240.,140.],[0.,140.]];
        d.assets.push(crate::document::ProjectItem{
            id:"beveled-slate-profile".into(),name:"Slate Profile".into(),kind:"shape".into(),
            size:[240.,140.],color_linear:[1.;4],shape:None,primitive:None,path:None,duration:None,
            path_geometry:Some(crate::document::PathGeometryV1{version:1,closed:true,
                points:points.into_iter().flat_map(|v|[v;3]).collect(),geometry_modifiers:vec![]}),
        });
        let recipe=crate::geometry::Geometry::Solid(crate::profile_solid::Solid{
            shape:"beveled-slate-profile".into(),guide:None,metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false,
            form:crate::profile_solid::Form::Bevel{depth:20.,width:4.},
        });
        let p=Primitive{kind:"geometry".into(),version:1,segments:32,source:None,geometry:Some(recipe.clone())};
        let g=crate::geometry::evaluate(&d,&recipe,crate::document::Time::new(0,1).unwrap()).unwrap();
        let mesh=&*g.mesh;let uv=&*g.uvs;
        assert_eq!(mesh.0.len(),16);assert_eq!(mesh.1.len(),28);
        let item=crate::document::ProjectItem{id:"slate".into(),name:"Slate".into(),kind:"mesh".into(),
            size:[320.;2],color_linear:[1.;4],shape:None,primitive:Some(p.clone()),path:None,duration:None,path_geometry:None};
        assert!(supported_item(&d,&item));
        let basis=[[1.,0.,0.],[0.,-1.,0.],[0.,0.,1.]];
        let base=world(mesh,basis,[0.;3]);
        let plan=Plan::new(&p,mesh,uv,&base,basis,2.).unwrap();
        let original=plan.nodes.clone();
        let samples=plan.query_uvs.iter().map(|u|(u[0]*0.6+u[1]*0.4) as f32).collect::<Vec<_>>();
        let actual=plan.finish(&samples).unwrap();watertight(&actual.faces);assert_eq!(actual.faces.len(),7168);
        let mut changed=BTreeSet::new();
        for (n,v) in original.iter().zip(&actual.vertices){
            if n.groups.len()>1{assert_eq!(&n.world,v)}
            else if length(sub(n.world,*v))>1e-6{changed.insert(*n.groups.first().unwrap());}
        }
        assert_eq!(changed.len(),14,"every physical cap/side/bevel chart must displace");
        let angle=0.7f64;let (sn,cs)=angle.sin_cos();
        let rot=[[cs,0.,-sn],[0.,1.,0.],[sn,0.,cs]];let shift=[20.,30.,40.];
        let b=basis.map(|v|affine(v,rot,[0.;3]));let turned=world(mesh,b,shift);
        let result=Plan::new(&p,mesh,uv,&turned,b,2.).unwrap().finish(&samples).unwrap();
        assert_eq!(result.faces,actual.faces);assert_eq!(result.uvs,actual.uvs);
        assert!(result.vertices.iter().zip(actual.vertices).all(|(a,v)|length(sub(*a,affine(v,rot,shift)))<1e-8));
        let proxy=Plan::new_with_detail(&p,mesh,uv,&base,basis,2.,true).unwrap();
        let samples=vec![0.7;proxy.query_uvs.len()];let proxy=proxy.finish(&samples).unwrap();watertight(&proxy.faces);assert_eq!(proxy.faces.len(),448);
        assert!(Plan::new(&p,mesh,uv,&base,basis,4.).is_err());
        let mut refined=p.clone();
        let crate::geometry::Geometry::Solid(options)=refined.geometry.as_mut().unwrap()else{unreachable!()};
        options.metric_uvs=true;options.fine_relief=true;
        let mg=crate::geometry::evaluate(&d,refined.geometry.as_ref().unwrap(),crate::document::Time::new(0,1).unwrap()).unwrap();
        assert_eq!(mg.mesh,g.mesh);assert_ne!(mg.uvs,g.uvs);
        let mut seen=BTreeMap::new();
        for (f,(uv,region)) in mg.mesh.1.iter().zip(mg.uvs.iter().zip(&mg.regions)){
            if *region==crate::procedural_geometry::Region::Back{continue}
            for (i,v) in f.iter().zip(uv.unwrap()){
                if let Some(old)=seen.insert(*i,v){assert_eq!(old,v,"shared top/side UV must not crack or flip");}
            }
        }
        let plan=Plan::new(&refined,mesh,&mg.uvs,&base,basis,2.).unwrap();
        let samples=vec![0.76;plan.query_uvs.len()];let f=plan.finish(&samples).unwrap();watertight(&f.faces);assert_eq!(f.faces.len(),28672);
        let plan=Plan::new_with_detail(&refined,mesh,&mg.uvs,&base,basis,2.,true).unwrap();
        let samples=vec![0.76;plan.query_uvs.len()];let f=plan.finish(&samples).unwrap();watertight(&f.faces);assert_eq!(f.faces.len(),448);

        let field=crate::object_field::Field{seed:91,frequency:3.6,displacement:2.6,color_contrast:0.6,bump:0.15,..Default::default()};
        let f=field_relief(&p,mesh,&base,basis,field,false,&||false).unwrap();watertight(&f.faces);
        let points=f.field_points.as_ref().unwrap();
        for (face,values) in f.faces.iter().zip(&f.heights){assert_eq!(face.map(|i|field.value(points[i]).clamp(0.,1.)),*values);}
        let mover=field_relief(&p,mesh,&turned,b,field,false,&||false).unwrap();
        assert_eq!(f.field_points,mover.field_points);assert_eq!(f.heights,mover.heights);
        assert!(mover.vertices.iter().zip(&f.vertices).all(|(a,v)|length(sub(*a,affine(*v,rot,shift)))<1e-8));
        let again=field_relief(&p,mesh,&base,basis,field,false,&||false).unwrap();assert_eq!(f.vertices,again.vertices);

        // A formerly straight profile becomes genuinely curved: the same
        // native recipe is now unsupported, so authored relief cannot lie.
        d.assets.last_mut().unwrap().path_geometry.as_mut().unwrap().points[2]=[80.,14.];
        assert!(!supported_item(&d,&item));
    }

    #[test]
    fn rounded_bevel_welded_continuous_height_normal_field_and_motion_budget(){
        let mut d=crate::editor::blank();
        let points=[[0.,0.],[240.,0.],[240.,140.],[0.,140.]];
        d.assets.push(crate::document::ProjectItem{
            id:"rounded-slate-profile".into(),name:"Rounded Profile".into(),kind:"shape".into(),
            size:[240.,140.],color_linear:[1.;4],shape:None,primitive:None,path:None,duration:None,
            path_geometry:Some(crate::document::PathGeometryV1{version:1,closed:true,
                points:points.into_iter().flat_map(|v|[v;3]).collect(),geometry_modifiers:vec![]}),
        });
        let form=crate::profile_solid::Form::RoundedBevel{depth:60.,width:20.,corner_radius:40.,segments:3,corner_segments:3};
        let recipe=crate::geometry::Geometry::Solid(crate::profile_solid::Solid{
            shape:"rounded-slate-profile".into(),guide:None,metric_uvs:true,edge_relief:false,linear_levels:None,fine_relief:false,form,
        });
        let p=Primitive{kind:"geometry".into(),version:1,segments:32,source:None,geometry:Some(recipe.clone())};
        let g=crate::geometry::evaluate(&d,&recipe,crate::document::Time::new(0,1).unwrap()).unwrap();
        let mesh=&*g.mesh;let uv=&*g.uvs;
        let normals=crate::profile_solid::rounded_indexed_normals(&mesh.0,form).unwrap();
        assert_eq!(normals.len(),mesh.0.len());
        assert!(validate_source(&p,mesh,uv).is_ok());
        let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let base=world(mesh,basis,[0.;3]);let amount=4.;
        let plan=Plan::new(&p,mesh,uv,&base,basis,amount).unwrap();
        assert!(plan.nodes.iter().all(|n|n.groups.len()==1));
        let nodes=plan.nodes.clone();let samples=vec![0.75;plan.query_uvs.len()];
        let actual=plan.finish(&samples).unwrap();watertight(&actual.faces);
        assert_eq!(mesh.1.len(),252);assert_eq!(actual.faces.len(),4032);
        // Independent constant-height oracle: every original corner moves
        // outward exactly h*amount, including formerly pinned shoulder joins.
        for (n,v) in nodes.iter().zip(&actual.vertices){
            if let Some((i,_))=n.key.iter().find(|(_,w)|*w as usize==4){
                // Final dyadic denominator is 4; one vertex has full weight.
                let expected=std::array::from_fn(|k|n.world[k]+normals[*i][k]*1.);
                assert!(length(sub(*v,expected))<1e-8);
            }
        }
        let mut seen=BTreeMap::new();
        for (f,ns) in actual.faces.iter().zip(&actual.normals){for (i,n) in f.iter().zip(ns){
            if let Some(old)=seen.insert(*i,*n){assert_eq!(old,*n,"smooth join normal continuity");}
        }}
        let proxy=Plan::new_with_detail(&p,mesh,uv,&base,basis,amount,true).unwrap();
        let n=proxy.query_uvs.len();let proxy=proxy.finish(&vec![0.75;n]).unwrap();watertight(&proxy.faces);assert_eq!(proxy.faces.len(),1008);
        assert!(Plan::new(&p,mesh,uv,&base,basis,8.1).is_err());
        // Exact source corner projection field deduplicates every shared node.
        let plan=Plan::new_field(&p,mesh,&base,basis,amount,false).unwrap();
        let q=plan.triplanar_queries(mesh,&g.normals).unwrap();
        assert!(q.per_node.iter().all(|m|m.len()==1));
        let sample_count=q.uvs.len();
        let projected=plan.finish_triplanar(q,&vec![0.75;sample_count]).unwrap();
        assert!(projected.vertices.iter().zip(&actual.vertices).all(|(a,b)|length(sub(*a,*b))<1e-6));assert_eq!(projected.faces,actual.faces);
        // Opt-in dense cap: ordinary recipe/source mesh stays exact; front
        // cap grows independently of the original shoulder/back density.
        let mut dense=p.clone();let Some(crate::geometry::Geometry::Solid(s))=&mut dense.geometry else{panic!()};s.fine_relief=true;
        let deep=24.;assert!(valid_scale(&dense,[1.;3],deep));assert!(!valid_scale(&p,[1.;3],deep));
        let plan=Plan::new(&dense,mesh,uv,&base,basis,deep).unwrap();
        let count=|p:&Plan|p.faces.iter().filter(|f|f.iter().all(|&i|p.nodes[i].cap_distance.is_some())).count();
        let front=count(&plan);assert!(front>400);assert!(plan.faces.len()<=8192);
        let deep_nodes=plan.nodes.clone();let deep_samples=vec![0.75;plan.query_uvs.len()];
        let actual_dense=plan.finish(&deep_samples).unwrap();watertight(&actual_dense.faces);
        let mut max_depth:f64=0.;let mut shoulder_max:f64=0.;
        for (n,v) in deep_nodes.iter().zip(&actual_dense.vertices){let delta=length(sub(*v,n.world));
            if n.cap_distance.is_some(){max_depth=max_depth.max(delta);}else{shoulder_max=shoulder_max.max(delta);}
            if n.cap_distance.is_some_and(|x|x<1e-7){assert!((delta-2.).abs()<1e-8);}
        }
        assert!(max_depth>5.5);assert!((shoulder_max-2.).abs()<1e-8);
        let proxy=Plan::new_with_detail(&dense,mesh,uv,&base,basis,deep,true).unwrap();assert!(proxy.faces.len()<actual_dense.faces.len());assert!(count(&proxy)<front);
        let proxy_samples=vec![0.75;proxy.query_uvs.len()];let proxy=proxy.finish(&proxy_samples).unwrap();watertight(&proxy.faces);
        let parked=Plan::new(&dense,mesh,uv,&base,basis,deep).unwrap();let samples=vec![0.75;parked.query_uvs.len()];let again=parked.finish(&samples).unwrap();assert_eq!(actual_dense.vertices,again.vertices);assert_eq!(actual_dense.faces,again.faces);
        let plan=Plan::new_field(&dense,mesh,&base,basis,deep,false).unwrap();let q=plan.triplanar_queries(mesh,&g.normals).unwrap();let count=q.uvs.len();let tri=plan.finish_triplanar(q,&vec![0.75;count]).unwrap();assert_eq!(actual_dense.faces,tri.faces);assert!(tri.vertices.iter().zip(&actual_dense.vertices).all(|(a,b)|length(sub(*a,*b))<1e-6));
        assert!(Plan::new(&dense,mesh,uv,&base,basis,36.1).is_err());
        println!("Dense cap front {front}, total {}, proxy {}, interior depth {max_depth}, shoulder {shoulder_max}",actual_dense.faces.len(),proxy.faces.len());
    }

    #[test]
    fn rounded_cap_edge_local_clearance_preserves_welded_shoulders_and_signed_height() {
        let mut d=crate::editor::blank();
        let points=[[0.,0.],[240.,0.],[240.,140.],[0.,140.]];
        d.assets.push(crate::document::ProjectItem{
            id:"edge-relief-profile".into(),name:"Edge Relief".into(),kind:"shape".into(),
            size:[240.,140.],color_linear:[1.;4],shape:None,primitive:None,path:None,duration:None,
            path_geometry:Some(crate::document::PathGeometryV1{version:1,closed:true,
                points:points.into_iter().flat_map(|v|[v;3]).collect(),geometry_modifiers:vec![]}),
        });
        let recipe=crate::geometry::Geometry::Solid(crate::profile_solid::Solid{
            shape:"edge-relief-profile".into(),guide:None,metric_uvs:true,edge_relief:false,linear_levels:None,fine_relief:true,
            form:crate::profile_solid::Form::RoundedBevel{depth:60.,width:20.,corner_radius:40.,segments:3,corner_segments:3},
        });
        let old=Primitive{kind:"geometry".into(),version:1,segments:32,source:None,geometry:Some(recipe.clone())};
        let mut new=old.clone();let Some(crate::geometry::Geometry::Solid(s))=&mut new.geometry else{panic!()};s.edge_relief=true;
        let g=crate::geometry::evaluate(&d,&recipe,crate::document::Time::new(0,1).unwrap()).unwrap();
        let mesh=&*g.mesh;let uv=&*g.uvs;let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let base=world(mesh,basis,[30.,50.,0.]);let amount=24.;
        for height in [0.75f32,0.25] {
            let legacy=Plan::new(&old,mesh,uv,&base,basis,amount).unwrap();
            let local=Plan::new(&new,mesh,uv,&base,basis,amount).unwrap();
            let local_nodes=local.nodes.clone();let shoulder=local.cap_shoulder_amount.unwrap();
            let distances=local.edge_clearance.clone().unwrap();
            let old_nodes=legacy.nodes.clone();let samples=vec![height;legacy.query_uvs.len()];
            let legacy=legacy.finish(&samples).unwrap();let samples=vec![height;local.query_uvs.len()];
            let local=local.finish(&samples).unwrap();watertight(&local.faces);
            assert!(local.faces.len()<=MAX_FACES);
            let old_shoulder=old_nodes.iter().zip(&legacy.vertices).filter(|(n,_)|n.cap_distance.is_none()).map(|(n,v)|(n.key.clone(),*v)).collect::<BTreeMap<_,_>>();
            for (n,v) in local_nodes.iter().zip(&local.vertices).filter(|(n,_)|n.cap_distance.is_none()){
                assert_eq!(old_shoulder.get(&n.key),Some(v));
            }
            let mut enhanced=0usize;
            for (i,n) in local_nodes.iter().enumerate(){
                let Some(distance)=distances[i] else{continue};
                let delta=length(sub(local.vertices[i],n.world));
                assert!(delta<=(height as f64-0.5).abs()*shoulder+2.*(distance-shoulder/2.).max(0.)+1e-8);
                if n.cap_distance.is_some_and(|x|x>6.&&x<18.) {
                    let t=((n.cap_distance.unwrap()-shoulder/2.)/(1.5*amount)).clamp(0.,1.);
                    let old_depth=(height as f64-0.5).abs()*(shoulder+(amount-shoulder)*t*t*(3.-2.*t));
                    if delta>old_depth+0.5{enhanced+=1;}
                }
            }
            assert!(enhanced>0,"actual signed edge relief must exceed old taper");
            let proxy=Plan::new_with_detail(&new,mesh,uv,&base,basis,amount,true).unwrap();
            let samples=vec![height;proxy.query_uvs.len()];let proxy=proxy.finish(&samples).unwrap();watertight(&proxy.faces);assert!(proxy.faces.len()<local.faces.len());
            let parked=Plan::new(&new,mesh,uv,&base,basis,amount).unwrap();
            let samples=vec![height;parked.query_uvs.len()];let parked=parked.finish(&samples).unwrap();assert_eq!(parked.vertices,local.vertices);assert_eq!(parked.faces,local.faces);
        }
    }

    #[test]
    fn rounded_cap_sliver_repair_locks_rim_and_compacts_exact_corner_streams(){
        // Measured terraced cap witness had ~0.168 px altitude and a
        // ~26.716 px long side. Create the same pathological near-rim
        // interior sample on a simple cap, with an independent welded
        // noncap support so all boundary vertices are truly locked.
        let points=[[0.,0.,0.],[26.716,0.,0.],[0.,20.,0.],[16.301,0.1683,0.],[8.,5.,-10.]];
        let faces=vec![[0,1,3],[1,2,3],[2,0,3],[1,0,4],[2,1,4],[0,2,4]];
        for analytic in [false,true]{
            let nodes=points.iter().enumerate().map(|(i,&p)|Node{
                key:[(i,1),(usize::MAX,0),(usize::MAX,0)],local:p,world:p,groups:BTreeSet::from([0]),
                samples:if analytic{BTreeMap::new()}else{BTreeMap::from([([i as i64,0],i)])},
                cap_distance:if i==4{None}else{Some(if i==3{0.1683}else{0.})}
            }).collect();
            let uv=points.map(|p|[p[0]/30.,p[1]/30.]);
            let mut plan=Plan{nodes,faces:faces.clone(),groups:vec![0;faces.len()],normal_fans:None,
                uvs:faces.iter().map(|f|if analytic{None}else{Some(f.map(|i|uv[i]))}).collect(),
                query_uvs:if analytic{vec![]}else{uv.to_vec()},query_faces:if analytic{vec![]}else{faces.clone()},
                source_faces:if analytic{vec![0;faces.len()]}else{vec![]},
                basis:[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],amount:2.,kind:"roundedGeometry".into(),
                bevel_width:Some(1.),bevel_charts:vec![],rounded_normals:vec![],
                cap_shoulder_amount:Some(1.),edge_clearance:None,denom:1,analytic};
            watertight(&plan.faces);
            assert_eq!(plan.repair_cap_slivers().unwrap(),1);
            watertight(&plan.faces);assert_eq!(plan.faces.len(),4);assert_eq!(plan.nodes.len(),4);
            assert_eq!(plan.nodes.iter().map(|n|n.world).collect::<Vec<_>>(),vec![points[0],points[1],points[2],points[4]]);
            let cap=plan.faces.iter().find(|f|f.iter().all(|&i|plan.nodes[i].cap_distance.is_some())).unwrap();
            let [a,b,c]=cap.map(|i|plan.nodes[i].local);assert!(cross(sub(b,a),sub(c,a))[2]>500.);
            assert_eq!(plan.groups.len(),4);assert_eq!(plan.uvs.len(),4);
            if analytic{assert_eq!(plan.source_faces.len(),4);assert!(plan.query_uvs.is_empty());}
            else{
                assert_eq!(plan.query_uvs,vec![uv[0],uv[1],uv[2],uv[4]]);
                assert_eq!(plan.query_faces.len(),4);
                for (i,f) in plan.faces.iter().enumerate(){assert_eq!(plan.uvs[i].unwrap(),f.map(|v|plan.query_uvs[v]));assert_eq!(plan.query_faces[i],*f);}
                for (i,n) in plan.nodes.iter().enumerate(){assert_eq!(n.samples.values().next(),Some(&i));}
            }
        }
    }
    #[test]
    fn rounded_cap_sliver_repair_exact_registered_artist_outline(){
        let mut d=crate::editor::blank();
        let points=[[-4.,6.6],[162.11509433962257,-1.2],[171.71509433962257,258.8372641509434],[5.4,252.33726415094338]];
        d.assets.push(crate::document::ProjectItem{
            id:"terrace-repair-profile".into(),name:"Registered Terrace Outline".into(),kind:"shape".into(),
            size:[167.71509433962257,260.1372641509434],color_linear:[1.;4],shape:None,primitive:None,path:None,duration:None,
            path_geometry:Some(crate::document::PathGeometryV1{version:1,closed:true,
                points:points.into_iter().flat_map(|v|[v;3]).collect(),geometry_modifiers:vec![]}),
        });
        let recipe=crate::geometry::Geometry::Solid(crate::profile_solid::Solid{
            shape:"terrace-repair-profile".into(),guide:None,metric_uvs:true,fine_relief:true,edge_relief:true,linear_levels:Some([1,2]),
            form:crate::profile_solid::Form::RoundedBevel{depth:70.,width:17.,corner_radius:32.5,segments:3,corner_segments:2},
        });
        let p=Primitive{kind:"geometry".into(),version:1,segments:32,source:None,geometry:Some(recipe.clone())};
        let g=crate::geometry::evaluate(&d,&recipe,crate::document::Time::new(0,1).unwrap()).unwrap();
        let mesh=&*g.mesh;let basis=[[1.055,0.,0.],[0.,1.035,0.],[0.,0.,1.]];
        let base=world(mesh,basis,[0.;3]);let amount=36.864;
        let plan=Plan::new_field(&p,mesh,&base,basis,amount,false).unwrap();
        watertight(&plan.faces);assert!(plan.faces.len()<=8192);
        // Actual recorded bad triangle must no longer exist. Source-local
        // witness approximate coordinates are diagnostic, not an art-specific
        // policy; the production repair never reads these values.
        let witness=[[2.872,-108.434,0.],[28.176,-109.423,0.],[18.317,-108.875,0.]];
        let seen=plan.faces.iter().any(|f|witness.iter().all(|q|f.iter().any(|&i|length(sub(plan.nodes[i].local,*q))<0.01)));
        assert!(!seen,"registered 159:1 cap sliver survives quality repair");
        let q=plan.triplanar_queries(mesh,&g.normals).unwrap();
        assert!(q.per_node.iter().all(|x|!x.is_empty()));
        let count=q.uvs.len();let r=plan.finish_triplanar(q,&vec![0.75;count]).unwrap();watertight(&r.faces);
        let again=Plan::new_field(&p,mesh,&base,basis,amount,false).unwrap();let q=again.triplanar_queries(mesh,&g.normals).unwrap();
        let count=q.uvs.len();let r2=again.finish_triplanar(q,&vec![0.75;count]).unwrap();assert_eq!(r.faces,r2.faces);assert_eq!(r.vertices,r2.vertices);
        // Deliberate physically impossible discontinuity at a well-inside
        // cap sample. The geometric quality repair must still refuse an
        // actual steep numeric Height field rather than weaken the slope
        // certificate, even though the input scalar range itself is valid.
        let unsafe_plan=Plan::new_field(&p,mesh,&base,basis,amount,false).unwrap();
        let idx=unsafe_plan.nodes.iter().enumerate().filter_map(|(i,n)|n.cap_distance.map(|d|(i,d)))
            .max_by(|a,b|a.1.total_cmp(&b.1)).unwrap().0;
        let queries=unsafe_plan.triplanar_queries(mesh,&g.normals).unwrap();
        let mut heights=vec![0.;queries.uvs.len()];
        for &i in queries.per_node[idx].values(){heights[i*3..i*3+3].fill(1.);}
        match unsafe_plan.finish_triplanar(queries,&heights){
            Err(e)=>{assert_eq!(e.code,"UNSUPPORTED_DISPLACEMENT");assert!(e.message.contains("slope exceeds 3:1")||e.message.contains("fold"),"{}",e.message);}
            Ok(_)=>panic!("quality repair must not admit an actually steep Height field"),
        }
    }

}

#[cfg(any(test,afs_stone_cap_qualification))]
#[cfg_attr(test,test)]
pub fn actual_chip_stone_cap_native_topology_cpu(){
    use crate::{geometry::{self,Geometry},stone_modifiers::{Source,Stack,Step},document::Time};
    let(mut d,shape,_)=crate::shape_contents::create_item_layer_at(&crate::editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
    let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();path.points[1]=[0.,15.];path.points[2]=[10.,1.];d.validate().unwrap();
    let g=Geometry::StoneModifiers(Stack{source:Source::Profile{shape,depth:45.},steps:vec![Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}]});
    let base=geometry::evaluate(&d,&g,Time::new(0,1).unwrap()).unwrap();
    let p=Primitive{version:1,kind:"geometry".into(),geometry:Some(g),segments:32,source:None};
    let mesh=&base.mesh;let world=mesh.0.iter().map(|v|v.map(f64::from)).collect::<Vec<_>>();
    let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    validate_source(&p,mesh,&base.uvs).unwrap();
    for level in [1,2,3]{
        let plan=Plan::new_with_stone_detail(&p,mesh,&base.uvs,&world,basis,1.5,false,Some(level)).unwrap();
        assert_eq!(plan.faces.len(),mesh.1.len()*4usize.pow(level as u32));
        let samples=vec![0.25;plan.query_uvs.len()];
        let active=plan.clone().finish(&samples).unwrap();let zero=plan.clone().finish(&vec![0.5;samples.len()]).unwrap();
        let mut recessed=0;
        for (i,node) in plan.nodes.iter().enumerate(){
            let a=active.vertices[i];let b=zero.vertices[i];
            assert_eq!([a[0],a[1]],[b[0],b[1]],"actual relief is local-Z only");
            if node.groups.len()>1||!node.groups.contains(&0){assert_eq!(a,b,"all side and rim points remain fixed");}
            else if a[2]<b[2]-1e-5{recessed+=1;}
        }
        eprintln!("Level {level}: {recessed} displaced interior vertices; {} front-only vertices",plan.nodes.iter().filter(|n|n.groups.len()==1&&n.groups.contains(&0)).count());
        if level>=2{assert!(recessed>10);}
        assert_eq!(active.faces,zero.faces);assert_eq!(active.uvs,zero.uvs);
        // Actual native chip+bevel closed Height normals, compare the old
        // deterministic BTreeMap path against the prepared split-fan result.
        let legacy=||{
            let mut sums=BTreeMap::<(usize,u8),V>::new();
            for (f,&g) in active.faces.iter().zip(&plan.groups){
                let[a,b,c]=f.map(|i|active.vertices[i]);let n=cross(sub(b,a),sub(c,a));
                for &i in f{let q=sums.entry((i,g)).or_insert([0.;3]);for k in 0..3{q[k]+=n[k];}}
            }active.faces.iter().zip(&plan.groups).map(|(f,&g)|f.map(|i|normalize(sums[&(i,g)]))).collect::<Vec<_>>()
        };
        assert_eq!(active.normals,legacy(),"prepared fans must preserve actual hard cap normals exactly");
        let fast=||plan.normal_fans.as_ref().unwrap().gather(&crate::normal_fans::Fans::face_vectors(&active.faces,&active.vertices,true),true);
        let mut old=Vec::new();let mut new=Vec::new();for _ in 0..9{
            let t=std::time::Instant::now();let a=std::hint::black_box(legacy());old.push(t.elapsed().as_secs_f64()*1e3);
            let t=std::time::Instant::now();let b=std::hint::black_box(fast());new.push(t.elapsed().as_secs_f64()*1e3);assert_eq!(a,b);
        }
        old.sort_by(f64::total_cmp);new.sort_by(f64::total_cmp);eprintln!("Actual native {}-triangle closed displacement normal phase old {:.3}→prepared {:.3} ms, exact",active.faces.len(),old[4],new[4]);
        let repeat=plan.finish(&samples).unwrap();assert_eq!(repeat.vertices,active.vertices);assert_eq!(repeat.normals,active.normals);
        eprintln!("Certified actual chipped+beveled source {} → {} welded refined triangles, {recessed} recessed front vertices, all side/rim fixed",mesh.1.len(),active.faces.len());
    }
    assert!(Plan::new_with_stone_detail(&p,mesh,&base.uvs,&world,basis,1.5,false,Some(4)).is_err(),"actual per-object 32768 face cap");
}
