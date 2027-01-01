//! Live extrusion derived from portable text outlines, not baked project meshes.
use crate::{
    document::{Document, Layer},
    error,
    media::MeshGeometry,
    Result,
};
use serde::{Deserialize, Serialize};
mod bevel;
pub mod materials;
use std::sync::{Arc, Mutex, OnceLock};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extrusion {
    pub version: u32,
    pub depth: f64,
    pub side_color: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevel: Option<Bevel>,
    #[serde(default, skip_serializing_if = "empty_slots")]
    pub materials: [Option<String>; 4],
}
fn empty_slots(slots: &[Option<String>; 4]) -> bool {
    slots.iter().all(Option::is_none)
}
impl Default for Extrusion {
    fn default() -> Self {
        Self {
            version: 1,
            depth: 24.,
            side_color: [0.18, 0.18, 0.22],
            bevel: None,
            materials: Default::default(),
        }
    }
}
impl Extrusion {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1
            || !self.depth.is_finite()
            || !(0.1..=1000.).contains(&self.depth)
            || self
                .side_color
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1.).contains(v))
        {
            return Err(fail(
                "Version 1, depth 0.1–1000 pixels and finite linear side color required",
            ));
        }
        if let Some(b) = &self.bevel {
            b.validate(self.depth)?;
        }
        Ok(())
    }
}
/// Existing files omitted this field and must continue to render their exact
/// original adaptive inset. New authoring explicitly persists Regularized.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum AdaptiveTransition { Legacy, Regularized }
pub const TRANSITION_FEATURE:&str="text-bevel-transition.v1";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum TransitionOutcome { Regularized, LegacyFallback }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bevel {
    pub width: f64,
    pub depth: f64,
    pub segments: u32,
    /// Interpolated analytic profile normals; legacy faces remain faceted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
    /// Opt-in local inset widths. Strict uniform width remains the default.
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub adaptive: bool,
    /// Native adaptive inner-width transition; absent means historical exact geometry.
    #[serde(default,rename="adaptiveTransition",skip_serializing_if="Option::is_none")]
    pub adaptive_transition: Option<AdaptiveTransition>,
    /// Cubic cross-section: [axial fraction, outward fraction], endpoints 0 and 1.
    pub controls: [[f64; 2]; 2],
}
impl Default for Bevel {
    fn default() -> Self {
        Self {
            width: 1.,
            depth: 1.,
            segments: 6,
            smooth: false,
            adaptive: false,
            adaptive_transition: None,
            controls: [[0.33, 0.33], [0.67, 0.67]],
        }
    }
}
impl Bevel {
    /// Artist-facing new bevel defaults, separate from the legacy structural
    /// Default used by existing project serde and native strict fixtures.
    pub fn authored_default(extrusion_depth:f64)->Self{
        Self{depth:1f64.min(extrusion_depth*0.5),smooth:true,adaptive:true,
            adaptive_transition:Some(AdaptiveTransition::Regularized),..Self::default()}
    }
    pub fn regularized_transition(&self)->bool{self.adaptive&&self.adaptive_transition==Some(AdaptiveTransition::Regularized)}
    pub fn validate(&self, depth: f64) -> Result<()> {
        if self.adaptive_transition.is_some()&&!self.adaptive{return Err(fail("Adaptive transition requires adaptive inward bevel"));}
        if !self.width.is_finite()
            || !(0.01..=100.).contains(&self.width)
            || !self.depth.is_finite()
            || self.depth < 0.01
            || self.depth > depth * 0.5
            || !(1..=16).contains(&self.segments)
            || self
                .controls
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || (0..2).any(|i| self.controls[0][i] > self.controls[1][i])
        {
            return Err(fail(
                "Bevel needs width 0.01–100 px, depth up to half extrusion, 1–16 segments, and monotone profile controls in 0–1",
            ));
        }
        Ok(())
    }
    pub fn sample(&self, t: f64) -> [f64; 2] {
        let u = 1. - t;
        std::array::from_fn(|i| {
            3. * u * u * t * self.controls[0][i] + 3. * u * t * t * self.controls[1][i] + t * t * t
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Front,
    Back,
    Side,
    Bevel,
}
impl Region {
    pub fn index(self) -> usize {
        match self {
            Self::Front => 0,
            Self::Back => 1,
            Self::Side => 2,
            Self::Bevel => 3,
        }
    }
}
fn fail(message: &str) -> crate::Error {
    error("TEXT_GEOMETRY_ERROR", "extrusion", message)
}
/// Measured effective perpendicular width in original text source pixels.
/// Not a requested value and not a screen-space approximation. A local miter
/// or narrow feature can limit only some vertices; report the actual range.
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="camelCase")]
pub struct BevelReport {
    pub requested_width_px:f64,pub minimum_width_px:f64,pub maximum_width_px:f64,
    pub mean_width_px:f64,pub limited_vertices:usize,pub contour_vertices:usize,
    /// Only explicit regularized requests carry this result; legacy reports remain exact.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub transition_outcome:Option<TransitionOutcome>,
}
impl BevelReport{
    pub(crate) fn new(requested:f64)->Self{Self{requested_width_px:requested,minimum_width_px:requested,maximum_width_px:0.,mean_width_px:0.,limited_vertices:0,contour_vertices:0,transition_outcome:None}}
    pub(crate) fn observe(&mut self,a:f64,b:f64){let old=self.contour_vertices;self.contour_vertices+=1;self.minimum_width_px=self.minimum_width_px.min(a.min(b));self.maximum_width_px=self.maximum_width_px.max(a.max(b));self.mean_width_px=(self.mean_width_px*old as f64+(a+b)*0.5)/self.contour_vertices as f64;if a.min(b)<self.requested_width_px-1e-5{self.limited_vertices+=1;}}
    pub(crate) fn merge(&mut self,other:Self){let count=self.contour_vertices+other.contour_vertices;if count==0{return;}self.mean_width_px=(self.mean_width_px*self.contour_vertices as f64+other.mean_width_px*other.contour_vertices as f64)/count as f64;self.contour_vertices=count;self.limited_vertices+=other.limited_vertices;self.minimum_width_px=self.minimum_width_px.min(other.minimum_width_px);self.maximum_width_px=self.maximum_width_px.max(other.maximum_width_px);}
}
pub struct Geometry {
    pub mesh: MeshGeometry,
    pub side_start: usize,
    pub regions: Vec<Region>,
    corner_uvs: OnceLock<Arc<crate::media::CornerUvs>>,
    /// Optional analytic bevel normals, aligned to all emitted faces.
    pub profile_normals: Option<Vec<[[f64; 3]; 3]>>,
    pub bevel_report: Option<BevelReport>,
}
type Cache = Mutex<Vec<(Vec<u8>, Vec<u8>, Arc<Geometry>)>>;
static CACHE: OnceLock<Cache> = OnceLock::new();
pub fn purge() {
    if let Some(c) = CACHE.get() {
        c.lock().unwrap().clear();
    }
}
pub fn set(doc: &Document, id: &str, mut value: Option<Extrusion>) -> Result<Document> {
    let mut next = doc.clone();
    if value.is_some() {
        next = crate::scene3d::toggle(&next, &[id.into()], true)?;
    }
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| fail("Text layer not found"))?;
    // A newly enabled adaptive bevel defaults to the improved certified
    // profile. Editing an existing legacy adaptive bevel does not migrate it.
    // An API artist may explicitly request Legacy. Older explicit strict
    // (adaptive=false) requests are not silently converted.
    if let Some(b)=value.as_mut().and_then(|v|v.bevel.as_mut()){
        if b.adaptive&&b.adaptive_transition.is_none(){
            let old=layer.extrusion.as_ref().and_then(|v|v.bevel.as_ref()).filter(|x|x.adaptive);
            if let Some(old)=old{b.adaptive_transition=old.adaptive_transition;}else{b.adaptive_transition=Some(AdaptiveTransition::Regularized);}
        }
    }
    let beveled = value.as_ref().is_some_and(|v| v.bevel.is_some());
    let smooth = value.as_ref().and_then(|v|v.bevel.as_ref()).is_some_and(|b|b.smooth);
    let adaptive = value.as_ref().and_then(|v|v.bevel.as_ref()).is_some_and(|b|b.adaptive);
    let transition=value.as_ref().and_then(|v|v.bevel.as_ref()).is_some_and(|b|b.adaptive_transition.is_some());
    layer.extrusion = value;
    if beveled {
        crate::editor::feature(&mut next, "text-bevel.v1");
    }
    if smooth { crate::editor::feature(&mut next,"text-bevel-smooth.v1"); }
    if adaptive {crate::editor::feature(&mut next,"text-bevel-adaptive.v1");}
    if transition {crate::editor::feature(&mut next,TRANSITION_FEATURE);}
    crate::editor::feature(&mut next, "text-extrusion.v1");
    next.validate()?;
    // A bad/missing outline is rejected before the artist commits extrusion.
    if let Some(layer) = next
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id && l.extrusion.is_some())
    {
        geometry(&next, layer)?;
    }
    Ok(next)
}
pub fn validate_layer(doc: &Document, layer: &Layer) -> Result<()> {
    if let Some(e) = &layer.extrusion {
        e.validate()?;
        let library = materials::list(doc);
        if e.materials
            .iter()
            .flatten()
            .any(|id| !library.contains_key(id))
        {
            return Err(fail(
                "Missing text material reference; reassign the material before deleting it",
            ));
        }
        if e.bevel.is_some() && !doc.required_features.iter().any(|f| f == "text-bevel.v1") {
            return Err(fail("Bevel requires text-bevel.v1"));
        }
        if e.bevel.as_ref().is_some_and(|b| b.smooth) && !doc.required_features.iter().any(|f| f=="text-bevel-smooth.v1") {
            return Err(fail("Smooth bevel requires text-bevel-smooth.v1"));
        }
        if e.bevel.as_ref().is_some_and(|b|b.adaptive)&&!doc.required_features.iter().any(|f|f=="text-bevel-adaptive.v1"){return Err(fail("Adaptive bevel requires text-bevel-adaptive.v1"));}
        if e.bevel.as_ref().is_some_and(|b|b.adaptive_transition.is_some())&&!doc.required_features.iter().any(|f|f==TRANSITION_FEATURE){return Err(fail("Explicit adaptive transition requires text-bevel-transition.v1"));}
        if layer.shape.is_some()
            || !layer.masks.is_empty()
            || layer
                .effects
                .iter()
                .any(|e| e.enabled && crate::effects::spatial(e))
        {
            return Err(fail(
                "Extruded text does not yet support masks or spatial effects; pre-compose it first",
            ));
        }
        if layer.scene_3d && (!layer.spatial_coordinates || layer.object_transform.is_none()) {
            return Err(fail("Extruded text requires spatial 3D transforms"));
        }
        let item = layer
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id));
        if !doc
            .required_features
            .iter()
            .any(|f| f == "text-extrusion.v1")
            || item.is_none_or(|a| a.kind != "text")
            || layer.camera.is_some()
        {
            return Err(fail(
                "Extrusion requires a text source and text-extrusion.v1",
            ));
        }
        // Stroke expansion/union is a separate geometry operation, not silently ignored.
        if layer
            .source
            .as_ref()
            .and_then(|id| crate::text::source(doc, id))
            .is_some_and(|t| t.stroke_width > 0.)
        {
            return Err(fail(
                "Extruded text currently requires zero text stroke width",
            ));
        }
    }
    Ok(())
}
pub fn geometry(doc: &Document, layer: &Layer) -> Result<Arc<Geometry>> {
    let e = layer
        .extrusion
        .as_ref()
        .ok_or_else(|| fail("Extrusion not enabled"))?;
    let item = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .ok_or_else(|| fail("Text source missing"))?;
    let path = item
        .path
        .as_ref()
        .ok_or_else(|| fail("Portable text outline missing"))?;
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| fail("Cannot read portable text outline"))?;
    let mut bytes = Vec::new();
    file.take(2_097_153)
        .read_to_end(&mut bytes)
        .map_err(|_| fail("Cannot read portable text outline"))?;
    if bytes.len() > 2_097_152 {
        return Err(fail("Text outline exceeds 2 MiB geometry limit"));
    }
    let key =
        serde_json::to_vec(&(e.depth, &e.bevel)).map_err(|_| fail("Invalid geometry settings"))?;
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, _, g)) = cache
        .lock()
        .unwrap()
        .iter()
        .find(|(b, d, _)| b == &bytes && d == &key)
    {
        return Ok(g.clone());
    }
    let g = Arc::new(from_svg_settings(&bytes, e)?);
    let mut guard = cache.lock().unwrap();
    // Keep enough entries for parallel viewer/render requests. A four-entry
    // cache was small enough for another text test to evict a still-live
    // geometry between two reads, defeating pointer reuse and causing avoidable
    // rebuilds during scrubbing.
    if guard.len() >= 32 {
        guard.remove(0);
    }
    guard.push((bytes, key, g.clone()));
    Ok(g)
}
type Point = [f64; 2];
fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
fn flatten(p: [Point; 4], out: &mut Vec<Point>, level: u32) -> Result<()> {
    if out.len() >= 2048 {
        return Err(fail("Outline exceeds 2048 flattened points per path"));
    }
    let distance = |q: Point| {
        let dx = p[3][0] - p[0][0];
        let dy = p[3][1] - p[0][1];
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 {
            ((q[0] - p[0][0]).powi(2) + (q[1] - p[0][1]).powi(2)).sqrt()
        } else {
            ((q[0] - p[0][0]) * dy - (q[1] - p[0][1]) * dx).abs() / len
        }
    };
    let length = |a: Point, b: Point| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let excess = length(p[0], p[1]) + length(p[1], p[2]) + length(p[2], p[3]) - length(p[0], p[3]);
    if distance(p[1]).max(distance(p[2])) <= 0.2 && excess <= 0.2 {
        out.push(p[3]);
        return Ok(());
    }
    if level >= 16 {
        return Err(fail("Outline curve exceeds refinement limit"));
    }
    let a = midpoint(p[0], p[1]);
    let b = midpoint(p[1], p[2]);
    let c = midpoint(p[2], p[3]);
    let d = midpoint(a, b);
    let e = midpoint(b, c);
    let m = midpoint(d, e);
    flatten([p[0], a, d, m], out, level + 1)?;
    flatten([m, e, c, p[3]], out, level + 1)
}
fn contours(path: &resvg::tiny_skia::Path) -> Result<Vec<Vec<Point>>> {
    use resvg::tiny_skia::PathSegment::*;
    let mut result = vec![];
    let mut points = vec![];
    let mut last = [0.; 2];
    let point = |p: resvg::tiny_skia::Point| [p.x as f64, p.y as f64];
    for segment in path.segments() {
        match segment {
            MoveTo(p) => {
                if points.len() > 2 {
                    result.push(std::mem::take(&mut points));
                } else {
                    points.clear();
                }
                last = point(p);
                points.push(last);
            }
            LineTo(p) => {
                last = point(p);
                points.push(last);
            }
            QuadTo(c, p) => {
                let c = point(c);
                let p = point(p);
                flatten(
                    [
                        last,
                        std::array::from_fn(|i| last[i] + (c[i] - last[i]) * 2. / 3.),
                        std::array::from_fn(|i| p[i] + (c[i] - p[i]) * 2. / 3.),
                        p,
                    ],
                    &mut points,
                    0,
                )?;
                last = p;
            }
            CubicTo(a, b, p) => {
                let p = point(p);
                flatten([last, point(a), point(b), p], &mut points, 0)?;
                last = p;
            }
            Close => {
                if points.len() > 2 {
                    result.push(std::mem::take(&mut points));
                }
            }
        }
        if points.len() > 2048 {
            return Err(fail("Too many outline points"));
        }
    }
    if points.len() > 2 {
        result.push(points);
    }
    if result.iter().map(Vec::len).sum::<usize>() > 2048 {
        return Err(fail("Too many outline points"));
    }
    Ok(result)
}
fn triangle(mesh: &mut MeshGeometry, p: [[f64; 3]; 3]) -> Result<()> {
    if mesh.1.len() >= 65536 {
        return Err(fail("Text exceeds 65536 triangles"));
    }
    let a: [f64; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
    let b: [f64; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    if cross.iter().map(|v| v * v).sum::<f64>() < 1e-16 {
        return Ok(());
    }
    let i = mesh.0.len();
    mesh.0.extend(p.map(|v| v.map(|x| x as f32)));
    mesh.1.push([i, i + 1, i + 2]);
    Ok(())
}
/// Horizontal monotone slabs with nonzero/even-odd winding preserve glyph counters.
/// No triangulation inferred from a raster or from the rendered acceptance fixture.
fn tessellate(
    contours: &[Vec<Point>],
    evenodd: bool,
    depth: f64,
    caps: &mut MeshGeometry,
    sides: &mut MeshGeometry,
) -> Result<()> {
    let mut edges = vec![];
    let mut ys = vec![];
    for contour in contours {
        for (a, b) in contour
            .iter()
            .zip(contour.iter().cycle().skip(1))
            .take(contour.len())
        {
            if a == b {
                continue;
            }
            edges.push([*a, *b]);
            ys.extend([a[1], b[1]]);
        }
    }
    // Orient side walls away from filled space, including same-winding even-odd holes.
    let inside = |p: Point| {
        let mut winding = 0i32;
        for e in &edges {
            if e[0][1].min(e[1][1]) <= p[1] && p[1] < e[0][1].max(e[1][1]) {
                let x = e[0][0] + (p[1] - e[0][1]) * (e[1][0] - e[0][0]) / (e[1][1] - e[0][1]);
                if x > p[0] {
                    winding += if e[1][1] > e[0][1] { 1 } else { -1 };
                }
            }
        }
        if evenodd {
            winding % 2 != 0
        } else {
            winding != 0
        }
    };
    for [a, b] in &edges {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let mid = midpoint(*a, *b);
        let offset = [-d[1] / len * 0.0001, d[0] / len * 0.0001];
        let left = inside([mid[0] + offset[0], mid[1] + offset[1]]);
        let right = inside([mid[0] - offset[0], mid[1] - offset[1]]);
        if left == right {
            continue;
        }
        let top = |p: Point, z: f64| [p[0], p[1], z];
        for mut face in [
            [top(*a, 0.), top(*b, 0.), top(*b, -depth)],
            [top(*a, 0.), top(*b, -depth), top(*a, -depth)],
        ] {
            if left {
                face.swap(1, 2);
            }
            triangle(sides, face)?;
        }
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
    for pair in ys.windows(2) {
        let (lo, hi) = (pair[0], pair[1]);
        let mid = (lo + hi) * 0.5;
        let x = |e: &[Point; 2], y: f64| {
            e[0][0] + (y - e[0][1]) * (e[1][0] - e[0][0]) / (e[1][1] - e[0][1])
        };
        let mut active: Vec<_> = edges
            .iter()
            .filter(|e| e[0][1].min(e[1][1]) < mid && mid < e[0][1].max(e[1][1]))
            .collect();
        active.sort_by(|a, b| x(a, mid).total_cmp(&x(b, mid)));
        let mut winding = 0i32;
        let mut left = None;
        for e in active {
            let was = if evenodd {
                winding % 2 != 0
            } else {
                winding != 0
            };
            winding += if e[1][1] > e[0][1] { 1 } else { -1 };
            let inside = if evenodd {
                winding % 2 != 0
            } else {
                winding != 0
            };
            if !was && inside {
                left = Some(e);
            }
            if was && !inside {
                if let Some(a) = left.take() {
                    let points = [
                        [x(a, lo), lo, 0.],
                        [x(e, lo), lo, 0.],
                        [x(e, hi), hi, 0.],
                        [x(a, hi), hi, 0.],
                    ];
                    // Crossing edges inside a slab require a general polygon boolean solver.
                    if points[0][0] > points[1][0] + 1e-6 || points[3][0] > points[2][0] + 1e-6 {
                        return Err(fail("Self-intersecting text outline unsupported"));
                    }
                    for f in [[0, 1, 2], [0, 2, 3]] {
                        triangle(caps, f.map(|i| points[i]))?;
                        triangle(
                            caps,
                            [f[2], f[1], f[0]].map(|i| [points[i][0], points[i][1], -depth]),
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}
pub fn from_svg(bytes: &[u8], depth: f64) -> Result<Geometry> {
    from_svg_settings(
        bytes,
        &Extrusion {
            depth,
            ..Default::default()
        },
    )
}
pub fn from_svg_settings(bytes:&[u8],settings:&Extrusion)->Result<Geometry>{
    settings.validate()?;
    if settings.bevel.as_ref().is_some_and(Bevel::regularized_transition){
        match build_svg_settings(bytes,settings){
            Ok(g)=>Ok(g),
            Err(_)=>{
                // Entire glyph path tessellation / geometry budget can reject a
                // different regularized inset even after ring certification.
                // Retry the exact native legacy route with fresh buffers only;
                // if that also fails, propagate the actual safety refusal.
                let mut legacy=settings.clone();legacy.bevel.as_mut().unwrap().adaptive_transition=None;
                let mut g=build_svg_settings(bytes,&legacy)?;
                if let Some(r)=&mut g.bevel_report{r.transition_outcome=Some(TransitionOutcome::LegacyFallback);}
                Ok(g)
            }
        }
    }else{build_svg_settings(bytes,settings)}
}
fn build_svg_settings(bytes:&[u8],settings:&Extrusion)->Result<Geometry>{
    settings.validate()?;
    if bytes.len() > 2_097_152 {
        return Err(fail("Text outline exceeds 2 MiB"));
    }
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data_nested(bytes, &options)
        .map_err(|_| fail("Invalid portable text outline"))?;
    let mut caps = (vec![], vec![]);
    let mut sides = (vec![], vec![]);
    let mut bevels = (vec![], vec![]);
    let mut bevel_normals = vec![];
    let mut bevel_report=None;
    fn walk(
        group: &resvg::usvg::Group,
        settings: &Extrusion,
        caps: &mut MeshGeometry,
        sides: &mut MeshGeometry,
        bevels: &mut MeshGeometry,
        bevel_normals: &mut Vec<[[f64;3];3]>,
        bevel_report:&mut Option<BevelReport>,
    ) -> Result<()> {
        for node in group.children() {
            match node {
                resvg::usvg::Node::Group(g) => walk(g, settings, caps, sides, bevels,bevel_normals,bevel_report)?,
                resvg::usvg::Node::Path(p) => {
                    if let Some(fill) = p.fill() {
                        let path = p
                            .data()
                            .clone()
                            .transform(p.abs_transform())
                            .ok_or_else(|| fail("Invalid outline transform"))?;
                        let contours = contours(&path)?;
                        if let Some(bevel) = &settings.bevel {
                            bevel::build(
                                &contours,
                                fill.rule() == resvg::usvg::FillRule::EvenOdd,
                                settings.depth,
                                bevel,
                                caps,
                                sides,
                                bevels,
                                bevel_normals,
                                bevel_report,
                            )?;
                        } else {
                            tessellate(
                                &contours,
                                fill.rule() == resvg::usvg::FillRule::EvenOdd,
                                settings.depth,
                                caps,
                                sides,
                            )?;
                        }
                    }
                }
                _ => {
                    return Err(fail(
                        "Extrusion requires outlined paths, not image or live SVG text nodes",
                    ));
                }
            }
        }
        Ok(())
    }
    walk(tree.root(), settings, &mut caps, &mut sides, &mut bevels, &mut bevel_normals,&mut bevel_report)?;
    if caps.1.len() + sides.1.len() + bevels.1.len() > 65536 {
        return Err(fail("Text exceeds 65536 triangles"));
    }
    let mut regions: Vec<_> = caps
        .1
        .iter()
        .map(|f| {
            if caps.0[f[0]][2] == 0. {
                Region::Front
            } else {
                Region::Back
            }
        })
        .collect();
    regions.extend(vec![Region::Side; sides.1.len()]);
    regions.extend(vec![Region::Bevel; bevels.1.len()]);
    let side_start = caps.1.len();
    let offset = caps.0.len();
    caps.0.extend(sides.0);
    caps.1
        .extend(sides.1.into_iter().map(|f| f.map(|i| i + offset)));
    let offset = caps.0.len();
    caps.0.extend(bevels.0);
    caps.1
        .extend(bevels.1.into_iter().map(|f| f.map(|i| i + offset)));
    let profile_normals=if settings.bevel.as_ref().is_some_and(|b|b.smooth) {
        let nflat=regions.iter().position(|r|*r==Region::Bevel).unwrap_or(regions.len());
        assert_eq!(bevel_normals.len(),caps.1.len()-nflat);
        let mut normals:Vec<_>=caps.1[..nflat].iter().map(|f|{
            let v=f.map(|i|caps.0[i].map(f64::from));
            let a:[f64;3]=std::array::from_fn(|i|v[1][i]-v[0][i]);
            let b:[f64;3]=std::array::from_fn(|i|v[2][i]-v[0][i]);
            [[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];3]
        }).collect();
        normals.extend(bevel_normals);
        Some(normals)
    }else{None};
    Ok(Geometry {
        mesh: caps,
        side_start,
        regions,
        corner_uvs: OnceLock::new(),
        profile_normals,
        bevel_report,
    })
}

/// Font fill drives front material unless the artist enables a material override.
pub fn surfaces(doc: &Document, layer: &Layer) -> ([crate::lighting::Surface; 4], f64) {
    let text = layer
        .source
        .as_ref()
        .and_then(|id| crate::text::source(doc, id))
        .unwrap_or_default();
    if crate::scene_render_settings::layout_active(doc) && crate::scene_render_settings::layout_geometry(doc,layer) {
        return (std::array::from_fn(|_|crate::lighting::layout_surface(None)),text.color[3] as f64/255.);
    }
    let linear = |byte: u8| {
        let v = byte as f64 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let front = crate::lighting::surface(doc, &layer.id)
        .filter(|s| s.enabled)
        .unwrap_or_else(|| crate::lighting::Surface {
            color: std::array::from_fn(|i| linear(text.color[i])),
            ..Default::default()
        });
    let side = crate::lighting::Surface {
        color: layer.extrusion.as_ref().unwrap().side_color,
        ..front.clone()
    };
    let mut surfaces = [front.clone(), front, side.clone(), side];
    let library = materials::list(doc);
    for (i, id) in layer
        .extrusion
        .as_ref()
        .unwrap()
        .materials
        .iter()
        .enumerate()
    {
        if let Some(material) = id.as_ref().and_then(|id| library.get(id)) {
            surfaces[i] = material
                .resolved(doc)
                .unwrap_or_else(|_| material.surface.clone());
        }
    }
    (surfaces, text.color[3] as f64 / 255.)
}

/// Stable source-space UVs for derived editable text geometry. Front/back
/// share planar letter-space mapping; sides/bevels use dominant-axis projection
/// from the native triangle normal. No baked mesh asset or font conversion is
/// needed; changing the editable source regenerates both geometry and UVs.
pub fn texture_coordinates(doc: &Document, layer: &Layer) -> Result<Arc<crate::media::CornerUvs>> {
    let g = geometry(doc, layer)?;
    Ok(g.corner_uvs
        .get_or_init(|| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for v in &g.mesh.0 {
                for i in 0..3 {
                    lo[i] = lo[i].min(v[i] as f64);
                    hi[i] = hi[i].max(v[i] as f64);
                }
            }
            let extent: [f64; 3] = std::array::from_fn(|i| (hi[i] - lo[i]).max(1e-9));
            let result = g
                .mesh
                .1
                .iter()
                .enumerate()
                .map(|(i, face)| {
                    let points = face.map(|j| g.mesh.0[j].map(f64::from));
                    let edge1: [f64; 3] = std::array::from_fn(|k| points[1][k] - points[0][k]);
                    let edge2: [f64; 3] = std::array::from_fn(|k| points[2][k] - points[0][k]);
                    let normal = [
                        edge1[1] * edge2[2] - edge1[2] * edge2[1],
                        edge1[2] * edge2[0] - edge1[0] * edge2[2],
                        edge1[0] * edge2[1] - edge1[1] * edge2[0],
                    ];
                    let drop_axis = match g.regions[i] {
                        Region::Front | Region::Back => 2,
                        _ => (0..3)
                            .max_by(|a, b| normal[*a].abs().total_cmp(&normal[*b].abs()))
                            .unwrap(),
                    };
                    let axes = match drop_axis {
                        0 => [1, 2],
                        1 => [0, 2],
                        _ => [0, 1],
                    };
                    Some(points.map(|p| {
                        [
                            (p[axes[0]] - lo[axes[0]]) / extent[axes[0]],
                            1. - (p[axes[1]] - lo[axes[1]]) / extent[axes[1]],
                        ]
                    }))
                })
                .collect::<Vec<_>>();
            Arc::new(result)
        })
        .clone())
}
