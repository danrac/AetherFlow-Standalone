//! Profile operations in mesh-local coordinates. The shared Shape and Curve3D
//! project items own authored data. Layer transforms remain instance properties.
use crate::{
    curve3d::{self, add, cross, dot, mul, sub, Curve, Frame, Point as V},
    document::{Document, PathGeometryV1, Time},
    geometry::{invalid, Evaluated},
    procedural_geometry::{self as kernel, Mesh, Region, MAX_FACES, MAX_VERTICES},
    Result,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
type P = [f64; 2];
pub const FILL_FEATURE:&str="native-profile-fill.v1";
pub const METRIC_UV_FEATURE:&str="bevel-metric-uv.v1";
pub const FINE_RELIEF_FEATURE:&str="bevel-fine-relief.v1";
pub const ROUNDED_BEVEL_FEATURE:&str="rounded-convex-bevel.v1";
pub const ROUNDED_CAP_FEATURE:&str="rounded-cap-relief.v1";
pub const EDGE_RELIEF_FEATURE:&str="rounded-cap-edge-relief.v1";
fn no(v:&bool)->bool{!*v}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Axis {
    X,
    Y,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Form {
    /// A genuine zero-thickness planar mesh, not a microscopic extrusion.
    Fill,
    Sweep {
        segments: u16,
        scale: f64,
    },
    Revolve {
        axis: Axis,
        offset: f64,
        degrees: f64,
        segments: u16,
    },
    Bevel {
        depth: f64,
        width: f64,
    },
    /// Genuine quarter-round shoulders and rounded convex outline, not
    /// merely normal smoothing. Separate authored form preserves legacy.
    #[serde(rename_all = "camelCase")]
    RoundedBevel {
        depth: f64,
        width: f64,
        corner_radius: f64,
        segments: u16,
        corner_segments: u16,
    },
}
impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fill=>"Fill Profile",
            Self::Sweep { .. } => "Sweep",
            Self::Revolve { .. } => "Revolve",
            Self::Bevel { .. } => "Bevel Profile",
            Self::RoundedBevel { .. } => "Rounded Bevel Profile",
        }
    }
    pub fn validate(self) -> Result<()> {
        match self{
            Self::Fill=>Ok(()),
            Self::Sweep{segments,scale} if (4..=128).contains(&segments)&&(0.001..=10.).contains(&scale)=>Ok(()),
            Self::Revolve{offset,degrees,segments,..} if (3..=256).contains(&segments)&&(0.1..=10000.).contains(&offset)&&(1.0..=360.).contains(&degrees)&&degrees/segments as f64<=120.=>Ok(()),
            Self::Bevel{depth,width} if (0.1..=1000.).contains(&depth)&&width>=0.01&&width*2.<depth=>Ok(()),
            Self::RoundedBevel{depth,width,corner_radius,segments,corner_segments}
                if (0.1..=1000.).contains(&depth)&&width>=0.01&&width*2.<depth
                &&corner_radius.is_finite()&&corner_radius>=width*1.1
                &&corner_radius<=1000.&&(2..=6).contains(&segments)
                &&(2..=4).contains(&corner_segments)=>Ok(()),
            _=>Err(invalid("Invalid profile settings. Check subdivisions, positive radius and bevel width below half depth.")),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Solid {
    pub shape: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<String>,
    pub form: Form,
    /// Opt-in continuous front + all physical edge bands. Legacy UV exact.
    #[serde(default,skip_serializing_if="no")]
    pub metric_uvs:bool,
    /// Opt-in hero displacement detail. Hard four-corner profiles retain
    /// their original Fine tier; rounded profiles use independent dense front
    /// cap relief while preserving the certified curved shoulder. Does not
    /// change the ordinary source mesh.
    #[serde(default,skip_serializing_if="no")]
    pub fine_relief:bool,
    /// Opt-in edge-local cap envelope and bounded near-rim sampling.
    /// Curved shoulder retains its original curvature-safe limit.
    #[serde(default,skip_serializing_if="no")]
    pub edge_relief:bool,
    /// Independent bounded pre-Height cap sampling levels: [Preview, Final].
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub linear_levels:Option<[u8;2]>,
}
impl Solid {
    pub fn validate(&self) -> Result<()> {
        self.form.validate()?;
        if self.edge_relief&&(!self.fine_relief||!matches!(self.form,Form::RoundedBevel{..})){return Err(invalid("Edge relief needs certified Fine Rounded Bevel Profile"));}
        if self.linear_levels.is_some_and(|levels|!self.edge_relief||levels.iter().any(|&l|l>2)){return Err(invalid("Linear cap levels require edge relief and 0–2 for Preview and Final"));}
        if self.metric_uvs&&!matches!(self.form,Form::Bevel{..}|Form::RoundedBevel{..})||self.fine_relief&&!matches!(self.form,Form::Bevel{..}|Form::RoundedBevel{..}){
            return Err(invalid("Metric edge UV and Fine relief are certified only for native Bevel Profile"));
        }
        if self.shape.is_empty()
            || self.guide.is_some() != matches!(self.form, Form::Sweep { .. })
            || self.guide.as_ref().is_some_and(|g| g.is_empty())
        {
            return Err(invalid(
                "Supply one Shape and a Curve3D guide only for Sweep",
            ));
        }
        Ok(())
    }
}
#[derive(PartialEq)]
struct Key {
    profile: PathGeometryV1,
    size: P,
    guide: Option<Curve>,
    time: Option<Time>,
    form: Form,
    metric_uvs:bool,
}
type Cache = Mutex<Vec<(Key, Arc<Evaluated>)>>;
static CACHE: OnceLock<Cache> = OnceLock::new();

pub fn evaluate(doc: &Document, solid: &Solid, t: Time) -> Result<Arc<Evaluated>> {
    solid.validate()?;
    let resolved=crate::geometry::resolve_profile(doc,&solid.shape,t)?;
    let profile=resolved.path.as_ref();
    if !profile.closed{return Err(invalid("Use one closed profile"));}
    if profile
        .geometry_modifiers
        .iter()
        .any(|m| m.enabled && !m.tracks.is_empty())
    {
        return Err(invalid(
            "Use a static Shape profile. Sweep supports animated guide knots.",
        ));
    }
    if solid.metric_uvs||solid.fine_relief||matches!(solid.form,Form::RoundedBevel{..}){
        let curves=profile.as_path().map_err(|_|invalid("Metric Bevel requires a straight static convex Shape"))?.cubics;
        if !profile.geometry_modifiers.is_empty()||!(4..=8).contains(&curves.len())
            ||solid.fine_relief&&matches!(solid.form,Form::Bevel{..})&&curves.len()!=4
            ||curves.iter().any(|c|{
                let v=[c.p3[0]-c.p0[0],c.p3[1]-c.p0[1]];let l=v[0]*v[0]+v[1]*v[1];
                if l<=1e-12{return true}
                let t=[c.p1,c.p2].map(|q|{let w=[q[0]-c.p0[0],q[1]-c.p0[1]];(w[0]*v[1]-w[1]*v[0],(w[0]*v[0]+w[1]*v[1])/l)});
                t.iter().any(|(cross,u)|cross.abs()>l*1e-8||!(-1e-8..=1.+1e-8).contains(u))||t[0].1>t[1].1+1e-8
            }){
            return Err(invalid("Metric edge UV and Rounded Bevel require 4–8 straight static convex corners; Fine relief requires exactly four hard-bevel corners"));
        }
    }
    let guide: Option<Curve> = if let Some(id) = &solid.guide {
        if !doc.assets.iter().any(|a| &a.id == id && a.kind == "null") {
            return Err(invalid("Missing Curve3D project source"));
        }
        let raw = doc
            .extensions
            .get(curve3d::EXT)
            .and_then(|e| e.get(id.as_str()))
            .ok_or_else(|| invalid("Choose an editable Curve3D guide"))?;
        Some(serde_json::from_value(raw.clone()).map_err(|_| invalid("Invalid Curve3D guide"))?)
    } else {
        None
    };
    let animated = guide
        .as_ref()
        .is_some_and(|g| g.knots.iter().any(|k| !k.tracks.is_empty()));
    let key = Key {
        profile: profile.clone(),
        size: resolved.size,
        guide,
        time: animated.then_some(t),
        form: solid.form,
        metric_uvs:solid.metric_uvs,
    };
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, v)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Ok(v.clone());
    }
    let path = crate::shape_contents::evaluated_path_at(profile, t)?
        .filter(|g| g.closed)
        .ok_or_else(|| invalid("Empty or partially trimmed profile"))?;
    let mut p = kernel::simple_contour(&path, 0.1)
        .map_err(|e| invalid(&format!("Invalid simple closed profile ({e:?})")))?;
    // Undo canvas Y-down and restore counterclockwise polygon orientation.
    for q in &mut p {
        *q = [q[0] - resolved.size[0] * 0.5, resolved.size[1] * 0.5 - q[1]];
    }
    p.reverse();
    let mut mesh=if matches!(solid.form,Form::Fill){
        fill(&p)?
    }else if let Form::RoundedBevel{depth,width,corner_radius,segments,corner_segments}=solid.form{
        rounded_bevel(&p,depth,width,corner_radius,segments,corner_segments,solid.metric_uvs)?
    }else{
    let (rows, closed, smooth) = match solid.form {
        Form::Sweep { segments, scale } => {
            let guide = key
                .guide
                .as_ref()
                .ok_or_else(|| invalid("Missing Sweep guide"))?;
            let closed = guide.closed;
            budget(p.len(), segments as usize, closed)?;
            (sweep(&p, guide, t, segments as usize, scale)?, closed, true)
        }
        Form::Revolve {
            axis,
            offset,
            degrees,
            segments,
        } => {
            let closed = degrees == 360.;
            budget(p.len(), segments as usize, closed)?;
            if axis == Axis::X {
                for q in &mut p {
                    q.swap(0, 1);
                }
                p.reverse();
            }
            if p.iter().any(|q| q[0] + offset <= 0.01) {
                return Err(invalid("Revolve profile must stay entirely outside the axis. Increase the radial offset."));
            }
            let mut rows = vec![];
            for i in 0..segments as usize + usize::from(!closed) {
                let (s, c) = (degrees.to_radians() * i as f64 / segments as f64).sin_cos();
                rows.push(
                    p.iter()
                        .map(|&[x, y]| {
                            let r = x + offset;
                            match axis {
                                Axis::Y => [c * r, y, s * r],
                                Axis::X => [y, c * r, -s * r],
                            }
                        })
                        .collect(),
                );
            }
            (rows, closed, true)
        }
        Form::Fill|Form::RoundedBevel{..}=>unreachable!(),
        Form::Bevel { depth, width } => {
            budget(p.len(), 3, false)?;
            let inner = inset_convex(&p, width)?;
            let ring = |v: &[P], z: f64| v.iter().map(|q| [q[0], q[1], z]).collect::<Vec<_>>();
            (
                vec![
                    ring(&inner, -depth),
                    ring(&p, width - depth),
                    ring(&p, -width),
                    ring(&inner, 0.),
                ],
                false,
                false,
            )
        }
    };
    loft(&p, rows, closed, smooth)?
    };
    if solid.metric_uvs&&matches!(solid.form,Form::Bevel{..}){
        let Form::Bevel{depth,width}=solid.form else{unreachable!()};
        metric_bevel_uvs(&p,depth,width,&mut mesh)?;
    }
    let result = Arc::new(Evaluated {
        mesh: Arc::new((mesh.vertices, mesh.faces)),
        uvs: Arc::new(mesh.uvs.into_iter().map(Some).collect()),
        regions: mesh.regions,
        normals: mesh.normals,
        center: [0.; 2],
        side_tint: [1.; 3],
        lineage: vec![],
    });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 3 {
        cache.remove(0);
    }
    cache.push((key, result.clone()));
    Ok(result)
}

/// Triangulate a certified simple contour into a true native planar cap.
/// One boundary, no artificial depth or duplicate coplanar back faces.
fn fill(p:&[P])->Result<Mesh>{
    let triangles=kernel::triangulate(p).map_err(|_|invalid("Cannot triangulate closed Fill Profile"))?;
    let lo:P=std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::INFINITY,f64::min));
    let hi:P=std::array::from_fn(|i|p.iter().map(|v|v[i]).fold(f64::NEG_INFINITY,f64::max));
    if (0..2).any(|i|hi[i]-lo[i]<=1e-8){return Err(invalid("Fill requires nonzero planar area"));}
    let mut mesh=Mesh::empty();
    mesh.vertices=p.iter().map(|v|[v[0]as f32,v[1]as f32,0.]).collect();
    for face in triangles{
        let [a,b,c]=face.map(|i|mesh.vertices[i].map(f64::from));
        let normal=unit(cross(sub(b,a),sub(c,a)))?;
        if normal[2]<0.999999{return Err(invalid("Invalid Fill Profile orientation"));}
        let uv=face.map(|j|std::array::from_fn(|i|(p[j][i]-lo[i])/(hi[i]-lo[i])));
        mesh.push(face,[normal;3],uv,Region::Front);
    }
    Ok(mesh)
}
fn budget(n: usize, segments: usize, closed: bool) -> Result<()> {
    // n <= 1024 and segments <= 256, checked before allocating the grid.
    if n < 3
        || n > kernel::MAX_POINTS
        || !(3..=256).contains(&segments)
        || n * (segments + usize::from(!closed)) > MAX_VERTICES
        || 2 * n * segments + if closed { 0 } else { 2 * (n - 2) } > MAX_FACES
    {
        return Err(invalid(
            "Reduce profile complexity or segments to fit the 65,536 triangle budget",
        ));
    }
    Ok(())
}
fn unit(v: V) -> Result<V> {
    let l = dot(v, v).sqrt();
    if l < 1e-9 || !l.is_finite() {
        return Err(invalid("Collapsed or non-finite surface"));
    }
    Ok(mul(v, 1. / l))
}
fn sweep(p: &[P], guide: &Curve, t: Time, steps: usize, scale: f64) -> Result<Vec<Vec<V>>> {
    let table = guide.table(crate::parenting3d::IDENTITY, t)?;
    let mut frames = Vec::new();
    let mut rows = Vec::new();
    for i in 0..steps + usize::from(!guide.closed) {
        let f = table.sample(i as f64 / steps as f64, guide.closed)?;
        rows.push(
            p.iter()
                .map(|q| {
                    add(
                        f.position,
                        add(mul(f.normal, q[0] * scale), mul(f.binormal, q[1] * scale)),
                    )
                })
                .collect::<Vec<_>>(),
        );
        frames.push(f);
    }
    check_sweep(&frames, &rows, steps)?;
    Ok(rows)
}
fn check_sweep(frames: &[Frame], rows: &[Vec<V>], steps: usize) -> Result<()> {
    let count = frames.len();
    let fail = || {
        invalid("Sweep turns too sharply or rings overlap. Reduce section scale or adjust the guide and segments.")
    };
    for i in 0..steps {
        let j = (i + 1) % count;
        let (a, b) = (frames[i], frames[j]);
        if dot(a.tangent, b.tangent) < 0.5
            || dot(a.normal, b.normal) < 0.
            || dot(a.binormal, b.binormal) < 0.
        {
            return Err(fail());
        }
        for (&u, &v) in rows[i].iter().zip(&rows[j]) {
            let edge = sub(v, u);
            if dot(edge, a.tangent) <= 1e-5 || dot(edge, b.tangent) <= 1e-5 {
                return Err(fail());
            }
        }
        // A separating plane between nonadjacent spans certifies the two
        // triangle strips are disjoint. Refuse ambiguous cases conservatively.
        for k in i + 2..steps {
            let l = (k + 1) % count;
            if l == i {
                continue;
            }
            let mid1 = mul(add(a.position, b.position), 0.5);
            let mid2 = mul(add(frames[k].position, frames[l].position), 0.5);
            let directions = [
                a.tangent,
                b.tangent,
                frames[k].tangent,
                frames[l].tangent,
                sub(mid2, mid1),
            ];
            if !directions.iter().any(|&dir| {
                let range = |m: usize, n: usize| {
                    rows[m]
                        .iter()
                        .chain(&rows[n])
                        .map(|&v| dot(sub(v, mid1), dir))
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                            (lo.min(x), hi.max(x))
                        })
                };
                let (u, v) = range(i, j);
                let (x, y) = range(k, l);
                v + 1e-6 < x || y + 1e-6 < u
            }) {
                return Err(fail());
            }
        }
    }
    Ok(())
}

fn inset_convex(p: &[P], width: f64) -> Result<Vec<P>> {
    let n = p.len();
    let mut normals = vec![];
    let fail = || invalid("Bevel needs a strictly convex profile with room for every offset edge");
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len <= 1e-7 {
            return Err(fail());
        }
        normals.push([-dy / len, dx / len]);
    }
    let mut result = vec![];
    for i in 0..n {
        let a = normals[(i + n - 1) % n];
        let b = normals[i];
        let denom = 1. + a[0] * b[0] + a[1] * b[1];
        if a[0] * b[1] - a[1] * b[0] <= 1e-7 || denom <= 1e-5 {
            return Err(fail());
        }
        let q: P = std::array::from_fn(|k| p[i][k] + width * (a[k] + b[k]) / denom);
        if normals
            .iter()
            .zip(p)
            .any(|(normal, v)| (q[0] - v[0]) * normal[0] + (q[1] - v[1]) * normal[1] < width - 1e-7)
        {
            return Err(fail());
        }
        result.push(q);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        if (result[j][0] - result[i][0]) * (p[j][0] - p[i][0])
            + (result[j][1] - result[i][1]) * (p[j][1] - p[i][1])
            <= 1e-6
        {
            return Err(fail());
        }
    }
    Ok(result)
}

/// Rounded outline offset ring with the same correspondences at every
/// shoulder step. Positive residual corner radius forbids a collapsed arc.
fn rounded_ring(p:&[P],radius:f64,steps:usize)->Result<Vec<P>>{
    if !(4..=8).contains(&p.len())||!(2..=4).contains(&steps)||radius<=0.{
        return Err(invalid("Rounded Bevel needs 4–8 convex corners and positive radius"))
    }
    let n=p.len();
    let d=|a:P,b:P|{let v=[b[0]-a[0],b[1]-a[1]];let l=v[0].hypot(v[1]);(v.map(|x|x/l),l)};
    let mut dirs=Vec::with_capacity(n);
    let mut lengths=Vec::with_capacity(n);
    for i in 0..n{let (v,l)=d(p[i],p[(i+1)%n]);if !l.is_finite()||l<1e-4{return Err(invalid("Collapsed rounded edge"))}dirs.push(v);lengths.push(l);}
    let mut angle=Vec::with_capacity(n);let mut offsets=Vec::with_capacity(n);
    for i in 0..n{
        let a=dirs[(i+n-1)%n];let b=dirs[i];
        let turn=(a[0]*b[1]-a[1]*b[0]).atan2(a[0]*b[0]+a[1]*b[1]);
        if !turn.is_finite()||!(0.04..=std::f64::consts::PI-0.04).contains(&turn){
            return Err(invalid("Rounded Bevel outline must be strictly convex with finite nonacute corners"))
        }
        angle.push(turn);offsets.push(radius*(turn*0.5).tan());
    }
    if (0..n).any(|i|offsets[i]+offsets[(i+1)%n]>=lengths[i]*(1.-1e-4)){
        return Err(invalid("Rounded corner radii overlap on an outline edge; reduce radius"))
    }
    let mut out=Vec::with_capacity(n*(steps+1));
    for i in 0..n{
        let a=dirs[(i+n-1)%n];let outward=[a[1],-a[0]];
        let center:[f64;2]=std::array::from_fn(|k|p[i][k]-a[k]*offsets[i]-outward[k]*radius);
        for j in 0..=steps{
            let (sn,cs)=(angle[i]*j as f64/steps as f64).sin_cos();
            let normal=[outward[0]*cs-outward[1]*sn,outward[0]*sn+outward[1]*cs];
            out.push(std::array::from_fn(|k|center[k]+radius*normal[k]));
        }
    }
    Ok(out)
}

/// Same indexed, analytic corner and shoulder normals are used by the source
/// mesh, the displaced vertex normal field and projected Height coordinates.
/// Reconstruct directions from straight segments of the actual outer ring,
/// rather than assume arbitrary input vertices describe a rounded solid.
pub(crate) fn rounded_indexed_normals(vertices:&[[f32;3]],form:Form)->Result<Vec<V>>{
    let Form::RoundedBevel{segments,corner_segments,..}=form else{return Err(invalid("Not Rounded Bevel"))};
    let s=segments as usize;let c=corner_segments as usize;let rings=2*s+2;
    if vertices.len()%rings!=0{return Err(invalid("Invalid rounded ring tessellation"))}
    let n=vertices.len()/rings;
    if n%(c+1)!=0||!(4..=8).contains(&(n/(c+1))){return Err(invalid("Invalid rounded contour count"))}
    let ring=&vertices[s*n..(s+1)*n];
    let direction=|a:usize,b:usize|->Result<P>{
        let d=[f64::from(ring[b][0])-f64::from(ring[a][0]),f64::from(ring[b][1])-f64::from(ring[a][1])];
        let l=d[0].hypot(d[1]);if l<=1e-5||!l.is_finite(){return Err(invalid("Collapsed rounded tangent"))}
        Ok(d.map(|x|x/l))
    };
    let mut outline=Vec::with_capacity(n);
    for g in 0..n/(c+1){
        let start=g*(c+1);let end=start+c;
        let a=direction((start+n-1)%n,start)?;let b=direction(end,(end+1)%n)?;
        let turn=(a[0]*b[1]-a[1]*b[0]).atan2(a[0]*b[0]+a[1]*b[1]);
        if !turn.is_finite()||!(0.039..=std::f64::consts::PI-0.039).contains(&turn){return Err(invalid("Invalid rounded tangent turn"))}
        let v=[a[1],-a[0]];
        for j in 0..=c{
            let (sn,cs)=(turn*j as f64/c as f64).sin_cos();
            outline.push([v[0]*cs-v[1]*sn,v[0]*sn+v[1]*cs]);
        }
    }
    let mut normals=Vec::with_capacity(vertices.len());
    for row in 0..rings{
        let (side,z)=if row==0{(0.,-1.)}else if row==rings-1{(0.,1.)}
        else if row==s||row==s+1{(1.,0.)}else if row<=s{
            let (sn,cs)=(std::f64::consts::FRAC_PI_2*row as f64/s as f64).sin_cos();(sn,-cs)
        }else{
            let t=(rings-1-row) as f64/s as f64;let (sn,cs)=(std::f64::consts::FRAC_PI_2*t).sin_cos();(sn,cs)
        };
        normals.extend(outline.iter().map(|v|[side*v[0],side*v[1],z]));
    }
    Ok(normals)
}
fn rounded_bevel(p:&[P],depth:f64,width:f64,radius:f64,segments:u16,corner_segments:u16,metric:bool)->Result<Mesh>{
    let s=segments as usize;let c=corner_segments as usize;
    let mut rows=Vec::with_capacity(2*s+2);let mut travel=Vec::with_capacity(2*s+2);
    let mut front=Vec::new();
    let ring=|d:f64|->Result<Vec<P>>{
        let inset=if d==0.{p.to_vec()}else{inset_convex(p,d)?};
        rounded_ring(&inset,radius-d,c)
    };
    // Back cap -> vertical side. Front shoulder mirrors this.
    // d=r(1−sin θ), z=-depth+r(1−cos θ).
    for j in 0..=s{
        let theta=std::f64::consts::FRAC_PI_2*j as f64/s as f64;
        let d=if j==s{0.}else{width*(1.-theta.sin())};
        let z=-depth+width*(1.-theta.cos());
        let points=ring(d)?;
        rows.push(points.iter().map(|q|[q[0],q[1],z]).collect());
        travel.push(width*theta);
    }
    for j in (0..=s).rev(){
        let theta=std::f64::consts::FRAC_PI_2*j as f64/s as f64;
        let d=if j==s{0.}else{width*(1.-theta.sin())};
        let z=-width*(1.-theta.cos());
        let points=ring(d)?;
        rows.push(points.iter().map(|q|[q[0],q[1],z]).collect());
        travel.push(width*std::f64::consts::FRAC_PI_2+(depth-2.*width)+width*(std::f64::consts::FRAC_PI_2-theta));
        if j==0{front=points;}
    }
    let mut mesh=loft(&front,rows,false,false)?;
    let form=Form::RoundedBevel{depth,width,corner_radius:radius,segments,corner_segments};
    let normals=rounded_indexed_normals(&mesh.vertices,form)?;
    // Identical indexed normal at cap/shoulder/side join, irrespective of
    // triangle ordering or a UV seam. This alters genuine geometry as well.
    for (i,f) in mesh.faces.iter().enumerate(){mesh.normals[i]=f.map(|v|normals[v]);}
    if metric{
        let n=front.len();let total=*travel.last().unwrap();
        let side_normals=&normals[s*n..(s+1)*n];
        let ring_uv=|row:usize,i:usize|->P{
            std::array::from_fn(|k|front[i][k]+(total-travel[row])*side_normals[i][k])
        };
        let outer=(0..n).map(|i|ring_uv(0,i)).collect::<Vec<_>>();
        let lo:P=std::array::from_fn(|k|outer.iter().map(|v|v[k]).fold(f64::INFINITY,f64::min));
        let hi:P=std::array::from_fn(|k|outer.iter().map(|v|v[k]).fold(f64::NEG_INFINITY,f64::max));
        let pitch=(hi[0]-lo[0]).max(hi[1]-lo[1]);if !pitch.is_finite()||pitch<=1e-6{return Err(invalid("Rounded metric UV collapsed"))}
        let center:P=std::array::from_fn(|k|(lo[k]+hi[k])*0.5);
        for (i,f) in mesh.faces.iter().enumerate(){
            mesh.uvs[i]=f.map(|v|{let q=if mesh.regions[i]==Region::Back{front[v%n]}else{ring_uv(v/n,v%n)};
                std::array::from_fn(|k|0.5+(q[k]-center[k])/pitch)});
        }
    }
    Ok(mesh)
}

/// A continuous top + physical upper chamfer + vertical side + lower
/// chamfer unwrap. Unfold the convex rings by the travelled cross-section
/// length, rather than allocating each strip an equal third of the image.
/// Adjacent visible charts share *identical* UV values at every vertex;
/// the reverse underside remains its own planar island. One square
/// texture unit uses a common local distance scale on both axes.
fn metric_bevel_uvs(p:&[P],depth:f64,width:f64,m:&mut Mesh)->Result<()>{
    let n=p.len();if !(4..=8).contains(&n)||m.vertices.len()!=4*n{return Err(invalid("Invalid static bevel chart topology"))}
    let inner=inset_convex(p,width)?;
    let bevel=width*std::f64::consts::SQRT_2;
    let middle=depth-2.*width;
    let outer_top=inset_convex(&inner,-bevel)?;
    let outer_bottom=inset_convex(&inner,-(bevel+middle))?;
    let bottom=inset_convex(&inner,-(2.*bevel+middle))?;
    let lo:P=std::array::from_fn(|i|bottom.iter().map(|v|v[i]).fold(f64::INFINITY,f64::min));
    let hi:P=std::array::from_fn(|i|bottom.iter().map(|v|v[i]).fold(f64::NEG_INFINITY,f64::max));
    let pitch=(hi[0]-lo[0]).max(hi[1]-lo[1]);if !pitch.is_finite()||pitch<=1e-6{return Err(invalid("Metric bevel UV domain collapsed"))}
    let center:P=std::array::from_fn(|i|(lo[i]+hi[i])*0.5);
    let rings=[bottom,outer_bottom,outer_top,inner.clone()];
    let uv=|v:P|std::array::from_fn(|i|0.5+(v[i]-center[i])/pitch);
    for (fi,face) in m.faces.iter().enumerate(){
        // Separate back island has the same world texel pitch; unavoidable
        // underside seam is explicit. Front and surrounding bands continuous.
        m.uvs[fi]=face.map(|i|uv(if m.regions[fi]==Region::Back{inner[i%n]}else{rings[i/n][i%n]}));
    }
    Ok(())
}

fn loft(p: &[P], rows: Vec<Vec<V>>, closed: bool, smooth: bool) -> Result<Mesh> {
    let n = p.len();
    let segments = rows.len() - usize::from(!closed);
    budget(n, segments, closed)?;
    let mut m = Mesh::empty();
    m.vertices = rows.iter().flatten().map(|v| v.map(|x| x as f32)).collect();
    let point = |i: usize| m.vertices[i].map(f64::from);
    let mut distance = vec![0.];
    for i in 0..n {
        let q = p[(i + 1) % n];
        distance.push(distance[i] + (q[0] - p[i][0]).hypot(q[1] - p[i][1]));
    }
    let mut bands = Vec::with_capacity(n * segments);
    for s in 0..segments {
        let next = (s + 1) % rows.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let indices = [s * n + i, s * n + j, next * n + j, next * n + i];
            let [a, b, c, d] = indices.map(point);
            let n0 = unit(cross(sub(b, a), sub(c, a)))?;
            let n1 = unit(cross(sub(c, a), sub(d, a)))?;
            if dot(n0, n1) <= 0. {
                return Err(invalid(
                    "Folded profile strip. Reduce profile scale or increase segment count.",
                ));
            }
            bands.push((indices, unit(add(n0, n1))?));
        }
    }
    for s in 0..segments {
        for i in 0..n {
            let (indices, normal) = bands[s * n + i];
            let adjacent = |other: usize| -> Result<V> {
                let v = bands[other * n + i].1;
                if !smooth {
                    return Ok(normal);
                }
                if dot(v, normal) <= -0.75 {
                    return Err(invalid("Surface reverses direction"));
                }
                unit(add(normal, v))
            };
            let low = if s == 0 && !closed {
                normal
            } else {
                adjacent((s + segments - 1) % segments)?
            };
            let high = if s + 1 == segments && !closed {
                normal
            } else {
                adjacent((s + 1) % segments)?
            };
            let normals = [low, low, high, high];
            let (u0, u1) = (distance[i] / distance[n], distance[i + 1] / distance[n]);
            let (v0, v1) = (s as f64 / segments as f64, (s + 1) as f64 / segments as f64);
            let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                m.push(
                    tri.map(|k| indices[k]),
                    tri.map(|k| normals[k]),
                    tri.map(|k| uv[k]),
                    Region::Side,
                );
            }
        }
    }
    if !closed {
        let tris = kernel::triangulate(p).map_err(|_| invalid("Cannot triangulate profile cap"))?;
        let lo: P = std::array::from_fn(|i| p.iter().map(|v| v[i]).fold(f64::INFINITY, f64::min));
        let hi: P =
            std::array::from_fn(|i| p.iter().map(|v| v[i]).fold(f64::NEG_INFINITY, f64::max));
        for tri in tris {
            for (off, order, region) in [
                (0, [0, 2, 1], Region::Back),
                (segments * n, [0, 1, 2], Region::Front),
            ] {
                let face = order.map(|i| off + tri[i]);
                let [a, b, c] = face.map(|i| m.vertices[i].map(f64::from));
                let normal = unit(cross(sub(b, a), sub(c, a)))?;
                let uv = order
                    .map(|k| std::array::from_fn(|i| (p[tri[k]][i] - lo[i]) / (hi[i] - lo[i])));
                m.push(face, [normal; 3], uv, region);
            }
        }
    }
    m.validate_shell(if closed { 0 } else { 2 })
        .map_err(|e| invalid(&format!("Invalid ring topology ({e:?})")))?;
    // Paired directed edges alone do not distinguish an inside-out shell.
    let origin = m.vertices[0].map(f64::from);
    let volume6 = m
        .faces
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| sub(m.vertices[i].map(f64::from), origin));
            dot(a, cross(b, c))
        })
        .sum::<f64>();
    if !volume6.is_finite() || volume6 <= 1e-8 {
        return Err(invalid("Invalid shell orientation or collapsed volume"));
    }
    Ok(m)
}

/// Existing signed native layer: a scoped cap-edge toggle forks only this
/// selected layer source. The original shape, shared source and every
/// material/transform/timing/light-link setting remain unchanged.
pub(crate) fn editable_edge_relief(doc:&Document,comp:&str,layer:&str)->Result<(String,Solid)>{
    let l=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==layer))
        .filter(|l|l.scene_3d&&l.extrusion.is_none()).ok_or_else(||invalid("Choose an existing native 3D Fine Rounded Profile layer"))?;
    let id=l.source.as_ref().ok_or_else(||invalid("Missing native Profile source"))?;
    let Some(crate::geometry::Geometry::Solid(solid))=doc.assets.iter().find(|a|a.id==*id).and_then(crate::geometry::recipe)else{return Err(invalid("Choose a native Fine Rounded Profile"))};
    if !solid.fine_relief||!matches!(solid.form,Form::RoundedBevel{..}){return Err(invalid("Edge relief requires Fine Rounded Bevel Profile"))}
    solid.validate()?;
    Ok((id.clone(),solid.clone()))
}
pub(crate) fn fork_edge_relief(doc:&Document,comp:&str,layer:&str,asset_id:&str,expected_source:&str,expected_solid:&Solid,enabled:bool,linear_levels:Option<[u8;2]>)->Result<Document>{
    let(old,mut solid)=editable_edge_relief(doc,comp,layer)?;
    if old!=expected_source||solid!=*expected_solid||!crate::primitives::object_id_fresh(doc,asset_id){return Err(invalid("Rounded profile changed or fresh asset ID already exists"))}
    solid.edge_relief=enabled;solid.linear_levels=if enabled{linear_levels.or(solid.linear_levels)}else{None};solid.validate()?;
    let mut item=doc.assets.iter().find(|a|a.id==old).cloned().ok_or_else(||invalid("Missing Rounded Profile source"))?;
    item.id=asset_id.into();
    let primitive=item.primitive.as_mut().ok_or_else(||invalid("Missing native primitive"))?;
    primitive.geometry=Some(crate::geometry::Geometry::Solid(solid));
    let mut next=doc.clone();crate::primitives::enroll_profile_options(&mut next,primitive);next.assets.push(item);
    next.compositions.iter_mut().find(|c|c.id==comp).unwrap().layers.iter_mut().find(|l|l.id==layer).unwrap().source=Some(asset_id.into());
    next.validate()?;Ok(next)
}
