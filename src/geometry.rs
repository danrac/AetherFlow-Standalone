//! Native geometry recipes live on project mesh items. Graph and timeline
//! instances both refer to that item. Only immutable evaluated data is cached.
use crate::{
    document::{Document, Key, PathGeometryV1, ProjectItem, Time, Track},
    error,
    media::{CornerUvs, MeshGeometry},
    procedural_geometry::{self as kernel, Region},
    Result,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
pub const FEATURE: &str = "procedural-geometry.v1";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub enum Geometry {
    WaterSurface(crate::water_surface::Recipe),
    VolumeToMesh(crate::volume_to_mesh::Recipe),
    ProfileCollection(crate::profile_collection::Recipe),
    Boolean(crate::boolean_geometry::Recipe),
    Solid(crate::profile_solid::Solid),
    Shape(Profile),
    Deform(crate::deformation::Stack),
    StoneModifiers(crate::stone_modifiers::Stack),
    MeshModifiers(crate::mesh_modifiers::Stack),
    CellTerraces(crate::cell_terraces::Recipe),
    Remesh(crate::remesh_geometry::Recipe),
    Cube {
        source: String,
        steps: Vec<crate::quad_model::Step>,
    },
}
impl Geometry {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::WaterSurface(r)=>r.validate().map_err(invalid),
            Self::VolumeToMesh(r)=>r.validate().map_err(|e|invalid(&e)),
            Self::ProfileCollection(s)=>s.validate(),
            Self::Boolean(s)=>s.validate(),
            Self::Solid(s) => s.validate(),
            Self::Shape(p) => p.validate(),
            Self::Deform(s) => s.validate(),
            Self::StoneModifiers(s)=>s.validate(),
            Self::MeshModifiers(s)=>s.validate(),
            Self::CellTerraces(s)=>s.validate(),
            Self::Remesh(s)=>s.validate(),
            Self::Cube { steps, .. } => crate::quad_model::validate(steps),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Profile {
    pub shape: String,
    pub modifiers: Vec<Modifier>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields, rename_all = "camelCase")]
pub enum Modifier {
    Extrude {
        depth: f64,
        animation: Option<Track>,
        side_tint: [f64; 3],
    },
}
pub(crate) fn invalid(reason: &str) -> crate::Error {
    error("INVALID_GEOMETRY", "geometry", reason)
}
fn depth_ok(v: f64) -> bool {
    (0.1..=1000.).contains(&v)
}
impl Profile {
    pub fn extrusion(shape: String, depth: f64) -> Self {
        Self {
            shape,
            modifiers: vec![Modifier::Extrude {
                depth,
                animation: None,
                side_tint: [1.; 3],
            }],
        }
    }
    pub fn validate(&self) -> Result<()> {
        let [Modifier::Extrude {
            depth,
            animation,
            side_tint,
        }] = self.modifiers.as_slice()
        else {
            return Err(invalid("Expected one Extrude operation"));
        };
        if !depth_ok(*depth) || side_tint.iter().any(|x| !(0.0..=1.).contains(x)) {
            return Err(invalid("Invalid depth or side tint"));
        }
        if let Some(t) = animation {
            if t.property != "depth"
                || t.interpolation != "linear"
                || t.keys.is_empty()
                || t.keys.len() > 256
            {
                return Err(invalid("Expected 1–256 linear depth keys"));
            }
            for (i, k) in t.keys.iter().enumerate() {
                if k.time.num < 0
                    || Time::new(k.time.num, k.time.den)? != k.time
                    || k.time.seconds() > 86400.
                    || k.tangents.is_some()
                    || !k.value.as_f64().is_some_and(depth_ok)
                    || i > 0 && !t.keys[i - 1].time.compare(k.time).is_lt()
                {
                    return Err(invalid("Invalid depth key"));
                }
            }
        }
        Ok(())
    }
    pub fn depth_at(&self, time: Time) -> Result<f64> {
        self.validate()?;
        let Modifier::Extrude {
            depth, animation, ..
        } = &self.modifiers[0];
        match animation {
            None => Ok(*depth),
            Some(t) => crate::evaluate::sample(t, time)?
                .as_f64()
                .filter(|v| depth_ok(*v))
                .ok_or_else(|| invalid("Invalid sampled depth")),
        }
    }
    pub fn edit_depth(&mut self, time: Time, value: f64, key: bool) -> Result<()> {
        if !depth_ok(value) {
            return Err(invalid("Depth must be 0.1–1000 px"));
        }
        let mut next = self.clone();
        let [Modifier::Extrude {
            depth, animation, ..
        }] = next.modifiers.as_mut_slice()
        else {
            return Err(invalid("Expected Extrude"));
        };
        if !key && animation.is_none() {
            *depth = value
        } else {
            let track = animation.get_or_insert_with(|| Track {
                property: "depth".into(),
                interpolation: "linear".into(),
                keys: vec![],
            });
            let k = Key {
                time,
                value: serde_json::json!(value),
                tangents: None,
            };
            match track.keys.binary_search_by(|k| k.time.compare(time)) {
                Ok(i) => track.keys[i] = k,
                Err(i) => track.keys.insert(i, k),
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}
pub struct Evaluated {
    pub lineage: Vec<crate::quad_model::Lineage>,
    pub mesh: Arc<MeshGeometry>,
    pub uvs: Arc<CornerUvs>,
    pub regions: Vec<Region>,
    pub normals: Vec<[[f64; 3]; 3]>,
    pub side_tint: [f64; 3],
    pub center: [f64; 2],
}
#[derive(PartialEq)]
struct CacheKey {
    profile: PathGeometryV1,
    depth: f64,
    tint: [f64; 3],
    center: [f64; 2],
    time: Option<Time>,
}
type Cache = Mutex<Vec<(CacheKey, Arc<Evaluated>)>>;
static CACHE: OnceLock<Cache> = OnceLock::new();
pub(crate) fn uses_rectilinear_boolean(g:&Geometry)->bool{
    match g {
        Geometry::Boolean(r)=>r.settings.rectilinear||(r.settings.manifold&&std::iter::once(&r.a).chain(std::iter::once(&r.b)).chain(&r.extras).any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_rectilinear_boolean(g)))),
        Geometry::MeshModifiers(r)=>uses_rectilinear_boolean(&r.source),
        Geometry::Remesh(r)=>uses_rectilinear_boolean(&r.source),
        Geometry::Deform(r)=>matches!(&r.source,crate::deformation::Source::Recipe{geometry} if uses_rectilinear_boolean(geometry)),
        _=>false,
    }
}
pub(crate) fn uses_manifold_boolean(g:&Geometry)->bool{
    match g{
        Geometry::Boolean(r)=>r.settings.manifold||std::iter::once(&r.a).chain(std::iter::once(&r.b)).chain(&r.extras).any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_manifold_boolean(g))),
        Geometry::MeshModifiers(r)=>uses_manifold_boolean(&r.source),
        Geometry::Remesh(r)=>uses_manifold_boolean(&r.source),
        Geometry::Deform(r)=>matches!(&r.source,crate::deformation::Source::Recipe{geometry} if uses_manifold_boolean(geometry)),
        _=>false,
    }
}
pub(crate) fn uses_boolean(g:&Geometry)->bool{
    match g{
        Geometry::MeshModifiers(s)=>uses_boolean(&s.source),
        Geometry::Boolean(_)=>true,
        Geometry::Remesh(r)=>uses_boolean(&r.source),
        Geometry::Deform(s)=>match &s.source{crate::deformation::Source::Recipe{geometry}=>uses_boolean(geometry),_=>false},
        _=>false,
    }
}
/// The same native cubic profile contract is shared by Shape and live
/// Curve3D sources. A Curve3D owns local coordinates already, so its virtual
/// profile center is exactly zero (not a bounds-dependent recenter).
pub(crate) struct ResolvedProfile<'a>{
    pub path:std::borrow::Cow<'a,PathGeometryV1>,
    pub size:[f64;2],
}
pub(crate) fn resolve_profile<'a>(doc:&'a Document,id:&str,time:Time)->Result<ResolvedProfile<'a>>{
    if let Some(shape)=doc.assets.iter().find(|a|a.id==id&&a.kind=="shape"){
        let path=shape.path_geometry.as_ref().ok_or_else(||invalid("Profile needs one editable cubic contour"))?;
        return Ok(ResolvedProfile{path:std::borrow::Cow::Borrowed(path),size:shape.size});
    }
    if crate::curve3d::profile_source(doc,id){
        return Ok(ResolvedProfile{path:std::borrow::Cow::Owned(crate::curve3d::profile_at(doc,id,time)?),size:[0.;2]});
    }
    Err(invalid("Link an existing Shape or certified closed Curve3D profile"))
}
pub(crate) fn uses_custom_bevel_profile(g:&Geometry)->bool{
    match g{
        Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,crate::mesh_modifiers::Operation::Bevel{step}if step.bevel_profile().is_some()))||uses_custom_bevel_profile(&s.source),
        Geometry::Cube{steps,..}=>steps.iter().any(|s|crate::quad_model::bevel_profile(s).is_some()),
        Geometry::StoneModifiers(s)=>s.has_custom_bevel_profile(),
        Geometry::ProfileCollection(r)=>matches!(&r.operation,crate::profile_collection::Operation::Stone{steps,..} if steps.iter().any(|s|s.bevel_profile().is_some())),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_custom_bevel_profile(geometry)),
        Geometry::Remesh(r)=>uses_custom_bevel_profile(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_custom_bevel_profile(g))),
        _=>false,
    }
}
pub(crate) fn uses_decorative_bevel_profile(doc:&Document,g:&Geometry)->bool{
    let sample=|id:&str,segments:u8|crate::stone_modifiers::sample_bevel_profile(doc,id,segments).is_ok_and(|s|s.requires_local);
    let stone=|s:&crate::stone_modifiers::Step|matches!(s,crate::stone_modifiers::Step::EdgeBevel{profile:Some(id),segments,..} if sample(id,*segments));
    match g{
        Geometry::Cube{steps,..}=>steps.iter().any(|s|matches!(&s.op,crate::quad_model::Operation::SegmentedBevel{profile:Some(id),segments,..}if sample(id,*segments))),
        Geometry::StoneModifiers(s)=>s.steps.iter().any(stone),
        Geometry::ProfileCollection(r)=>matches!(&r.operation,crate::profile_collection::Operation::Stone{steps,..}if steps.iter().any(stone)),
        Geometry::MeshModifiers(s)=>s.steps.iter().any(|op|matches!(op,crate::mesh_modifiers::Operation::Bevel{step}if stone(step)))||uses_decorative_bevel_profile(doc,&s.source),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_decorative_bevel_profile(doc,geometry)),
        Geometry::Remesh(r)=>uses_decorative_bevel_profile(doc,&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_decorative_bevel_profile(doc,g))),
        _=>false,
    }
}
pub(crate) fn uses_fill_profile(g:&Geometry)->bool{
    match g{
        Geometry::MeshModifiers(s)=>uses_fill_profile(&s.source),
        Geometry::ProfileCollection(s)=>matches!(s.operation,crate::profile_collection::Operation::Fill),
        Geometry::Solid(s)=>matches!(s.form,crate::profile_solid::Form::Fill),
        Geometry::Deform(s)=>match &s.source{crate::deformation::Source::Recipe{geometry}=>uses_fill_profile(geometry),_=>false},
        Geometry::Remesh(r)=>uses_fill_profile(&r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_fill_profile(g))),
        _=>false,
    }
}
pub(crate) fn uses_curve_profile(doc:&Document,g:&Geometry)->bool{
    match g {
        Geometry::MeshModifiers(s)=>uses_curve_profile(doc,&s.source),
        Geometry::ProfileCollection(s)=>s.members.iter().any(|m|crate::curve3d::profile_source(doc,&m.source)),
        Geometry::Shape(p)=>crate::curve3d::profile_source(doc,&p.shape),
        Geometry::Solid(s)=>crate::curve3d::profile_source(doc,&s.shape),
        Geometry::StoneModifiers(s)=>matches!(&s.source,crate::stone_modifiers::Source::Profile{shape,..} if crate::curve3d::profile_source(doc,shape)),
        Geometry::Deform(s)=>match &s.source{crate::deformation::Source::Recipe{geometry}=>uses_curve_profile(doc,geometry),_=>false},
        Geometry::Remesh(r)=>uses_curve_profile(doc, &r.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_curve_profile(doc, g))),
        _=>false
    }
}
pub(crate) fn uses_curved_stone(doc:&Document,g:&Geometry)->bool{
    match g{
        Geometry::MeshModifiers(s)=>uses_curved_stone(doc,&s.source),
        Geometry::ProfileCollection(s)=>matches!(s.operation,crate::profile_collection::Operation::Stone{..})&&s.members.iter().any(|m|s.member_recipe(m).is_ok_and(|g|uses_curved_stone(doc,&g))),
        Geometry::StoneModifiers(s)=>crate::stone_modifiers::curved_profile_source(doc,&s.source),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if uses_curved_stone(doc,geometry)),
        Geometry::Remesh(s)=>uses_curved_stone(doc,&s.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if uses_curved_stone(doc,g))),
        _=>false,
    }
}
pub(crate) fn has_stone_profile(g:&Geometry)->bool{
    match g{
        Geometry::MeshModifiers(s)=>has_stone_profile(&s.source),
        Geometry::ProfileCollection(s)=>matches!(s.operation,crate::profile_collection::Operation::Stone{..}),
        Geometry::StoneModifiers(s)=>matches!(&s.source,crate::stone_modifiers::Source::Profile{..}),
        Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry} if has_stone_profile(geometry)),
        Geometry::Remesh(s)=>has_stone_profile(&s.source),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g) if has_stone_profile(g))),
        _=>false
    }
}
pub(crate) fn uses_mesh_modifiers(g:&Geometry)->bool{match g{
 Geometry::MeshModifiers(_)=>true,Geometry::Deform(s)=>matches!(&s.source,crate::deformation::Source::Recipe{geometry}if uses_mesh_modifiers(geometry)),Geometry::Remesh(s)=>uses_mesh_modifiers(&s.source),Geometry::Boolean(s)=>[&s.a,&s.b].into_iter().any(|o|matches!(o,crate::boolean_geometry::Operand::Recipe(g)if uses_mesh_modifiers(g))),_=>false}}
pub fn evaluate(doc: &Document, g: &Geometry, time: Time) -> Result<Arc<Evaluated>> {
    let g = match g {
        Geometry::Cube { source, steps } => {
            let base = doc
                .assets
                .iter()
                .find(|a| {
                    a.id == *source
                        && a.kind == "mesh"
                        && a.primitive
                            .as_ref()
                            .is_some_and(|p| p.kind == "cube" && p.geometry.is_none())
                })
                .ok_or_else(|| invalid("Face operations require a native Cube source"))?;
            let width = base.size[0].min(base.size[1]) * 0.64;
            let section=steps.iter().find_map(|s|match &s.op{crate::quad_model::Operation::SegmentedBevel{profile:Some(p),segments,..}=>Some(crate::stone_modifiers::sample_bevel_profile(doc,p,*segments)),_=>None}).transpose()?;
            type Cubes = Mutex<Vec<(f64, Vec<crate::quad_model::Step>, Option<crate::stone_modifiers::BevelProfileSample>, Arc<Evaluated>)>>;
            static CUBES: OnceLock<Cubes> = OnceLock::new();
            let cache = CUBES.get_or_init(Default::default);
            if let Some((_, _, _, v)) = cache
                .lock()
                .unwrap()
                .iter()
                .find(|(w, s, q, _)| *w == width && s == steps && q==&section)
            {
                return Ok(v.clone());
            }
            let value = Arc::new(crate::quad_model::evaluate_with_section(width, steps, section.as_ref())?);
            let mut cache = cache.lock().unwrap();
            if cache.len() >= 3 {
                cache.remove(0);
            }
            cache.push((width, steps.clone(), section, value.clone()));
            return Ok(value);
        }
        Geometry::WaterSurface(r)=>return crate::water_surface::evaluate(r,time),
        Geometry::VolumeToMesh(r)=>return crate::volume_to_mesh::evaluate(r,time),
        Geometry::ProfileCollection(s)=>return crate::profile_collection::evaluate(doc,s,time),
        Geometry::Boolean(s)=>return crate::boolean_geometry::evaluate(doc,s,time),
        Geometry::Solid(s) => return crate::profile_solid::evaluate(doc, s, time),
        Geometry::Deform(s) => return crate::deformation::evaluate(doc,s,time),
        Geometry::StoneModifiers(s)=>return crate::stone_modifiers::evaluate(doc,s,time),
        Geometry::MeshModifiers(s)=>return crate::mesh_modifiers::evaluate(doc,s,time),
        Geometry::CellTerraces(s)=>return crate::cell_terraces::evaluate(doc,s,time),
        Geometry::Remesh(s)=>return crate::remesh_geometry::evaluate(doc,s,time),
        Geometry::Shape(profile) => profile,
    };
    let depth = g.depth_at(time)?;
    let Modifier::Extrude { side_tint, .. } = g.modifiers[0];
    let resolved=resolve_profile(doc,&g.shape,time)?;
    let profile=resolved.path.as_ref();
    if !profile.closed {return Err(invalid("Extrude requires a closed profile"));}
    let center=[resolved.size[0]*0.5,-resolved.size[1]*0.5];
    let animated = profile
        .geometry_modifiers
        .iter()
        .any(|m| m.enabled && !m.tracks.is_empty());
    let key = CacheKey {
        profile: profile.clone(),
        depth,
        tint: side_tint,
        center,
        time: animated.then_some(time),
    };
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, v)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Ok(v.clone());
    }
    let mut path = crate::shape_contents::evaluated_path_at(profile, time)?
        .filter(|p| p.closed)
        .ok_or_else(|| invalid("Empty or partially trimmed Shape"))?;
    // Native mesh space is Y-up. Convert before computing winding,
    // hard normals and UVs, so asymmetric profiles remain upright.
    for c in &mut path.cubics {
        for p in [&mut c.p0, &mut c.p1, &mut c.p2, &mut c.p3] {
            p[1] = -p[1];
        }
    }
    let m = kernel::extrude(&[path], depth, 0.1).map_err(|e| {
        invalid(&format!(
            "Extrude failed ({e:?}). Use a single simple closed contour without holes."
        ))
    })?;
    let result = Arc::new(Evaluated {
        lineage: vec![],
        mesh: Arc::new((m.vertices, m.faces)),
        uvs: Arc::new(m.uvs.into_iter().map(Some).collect()),
        regions: m.regions,
        normals: m.normals,
        side_tint,
        center,
    });
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 8 {
        cache.remove(0);
    }
    cache.push((key, result.clone()));
    Ok(result)
}
pub fn recipe(item: &ProjectItem) -> Option<&Geometry> {
    item.primitive.as_ref()?.geometry.as_ref()
}
pub fn add(doc: &Document, shape: &str, depth: f64) -> Result<(Document, String)> {
    let g = Geometry::Shape(Profile::extrusion(shape.into(), depth));
    add_recipe(doc, g)
}
pub fn add_recipe(doc: &Document, g: Geometry) -> Result<(Document, String)> {
    evaluate(doc, &g, Time::new(0, 1)?)?;
    let base=match &g{Geometry::Remesh(r)=>r.source.as_ref(),_=>&g};
    let settings = match base {
        Geometry::Cube { source, .. } => doc
            .assets
            .iter()
            .find(|a| &a.id == source)
            .and_then(|a| a.primitive.as_ref())
            .and_then(|p| p.source.clone()),
        _ => None,
    };
    let mut next = doc.clone();
    crate::editor::feature(&mut next, FEATURE);
    if matches!(&g,Geometry::Deform(_)){crate::editor::feature(&mut next,crate::deformation::FEATURE);}
    if matches!(&g,Geometry::Remesh(_)){crate::editor::feature(&mut next,crate::remesh_geometry::FEATURE);}
    crate::primitives::add_source(
        &next,
        crate::primitives::Primitive {
            kind: "geometry".into(),
            version: 1,
            source: settings,
            segments: 32,
            geometry: Some(g),
        },
    )
}
