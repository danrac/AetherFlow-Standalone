//! Versioned, project-owned procedural geometry; no generated OBJ files.
use crate::{
    document::{Document, ProjectItem},
    editor, error,
    media::MeshGeometry,
    session::Command,
    Result,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Primitive {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<crate::geometry::Geometry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceSettings>,
    pub version: u32,
    pub kind: String,
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSettings {
    pub scale: [f64; 3],
    pub color: [f64; 3],
}
impl Default for SourceSettings {
    fn default() -> Self {
        Self {
            scale: [1.; 3],
            color: crate::lighting::Surface::default().color,
        }
    }
}
pub const PLANAR_DECAL_FEATURE: &str = "planar-decal-mesh.v1";
pub fn is_plane(item:&ProjectItem)->bool { item.primitive.as_ref().is_some_and(|p|p.geometry.is_none()&&p.kind=="plane") }
pub fn source_scale(item: &ProjectItem) -> [f64; 3] {
    item.primitive
        .as_ref()
        .and_then(|p| p.source.as_ref())
        .map_or([1.; 3], |s| s.scale)
}
/// Shared geometry edits preserve instance animation. Explicit source-color edits
/// update every referencing material, preserving all non-color material settings.
pub(crate) fn enroll_profile_options(doc:&mut Document,p:&Primitive){
    if p.geometry.is_none()&&p.kind=="plane"{editor::feature(doc,PLANAR_DECAL_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::VolumeToMesh(_))){editor::feature(doc,crate::volume_to_mesh::FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::WaterSurface(_))){editor::feature(doc,crate::water_surface::FEATURE);}
    if !doc.required_features.iter().any(|f|f==crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE)&&p.geometry.as_ref().is_some_and(|g|crate::geometry::uses_decorative_bevel_profile(doc,g)){editor::feature(doc,crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_custom_bevel_profile){editor::feature(doc,crate::stone_modifiers::CUSTOM_BEVEL_PROFILE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::has_stone_profile){editor::feature(doc,crate::stone_modifiers::CURVED_PROFILE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_boolean){editor::feature(doc,crate::boolean_geometry::FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_cut_lip_post){editor::feature(doc,crate::mesh_modifiers::CUT_LIP_POST_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_rectilinear_boolean){editor::feature(doc,crate::boolean_geometry::RECTILINEAR_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_manifold_boolean){editor::feature(doc,crate::boolean_geometry::MANIFOLD_FEATURE);}
    if let Some(crate::geometry::Geometry::Boolean(r))=&p.geometry{if r.settings.manifold{
        // New robust mode may consume actual modeled recipes. Enroll their
        // existing authored feature capabilities; legacy Boolean paths
        // retain their exact prior feature/serialization behavior.
        for operand in std::iter::once(&r.a).chain(std::iter::once(&r.b)).chain(&r.extras){
            if let crate::boolean_geometry::Operand::Recipe(g)=operand{
                let mut inner=p.clone();inner.geometry=Some(g.as_ref().clone());
                enroll_profile_options(doc,&inner);
            }
        }
    }}
    if let Some(crate::geometry::Geometry::ProfileCollection(r))=&p.geometry{
        editor::feature(doc,crate::profile_collection::FEATURE);
        for m in &r.members{if let Ok(g)=r.member_recipe(m){let mut inner=p.clone();inner.geometry=Some(g);enroll_profile_options(doc,&inner);}}
        return;
    }
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_mesh_custom_bevel){editor::feature(doc,crate::mesh_modifiers::BEVEL_CUSTOM_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_fractal){editor::feature(doc,crate::fractal_deform::FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_fractal_high_detail){editor::feature(doc,crate::fractal_deform::HIGH_DETAIL_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_uv_placement){editor::feature(doc,crate::geometry_uv::FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_texture_displace){editor::feature(doc,crate::texture_displace::FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::mesh_modifiers::uses_mesh_bevel){editor::feature(doc,crate::mesh_modifiers::BEVEL_FEATURE);}
    if let Some(crate::geometry::Geometry::MeshModifiers(r))=&p.geometry{
        editor::feature(doc,crate::mesh_modifiers::FEATURE);let mut inner=p.clone();inner.geometry=Some(r.source.as_ref().clone());enroll_profile_options(doc,&inner);return;
    }
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_mesh_modifiers){editor::feature(doc,crate::mesh_modifiers::FEATURE);}
    if let Some(crate::geometry::Geometry::Remesh(r))=&p.geometry{
        editor::feature(doc,crate::remesh_geometry::FEATURE);
        let mut inner=p.clone();inner.geometry=Some(r.source.as_ref().clone());enroll_profile_options(doc,&inner);return;
    }
    if p.geometry.as_ref().is_some_and(|g|crate::geometry::uses_curve_profile(doc,g)){editor::feature(doc,crate::curve3d::PROFILE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::geometry::uses_fill_profile){editor::feature(doc,crate::profile_solid::FILL_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_cap_transforms){editor::feature(doc,crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_cap_flare){editor::feature(doc,crate::quad_model::CAP_FLARE_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_cap_insets){editor::feature(doc,crate::quad_model::INTERACTIVE_INSET_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_ordered_bevel){editor::feature(doc,crate::quad_model::ORDERED_BEVEL_FEATURE);}
    if p.geometry.as_ref().is_some_and(|g|crate::modeling_nodes::uses_local_dihedral_bevel(doc,g)){editor::feature(doc,crate::quad_model::LOCAL_DIHEDRAL_BEVEL_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_local_concave_chamfer){editor::feature(doc,crate::quad_model::LOCAL_CONCAVE_CHAMFER_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_convex_segmented_bevel){editor::feature(doc,crate::quad_model::CONVEX_SEGMENTED_BEVEL_FEATURE);}
    if p.geometry.as_ref().is_some_and(crate::modeling_nodes::uses_stacked_segmented_bevel){editor::feature(doc,crate::quad_model::STACKED_SEGMENTED_BEVEL_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::CellTerraces(_))){editor::feature(doc,crate::cell_terraces::FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::Deform(_))){editor::feature(doc,crate::deformation::FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_segmented_bevel()){editor::feature(doc,crate::stone_modifiers::SEGMENTED_BEVEL_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(_))){editor::feature(doc,crate::stone_modifiers::FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_shoulder()){editor::feature(doc,crate::stone_modifiers::SHOULDER_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_multiple_shoulders()){editor::feature(doc,crate::stone_modifiers::MULTI_SHOULDER_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_facet()){editor::feature(doc,crate::stone_modifiers::FACET_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_planar_fissure()){editor::feature(doc,crate::stone_modifiers::PLANAR_FISSURE_FEATURE);}
    if matches!(&p.geometry,Some(crate::geometry::Geometry::StoneModifiers(s)) if s.has_fissure()){editor::feature(doc,crate::stone_modifiers::FISSURE_FEATURE);}
    if let Some(crate::geometry::Geometry::Solid(s))=&p.geometry{
        if s.metric_uvs{editor::feature(doc,crate::profile_solid::METRIC_UV_FEATURE);}
        if s.edge_relief{editor::feature(doc,crate::profile_solid::EDGE_RELIEF_FEATURE);}
        if s.fine_relief{editor::feature(doc,if matches!(s.form,crate::profile_solid::Form::RoundedBevel{..}){crate::profile_solid::ROUNDED_CAP_FEATURE}else{crate::profile_solid::FINE_RELIEF_FEATURE});}
        if matches!(s.form,crate::profile_solid::Form::RoundedBevel{..}){editor::feature(doc,crate::profile_solid::ROUNDED_BEVEL_FEATURE);}
    }
}
pub fn edit_source(
    doc: &Document,
    id: &str,
    name: String,
    primitive: Primitive,
) -> Result<Document> {
    if crate::live_geometry_output::asset_owner(doc,id).is_some(){return Err(error("INVALID_REFERENCE",id,"Edit the live Geometry output from its workflow; detach first for independent source edits."));}
    if crate::primitive_workflow::owner(doc,id).is_some(){return Err(error("INVALID_REFERENCE",id,"Edit this graph-owned 3D Primitive from its node."));}
    primitive.validate()?;
    let mut next = doc.clone();
    enroll_profile_options(&mut next,&primitive);
    let item = next
        .assets
        .iter_mut()
        .find(|a| a.id == id && a.primitive.is_some())
        .ok_or_else(|| error("INVALID_REFERENCE", id, "Choose a native 3D source"))?;
    let old = item
        .primitive
        .as_ref()
        .unwrap()
        .source
        .clone()
        .unwrap_or_default();
    let new = primitive.source.clone().unwrap_or_default();
    item.name = name;
    item.primitive = Some(primitive);
    if old.color != new.color {
        crate::lighting::update_source_color(&mut next, id, new.color)?;
    }
    editor::feature(&mut next, "primitive-source-properties.v1");
    next.validate()?;
    Ok(next)
}
impl Primitive {
    pub fn validate(&self) -> Result<()> {
        if let Some(g)=&self.geometry { g.validate()?; }
        if self.source.as_ref().is_some_and(|s| {
            s.scale
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=1000.).contains(v))
                || s.color
                    .iter()
                    .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        }) || self.version != 1
            || !(match self.geometry.as_ref(){
                Some(_) => self.kind=="geometry" && self.segments==32,
                None => ["cube", "sphere", "cylinder", "plane"].contains(&self.kind.as_str()),
            })
            || !(8..=64).contains(&self.segments)
            || (self.kind=="plane"&&self.segments!=32)
        {
            return Err(error(
                "INVALID_GEOMETRY",
                "primitive",
                "Version 1 cube/sphere/cylinder (8–64 segments) or single flat XY plane (fixed default segments) required",
            ));
        }
        Ok(())
    }
}
pub(crate) const CUBE_POINTS:[[f32;3];8]=[
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., 1., -1.],
            [-1., 1., -1.],
            [-1., -1., 1.],
            [1., -1., 1.],
            [1., 1., 1.],
            [-1., 1., 1.],
        ];
/// Polygon identity survives the triangle split used by the legacy raster path.
pub(crate) const CUBE_QUADS:[[usize;4];6]=[
    [0,3,2,1],[4,5,6,7],[0,1,5,4],[3,7,6,2],[0,4,7,3],[1,2,6,5]
];
type GeometryCache = Mutex<Vec<(Primitive, Arc<MeshGeometry>)>>;
static CACHE: OnceLock<GeometryCache> = OnceLock::new();
pub fn geometry(p: &Primitive) -> Result<Arc<MeshGeometry>> {
    p.validate()?;
    if p.geometry.is_some(){return Err(error("INVALID_REFERENCE","geometry","Evaluating a live shape needs its document and time"))}
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, mesh)) = cache.lock().unwrap().iter().find(|(key, _)| key == p) {
        crate::profile_capture::count("3D immutable primitive source cache hit",1);
        return Ok(mesh.clone());
    }
    crate::profile_capture::count("3D immutable primitive source cache miss",1);
    let mut vertices = vec![];
    let mut faces = vec![];
    let n = p.segments as usize;
    if p.kind == "cube" {
        vertices = CUBE_POINTS.to_vec();
        for (index,[a,b,c,d]) in CUBE_QUADS.into_iter().enumerate(){
            let mut pair=[[a,b,c],[a,c,d]];
            if index==0 {pair.reverse();} // preserve the historical back-face triangle order
            faces.extend(pair);
        }
    } else if p.kind == "plane" {
        vertices.extend([[-1.,-1.,0.],[1.,-1.,0.],[1.,1.,0.],[-1.,1.,0.]]);
        faces.extend([[0,1,2],[0,2,3]]);
    } else if p.kind == "sphere" {
        vertices.push([0., 1., 0.]);
        let rings = n / 2;
        for y in 1..rings {
            let latitude = std::f32::consts::PI * y as f32 / rings as f32;
            for x in 0..n {
                let longitude = std::f32::consts::TAU * x as f32 / n as f32;
                vertices.push([
                    latitude.sin() * longitude.cos(),
                    latitude.cos(),
                    latitude.sin() * longitude.sin(),
                ]);
            }
        }
        let bottom = vertices.len();
        vertices.push([0., -1., 0.]);
        for x in 0..n {
            let next = (x + 1) % n;
            faces.push([0, 1 + next, 1 + x]);
            for y in 0..rings - 2 {
                let a = 1 + y * n + x;
                let b = 1 + y * n + next;
                faces.push([a, b, a + n]);
                faces.push([b, b + n, a + n]);
            }
            let last = 1 + (rings - 2) * n;
            faces.push([bottom, last + x, last + next]);
        }
    } else {
        for y in [-1., 1.] {
            for x in 0..n {
                let a = std::f32::consts::TAU * x as f32 / n as f32;
                vertices.push([a.cos(), y, a.sin()]);
            }
        }
        vertices.push([0., -1., 0.]);
        vertices.push([0., 1., 0.]);
        for x in 0..n {
            let next = (x + 1) % n;
            faces.push([x, x + n, next]);
            faces.push([next, x + n, next + n]);
            faces.push([2 * n, x, next]);
            faces.push([2 * n + 1, next + n, x + n]);
        }
    }
    let mesh = Arc::new((vertices, faces));
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 16 {
        cache.remove(0);
    }
    cache.push((p.clone(), mesh.clone()));
    Ok(mesh)
}
pub fn source_geometry_at(doc:&Document,item:&ProjectItem,time:crate::document::Time)->Result<Arc<MeshGeometry>> {
    if let Some(g)=crate::geometry::recipe(item){return Ok(crate::geometry::evaluate(doc,g,time)?.mesh.clone())}
    source_geometry(item)
}
pub fn source_geometry(item: &ProjectItem) -> Result<Arc<MeshGeometry>> {
    if let Some(p) = &item.primitive {
        geometry(p)
    } else {
        crate::media::mesh_geometry(std::path::Path::new(
            item.path
                .as_deref()
                .ok_or_else(|| error("MISSING_MEDIA", &item.id, "Mesh source missing"))?,
        ))
    }
}
pub fn add(doc: &Document, kind: &str) -> Result<(Document, String)> {
    let p = Primitive {
        geometry: None,
        source: None,
        version: 1,
        kind: kind.into(),
        segments: 32,
    };
    add_source(doc,p)
}
pub(crate) fn add_source(doc:&Document,p:Primitive)->Result<(Document,String)>{
    add_source_with_identity(doc,p,None)
}
fn add_source_with_identity(doc:&Document,p:Primitive,identity:Option<(&str,&str,&str)>)->Result<(Document,String)>{
    p.validate()?;
    let name=match &p.geometry{
        Some(crate::geometry::Geometry::Cube{..})=>"Modeled Cube".to_string(),
        Some(crate::geometry::Geometry::Deform(_))=>"Deformed Mesh".to_string(),
        Some(crate::geometry::Geometry::Boolean(_))=>"Boolean".to_string(),
        Some(crate::geometry::Geometry::StoneModifiers(_))=>"Stone Modifiers".to_string(),
        Some(crate::geometry::Geometry::MeshModifiers(_))=>"Ordered Mesh Modifiers".to_string(),
        Some(crate::geometry::Geometry::ProfileCollection(_))=>"Profile Collection".to_string(),
        Some(crate::geometry::Geometry::WaterSurface(_))=>"Water Surface".to_string(),
        Some(crate::geometry::Geometry::VolumeToMesh(_))=>"Volume to Mesh".to_string(),
        Some(crate::geometry::Geometry::CellTerraces(_))=>"Cell Terrace Profile".to_string(),
        Some(crate::geometry::Geometry::Remesh(_))=>"Remeshed Geometry".to_string(),
        Some(crate::geometry::Geometry::Solid(s))=>s.form.name().to_owned(),
        Some(_)=>"Shape Extrude".to_string(),
        None=>format!("3D {}",p.kind),
    };
    let mut d = doc.clone();
    enroll_profile_options(&mut d,&p);
    let source = identity.map(|(_,asset,_)|asset.to_owned()).unwrap_or_else(||editor::unique_layer_id(&d));
    let name = identity.map(|(_,_,name)|name.to_owned()).unwrap_or(name);
    d.assets.push(ProjectItem {
        primitive: Some(p),
        path_geometry: None,
        shape: None,
        path: None,
        duration: None,
        id: source.clone(),
        name,
        kind: "mesh".into(),
        size: [320., 320.],
        color_linear: [1.; 4],
    });
    for f in ["project-items.v1", "native-primitives.v1"] {
        editor::feature(&mut d, f);
    }
    let instance=if let Some((id,_,_))=identity {editor::instance_native_named(&d,&source,id)?} else {editor::instance(&d,&source)?};
    let (id, Command::ReplaceDocument { document: next }) = instance else {
        unreachable!()
    };
    d = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)?;
    let c = d.composition();
    let position = [c.width as f64 * 0.5, c.height as f64 * 0.5, 0.];
    let layer = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.object_transform.as_mut().unwrap().position = position;
    // Native object creation starts from its authored neutral local axes.
    // Demonstration framing belongs in the camera, not object rotation.
    let light = crate::lighting::light(&d);
    let mut surface=crate::lighting::Surface::default();
    if let Some(a)=d.assets.iter().find(|a|a.id==source&&crate::geometry::recipe(a).is_some()){
        surface.smooth=true;
        if let Some(settings)=a.primitive.as_ref().and_then(|p|p.source.as_ref()){surface.color=settings.color;}
    }
    crate::lighting::set(&mut d, &id, surface, light)?;
    d.validate()?;
    Ok((d, id))
}

/// Compact native 3D object authoring. These operations produce the same
/// existing mesh/recipe, transform, and PBR layer properties as Studio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag="kind",deny_unknown_fields,rename_all="camelCase")]
pub enum ObjectGeometry {
    Primitive {
        primitive:String,
        /// Omit to retain the native 32-segment source. Cube has no
        /// round subdivision count; explicit segments are curved mesh only.
        #[serde(default,skip_serializing_if="Option::is_none")]
        segments:Option<u32>,
    },
    ModelCube { source:String, steps:Vec<crate::quad_model::Step> },
    ExtrudeShape { shape:String, depth:f64 },
    ProfileSolid { solid:crate::profile_solid::Solid },
    Deform { source:String, steps:Vec<crate::deformation::Step> },
    StoneModifiers { source:crate::stone_modifiers::Source, steps:Vec<crate::stone_modifiers::Step> },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct ObjectSurface {
    pub color:[f64;3],
    pub roughness:f64,
    pub metallic:f64,
    #[serde(default)] pub smooth:Option<bool>,
}
fn visible_default()->bool {true}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct ObjectSpec {
    pub id:String,
    pub asset_id:String,
    pub name:String,
    pub geometry:ObjectGeometry,
    pub position:[f64;3],
    pub rotation:[f64;3],
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub scale:Option<[f64;3]>,
    /// Requested local-axis dimensions in actual scene pixels, before rotation.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub dimensions:Option<[f64;3]>,
    pub surface:ObjectSurface,
    #[serde(default="visible_default")] pub visible:bool,
}
pub(crate) fn object_id_fresh(doc:&Document,id:&str)->bool {
    !id.is_empty() && id.len()<=128 && id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))
        && doc.document_id!=id && !doc.assets.iter().any(|a|a.id==id)
        && !doc.compositions.iter().any(|c|c.id==id||c.layers.iter().any(|l|l.id==id))
        && !crate::roto::read(doc).iter().any(|o|o.layer==id)
}
impl ObjectSpec {
    /// Validate new identities against the entire document without granting
    /// access to any existing asset or allowing a creation to replace one.
    pub(crate) fn validate_new_ids(&self,doc:&Document)->Result<()> {
        if self.id==self.asset_id || !object_id_fresh(doc,&self.id) || !object_id_fresh(doc,&self.asset_id) {
            return Err(crate::error("INVALID_REFERENCE","object.id","Choose distinct fresh native layer and asset IDs (1..128 ASCII identifier characters); creation cannot replace existing objects."));
        }
        Ok(())
    }
}
/// Source vertices and axis multipliers using the real native mesh renderer's
/// normalized radius and scene unit. Live profile meshes already carry actual
/// scene-pixel dimensions and must not receive primitive normalization again.
/// External/imported geometry is intentionally excluded from this bounded
/// native authoring/inspection helper.
fn native_mesh_metrics(doc:&Document,item:&ProjectItem,size:[f64;2],time:crate::document::Time)
    ->Result<(Arc<MeshGeometry>,[f64;3],[f64;3])>{
    let p=item.primitive.as_ref().ok_or_else(||error("INVALID_REFERENCE","geometry","Native item required"))?;
    let mesh=source_geometry_at(doc,item,time)?;
    let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
    for v in &mesh.0 {for i in 0..3{let x=v[i] as f64;lo[i]=lo[i].min(x);hi[i]=hi[i].max(x);}}
    let radius=(0..3).map(|i|(hi[i]-lo[i])*0.5).fold(0.,f64::max).max(1e-9);
    let unit=if p.geometry.is_some(){1.}else{size[0].min(size[1])*0.32/radius};
    let factor=source_scale(item).map(|v|v*unit);
    let extent=std::array::from_fn(|i|(hi[i]-lo[i])*factor[i].abs());
    if !extent.iter().enumerate().all(|(i,v)|v.is_finite()&&(if p.kind=="plane"&&i==2{*v==0.}else{*v>1e-9})){return Err(error("INVALID_GEOMETRY","dimensions","Native solids need nonzero extent along every local axis; a planar decal has positive X/Y and exactly zero Z"));}
    Ok((mesh,factor,extent))
}
/// Actual native mesh dimensions, not Project item size metadata. Local axes
/// include the evaluated scale, before rotation/parent/modifier transforms.
/// An exact rotated mesh AABB extent is supplied only for normal spatial,
/// unparented, unmodified objects, using every native vertex (not cage corners).
pub(crate) fn dimensions_inspection(doc:&Document,layer:&crate::document::Layer,time:crate::document::Time)->Result<Option<serde_json::Value>>{
    if !layer.scene_3d {return Ok(None);}
    let Some(item)=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).filter(|a|a.primitive.is_some())else{return Ok(None);};
    let Some(t)=crate::rigging::evaluated_transform(doc,layer,time)?else{return Ok(None);};
    let (mesh,factor,source)=native_mesh_metrics(doc,item,layer.size,time)?;
    let local:[f64;3]=std::array::from_fn(|i|source[i]*t.scale[i].abs());
    let world_aabb=if layer.spatial_coordinates&&layer.modifiers.is_empty()
        &&crate::parenting3d::link(doc,&layer.id).is_none()&&crate::parenting::link(doc,&layer.id).is_none()
        &&!crate::mograph3d::generator(layer)&&crate::lighting::surface(doc,&layer.id).is_none_or(|s|s.maps.displacement==0.){
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        let rotation=t.rotation.map(|x|x.to_radians().sin_cos());
        for v in &mesh.0{
            let mut q:[f64;3]=std::array::from_fn(|i|v[i] as f64*factor[i]*t.scale[i]);
            // Centring, anchor and translation cancel in min/max extent.
            // World Y reflection does not change extent.
            for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate(){
                let (s,c)=rotation[axis];let x=q[a]*c-q[b]*s;
                q[b]=q[a]*s+q[b]*c;q[a]=x;
            }
            for i in 0..3{lo[i]=lo[i].min(q[i]);hi[i]=hi[i].max(q[i]);}
        }
        Some(std::array::from_fn::<_,3,_>(|i|hi[i]-lo[i]))
    }else{None};
    Ok(Some(serde_json::json!({"time":time,"unit":"scenePixels","sourceLocalAxesDimensions":source,
        "localAxesDimensionsBeforeRotation":local,"rotatedWorldAabbExtent":world_aabb,
        "meaning":"Authored full native source mesh dimensions and scaled local axes before shader displacement or adaptive LOD, not asset-size metadata. RotatedWorldAabbExtent uses full evaluated mesh vertices and object rotation, for unparented, unmodified spatial objects without displacement or repeated instances only; null otherwise."})))
}
pub(crate) fn create_object(doc:&Document,spec:&ObjectSpec)->Result<Document> {
    spec.validate_new_ids(doc)?;
    for (index,value) in spec.position.iter().chain(&spec.rotation).enumerate() {
        crate::document::property_value(crate::document::OBJECT_PROPERTIES[index],&serde_json::json!(value))?;
    }
    let plane=matches!(&spec.geometry,ObjectGeometry::Primitive{primitive,..} if primitive=="plane");
    match (spec.scale,spec.dimensions) {
        (Some(scale),None)=>{for (i,value) in scale.iter().enumerate(){
            crate::document::property_value(crate::document::OBJECT_PROPERTIES[6+i],&serde_json::json!(value))?;
        }},
        (None,Some(dim)) if dim.iter().enumerate().all(|(i,v)|v.is_finite()&&*v<=1e6&&(if plane&&i==2{*v==0.}else{*v>0.}))=>{},
        _=>return Err(error("INVALID_VALUE","object.dimensions","Supply exactly one of scale (ratios) or dimensions (positive actual scene-pixel lengths, <=1000000; a planar decal has dimensions [width,height,0]).")),
    }
    if spec.name.trim().is_empty() || !spec.surface.color.iter().all(|v|v.is_finite()&&(0. ..=1.).contains(v))
        || !(0. ..=1.).contains(&spec.surface.roughness) || !(0. ..=1.).contains(&spec.surface.metallic) {
        return Err(crate::error("INVALID_VALUE","object.surface","Name must not be empty; color, roughness and metallic must be finite linear values in 0..1."));
    }
    let mut d=doc.clone();
    let recipe=match &spec.geometry {
        ObjectGeometry::Primitive{primitive,segments}=>{
            if !matches!(primitive.as_str(),"cube"|"sphere"|"cylinder"|"plane") {
                return Err(crate::error("INVALID_GEOMETRY","object.geometry.primitive","Use cube, sphere, cylinder or plane."));
            }
            if let Some(n)=segments {
                if matches!(primitive.as_str(),"cube"|"plane") || !(8..=64).contains(n) {
                    return Err(crate::error("INVALID_GEOMETRY","object.geometry.segments","Use 8–64 segments for sphere or cylinder only; omit for cube and plane."));
                }
            }
            None
        },
        ObjectGeometry::ModelCube{source,steps}=>Some(crate::geometry::Geometry::Cube{source:source.clone(),steps:steps.clone()}),
        ObjectGeometry::ExtrudeShape{shape,depth}=>Some(crate::geometry::Geometry::Shape(crate::geometry::Profile::extrusion(shape.clone(),*depth))),
        ObjectGeometry::ProfileSolid{solid}=>Some(crate::geometry::Geometry::Solid(solid.clone())),
        ObjectGeometry::Deform{source,steps}=>Some(crate::geometry::Geometry::Deform(crate::deformation::Stack{source:crate::deformation::Source::Native{source:source.clone()},steps:steps.clone()})),
        ObjectGeometry::StoneModifiers{source,steps}=>{
            if steps.iter().any(|s|matches!(s,crate::stone_modifiers::Step::FractureShoulder{..})){return Err(crate::geometry::invalid("Create a base Stone source first, then use editStoneModifiers for Fracture Shoulder"));}
            Some(crate::geometry::Geometry::StoneModifiers(crate::stone_modifiers::Stack{source:source.clone(),steps:steps.clone()}))
        },
    };
    let (kind,segments)=match &spec.geometry {
        ObjectGeometry::Primitive{primitive,segments}=>(primitive.clone(),segments.unwrap_or(32)),
        _=>("geometry".into(),32),
    };
    if let Some(g)=&recipe {
        crate::geometry::evaluate(doc,g,crate::document::Time::new(0,1)?)?;
        crate::editor::feature(&mut d,crate::geometry::FEATURE);
        if matches!(g,crate::geometry::Geometry::Deform(_)){crate::editor::feature(&mut d,crate::deformation::FEATURE);}
    }
    let settings= match &recipe {
        Some(crate::geometry::Geometry::Cube{source,..})=>doc.assets.iter().find(|a|&a.id==source).and_then(|a|a.primitive.as_ref()).and_then(|p|p.source.clone()),
        _=>None,
    };
    let smooth=spec.surface.smooth.unwrap_or(recipe.is_some());
    let p=Primitive{kind,version:1,source:settings,segments,geometry:recipe};
    let (mut next,id)=add_source_with_identity(&d,p,Some((&spec.id,&spec.asset_id,&spec.name)))?;
    let scale=match (spec.scale,spec.dimensions) {
        (Some(s),None)=>s,
        (None,Some(dim))=>{
            let l=next.composition().layers.iter().find(|l|l.id==id).expect("new native object");
            let item=next.assets.iter().find(|a|a.id==spec.asset_id).expect("new native source");
            let (_,_,extent)=native_mesh_metrics(&next,item,l.size,crate::document::Time::new(0,1)?)?;
            let ratio=std::array::from_fn(|i|if plane&&i==2 {1.}else{dim[i]/extent[i]});
            for (i,v) in ratio.iter().enumerate(){
                crate::document::property_value(crate::document::OBJECT_PROPERTIES[6+i],&serde_json::json!(v))?;
            }
            ratio
        },
        _=>unreachable!("validated one sizing method"),
    };
    {
        let l=next.composition_mut().layers.iter_mut().find(|l|l.id==id).expect("new native object");
        let t=l.object_transform.as_mut().expect("native 3D transform");
        t.position=spec.position;t.rotation=spec.rotation;t.scale=scale;
        l.visible=spec.visible;
    }
    let light=crate::lighting::light(&next);
    let surface=crate::lighting::Surface{
        model:crate::lighting::Model::MetallicRoughness,
        color:spec.surface.color,roughness:spec.surface.roughness,metallic:spec.surface.metallic,
        smooth,..Default::default()
    };
    crate::lighting::set(&mut next,&id,surface,light)?;
    next.validate()?;
    Ok(next)
}

/// Analytic corner normals transformed by the affine cofactor (inverse transpose
/// up to determinant). Preserves sharp caps; handles nonuniform/negative scale.
/// Singular transforms safely produce zero normals instead of NaN/Inf.
pub fn shading_normals(
    p: &Primitive,
    mesh: &MeshGeometry,
    basis: [[f64; 3]; 3],
) -> Vec<[[f64; 3]; 3]> {
    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    let cofactors = [
        cross(basis[1], basis[2]),
        cross(basis[2], basis[0]),
        cross(basis[0], basis[1]),
    ];
    mesh.1
        .iter()
        .map(|face| {
            let points = face.map(|i| mesh.0[i].map(f64::from));
            let a = std::array::from_fn(|i| points[1][i] - points[0][i]);
            let b = std::array::from_fn(|i| points[2][i] - points[0][i]);
            let flat = cross(a, b);
            let cap = points.iter().all(|v| (v[1] - points[0][1]).abs() < 1e-6);
            points.map(|v| {
                let n = match p.kind.as_str() {
                    "sphere" => v,
                    "cylinder" if !cap => [v[0], 0., v[2]],
                    _ => flat,
                };
                let transformed: [f64; 3] =
                    std::array::from_fn(|i| (0..3).map(|j| n[j] * cofactors[j][i]).sum());
                let len = transformed
                    .iter()
                    .map(|v| v * v)
                    .sum::<f64>()
                    .sqrt()
                    .max(1e-12);
                transformed.map(|v| v / len)
            })
        })
        .collect()
}

/// Version-one per-corner UVs: cube face projection, sphere longitude/latitude,
/// cylinder longitude/height with planar caps. U seams never span a whole face.
pub fn texture_coordinates(p: &Primitive) -> Result<Arc<crate::media::CornerUvs>> {
    let mesh = geometry(p)?;
    let n = p.segments as usize;
    let rings = n / 2;
    let mut result = Vec::with_capacity(mesh.1.len());
    for (face_index, face) in mesh.1.iter().enumerate() {
        let mut uv = [[0.; 2]; 3];
        if p.kind == "plane" {
            for (corner,&index) in face.iter().enumerate(){ let [x,y,_]=mesh.0[index].map(f64::from); uv[corner]=[(x+1.)*0.5,(y+1.)*0.5]; }
        } else if p.kind == "cube" {
            for (corner, &index) in face.iter().enumerate() {
                let [x, y, z] = mesh.0[index].map(f64::from);
                let xy = match face_index / 2 {
                    0 => [-x, y],
                    1 => [x, y],
                    2 => [x, z],
                    3 => [x, -z],
                    4 => [z, y],
                    _ => [-z, y],
                };
                uv[corner] = xy.map(|v| (v + 1.) * 0.5);
            }
        } else if p.kind == "cylinder" && face_index % 4 >= 2 {
            for (corner, &index) in face.iter().enumerate() {
                let [x, _, z] = mesh.0[index].map(f64::from);
                uv[corner] = [(x + 1.) * 0.5, (z + 1.) * 0.5];
            }
        } else {
            let mut pole = None;
            for (corner, &index) in face.iter().enumerate() {
                if p.kind == "sphere" {
                    if index == 0 || index == mesh.0.len() - 1 {
                        pole = Some(corner);
                        uv[corner][1] = if index == 0 { 1. } else { 0. };
                    } else {
                        uv[corner] = [
                            ((index - 1) % n) as f64 / n as f64,
                            1. - ((index - 1) / n + 1) as f64 / rings as f64,
                        ];
                    }
                } else {
                    uv[corner] = [
                        (index % n) as f64 / n as f64,
                        if index < n { 0. } else { 1. },
                    ];
                }
            }
            let values: Vec<f64> = (0..3)
                .filter(|i| Some(*i) != pole)
                .map(|i| uv[i][0])
                .collect();
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if max - min > 0.5 {
                for (i, v) in uv.iter_mut().enumerate() {
                    if Some(i) != pole && v[0] < 0.5 {
                        v[0] += 1.;
                    }
                }
            }
            if let Some(i) = pole {
                uv[i][0] = (uv[(i + 1) % 3][0] + uv[(i + 2) % 3][0]) * 0.5;
            }
        }
        result.push(Some(uv));
    }
    Ok(Arc::new(result))
}
