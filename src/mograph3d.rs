//! Mesh instance planning only. No authoring or render expansion of mesh copies.
//! Visibility, packet ranges, material/shell identity and final admission belong to scene3d.
use crate::{
    curve3d::{self as curve, cross, dot},
    document::{Composition, Document, Layer, Time},
    editor, error,
    modifiers::{self, Matrix3, Modifier},
    mograph::{self, Node, Source},
    parenting3d as mat, Result,
};
pub const FEATURE: &str = "mograph-mesh.v1";
fn fail() -> crate::Error {
    error("INVALID_MOGRAPH_MESH","mograph","Select one rigid 3D mesh and a compatible spatial guide. Use an unparented spatial source without effects or masks.")
}
pub fn generator(l: &Layer) -> bool {
    matches!(mograph::source(l), Some(Source::Mesh(_)))
}
pub fn mesh<'a>(d: &Document, c: &'a Composition, id: &str) -> Option<&'a Layer> {
    c.layers.iter().find(|l| {
        l.id == id
            && l.scene_3d
            && l.spatial_coordinates
            && l.blend == "normal"
            && mat::link(d, &l.id).is_none()
            && !crate::roto::attached(d, l)
            && !crate::camera_solve::is_shadow_catcher(d, &l.id)
            && l.kind == "solid"
            && l.modifiers.is_empty()
            && l.effects.is_empty()
            && l.matte.is_none()
            && l.camera.is_none()
            && l.light.is_none()
            && l.extrusion.is_none()
            && l.masks.is_empty()
            && d.assets
                .iter()
                .any(|a| Some(&a.id) == l.source.as_ref() && a.kind == "mesh")
    })
}
/// Surface distribution uses the same mesh asset and transform as the rigid
/// native renderer. No height/displacement, parenting or hidden mesh copy.
pub fn surface_target<'a>(d:&Document,c:&'a Composition,id:&str)->Option<&'a Layer>{
    let l=mesh(d,c,id)?;
    let asset=d.assets.iter().find(|a|Some(&a.id)==l.source.as_ref())?;
    if asset.primitive.is_none()||crate::lighting::authored_surface(d,id).is_some_and(|s|
        s.maps.has_height_displacement()||s.object_field.is_some_and(|f|f.displacement!=0.)){return None;}
    Some(l)
}
/// Only the authored native raw Cube has this exact certified topology:
/// eight shared vertices and six root quads, not twelve GPU triangles.
pub fn cube_surface_target<'a>(d:&Document,c:&'a Composition,id:&str)->Option<&'a Layer>{
    let l=surface_target(d,c,id)?;
    let primitive=d.assets.iter().find(|a|Some(&a.id)==l.source.as_ref())?.primitive.as_ref()?;
    (primitive.kind=="cube"&&primitive.geometry.is_none()).then_some(l)
}
/// The original candidate identity stays independent of subsequent masks.
/// A root-quad center has a certified diagonal UV witness; a cube corner has
/// several incident UV charts and intentionally supplies no ambiguous witness.
#[derive(Clone,Debug,PartialEq)]
pub struct SurfaceSample {
    pub frame:Matrix3,
    pub sample_index:u32,
    pub triangle:Option<usize>,
    pub barycentric:Option<[f64;3]>,
    pub enabled:bool,
    pub normal:Option<[f64;3]>,
}
fn surface_unit(v:[f64;3])->Result<[f64;3]>{
    let n=dot(v,v).sqrt();
    if n<=1e-14||!n.is_finite(){return Err(error("INVALID_MOGRAPH_SURFACE","surface","Cannot align to a degenerate surface normal or tangent"))}
    Ok(v.map(|v|v/n))
}
fn surface_frame(p:[f64;3],normal:Option<[f64;3]>,local_normal:[f64;3],basis:[[f64;3];3])->Result<Matrix3>{
    let mut frame=modifiers::IDENTITY3;
    for j in 0..3{frame[j][3]=p[j];}
    if p.iter().any(|v|!v.is_finite()){return Err(fail());}
    if let Some(n)=normal{
        let local=surface_unit(local_normal)?;
        // A target-local reference axis (not a camera/world axis or vertex
        // ordering) determines tangent roll. Ties are fixed by axis index.
        let mut axes=[0,1,2];
        axes.sort_by(|a,b|local[*a].abs().total_cmp(&local[*b].abs()).then(a.cmp(b)));
        let mut tangent=None;
        for axis in axes{
            let candidate=curve::sub(basis[axis],curve::mul(n,dot(n,basis[axis])));
            if let Ok(t)=surface_unit(candidate){tangent=Some(t);break;}
        }
        let t=tangent.ok_or_else(fail)?;
        let b=surface_unit(cross(n,t))?;
        let t=surface_unit(cross(b,n))?;
        for j in 0..3{frame[j][0]=t[j];frame[j][1]=b[j];frame[j][2]=n[j];}
    }
    Ok(frame)
}
pub fn surface_samples(doc:Option<&Document>,m:&Modifier,time:Time)->Result<Vec<SurfaceSample>>{
    let Some(Node::Surface{layer})=&m.node else{return Ok(vec![]);};
    let d=doc.ok_or_else(fail)?;
    let l=surface_target(d,d.composition(),layer).ok_or_else(fail)?;
    let options=m.surface_placement.clone().unwrap_or_default();
    crate::mograph_density::validate(d,m)?;
    let density=crate::mograph_density::Sampler::load(d,l,time,m)?;
    if options.mode!=mograph::SurfaceMode::Area&&cube_surface_target(d,d.composition(),layer).is_none(){return Err(fail());}
    if options.faces.as_ref().is_some_and(|faces|options.mode!=mograph::SurfaceMode::FaceCenters||faces.iter().any(|&id|id>5)||faces.windows(2).any(|p|p[0]>=p[1])){return Err(fail());}
    let item=d.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).ok_or_else(fail)?;
    let procedural=crate::geometry::recipe(item).map(|g|crate::geometry::evaluate(d,g,time)).transpose()?;
    let mesh=crate::primitives::source_geometry_at(d,item,time)?;
    if mesh.0.len()>65535||mesh.1.len()>65535||mesh.0.is_empty()||!(1..=64).contains(&m.copies){return Err(fail());}
    let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
    for v in &mesh.0{for i in 0..3{lo[i]=lo[i].min(v[i]as f64);hi[i]=hi[i].max(v[i]as f64);}}
    let radius=(0..3).map(|i|(hi[i]-lo[i])*0.5).fold(0.,f64::max).max(1e-9);
    let size=l.size[0].min(l.size[1])*0.32;
    let scale=crate::primitives::source_scale(item);
    let object=crate::rigging::evaluated_transform(d,l,time)?.ok_or_else(fail)?;
    let matrix=modifiers::render_matrix(d,l);
    // Same f64 affine/arithmetic as frozen R62 and the native renderer.
    let map=|v:&[f32;3]|{
        let mut p:[f64;3]=std::array::from_fn(|i|(if let Some(g)=&procedural{
            (v[i]as f64-g.center.get(i).copied().unwrap_or(0.))*scale[i]
        }else{(v[i]as f64-(lo[i]+hi[i])*0.5)/radius*scale[i]*size}-object.anchor[i])*object.scale[i]);
        for(axis,(a,b))in[(1,2),(2,0),(0,1)].into_iter().enumerate(){
            let(s,c)=object.rotation[axis].to_radians().sin_cos();let x=p[a]*c-p[b]*s;p[b]=p[a]*s+p[b]*c;p[a]=x;
        }
        modifiers::point3(matrix,[object.position[0]+object.anchor[0]+p[0],object.position[1]-object.anchor[1]-p[1],object.position[2]+object.anchor[2]+p[2]])
    };
    let points=mesh.0.iter().map(map).collect::<Vec<_>>();
    let origin=map(&[0.;3]);
    let basis:[[f64;3];3]=std::array::from_fn(|i|{let mut p=[0.;3];p[i]=1.;curve::sub(map(&p),origin)});
    let det=dot(basis[0],cross(basis[1],basis[2]));
    if options.align_normal&&(!det.is_finite()||det==0.){return Err(fail());}
    let sign=if det>=0.{1.}else{-1.}; // renderer y reflection (or negative scale) reverses winding
    let local=|i:usize|mesh.0[i].map(|x|x as f64);
    let normal_for=|tri:[usize;3]|->Result<([f64;3],[f64;3])>{
        let [a,b,c]=tri.map(|i|points[i]);
        let [x,y,z]=tri.map(local);
        Ok((surface_unit(curve::mul(cross(curve::sub(b,a),curve::sub(c,a)),sign))?,
            surface_unit(cross(curve::sub(y,x),curve::sub(z,x)))?))
    };
    let make=|index,position,triangle,barycentric,enabled,n:Option<([f64;3],[f64;3])>|->Result<SurfaceSample>{
        let (world,local)=n.map_or((None,[0.;3]),|(n,l)|(Some(n),l));
        let frame=surface_frame(position,world,local,basis)?;
        let enabled=if let Some(d)=&density {let mask=d.enabled(m,index,triangle,barycentric)?;enabled&&mask}else{enabled};
        Ok(SurfaceSample{frame,sample_index:index,triangle,barycentric,enabled,normal:world})
    };
    if options.mode!=mograph::SurfaceMode::Area{
        if mesh.0.len()!=8||mesh.1.len()!=12{return Err(fail());}
        let quads=crate::primitives::CUBE_QUADS;
        if options.mode==mograph::SurfaceMode::Vertices{
            return (0..8).map(|i|{
                // Exactly one per topological corner, no duplicate UV vertices.
                let n=if options.align_normal{
                    let mut world=[0.;3];let mut local=[0.;3];
                    for q in quads.iter().filter(|q|q.contains(&i)){
                        let(n,l)=normal_for([q[0],q[1],q[2]])?;
                        world=curve::add(world,n);local=curve::add(local,l);
                    }
                    Some((surface_unit(world)?,surface_unit(local)?))
                }else{None};
                make(i as u32,points[i],None,None,true,n)
            }).collect();
        }
        return quads.into_iter().enumerate().map(|(i,q)|{
            let p=std::array::from_fn(|axis|q.into_iter().map(|j|points[j][axis]).sum::<f64>()*0.25);
            // Native quad center lies on the authored a–c diagonal: both
            // GPU triangles share this exact same point, so one sample.
            let triangle=2*i;
            let face=mesh.1[triangle];
            if !face.contains(&q[0])||!face.contains(&q[2]){return Err(fail());}
            let barycentric=face.map(|v|if v==q[0]||v==q[2]{0.5}else{0.});
            let enabled=options.faces.as_ref().is_none_or(|faces|faces.contains(&(i as u8)));
            let n=if options.align_normal{Some(normal_for([q[0],q[1],q[2]])?)}else{None};
            make(i as u32,p,Some(triangle),Some(barycentric),enabled,n)
        }).collect();
    }
    // Exact Review62 stratified world-area algorithm, retaining triangle
    // identity and barycentric witness for optional native map sampling.
    let mut total=0.;let mut cdf=Vec::new();
    for (triangle,&tri) in mesh.1.iter().enumerate(){
        let [a,b,c]=tri.map(|i|points[i]);
        let n=cross(curve::sub(b,a),curve::sub(c,a));
        let area=dot(n,n).sqrt()*0.5;
        if !area.is_finite(){return Err(fail());}
        if area>1e-12{total+=area;cdf.push((total,[a,b,c],triangle));}
    }
    if total<=0.||!total.is_finite(){return Err(fail());}
    (0..m.copies).map(|i|{
        let u=modifiers::random(m.seed,i.wrapping_mul(3));
        let t=((i as f64+u.min(1.-f64::EPSILON))/m.copies as f64)*total;
        let index=cdf.partition_point(|(end,_,_)|*end<=t).min(cdf.len()-1);
        let [a,b,c]=cdf[index].1;
        let r=modifiers::random(m.seed,i.wrapping_mul(3).wrapping_add(1)).sqrt();
        let v=modifiers::random(m.seed,i.wrapping_mul(3).wrapping_add(2));
        let p=std::array::from_fn::<_,3,_>(|j|(1.-r)*a[j]+r*(1.-v)*b[j]+r*v*c[j]);
        let triangle=cdf[index].2;
        let n=if options.align_normal{Some(normal_for(mesh.1[triangle])?)}else{None};
        make(i,p,Some(triangle),Some([1.-r,r*(1.-v),r*v]),true,n)
    }).collect()
}
pub fn surface_frames(doc:Option<&Document>,m:&Modifier,time:Time)->Result<Vec<Matrix3>>{
    Ok(surface_samples(doc,m,time)?.into_iter().map(|sample|sample.frame).collect())
}
pub fn guide<'a>(d: &Document, c: &'a Composition, id: &str) -> Option<&'a Layer> {
    c.layers
        .iter()
        .find(|l| l.id == id && l.modifiers.is_empty() && curve::get(d, l).is_some())
}
pub fn create(doc: &Document, id: &str) -> Result<(Document, String)> {
    let source = mesh(doc, doc.composition(), id).ok_or_else(fail)?;
    let (mut d, _, owner) = curve::new_null(doc, "MoGraph 3D · placements")?;
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == owner)
        .ok_or_else(fail)?;
    l.visible = true;
    l.object_transform = Some(Default::default());
    let mut input = Modifier::new("input", "input".into());
    input.node = Some(Node::Input(Source::Mesh(source.id.clone())));
    l.modifiers = vec![input, Modifier::new("array", "array-1".into())];
    for f in [
        FEATURE,
        mograph::FEATURE,
        "layer-modifiers.v1",
        "layer-modifiers-3d.v1",
    ] {
        editor::feature(&mut d, f);
    }
    d.validate()?;
    Ok((d, owner))
}
pub fn path_frames(doc: Option<&Document>, m: &Modifier, time: Time) -> Result<Vec<Matrix3>> {
    let Some(Node::Path {
        layer,
        orient,
        wrap,
    }) = &m.node
    else {
        return Ok(vec![]);
    };
    let d = doc.ok_or_else(fail)?;
    let l = guide(d, d.composition(), layer).ok_or_else(fail)?;
    let table = curve::get(d, l)
        .ok_or_else(fail)?
        .table(curve::world(d, l, time)?, time)?;
    let n = m.copies;
    if !(1..=64).contains(&n) {
        return Err(fail());
    }
    let denom = if table.closed || *wrap {
        n
    } else {
        (n - 1).max(1)
    };
    let offset = m.value("offset", time)?;
    let (s, c) = m.value("rotation", time)?.to_radians().sin_cos();
    (0..n)
        .map(|i| {
            let frame = table.sample(i as f64 / denom as f64 + offset, *wrap)?;
            let [x, y, z] = if *orient {
                [frame.tangent, frame.normal, frame.binormal]
            } else {
                [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
            };
            let mut a = modifiers::IDENTITY3;
            for k in 0..3 {
                a[k] = [
                    x[k],
                    c * y[k] + s * z[k],
                    c * z[k] - s * y[k],
                    frame.position[k],
                ]
            }
            Ok(a)
        })
        .collect()
}
#[derive(Clone, Debug)]
pub struct Placement {
    /// Retained for renderer admission against its exact evaluated basis.
    pub world: mat::Matrix,
    pub identity: String,
    /// Native distribution index before trim/culling; sequential collections cycle this index.
    pub ordinal:usize,
    pub rows: [[f32; 4]; 3],
    pub cofactors: [[f32; 4]; 3],
    pub opacity: f64,
    /// None is the exact archived synchronous source path. Some is the
    /// accumulated inherited source delay (seconds), including first rank 0.
    pub source_delay: Option<f64>,
    pub mirrored: bool,
}
impl Placement{
    pub(crate) fn apply_collection(&mut self,local:mat::Matrix)->Result<()>{
        if local==mat::IDENTITY{return Ok(())}
        let transform=mat::multiply(self.world,local);
        let b:[[f64;3];3]=std::array::from_fn(|j|std::array::from_fn(|k|transform[k*4+j]));
        let co=[cross(b[1],b[2]),cross(b[2],b[0]),cross(b[0],b[1])];
        let det=dot(b[0],co[0]);
        let norm=|v:[[f64;3];3]|v.into_iter().map(|p|dot(p,p).sqrt()).fold(0.,f64::max);
        if !det.is_finite()||det==0.||norm(b)*norm(co)/det.abs()>1e6{return Err(fail())}
        let rows:[[f32;4];3]=std::array::from_fn(|r|std::array::from_fn(|k|transform[4*r+k] as f32));
        let cofactors:[[f32;4];3]=std::array::from_fn(|r|std::array::from_fn(|k|if k==3{0.}else{co[k][r] as f32}));
        if !rows.iter().chain(&cofactors).flatten().all(|v|v.is_finite()){return Err(fail())}
        self.world=transform;self.rows=rows;self.cofactors=cofactors;self.mirrored=det<0.;Ok(())
    }
}
pub struct Batch<'a> {
    pub source_layer: &'a Layer,
    pub source_item: &'a str,
    pub placements: Vec<Placement>,
}
/// Coordinate frame in which spatial MoGraph field values are evaluated.
/// The modifier stack's placement matrix operates here, before the exact
/// group/source affine used to place the mesh in composition world space.
pub fn field_space(d:&Document,owner:&str,time:Time)->Result<mat::Matrix>{
    let c=d.composition();
    let l=c.layers.iter().find(|l|l.id==owner).ok_or_else(fail)?;
    let Some(Source::Mesh(id))=mograph::source(l)else{return Err(fail());};
    let source_layer=mesh(d,c,id).ok_or_else(fail)?;
    group_space(d,l,source_layer,time)
}
fn group_space(d:&Document,l:&Layer,source_layer:&Layer,time:Time)->Result<mat::Matrix>{
    let group=curve::world(d,l,time)?;
    // A guide already supplies world-space positions. Array/Grid instead
    // start at the evaluated source origin and retain their own group offset.
    if mograph::execution_stages(l)?.unwrap_or_default().into_iter().any(|m|m.enabled&&matches!(m.kind.as_str(),"path"|"surface")){Ok(group)}
    else{let obj=crate::rigging::evaluated_transform(d,source_layer,time)?.ok_or_else(fail)?;
        Ok(mat::multiply(group,mat::translation(obj.position)))}
}
/// source_local is the renderer-provided asset-to-pivot affine. It includes any source
/// normalization and coordinate reflection exactly once. Ranges are assigned after culling.
pub fn plan<'a>(
    d: &'a Document,
    owner: &str,
    time: Time,
    source_local: mat::Matrix,
) -> Result<Batch<'a>> {
    let c = d.composition();
    let l = c.layers.iter().find(|l| l.id == owner).ok_or_else(fail)?;
    let Some(Source::Mesh(id)) = mograph::source(l) else {
        return Err(fail());
    };
    let source_layer = mesh(d, c, id).ok_or_else(fail)?;
    let source_item = crate::mograph_geometry::override_item(d,owner).or(source_layer.source.as_deref()).ok_or_else(fail)?;
    let controller_group=curve::world(d,l,time)?;
    let path=mograph::execution_stages(l)?.unwrap_or_default().into_iter().any(|m|m.enabled&&matches!(m.kind.as_str(),"path"|"surface"));
    let group=group_space(d,l,source_layer,time)?;
    if source_local[12..] != [0., 0., 0., 1.] {
        return Err(fail());
    }
    let alpha = crate::evaluate::layer_values(l, time)?.1;
    let mut placements = vec![];
    let instances=modifiers::instances3_with_source_delay(Some(d),l,time,[0.;3])?;
    let staggered=instances.iter().any(|(_,_,delay)|*delay>0.);
    for (i,(m,a,delay)) in instances.into_iter().enumerate() {
        let source_delay=staggered.then_some(delay);
        let group=if staggered {
            let (src,sample)=mograph::source_sample_at_delay(source_layer,time,delay)?;
            // The original source eye is intentionally ignored. With an
            // authored cascade, its trimmed interval follows each source
            // clock, while controller visibility remains independent.
            let source_now=src.render_time.unwrap_or(sample);
            if src.timing.as_ref().is_some_and(|t|source_now.compare(t.in_point).is_lt()
                ||!source_now.compare(t.out_point).is_lt()||source_now.compare(t.start).is_lt()){continue;}
            if path||delay==0.{group}else{
                let object=crate::rigging::evaluated_transform(d,&src,sample)?.ok_or_else(fail)?;
                mat::multiply(controller_group,mat::translation(object.position))
            }
        }else{group};
        let transform = mat::multiply(
            group,
            mat::multiply(std::array::from_fn(|k| m[k / 4][k % 4]), source_local),
        );
        let b: [[f64; 3]; 3] =
            std::array::from_fn(|j| std::array::from_fn(|k| transform[k * 4 + j]));
        let co = [cross(b[1], b[2]), cross(b[2], b[0]), cross(b[0], b[1])];
        let det = dot(b[0], co[0]);
        let norm = |v: [[f64; 3]; 3]| v.into_iter().map(|p| dot(p, p).sqrt()).fold(0., f64::max);
        if !det.is_finite()
            || det == 0.
            || norm(b) * norm(co) / det.abs() > 1e6
            || !(0.0..=1.).contains(&(a * alpha))
        {
            return Err(fail());
        }
        let rows: [[f32; 4]; 3] =
            std::array::from_fn(|r| std::array::from_fn(|k| transform[4 * r + k] as f32));
        let cofactors: [[f32; 4]; 3] = std::array::from_fn(|r| {
            std::array::from_fn(|k| if k == 3 { 0. } else { co[k][r] as f32 })
        });
        if !rows
            .iter()
            .chain(&cofactors)
            .flatten()
            .all(|v| v.is_finite())
        {
            return Err(fail());
        }
        placements.push(Placement {
            world: transform,
            identity: mograph::instance_name(l, i),
            ordinal:i,
            rows,
            cofactors,
            opacity: a * alpha,
            source_delay,
            mirrored: det < 0.,
        });
    }
    Ok(Batch {
        source_layer,
        source_item,
        placements,
    })
}

/// Render-only draw identity. No Layer clone or separately authored mesh.
pub(crate) struct Draw<'a> {
    pub receiver:&'a str,
    pub layer: &'a Layer,
    pub asset_override: Option<&'a str>,
    pub collection_material:Option<crate::lighting::Surface>,
    /// Stable actual provider identity for per-provider texture/atlas residency.
    pub collection_material_id:Option<String>,
    pub placement: Option<Placement>,
    pub mesh: Option<std::sync::Arc<crate::media::MeshGeometry>>,
}
impl Draw<'_> {
    pub fn id(&self) -> &str {
        self.placement
            .as_ref()
            .map_or(&self.layer.id, |p| &p.identity)
    }
}

/// Build once before the view, shadow and secondary passes. The held Arc also
/// pins the exact source across passes if the file changes during the frame.
/// Descriptor allocation remains defensively bounded, independent from
/// topology totals. Geometry admission matches the existing full-width world
/// packets; visible raster clipping, material residency, adapter buffers and
/// the actual 1 GiB transient budget remain authoritative at render time.
pub(crate) const NATIVE_PLACEMENT_DESCRIPTOR_BYTES:usize=128;
const NATIVE_PLACEMENT_DESCRIPTOR_BUDGET:usize=2*1024*1024;
pub(crate) const MAX_GROUP_INSTANCES:usize=NATIVE_PLACEMENT_DESCRIPTOR_BUDGET/NATIVE_PLACEMENT_DESCRIPTOR_BYTES;
pub(crate) const MAX_TRANSFORMED_VERTICES:usize=(8*1024*1024)/16; // float4 transform scratch
const MAX_GROUP_FACES:usize=crate::scene_lights::MAX_OPAQUE_SHADOW_TRIANGLES;
#[derive(Default)]
struct GeometryBudget{placements:usize,faces:usize,vertices:usize}
impl GeometryBudget{
    fn charge(&mut self,n:usize,mesh:&crate::media::MeshGeometry,owner:&str)->Result<()>{
        let next=|total:usize,per:usize,limit:usize,what:&str|->Result<usize>{
            let demand=n.checked_mul(per).and_then(|cost|total.checked_add(cost))
                .ok_or_else(||error("LIMIT_EXCEEDED",owner,&format!("Native scene {what} demand overflow; maximum {limit}")))?;
            if demand>limit{
                return Err(error("LIMIT_EXCEEDED",owner,&format!("Native scene {what} budget exceeded: {demand} requested, {limit} maximum")));
            }
            Ok(demand)
        };
        self.placements=next(self.placements,1,MAX_GROUP_INSTANCES,"placement descriptors")?;
        self.faces=next(self.faces,mesh.1.len(),MAX_GROUP_FACES,"evaluated source triangles")?;
        self.vertices=next(self.vertices,mesh.0.len(),MAX_TRANSFORMED_VERTICES,"transformed vertices")?;
        Ok(())
    }
}
pub(crate) fn draws<'a>(
    doc: &'a Document,
    layers: &[&'a Layer],
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Draw<'a>>> {
    let mut draws = Vec::with_capacity(layers.len());
    let mut ids = std::collections::BTreeSet::new();
    let mut budget=GeometryBudget::default();
    let authored_ids:std::collections::BTreeSet<_>=doc.composition().layers.iter().map(|l|l.id.as_str()).collect();
    let mut assets = std::collections::BTreeMap::new();
    for &owner in layers {
        if !generator(owner) {
            draws.push(Draw {
                receiver:&owner.id,
                layer: owner,
                asset_override:None,
                collection_material:None,
                collection_material_id:None,
                placement: None,
                mesh: None,
            });
            continue;
        }
        if !crate::evaluate::layer_enabled(owner, time) {
            continue;
        }
        if cancelled() {
            return Err(error(
                "CANCELLED",
                &owner.id,
                "MoGraph preparation cancelled",
            ));
        }
        let batch = plan(doc, &owner.id, time, mat::IDENTITY)?;
        if let Some(collection)=crate::mograph_collections::owner(doc,&owner.id,time)?{
            for mut placement in batch.placements{
                placement.apply_collection(collection.transform)?;
                let (layer,asset_override)=collection.geometry_choice(&placement.identity,placement.ordinal).unwrap_or((batch.source_layer,None));
                let id=asset_override.or(layer.source.as_deref()).ok_or_else(fail)?;
                let item=doc.assets.iter().find(|a|a.id==id).ok_or_else(fail)?;
                if !assets.contains_key(id){assets.insert(id,crate::primitives::source_geometry_at(doc,item,time)?);}
                let mesh=&assets[id];
                budget.charge(1,mesh,&owner.id)?;
                if !ids.insert(placement.identity.clone())||authored_ids.contains(placement.identity.as_str()){
                    return Err(error("INVALID_MOGRAPH_MESH",&owner.id,"Ambiguous collection occurrence identity"))
                }
                let (collection_material_id,collection_material)=collection.material_choice(&placement.identity,placement.ordinal).map_or((None,None),|(id,s)|(Some(id.to_owned()),Some(s)));
                draws.push(Draw{receiver:&owner.id,layer,asset_override,collection_material,collection_material_id,
                    placement:Some(placement),mesh:Some(mesh.clone())});
            }
            continue;
        }
        let layer = batch.source_layer;
        if crate::scene_render_settings::surface(doc, &layer.id)
            .is_some_and(|s| s.maps.has_height_displacement())
        {
            return Err(error(
                "UNSUPPORTED_MOGRAPH_SOURCE",
                &owner.id,
                "Mesh instances require rigid geometry without height displacement",
            ));
        }
        let item = doc
            .assets
            .iter()
            .find(|a| a.id == batch.source_item)
            .ok_or_else(fail)?;
        if !assets.contains_key(batch.source_item) {
            assets.insert(batch.source_item, crate::primitives::source_geometry_at(doc,item,time)?);
        }
        let mesh = &assets[batch.source_item];
        let n = batch.placements.len();
        budget.charge(n,mesh,&owner.id)?;
        for placement in batch.placements {
            if !ids.insert(placement.identity.clone())
                || authored_ids.contains(placement.identity.as_str())
            {
                return Err(error(
                    "INVALID_MOGRAPH_MESH",
                    &owner.id,
                    "Ambiguous mesh occurrence identity",
                ));
            }
            draws.push(Draw {
                receiver:&owner.id,
                layer,
                asset_override:crate::mograph_geometry::override_item(doc,&owner.id),
                collection_material:None,
                collection_material_id:None,
                placement: Some(placement),
                mesh: Some(mesh.clone()),
            });
        }
    }
    // Legacy direct-only scene admission is unchanged. When entering the
    // expanded native tier, also account for directly authored native meshes,
    // sharing source geometry with controllers and sibling rows across all
    // render passes. Count all live geometry, including off-camera casters;
    // never drop secondary/reflection/GI geometry to admit more placements.
    let direct_count=draws.iter().filter(|d|d.placement.is_none()
        &&modifiers::native_mesh_row(doc,d.layer)&&crate::evaluate::layer_enabled(d.layer,time)).count();
    let generated=budget.placements;
    if generated.saturating_add(direct_count)>256{
        for draw in &draws{
            let l=draw.layer;
            if draw.placement.is_some()||!modifiers::native_mesh_row(doc,l)||!crate::evaluate::layer_enabled(l,time){continue;}
            if cancelled(){return Err(error("CANCELLED",&l.id,"Native geometry preparation cancelled"));}
            let id=l.source.as_deref().ok_or_else(fail)?;
            if !assets.contains_key(id){
                let item=doc.assets.iter().find(|a|a.id==id).ok_or_else(fail)?;
                assets.insert(id,crate::primitives::source_geometry_at(doc,item,time)?);
            }
            budget.charge(1,&assets[id],&l.id)?;
        }
        crate::profile_capture::count("3D native evaluated placements",budget.placements as u64);
        crate::profile_capture::count("3D native evaluated source triangles",budget.faces as u64);
        crate::profile_capture::count("3D native transformed vertex demand",budget.vertices as u64);
    }
    if !assets.is_empty() {
        crate::profile_capture::count(
            "MoGraph resolved immutable mesh assets",
            assets.len() as u64,
        );
        crate::profile_capture::count("MoGraph submitted mesh occurrences", generated as u64);
    }
    for draw in &mut draws {
        if draw.placement.is_none() {
            draw.mesh = draw
                .layer
                .source
                .as_deref()
                .and_then(|id| assets.get(id))
                .cloned();
        }
    }
    Ok(draws)
}

#[cfg(test)]
mod submission_tests {
    use super::*;
    #[test]
    fn shared_draw_identity_and_cost_limit() {
        let t = Time::new(0, 1).unwrap();
        let (d, src) = crate::primitives::add(&editor::blank(), "cube").unwrap();
        let (mut d, owner) = create(&d, &src).unwrap();
        let layers = |d: &Document| -> Vec<String> { d.composition().layer_order.clone() };
        let before = layers(&d);
        let controller = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .unwrap();
        let source = d.composition().layers.iter().find(|l| l.id == src).unwrap();
        let list = draws(&d, &[source, controller], t, &|| false).unwrap();
        assert_eq!(list.len(), 4);
        for (i, draw) in list.iter().enumerate().skip(1) {
            assert!(std::ptr::eq(draw.layer, source));
            assert!(std::sync::Arc::ptr_eq(
                draw.mesh.as_ref().unwrap(),
                list[0].mesh.as_ref().unwrap()
            ));
            assert_eq!(draw.id(), mograph::instance_name(controller, i - 1));
        }
        assert_eq!(before, layers(&d));
        assert!(draws(&d, &[controller], t, &|| true).is_err());
        drop(list);
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == owner)
            .unwrap();
        l.modifiers[1].copies = 64;
        let mut m = Modifier::new("array", "rows".into());
        m.copies = 5;
        l.modifiers.push(m);
        let l = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .unwrap();
        assert_eq!(draws(&d,&[l],t,&||false).unwrap().len(),320);
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        let mut extra=Modifier::new("array","third-axis".into());extra.copies=64;l.modifiers.push(extra);
        let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
        assert!(matches!(draws(&d,&[l],t,&||false),Err(e) if e.code=="LIMIT_EXCEEDED"));
    }
}

#[cfg(any(test,afs_mograph3d_delay_diagnostic))]
#[path="mograph3d_delay_tests.rs"]
mod delay_tests;
#[cfg(afs_mograph3d_delay_diagnostic)]
pub fn run_delay_diagnostics(){delay_tests::run_all();}

// Test-only native caster witness for signed displacement and projection
// alignment. No diagnostic callable is registered in production.
#[cfg(afs_mograph3d_delay_diagnostic)]
pub fn instance_relief_cpu_casters(doc:&Document,owner:&str,time:Time)->Result<Vec<crate::scene_lights::Occluder>>{
    let layer=doc.composition().layers.iter().find(|l|l.id==owner).ok_or_else(fail)?;
    crate::scene3d::diagnostic_mograph3d_casters(doc,&[layer],time)
}
