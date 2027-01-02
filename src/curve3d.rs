//! A non-rendering editable spatial spline attached to a native 3D Null item.
//! Project item identity owns knots. Layer transform and parenting place each use.
use crate::{
    document::{Document, Key, Layer, Time, Track},
    editor, error, evaluate, parenting3d as mat,
    session::Command,
    Result,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FEATURE: &str = "spatial-curves.v1";
/// A typed live Profile consumer reads this native Curve3D source by ID.
pub const PROFILE_FEATURE:&str="curve3d-live-profile.v1";
pub const EXT: &str = "org.aetherflow.spatial-curves";
pub type Point = [f64; 3];
pub type Items = BTreeMap<String, Curve>;
pub const PARAMS: [&str; 9] = ["x", "y", "z", "inX", "inY", "inZ", "outX", "outY", "outZ"];
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Knot {
    pub id: u32,
    pub anchor: Point,
    pub incoming: Point,
    pub outgoing: Point,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Curve {
    pub closed: bool,
    pub knots: Vec<Knot>,
    pub up: Point,
}
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub position: Point,
    pub tangent: Point,
    pub normal: Point,
    pub binormal: Point,
}
#[derive(Clone, Debug)]
pub struct Table {
    pub closed: bool,
    pub distance: Vec<f64>,
    pub frames: Vec<Frame>,
}
fn fail(msg: &str) -> crate::Error {
    error("INVALID_SPATIAL_CURVE", EXT, msg)
}
pub fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
pub fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn mul(a: Point, k: f64) -> Point {
    a.map(|x| x * k)
}
pub fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn unit(v: Point) -> Option<Point> {
    let n = len(v);
    (n > 1e-10 && n.is_finite()).then(|| mul(v, 1. / n))
}
fn lerp(a: Point, b: Point, t: f64) -> Point {
    add(a, mul(sub(b, a), t))
}
fn normal(t: Point, n: Point) -> Point {
    let reject = |v: Point| unit(sub(v, mul(t, dot(t, v))));
    reject(n).unwrap_or_else(|| {
        let mut v = [0.; 3];
        v[(0..3)
            .min_by(|a, b| t[*a].abs().total_cmp(&t[*b].abs()))
            .unwrap()] = 1.;
        reject(v).unwrap()
    })
}
fn rotate(n: Point, t: Point, a: f64) -> Point {
    let (s, c) = a.sin_cos();
    add(mul(n, c), mul(cross(t, n), s))
}
fn transport(a: Point, b: Point, n: Point) -> Point {
    // At a true reversal preserve the prior normal and flip the binormal.
    let v = cross(a, b);
    let d = 1. + dot(a, b);
    normal(
        b,
        if d < 1e-8 {
            n
        } else {
            add(add(n, cross(v, n)), mul(cross(v, cross(v, n)), 1. / d))
        },
    )
}
fn bound(x: f64) -> bool {
    x.is_finite() && x.abs() <= 1e6
}
impl Knot {
    pub fn new(id: u32, anchor: Point) -> Self {
        Self {
            id,
            anchor,
            incoming: [0.; 3],
            outgoing: [0.; 3],
            tracks: vec![],
        }
    }
    pub fn points(&self, time: Time) -> Result<[Point; 3]> {
        let mut p = [self.anchor, self.incoming, self.outgoing];
        for t in &self.tracks {
            let i = PARAMS
                .iter()
                .position(|k| *k == t.property)
                .ok_or_else(|| fail("Unknown curve channel"))?;
            p[i / 3][i % 3] = evaluate::sample(t, time)?
                .as_f64()
                .filter(|v| bound(*v))
                .ok_or_else(|| fail("Invalid curve sample"))?;
        }
        Ok(p)
    }
    pub fn edit(&mut self, axis: usize, value: f64, time: Time, key: bool) -> Result<()> {
        if axis >= 9 || !bound(value) || time.validated()?.num < 0 {
            return Err(fail("Invalid curve edit"));
        }
        let name = PARAMS[axis];
        if key && !self.tracks.iter().any(|t| t.property == name) {
            self.tracks.push(Track {
                property: name.into(),
                interpolation: "linear".into(),
                keys: vec![],
            });
        }
        if let Some(t) = self.tracks.iter_mut().find(|t| t.property == name) {
            t.keys.retain(|k| !k.time.compare(time).is_eq());
            t.keys.push(Key {
                time,
                value: value.into(),
                tangents: None,
            });
            t.keys.sort_by(|a, b| a.time.compare(b.time));
        } else {
            match axis / 3 {
                0 => self.anchor[axis % 3] = value,
                1 => self.incoming[axis % 3] = value,
                _ => self.outgoing[axis % 3] = value,
            }
        }
        Ok(())
    }
}
impl Default for Curve {
    fn default() -> Self {
        let mut knots = vec![
            Knot::new(1, [-160., 60., -90.]),
            Knot::new(2, [0., -70., 75.]),
            Knot::new(3, [160., 60., 0.]),
        ];
        for k in &mut knots {
            k.incoming = [-60., 0., -15.];
            k.outgoing = [60., 0., 15.];
        }
        Self {
            closed: false,
            knots,
            up: [0., 1., 0.],
        }
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum CurvePreset { OpenBezier, Circle }
impl CurvePreset {
    pub const ALL:[Self;2]=[Self::OpenBezier,Self::Circle];
    pub fn label(self)->&'static str{match self{Self::OpenBezier=>"Open Bézier",Self::Circle=>"Circle Curve"}}
    pub fn curve(self)->Curve{match self{
        Self::OpenBezier=>Curve::default(),
        Self::Circle=>Self::circle(4).expect("four is a valid native circle"),
    }}
    pub fn circle(count:usize)->Result<Curve>{
        if !(3..=64).contains(&count){return Err(fail("Circle Curve needs 3–64 editable knots"));}
        let r=160.;let h=r*(4./3.)*(std::f64::consts::PI/(2.*count as f64)).tan();
        let knots=(0..count).map(|i|{
            let angle=std::f64::consts::TAU*i as f64/count as f64;
            let (s,c)=angle.sin_cos();
            let anchor=[r*c,r*s,0.];let outgoing=[-h*s,h*c,0.];
            Knot{id:(i+1)as u32,anchor,incoming:mul(outgoing,-1.),outgoing,tracks:vec![]}
        }).collect();
        Ok(Curve{closed:true,knots,up:[0.,0.,1.]})
    }
    pub fn identify(curve:&Curve)->Option<Self>{
        if Self::OpenBezier.curve()==*curve{Some(Self::OpenBezier)}
        else if Self::circle(curve.knots.len()).is_ok_and(|c|c==*curve){Some(Self::Circle)}
        else{None}
    }
}
pub fn items(doc: &Document) -> Result<Items> {
    match doc.extensions.get(EXT) {
        None => Ok(Items::new()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| fail("Malformed Curve3D data")),
    }
}
pub fn get(doc: &Document, l: &Layer) -> Option<Curve> {
    if !l.scene_3d || l.kind != "null" {
        return None;
    }
    serde_json::from_value(doc.extensions.get(EXT)?.get(l.source.as_ref()?)?.clone()).ok()
}
/// Resolve a single simple, closed source-local XY contour directly from
/// the native curve at this time. No Shape asset is created, and no layer
/// transform is baked: the profile retains its exact authored local origin.
pub fn profile_at(doc:&Document,id:&str,time:Time)->Result<crate::document::PathGeometryV1>{
    if !doc.assets.iter().any(|a|a.id==id&&a.kind=="null"){
        return Err(fail("Relink a native Curve3D profile source"));
    }
    let raw=doc.extensions.get(EXT).and_then(|v|v.get(id)).ok_or_else(||fail("Relink a native Curve3D profile source"))?;
    let curve:Curve=serde_json::from_value(raw.clone()).map_err(|_|fail("Invalid Curve3D profile source"))?;
    if !curve.closed||curve.knots.len()<3{return Err(fail("Profile needs a closed Curve3D with at least three anchors"));}
    // Keep the first implementation strictly local XY, z=0. All authored
    // depth channels must stay in plane, including keyed tangents.
    // Do not flatten an off-plane contour or invent its orientation.
    for k in &curve.knots{
        if [k.anchor[2],k.incoming[2],k.outgoing[2]].iter().any(|v|v.abs()>1e-8)
            ||k.tracks.iter().filter(|t|matches!(t.property.as_str(),"z"|"inZ"|"outZ"))
                .any(|t|t.keys.iter().any(|key|!key.value.as_f64().is_some_and(|v|v.abs()<=1e-8))){
            return Err(fail("Profile requires the closed curve and its handles in local XY (Z = 0); use Curve3D rail for spatial paths"));
        }
    }
    let mut points=Vec::with_capacity(curve.knots.len()*3);
    for k in &curve.knots{
        let [a,i,o]=k.points(time)?;
        for v in [a,add(a,i),add(a,o)]{
            if !v.iter().all(|v|v.is_finite())||v[2].abs()>1e-8{return Err(fail("Curve3D profile must remain in local XY (Z = 0)"));}
            points.push([v[0],v[1]]);
        }
    }
    let path=crate::document::PathGeometryV1{version:1,closed:true,points,geometry_modifiers:vec![]};
    let contour=path.as_path().map_err(|_|fail("Invalid Curve3D profile cubic contour"))?;
    crate::procedural_geometry::simple_contour(&contour,0.1).map_err(|_|fail("Profile needs a single simple non-self-intersecting closed curve"))?;
    Ok(path)
}
pub fn profile_source(doc:&Document,id:&str)->bool{
    doc.assets.iter().any(|a|a.id==id&&a.kind=="null")&&doc.extensions.get(EXT).and_then(|v|v.get(id)).is_some()
}
pub fn store(doc: &mut Document, id: &str, curve: Curve) -> Result<()> {
    let mut all = items(doc)?;
    all.insert(id.into(), curve);
    editor::feature(doc, FEATURE);
    doc.extensions.insert(
        EXT.into(),
        serde_json::to_value(all).map_err(|_| fail("Curve serialization failed"))?,
    );
    crate::stone_modifiers::enroll_decorative_profiles(doc);
    Ok(())
}
pub fn new_null(doc: &Document, label: &str) -> Result<(Document, String, String)> {
    let (id, Command::ReplaceDocument { document }) = editor::new_null(doc)? else {
        return Err(fail("Expected a native Null layer"));
    };
    let mut d = crate::scene3d::toggle(&document, std::slice::from_ref(&id), true)?;
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| fail("Missing curve layer"))?;
    l.name = label.into();
    let item = l
        .source
        .clone()
        .ok_or_else(|| fail("Missing source item"))?;
    d.assets
        .iter_mut()
        .find(|a| a.id == item)
        .ok_or_else(|| fail("Missing source item"))?
        .name = label.into();
    Ok((d, item, id))
}
pub fn create(doc: &Document) -> Result<(Document, String)> {create_preset(doc,CurvePreset::OpenBezier)}
pub fn create_preset(doc:&Document,preset:CurvePreset)->Result<(Document,String)>{
    let (mut d, item, id) = new_null(doc, if preset==CurvePreset::Circle{"3D Circle Curve"}else{"3D Curve"})?;
    store(&mut d, &item, preset.curve())?;
    d.validate()?;
    Ok((d, id))
}
/// The ordinary editable 2D Bézier Shape is distinct from a mask, a
/// raster/vector import or a 3D mesh. Do not pretend any of those is a rail.
pub fn convertible_2d_layer(doc:&Document,layer:&Layer)->bool {
    !layer.scene_3d && !layer.spatial_coordinates &&
    layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))
        .is_some_and(|a|a.kind=="shape"&&a.path_geometry.is_some())
}
/// Author an independent native Curve3D guide from the selected Shape at
/// the playhead. Copy the evaluated single Bézier contour, not fill/stroke,
/// effects, masks, or a tessellated surface. Original item/layer stays exact.
pub fn convert_2d_layer(doc:&Document,id:&str,time:Time)->Result<(Document,String)> {
    let layer=doc.composition().layers.iter().find(|l|l.id==id)
        .ok_or_else(||fail("Selected Shape layer is missing"))?;
    if !convertible_2d_layer(doc,layer){return Err(fail("Select an editable native 2D Bézier Shape layer"));}
    let item=doc.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
    let geo=item.path_geometry.as_ref().unwrap();
    let geometry=crate::shape_contents::instance_geometry_at(geo,layer,layer.render_time.unwrap_or(time))?
        .ok_or_else(||fail("Shape has no evaluated Bézier contour at the playhead"))?;
    let count=geometry.points.len()/3;
    if !(2..=128).contains(&count)||geometry.points.len()!=count*3 {
        return Err(fail("A Curve3D guide needs 2–128 contiguous Bézier anchors"));
    }
    let affine=crate::parenting::world(doc,layer,time)?;
    let origin=crate::evaluate::transform(layer,time)?.anchor;
    let at=crate::parenting::point(affine,origin);
    // Most Shapes have an actual positive-scale orthogonal 2D affine.
    // Preserve their local XYZ control values and separate editable TRS.
    // A sheared parent affine has no exact TRS representation; bake only
    // that affine into independent control coordinates at the playhead.
    let sx=affine[0].hypot(affine[1]); let sy=affine[2].hypot(affine[3]);
    let angle=affine[1].atan2(affine[0]);
    let (sn,cs)=angle.sin_cos();
    let tolerance=1.0e-10*sx.max(sy).max(1.);
    let trs=(0.000001..=1000.).contains(&sx)&&(0.000001..=1000.).contains(&sy)
        && (affine[2]+sn*sy).abs()<=tolerance && (affine[3]-cs*sy).abs()<=tolerance;
    let map=|p:[f64;2]| -> Point{
        if trs{[p[0]-origin[0],p[1]-origin[1],0.]}
        else{let q=crate::parenting::point(affine,p);[q[0]-at[0],q[1]-at[1],0.]}
    };
    let knots=geometry.points.chunks_exact(3).enumerate().map(|(i,p)|{
        let anchor=map(p[0]);
        Knot{id:(i+1) as u32,anchor,incoming:sub(map(p[1]),anchor),outgoing:sub(map(p[2]),anchor),tracks:vec![]}
    }).collect();
    let curve=Curve{closed:geometry.closed,knots,up:[0.,1.,0.]};
    let label=format!("3D Curve · {}",layer.name).chars().take(256).collect::<String>();
    let (mut next,source,new_id)=new_null(doc,&label)?;
    let transform=crate::document::ObjectTransform{
        position:[at[0],at[1],0.],rotation:if trs{[0.,0.,angle.to_degrees()]}else{[0.;3]},
        scale:if trs{[sx,sy,1.]}else{[1.;3]},anchor:[0.;3],
    };
    next.composition_mut().layers.iter_mut().find(|l|l.id==new_id).unwrap().object_transform=Some(transform.clone());
    // Verify the actual Guide curve can form the bounded native rail.
    curve.table(mat::local(&transform),time)?;
    store(&mut next,&source,curve)?;
    next.validate()?;
    Ok((next,new_id))
}
/// Shared Modeling library creation binds its typed Curve3D output to the
/// exact same native editable source created by the Primitives action.
pub fn create_guide_node(doc:&Document,node:&mut crate::workflows::Node)->Result<(Document,String)> {
    if node.kind!="curve_guide"{return Err(fail("Expected a Curve3D Guide node"));}
    let (mut next,id)=create(doc)?;
    crate::project_folders::organize_workflow_items(doc,&mut next).map_err(|e|fail(&e))?;
    let source=next.composition().layers.iter().find(|l|l.id==id).and_then(|l|l.source.as_deref())
        .ok_or_else(||fail("Created guide source missing"))?;
    crate::workflows::bind(&next,node,source).map_err(|e|fail(&e))?;
    Ok((next,id))
}
pub fn validate(doc: &Document) -> Result<()> {
    if !doc.extensions.contains_key(EXT) {
        return Ok(());
    }
    if !doc.required_features.iter().any(|f| f == FEATURE) {
        return Err(fail("Missing spatial-curves.v1"));
    }
    let mut keys = 0usize;
    for (id, c) in items(doc)? {
        if !doc.assets.iter().any(|a| a.id == id && a.kind == "null")
            || !(2..=128).contains(&c.knots.len())
            || !c.up.into_iter().all(bound)
            || unit(c.up).is_none()
        {
            return Err(fail("Invalid curve item, knots or up vector"));
        }
        if c.closed && c.knots.len() < 3 {
            return Err(fail("A closed curve needs three points"));
        }
        let mut ids = BTreeSet::new();
        for k in c.knots {
            if !ids.insert(k.id)
                || ![k.anchor, k.incoming, k.outgoing]
                    .into_iter()
                    .flatten()
                    .all(bound)
            {
                return Err(fail("Invalid or duplicate knot"));
            }
            let mut seen = BTreeSet::new();
            for t in &k.tracks {
                keys += t.keys.len();
                if keys > 65536
                    || !PARAMS.contains(&t.property.as_str())
                    || !seen.insert(&t.property)
                    || !matches!(t.interpolation.as_str(), "linear" | "hold")
                    || !(1..=4096).contains(&t.keys.len())
                {
                    return Err(fail("Invalid curve track or key limit exceeded"));
                }
                for (i, key) in t.keys.iter().enumerate() {
                    if key.time.validated()?.num < 0
                        || key.time.seconds() > 86400.
                        || key.tangents.is_some()
                        || !key.value.as_f64().is_some_and(bound)
                        || (i > 0 && !t.keys[i - 1].time.compare(key.time).is_lt())
                    {
                        return Err(fail("Invalid curve key"));
                    }
                }
            }
        }
    }
    Ok(())
}
pub fn world(doc: &Document, l: &Layer, time: Time) -> Result<mat::Matrix> {
    let obj = crate::rigging::evaluated_transform(doc,l,time)?.ok_or_else(|| fail("3D transform required"))?;
    Ok(mat::multiply(
        mat::correction(doc, l, time)?,
        mat::local(&obj),
    ))
}
fn flatten([a, b, c, d]: [Point; 4], depth: u8, out: &mut Vec<Point>) -> Result<()> {
    if out.len() >= 16384 {
        return Err(fail("Curve subdivision budget exceeded"));
    }
    // Convex-hull distance to the linear cubic controls bounds position error.
    if len(sub(b, lerp(a, d, 1. / 3.))).max(len(sub(c, lerp(a, d, 2. / 3.)))) <= 0.025 {
        if len(sub(d, *out.last().unwrap())) > 1e-9 {
            out.push(d)
        }
        return Ok(());
    }
    if depth >= 16 {
        return Err(fail("Curve tolerance unreachable"));
    }
    let ab = lerp(a, b, 0.5);
    let bc = lerp(b, c, 0.5);
    let cd = lerp(c, d, 0.5);
    let x = lerp(ab, bc, 0.5);
    let y = lerp(bc, cd, 0.5);
    let mid = lerp(x, y, 0.5);
    flatten([a, ab, x, mid], depth + 1, out)?;
    flatten([mid, y, cd, d], depth + 1, out)
}
impl Curve {
    pub fn table(&self, m: mat::Matrix, time: Time) -> Result<Table> {
        let n = self.knots.len();
        if !(2..=128).contains(&n) || !m.into_iter().all(f64::is_finite) {
            return Err(fail("Invalid curve"));
        }
        let p = self
            .knots
            .iter()
            .map(|k| k.points(time))
            .collect::<Result<Vec<_>>>()?;
        let map = |v| mat::point(m, v);
        let mut pts = vec![map(p[0][0])];
        for i in 0..if self.closed { n } else { n - 1 } {
            let a = p[i];
            let b = p[(i + 1) % n];
            flatten(
                [a[0], add(a[0], a[2]), add(b[0], b[1]), b[0]].map(map),
                0,
                &mut pts,
            )?;
        }
        if pts.len() < 2 {
            return Err(fail("Zero length 3D curve"));
        }
        let mut distance = vec![0.];
        let mut segments = Vec::new();
        for w in pts.windows(2) {
            let v = sub(w[1], w[0]);
            distance.push(distance.last().copied().unwrap() + len(v));
            segments.push(unit(v).ok_or_else(|| fail("Invalid curve segment"))?);
        }
        let count = segments.len();
        let mut frames: Vec<Frame> = Vec::new();
        for (i, position) in pts.into_iter().enumerate() {
            let a = segments[if i == 0 {
                if self.closed {
                    count - 1
                } else {
                    0
                }
            } else {
                i - 1
            }];
            let b = segments[if i == count {
                if self.closed {
                    0
                } else {
                    count - 1
                }
            } else {
                i
            }];
            let t = unit(add(a, b)).unwrap_or(b);
            let u = match frames.last() {
                Some(f) => transport(f.tangent, t, f.normal),
                None => normal(t, sub(map(self.up), map([0.; 3]))),
            };
            frames.push(Frame {
                position,
                tangent: t,
                normal: u,
                binormal: cross(t, u),
            });
        }
        if self.closed {
            let a = frames[0];
            let b = frames[count];
            let twist = dot(a.tangent, cross(b.normal, a.normal)).atan2(dot(b.normal, a.normal));
            for (i, f) in frames.iter_mut().enumerate() {
                f.normal = rotate(f.normal, f.tangent, twist * distance[i] / distance[count]);
                f.binormal = cross(f.tangent, f.normal);
            }
            frames[count] = a;
        }
        Ok(Table {
            closed: self.closed,
            distance,
            frames,
        })
    }
}
impl Table {
    pub fn sample(&self, fraction: f64, wrap: bool) -> Result<Frame> {
        if !fraction.is_finite()
            || self.frames.len() < 2
            || self.frames.len() != self.distance.len()
        {
            return Err(fail("Invalid path fraction or table"));
        }
        let f = if wrap || self.closed {
            fraction.rem_euclid(1.)
        } else {
            fraction.clamp(0., 1.)
        };
        let target = f * self.distance.last().unwrap();
        let i = self
            .distance
            .partition_point(|d| *d < target)
            .clamp(1, self.frames.len() - 1);
        let u = (target - self.distance[i - 1]) / (self.distance[i] - self.distance[i - 1]);
        let (a, b) = (self.frames[i - 1], self.frames[i]);
        let tangent = unit(lerp(a.tangent, b.tangent, u)).unwrap_or(b.tangent);
        let normal = normal(tangent, lerp(a.normal, b.normal, u));
        Ok(Frame {
            position: lerp(a.position, b.position, u),
            tangent,
            normal,
            binormal: cross(tangent, normal),
        })
    }
}
