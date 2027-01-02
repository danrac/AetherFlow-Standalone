//! Ordered, bounded 2D/3D instance evaluation. Authored layers remain authoritative.
use crate::{
    document::{Document, Layer, Time, Track},
    error, evaluate,
    parenting::{self, Matrix},
    Result,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub node: Option<crate::mograph::Node>,
    /// Optional native Matrix depth dimension. Absence is the exact legacy
    /// single XY plane, including its source IDs and random sequence.
    #[serde(default,rename="gridDepthLayers",skip_serializing_if="Option::is_none")]
    pub grid_depth_layers:Option<u32>,
    /// Native typed instance connectivity, stored only on required Input.
    #[serde(default,rename="instanceChain",skip_serializing_if="Option::is_none")]
    pub instance_chain: Option<crate::mograph::InstanceChain>,
    /// Opt-in live source-local animation binding. The stored origin is the
    /// source's initial authored top-left, not a copied animation track.
    #[serde(default,rename="sourceAnimationOrigin",skip_serializing_if="Option::is_none")]
    pub source_animation_origin: Option<[f64;2]>,
    #[serde(default,rename="fieldId",skip_serializing_if="Option::is_none")]
    pub field_id: Option<String>,
    #[serde(default,rename="surfaceDensityMap",skip_serializing_if="Option::is_none")]
    pub surface_density_map: Option<String>,
    #[serde(default,rename="surfaceDensityWorkflow",skip_serializing_if="Option::is_none")]
    pub surface_density_workflow: Option<String>,
    #[serde(default,rename="surfacePlacement",skip_serializing_if="Option::is_none")]
    pub surface_placement: Option<crate::mograph::SurfacePlacement>,
    /// Sparse per-leaf influence owned by this Field Stack. The legacy
    /// ordered native Node::FieldStack remains authoritative for membership.
    #[serde(default,rename="fieldLayers",skip_serializing_if="std::collections::BTreeMap::is_empty")]
    pub field_layers: std::collections::BTreeMap<String,crate::mograph::FieldLayerSettings>,
    /// None is the exact legacy world-coordinate transform.
    #[serde(default,rename="instanceTransformSpace",skip_serializing_if="Option::is_none")]
    pub instance_transform_space: Option<InstanceTransformSpace>,
    pub version: u32,
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub per_instance: bool,
    pub copies: u32,
    pub seed: u32,
    pub shuffle: bool,
    pub values: std::collections::BTreeMap<String, f64>,
    pub tracks: Vec<Track>,
}
pub const INSTANCE_TRANSFORM_FEATURE:&str="mograph-instance-transform.v1";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum InstanceTransformSpace{Local}
pub fn instance_axis_parameter(p:&str)->bool{matches!(p,"scaleX"|"scaleY"|"scaleZ"|"randomScaleX"|"randomScaleY"|"randomScaleZ")}
pub fn uses_instance_transform(m:&Modifier)->bool{m.instance_transform_space.is_some()||m.values.keys().any(|p|instance_axis_parameter(p))||m.tracks.iter().any(|t|instance_axis_parameter(&t.property))}
pub const PARAMETERS: &[(&str, &str, f64, f64, f64)] = &[
    ("radialRadius","Radius · px",100.,0.,100000.),
    ("radialArc","Arc · °",360.,0.01,360.),
    ("radialOffset","Angle offset · °",0.,-36000.,36000.),
    ("extent","Field extent · px",100.,0.001,100000.),
    ("offset","Path offset · turns",0.,-1000.,1000.),
    ("x", "X · px", 0., -100000., 100000.),
    ("y", "Y · px", 0., -100000., 100000.),
    ("rotation", "Rotation · °", 0., -36000., 36000.),
    ("scale", "Scale", 1., 0.001, 100.),
    ("opacity", "Opacity", 1., 0., 1.),
    ("frequency", "Frequency · Hz", 1., 0., 100.),
    ("delay", "Instance delay · s", 0., 0., 100.),
    ("z", "Z · px", 0., -100000., 100000.),
    ("rotationX", "Rotation X · °", 0., -36000., 36000.),
    ("rotationY", "Rotation Y · °", 0., -36000., 36000.),
    ("scaleX", "Instance Scale X", 1., 0.001, 100.),
    ("scaleY", "Instance Scale Y", 1., 0.001, 100.),
    ("scaleZ", "Instance Scale Z", 1., 0.001, 100.),
    ("randomScaleX", "Scale X variation · ±", 0., 0., 0.99),
    ("randomScaleY", "Scale Y variation · ±", 0., 0., 0.99),
    ("randomScaleZ", "Scale Z variation · ±", 0., 0., 0.99),
];
/// Defensive bound for expansion of legacy non-native modifiers (2D/3D).
pub(crate) const MAX_GPU_LAYER_SUBSET_INSTANCES: usize = 4096;
impl Modifier {
    pub fn new(kind: &str, id: String) -> Self {
        let mut values: std::collections::BTreeMap<_, _> = PARAMETERS
            .iter()
            .filter(|(k, ..)| !spatial_parameter(k) && !crate::mograph::radial_parameter(k) && !matches!(*k,"extent"|"offset"))
            .map(|(k, _, v, _, _)| (k.to_string(), *v))
            .collect();
        if kind == "array" {
            values.insert("x".into(), 100.);
        }
        if kind == "wiggle" || kind == "drift" {
            values.insert("x".into(), 25.);
            values.insert("y".into(), 25.);
        }
        Self {
            node: None,
            grid_depth_layers:None,
            instance_chain: None,
            source_animation_origin: None,
            field_id: None,
            surface_density_map: None,
            surface_density_workflow: None,
            surface_placement:None,
            field_layers: Default::default(),
            instance_transform_space:None,
            version: 1,
            id,
            kind: kind.into(),
            enabled: true,
            per_instance: true,
            copies: 3,
            seed: 1,
            shuffle: false,
            values,
            tracks: vec![],
        }
    }
    pub fn set_field_layer(&mut self,id:String,settings:crate::mograph::FieldLayerSettings)->Result<()>{
        if !settings.valid()||!matches!(&self.node,Some(crate::mograph::Node::FieldStack{sources,..})if sources.contains(&id)){
            return Err(error("INVALID_FIELD_LAYER",&id,"Choose an actual connected leaf Field and influence from 0 to 1"));
        }
        if settings==crate::mograph::FieldLayerSettings::default(){self.field_layers.remove(&id);}
        else{self.field_layers.insert(id,settings);}
        Ok(())
    }
    pub fn value(&self, name: &str, time: Time) -> Result<f64> {
        if let Some(t) = self.tracks.iter().find(|t| t.property == name) {
            return evaluate::sample(t, time)?
                .as_f64()
                .ok_or_else(|| error("INVALID_VALUE", "modifiers", "Expected scalar"));
        }
        Ok(self
            .values
            .get(name)
            .copied()
            .unwrap_or_else(|| PARAMETERS.iter().find(|p| p.0 == name).map_or(0., |p| p.2)))
    }
}
/// Preserve the existing non-mesh/effect expansion bound. Native spatial
/// mesh rows and native controller placements have separate admission:
/// their immutable source and evaluated topology are charged on the actual
/// scene draw path. No material, opacity, or specific primitive exception.
const LEGACY_EVALUATED_LIMIT:usize=256;
pub(crate) fn native_mesh_row(doc:&Document,l:&Layer)->bool{
    l.scene_3d && l.spatial_coordinates && l.kind=="solid" && l.modifiers.is_empty()
        && l.blend=="normal" && l.matte.is_none() && l.masks.is_empty() && l.shape.is_none()
        && l.effects.iter().all(|e|!e.enabled) && !crate::roto::attached(doc,l)
        && l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))
}
pub fn validate(doc: &Document) -> Result<()> {
    for c in &doc.compositions {
        let mut total = 0usize;
        let mut native_total=0usize;
        for l in &c.layers {
            for m in &l.modifiers {crate::mograph_density::validate(doc,m)?;}
            crate::mograph::validate(doc,c,l)?;
            let fail = || {
                error(
                    "INVALID_MODIFIER",
                    &l.id,
                    "Invalid modifier stack, parameters or unsupported source; visual modifiers exclude cameras, lights, track mattes and Roto",
                )
            };
            if l.modifiers.len() > 16 {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && (l.camera.is_some()
                    || l.light.is_some()
                    || l.matte.is_some()
                    || c.layers
                        .iter()
                        .any(|other| other.matte.as_ref().is_some_and(|m| m.layer == l.id))
                    || l.effects.iter().any(|e| e.kind == "roto_brush"))
            {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "layer-modifiers.v1")
            {
                return Err(fail());
            }
            if !l.modifiers.is_empty()
                && (l.scene_3d
                    || l.modifiers.iter().any(|m| {
                        m.values.keys().any(|p| spatial_parameter(p))
                            || m.tracks.iter().any(|t| spatial_parameter(&t.property))
                    }))
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "layer-modifiers-3d.v1")
            {
                return Err(fail());
            }
            let execution=crate::mograph::execution_stages(l)?;
            let mut count=if execution.is_some(){1usize}else{0usize};
            let active=execution.unwrap_or_default().into_iter().map(|m|m.id.as_str()).collect::<std::collections::BTreeSet<_>>();
            let mut ids = std::collections::BTreeSet::new();
            for (index,m) in l.modifiers.iter().enumerate() {
                if uses_instance_transform(m)&&(!crate::mograph3d::generator(l)||
                    !matches!(m.kind.as_str(),"transform"|"randomize")||
                    !doc.required_features.iter().any(|f|f==INSTANCE_TRANSFORM_FEATURE)||
                    m.values.keys().chain(m.tracks.iter().map(|t|&t.property)).any(|p|instance_axis_parameter(p)&&!crate::mograph::parameter(m,p))){
                    return Err(error("INVALID_MOGRAPH_TRANSFORM",&m.id,"Instance transform space and XYZ scale channels require a native mesh Transform or Randomize stage and feature"));
                }
                if m.grid_depth_layers.is_some()&&(!crate::mograph3d::generator(l)||!l.scene_3d||!matches!(m.node,Some(crate::mograph::Node::Grid{..}))||!doc.required_features.iter().any(|f|f==crate::mograph::MATRIX_3D_FEATURE)){return Err(fail());}
                if m.surface_placement.is_some()&&!matches!(m.node,Some(crate::mograph::Node::Surface{..})){return Err(fail());}
                if m.instance_chain.is_some()&&(index!=0||!matches!(m.node,Some(crate::mograph::Node::Input(_)))){return Err(fail());}
                if m.source_animation_origin.is_some() && !matches!(m.node,Some(crate::mograph::Node::Input(crate::mograph::Source::Layer(_)))) {return Err(fail());}
                if m.version != 1
                    || m.id.is_empty()
                    || !ids.insert(&m.id)
                    || (m.node.is_none() && !["array", "transform", "drift", "wiggle"].contains(&m.kind.as_str()))
                    || m.values.keys().chain(m.tracks.iter().map(|t|&t.property)).any(|p|(matches!(p.as_str(),"extent"|"offset")||crate::mograph::radial_parameter(p))&&!crate::mograph::parameter(m,p))
                    || m.copies == 0
                    || m.copies > 64
                    || m.values
                        .keys()
                        .any(|k| !PARAMETERS.iter().any(|p| p.0 == k))
                {
                    return Err(fail());
                }
                for (name, _, _, min, max) in PARAMETERS {
                    if (spatial_parameter(name)||crate::mograph::radial_parameter(name)||matches!(*name,"offset"|"extent")) && !m.values.contains_key(*name) {
                        continue;
                    }
                    if !m
                        .values
                        .get(*name)
                        .is_some_and(|v| v.is_finite() && v >= min && v <= max)
                    {
                        return Err(fail());
                    }
                }
                let mut channels = std::collections::BTreeSet::new();
                for t in &m.tracks {
                    crate::document::validate_key_side_modes(t, &doc.required_features)?;
                    if crate::spatial_path::has_spatial(t){return Err(crate::error("INVALID_TANGENT",&t.property,"Spatial Position handles are not modifier parameters"));}
                    let Some((_, _, _, min, max)) =
                        PARAMETERS.iter().find(|(k, ..)| *k == t.property)
                    else {
                        return Err(fail());
                    };
                    if !channels.insert(&t.property)
                        || t.keys.is_empty()
                        || t.keys.len() > 4096
                        || !["linear", "hold", "smooth", "weighted"]
                            .contains(&t.interpolation.as_str())
                    {
                        return Err(fail());
                    }
                    if (t.interpolation == "weighted"
                        || t.keys.iter().any(|k| k.tangents.is_some()))
                        && !doc
                            .required_features
                            .iter()
                            .any(|f| f == "weighted-tangents.v1")
                    {
                        return Err(fail());
                    }
                    for (i, k) in t.keys.iter().enumerate() {
                        k.time.validated()?;
                        if k.time.num < 0
                            || k.time.compare(c.duration).is_gt()
                            || !k
                                .value
                                .as_f64()
                                .is_some_and(|v| v.is_finite() && v >= *min && v <= *max)
                            || (i > 0 && !t.keys[i - 1].time.compare(k.time).is_lt())
                            || k.tangents.is_some_and(|h| {
                                h.incoming
                                    .into_iter()
                                    .chain(h.outgoing)
                                    .any(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
                            })
                        {
                            return Err(fail());
                        }
                    }
                }
                if m.enabled&&active.contains(m.id.as_str()) {
                    count = count.saturating_mul(crate::mograph::copies(m) as usize);
                }
            }
            if crate::mograph3d::generator(l) || native_mesh_row(doc,l) {
                // Hidden controllers retain their authored graph and per-owner
                // allocation safety, but do not charge current draw placements.
                if count>crate::mograph3d::MAX_GROUP_INSTANCES{
                    return Err(error("LIMIT_EXCEEDED",&l.id,&format!("Native mesh controller requests {count} placement descriptors; maximum {}",crate::mograph3d::MAX_GROUP_INSTANCES)));
                }
                if l.visible{
                    native_total=native_total.checked_add(count).ok_or_else(||error("LIMIT_EXCEEDED",&l.id,"Native placement count overflow"))?;
                    if native_total>crate::mograph3d::MAX_GROUP_INSTANCES{
                        return Err(error("LIMIT_EXCEEDED",&l.id,&format!("Native mesh composition requests {native_total} placement descriptors; maximum {}",crate::mograph3d::MAX_GROUP_INSTANCES)));
                    }
                }
            } else {
                total = total.saturating_add(count);
            }
        }
        if total > LEGACY_EVALUATED_LIMIT {
            return Err(error("LIMIT_EXCEEDED","modifiers","At most 256 evaluated non-mesh artwork instances per composition; native spatial meshes have a separate geometry/resource budget"));
        }
    }
    Ok(())
}
pub fn active(doc: &Document) -> bool {
    doc.composition()
        .layers
        .iter()
        .any(|l| !l.modifiers.is_empty() && !crate::mograph3d::generator(l))
}
pub(crate) fn random(seed: u32, index: u32) -> f64 {
    let mut x = seed.wrapping_add(index.wrapping_mul(0x9e3779b9));
    x = (x ^ (x >> 16)).wrapping_mul(0x85ebca6b);
    x = (x ^ (x >> 13)).wrapping_mul(0xc2b2ae35);
    (x ^ (x >> 16)) as f64 / u32::MAX as f64
}
fn noise(seed: u32, t: f64) -> f64 {
    let n = t.floor();
    let u = t - n;
    let u = u * u * (3. - 2. * u);
    let a = random(seed, n as i64 as u32);
    let b = random(seed, (n as i64).wrapping_add(1) as u32);
    (a + (b - a) * u) * 2. - 1.
}
fn around(p: [f64; 2], x: f64, y: f64, angle: f64, scale: f64) -> Matrix {
    let (s, c) = angle.to_radians().sin_cos();
    [
        c * scale,
        s * scale,
        -s * scale,
        c * scale,
        p[0] + x - c * scale * p[0] + s * scale * p[1],
        p[1] + y - s * scale * p[0] - c * scale * p[1],
    ]
}
/// Matrices map the original layer's world geometry into each modified instance.
pub fn instances(l: &Layer, time: Time, anchor: [f64; 2]) -> Result<Vec<(Matrix, f64)>> {
    instances_in(None,l,time,anchor)
}
pub fn instances_in(doc:Option<&Document>,l:&Layer,time:Time,anchor:[f64;2])->Result<Vec<(Matrix,f64)>>{
    Ok(instances_with_source_delay(doc,l,time,anchor)?.into_iter().map(|(matrix,alpha,_)|(matrix,alpha)).collect())
}
/// The independent third lane is the inherited source-layer delay, not a
/// change to controller or existing per-incoming-instance modifier samples.
/// Each distribution contributes its local copy rank exactly once.
fn instances_with_source_delay(doc:Option<&Document>,l:&Layer,time:Time,anchor:[f64;2])->Result<Vec<(Matrix,f64,f64)>>{
    use crate::mograph::{self,Node};
    let inherit_source=mograph::inherits_source_animation(l);
    let mut out = vec![(parenting::IDENTITY, 1., 0.)];
    let mut keys=vec![0u32];
    let Some(stages)=mograph::execution_stages(l)? else{return Ok(Vec::new());};
    for m in stages.into_iter().filter(|m|m.enabled) {
        let copies=mograph::copies(m);
        if copies==0||copies>64||out.len()*copies as usize>MAX_GPU_LAYER_SUBSET_INSTANCES{
            return Err(error("LIMIT_EXCEEDED",&m.id,"Instance budget exceeded"));
        }
        let path=mograph::path_samples(doc,m,time)?;
        let mut next_keys=Vec::new();
        let mut next = Vec::new();
        let mut ranks: Vec<usize> = (0..out.len()).collect();
        if m.shuffle {
            ranks.sort_by(|a, b| random(m.seed, *a as u32).total_cmp(&random(m.seed, *b as u32)));
        }
        // Distribution copies are newly emitted children of each incoming
        // instance. Their source timeline rank is separate from the old
        // modifier-control rank above. Grid uses row-major copy order.
        let authored_delay=m.value("delay",time)?;
        let source_distribution=inherit_source&&m.per_instance&&authored_delay>0.
            &&mograph::is_distribution(m);
        let mut source_ranks:Vec<u32>=if source_distribution{(0..copies).collect()}else{Vec::new()};
        if source_distribution&&m.shuffle {
            source_ranks.sort_by(|a,b|random(m.seed,*a).total_cmp(&random(m.seed,*b)));
        }
        for (i, (matrix, alpha, inherited_delay)) in out.iter().enumerate() {
            let rank = if m.per_instance {
                ranks.iter().position(|v| *v == i).unwrap_or(i)
            } else {
                0
            };
            let delay = authored_delay * rank as f64;
            let t = (time.num as f64 / time.den as f64 - delay).max(0.);
            // Rational quantization only for modifier controls; procedural motion uses exact input seconds.
            let sample = if delay == 0. {
                time
            } else {
                Time::new((t * 1_000_000.).round() as i64, 1_000_000)?
            };
            let x = m.value("x", sample)?;
            let y = m.value("y", sample)?;
            let r = m.value("rotation", sample)?;
            let scale = m.value("scale", sample)?;
            let pivot = if m.per_instance {
                parenting::point(*matrix, anchor)
            } else {
                anchor
            };
            let incoming=parenting::point(*matrix,anchor);
            let w=mograph::weight(l,m,sample,incoming)?;
            let weighted=|v:f64|1.+w*(v-1.);
            let seed=m.seed.wrapping_add(if m.per_instance{keys[i]}else{0});
            let jitter=|n|random(seed,n)*2.-1.;
            for copy in 0..copies {
                let cell=if matches!(m.node,Some(Node::Grid{..})){
                    (copy%m.copies,copy/m.copies)
                }else{(copy,0)};
                let key=if mograph::is_distribution(m){
                    m.id.bytes().fold(keys[i],|h,b|h.wrapping_mul(16777619)^b as u32)
                        .wrapping_mul(7919).wrapping_add(cell.0+64*cell.1)
                }else{keys[i]};
                next_keys.push(key);
                let (dx, dy, dr, ds) = match m.kind.as_str() {
                    "grid"=>(x*cell.0 as f64,y*cell.1 as f64,0.,1.),
                    "radial"=>{
                        let Some(Node::Radial{axis:mograph::RadialAxis::Z,orient})=m.node else{return Err(error("INVALID_MOGRAPH_RADIAL",&m.id,"2D Radial uses the native XY plane"));};
                        let (p,r)=mograph::radial_pose(mograph::RadialAxis::Z,orient,m.value("radialRadius",sample)?,m.value("radialArc",sample)?,m.value("radialOffset",sample)?,copy,copies);
                        (p[0],p[1],r[2],1.)
                    },
                    "path"=>{
                        let (p,angle)=path.get(copy as usize).ok_or_else(||error("INVALID_MOGRAPH",&m.id,"Missing path sample"))?;
                        (p[0]-anchor[0],p[1]-anchor[1],r+angle,1.)
                    },
                    "randomize"=>(x*w*jitter(1),y*w*jitter(2),r*w*jitter(3),1.),
                    "transform" if m.field_id.is_some()=>(x*w,y*w,r*w,weighted(scale)),
                    "array" => (
                        x * copy as f64,
                        y * copy as f64,
                        r * copy as f64,
                        scale.powi(copy as i32),
                    ),
                    "drift" => (x * t, y * t, r * t, 1.),
                    "wiggle" => {
                        let phase = t * m.value("frequency", sample)?;
                        let seed = m.seed.wrapping_add(if m.per_instance {
                            (i as u32).wrapping_mul(7919)
                        } else {
                            0
                        });
                        (
                            x * noise(seed, phase),
                            y * noise(seed.wrapping_add(17), phase),
                            r * noise(seed.wrapping_add(37), phase),
                            1.,
                        )
                    }
                    _ => (x, y, r, scale),
                };
                let result = parenting::multiply(around(pivot, dx, dy, dr, ds), *matrix);
                if result.iter().any(|v| !v.is_finite() || v.abs() > 1e12)
                    || parenting::inverse(result).is_err()
                {
                    return Err(error(
                        "INVALID_TRANSFORM",
                        "modifiers",
                        "Modifier transform overflow or singular scale",
                    ));
                }
                let density=if mograph::is_distribution(m)&&m.field_id.is_some(){
                    let weight=mograph::weight(l,m,sample,parenting::point(result,anchor))?;
                    if weight>=1.||(weight>0.&&random(m.seed,key)<weight){1.}else{0.}
                }else{1.};
                next.push((
                    result,
                    alpha*density * match m.kind.as_str(){
                        "array"=>m.value("opacity",sample)?.powi(copy as i32),
                        "grid"|"randomize"|"path"|"radial"=>1.,
                        "transform" if m.field_id.is_some()=>weighted(m.value("opacity",sample)?),
                        _=>m.value("opacity",sample)?,
                    },
                    *inherited_delay+if source_distribution {
                        authored_delay*source_ranks.iter().position(|v|*v==copy).unwrap_or(copy as usize) as f64
                    }else{0.},
                ));
            }
        }
        keys=next_keys;
        out = next;
    }
    Ok(out)
}
/// Disposable render expansion, never committed to the authored document.
pub fn expand(doc: &Document, time: Time) -> Result<Document> {
    expand_with_provenance(doc, time).map(|(expanded, _)| expanded)
}

/// Expand the whole document while retaining the authored ID for every
/// generated instance. Internal selected-layer renderers use this to preserve
/// full camera, light, parenting, and material context without rendering
/// unrelated expanded layers.
pub(crate) fn expand_with_provenance(
    doc: &Document,
    time: Time,
) -> Result<(Document, std::collections::BTreeMap<String, Vec<String>>)> {
    let mut d = doc.clone();
    let mut provenance = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut layers = Vec::new();
    let mut order = Vec::new();
    let mut spatial = serde_json::Map::new();
    let mut surfaces = Vec::new();
    let mut links = d
        .extensions
        .get(parenting::EXT)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let mut used: std::collections::BTreeSet<String> = doc
        .compositions
        .iter()
        .flat_map(|c| c.layers.iter().map(|l| l.id.clone()))
        .chain(doc.compositions.iter().map(|c| c.id.clone()))
        .chain(doc.assets.iter().map(|a| a.id.clone()))
        .collect();
    for id in &doc.composition().layer_order {
        let l = doc
            .composition()
            .layers
            .iter()
            .find(|l| &l.id == id)
            .unwrap();
        if l.modifiers.is_empty() {
            layers.push(l.clone());
            order.push(id.clone());
            provenance.entry(id.clone()).or_default().push(id.clone());
            continue;
        }
        // Scene traversal resolves mesh placements once for all ray passes.
        if crate::mograph3d::generator(l) {
            layers.push(l.clone()); order.push(id.clone());
            provenance.entry(id.clone()).or_default().push(id.clone()); continue;
        }
        if l.scene_3d {
            let anchor = crate::scene3d::base_selection_geometry(doc, l, time)?.2;
            for (i, (matrix, alpha)) in instances3(l, time, anchor)?.into_iter().enumerate() {
                let mut instance = l.clone();
                instance.modifiers.clear();
                if i > 0 {
                    let mut n = i;
                    loop {
                        let name = format!("modifier-instance-{n}");
                        if used.insert(name.clone()) {
                            instance.id = name;
                            break;
                        }
                        n += 1;
                    }
                }
                spatial.insert(instance.id.clone(), serde_json::to_value(matrix).unwrap());
                surfaces.push((l.id.clone(), instance.id.clone()));
                instance.opacity = evaluate::layer_values(l, time)?.1 * alpha;
                instance.tracks.retain(|t| t.property != "opacity");
                instance.expressions.remove("opacity");
                order.push(instance.id.clone());
                provenance
                    .entry(l.id.clone())
                    .or_default()
                    .push(instance.id.clone());
                layers.push(instance);
            }
            continue;
        }
        let world = parenting::world(doc, l, time)?;
        let anchor = parenting::point(world, evaluate::transform(l, time)?.anchor);
        let generator=crate::mograph::source(l).is_some();
        let mut template=l.clone();
        let (input_alpha,rect)=crate::mograph::bind(doc,&mut template,time)?;
        // Final source-local transform is applied AFTER the generator's
        // own local transform but BEFORE placement/modifier matrices.
        // Parent correction and controller keys remain independent.
        let source_delta=crate::mograph::source_animation_delta(doc,l,time)?;
        let source_correction=if let Some(delta)=source_delta.filter(|m|*m!=parenting::IDENTITY) {
            let local=parenting::local(l,time)?;
            Some(parenting::multiply(parenting::multiply(local,delta),parenting::inverse(local)?))
        }else{None};

        template.modifiers.clear();
        let collection=if generator{crate::mograph_collections::owner(doc,&l.id,time)?}else{None};
        for (i, (matrix, alpha, source_delay)) in instances_with_source_delay(Some(doc),l,time,anchor)?.into_iter().enumerate() {
            // Zero delay and archived unflagged generators retain the exact
            // Review54 template path. Only delayed inherited source layers
            // are bound/evaluated again at their own source sample time.
            let (mut instance,input_alpha,rect,instance_source_delta,instance_source_correction)=if let Some(selected)=collection.as_ref().and_then(|choice|choice.source(&crate::mograph::instance_name(l,i),i)){
                // Pick actual authored Layer reference before native source binding.
                // No duplicate controller or graph; only disposable render clone.
                let mut selected_owner=l.clone();
                let source=crate::mograph::Source::Layer(selected.id.clone());
                selected_owner.modifiers[0].node=Some(crate::mograph::Node::Input(source.clone()));
                // Keep the selected source's current authored local scale/rotation
                // and independent keyed motion; its authored world origin is not
                // an extra displacement of the native placement.
                selected_owner.modifiers[0].source_animation_origin=crate::mograph::source_animation_origin(doc,&source)?;
                let mut instance=selected_owner.clone();
                let (alpha,rect)=crate::mograph::bind_at_source_delay(doc,&mut instance,time,source_delay)?;
                let delta=crate::mograph::source_animation_delta_at_delay(doc,&selected_owner,time,source_delay)?;
                let correction=if let Some(delta)=delta.filter(|m|*m!=parenting::IDENTITY){
                    let local=parenting::local(l,time)?;
                    Some(parenting::multiply(parenting::multiply(local,delta),parenting::inverse(local)?))
                }else{None};
                instance.modifiers.clear();
                (instance,alpha,rect,delta,correction)
            }else if source_delay==0.{
                (template.clone(),input_alpha,rect,source_delta,source_correction)
            }else{
                let mut instance=l.clone();
                let (input_alpha,rect)=crate::mograph::bind_at_source_delay(doc,&mut instance,time,source_delay)?;
                let delta=crate::mograph::source_animation_delta_at_delay(doc,l,time,source_delay)?;
                let correction=if let Some(delta)=delta.filter(|m|*m!=parenting::IDENTITY){
                    let local=parenting::local(l,time)?;
                    Some(parenting::multiply(parenting::multiply(local,delta),parenting::inverse(local)?))
                }else{None};
                instance.modifiers.clear();
                (instance,input_alpha,rect,delta,correction)
            };
            // Generated instances use vector bounds so rotated copies have coverage.
            // Keep the legacy plain-solid CPU/compute contract unchanged.
            if rect && instance.shape.is_none() {
                instance.shape = Some(crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0., 0.], evaluate::material(doc, &instance).0],
                });
            }
            if i > 0 && generator{
                let generated = crate::mograph::instance_name(l,i);
                let mut n=0;
                instance.id=generated.clone();
                while !used.insert(instance.id.clone()){
                    n+=1;
                    instance.id=format!("{generated}-{n}");
                }
            }else if i > 0 {
                let mut n = i;
                loop {
                    let name = format!("modifier-instance-{n}");
                    if used.insert(name.clone()) {
                        instance.id = name;
                        break;
                    }
                    n += 1;
                }
            }
            let correction = parenting::multiply(matrix, parenting::correction(doc, l, time)?);
            let correction=if let Some(c)=collection.as_ref().filter(|c|c.transform!=crate::parenting3d::IDENTITY){
                let t=c.transform;let local_group=[t[0],t[4],t[1],t[5],t[3],t[7]];
                let local=parenting::local(l,time)?;
                let conjugated=parenting::multiply(parenting::multiply(local,local_group),parenting::inverse(local)?);
                parenting::multiply(correction,conjugated)
            }else{correction};
            let correction=instance_source_correction.map_or(correction,|delta|parenting::multiply(correction,delta));
            links.insert(
                instance.id.clone(),
                serde_json::to_value(parenting::Link {
                    parent: None,
                    offset: correction,
                })
                .unwrap(),
            );
            instance.opacity = evaluate::layer_values(l, time)?.1 * alpha * input_alpha;
            instance.tracks.retain(|t| t.property != "opacity");
            instance.expressions.remove("opacity");
            if instance_source_delta.is_some(){instance.animation_nodes.retain(|n|n.target!=crate::animation_nodes::Target::Opacity);}
            order.push(instance.id.clone());
            provenance
                .entry(l.id.clone())
                .or_default()
                .push(instance.id.clone());
            layers.push(instance);
        }
    }
    d.composition_mut().layers = layers;
    d.composition_mut().layer_order = order;
    d.extensions
        .insert(SPATIAL_EXT.into(), serde_json::Value::Object(spatial));
    for (from, to) in surfaces {
        crate::lighting::copy_surface(&mut d, &from, &to)?;
    }
    d.extensions
        .insert(parenting::EXT.into(), serde_json::Value::Object(links));
    if !d
        .required_features
        .iter()
        .any(|f| f == "layer-parenting.v1")
    {
        d.required_features.push("layer-parenting.v1".into());
    }
    if !d.required_features.iter().any(|f| f == "shape-masks.v1") {
        d.required_features.push("shape-masks.v1".into());
    }
    Ok((d, provenance))
}

/// Stable editor-only channel address. IDs cannot contain '/'.
pub fn channel(id: &str, parameter: &str) -> String {
    format!("modifier/{id}/{parameter}")
}
pub fn address(property: &str) -> Option<(&str, &str)> {
    let (id, parameter) = property.strip_prefix("modifier/")?.split_once('/')?;
    PARAMETERS
        .iter()
        .any(|p| p.0 == parameter)
        .then_some((id, parameter))
}
/// Disposable editing projection; never serialize this view. The document keeps tracks nested.
pub fn edit_layer(layer: &Layer) -> Layer {
    let mut view = layer.clone();
    view.tracks.retain(|t| address(&t.property).is_none());
    for m in &layer.modifiers {
        for t in &m.tracks {
            let mut t = t.clone();
            t.property = channel(&m.id, &t.property);
            view.tracks.push(t);
        }
    }
    view
}
pub fn edit_document(doc: &Document) -> Document {
    let mut view = doc.clone();
    for c in &mut view.compositions {
        for l in &mut c.layers {
            *l = edit_layer(l);
        }
    }
    view
}
pub fn finish_edit(doc: &mut Document) -> Result<()> {
    for c in &mut doc.compositions {
        for l in &mut c.layers {
            for m in &mut l.modifiers {
                m.tracks.clear();
            }
            let tracks = std::mem::take(&mut l.tracks);
            for t in tracks {
                if address(&t.property).is_some() {
                    set_track(l, &t)?;
                } else {
                    l.tracks.push(t);
                }
            }
        }
    }
    if doc.compositions.iter().flat_map(|c|&c.layers).filter(|l|crate::mograph3d::generator(l)).flat_map(|l|&l.modifiers).any(crate::mograph::uses_matrix3d){crate::editor::feature(doc,crate::mograph::MATRIX_3D_FEATURE);}
    Ok(())
}
pub fn set_track(layer: &mut Layer, track: &Track) -> Result<()> {
    let (id, p) = address(&track.property).ok_or_else(|| {
        error(
            "INVALID_PROPERTY",
            &track.property,
            "Invalid modifier channel",
        )
    })?;
    let m = layer
        .modifiers
        .iter_mut()
        .find(|m| m.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", id, "Destination modifier is missing"))?;
    let mut t = track.clone();
    t.property = p.into();
    m.tracks.retain(|t| t.property != p);
    m.tracks.push(t);
    Ok(())
}

/// Additional axes are optional in old 2D stacks.
pub fn spatial_parameter(p: &str) -> bool {
    matches!(p, "z" | "rotationX" | "rotationY")||instance_axis_parameter(p)
}
pub type Matrix3 = [[f64; 4]; 4];
pub const IDENTITY3: Matrix3 = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];
const SPATIAL_EXT: &str = "org.aetherflow.render-modifier-matrices";
pub fn render_matrix(doc: &Document, l: &Layer) -> Matrix3 {
    doc.extensions
        .get(SPATIAL_EXT)
        .and_then(|v| v.get(&l.id))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(IDENTITY3)
}
pub fn point3(m: Matrix3, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| m[i][3] + (0..3).map(|j| m[i][j] * p[j]).sum::<f64>())
}
fn multiply3(a: Matrix3, b: Matrix3) -> Matrix3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}
fn around3(p: [f64; 3], translation: [f64; 3], rotation: [f64; 3], scale: f64) -> Matrix3 {
    let mut m = IDENTITY3;
    for (i, row) in m.iter_mut().enumerate().take(3) {
        row[i] = scale;
    }
    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
        let (s, c) = rotation[axis].to_radians().sin_cos();
        let mut r = IDENTITY3;
        r[a][a] = c;
        r[a][b] = -s;
        r[b][a] = s;
        r[b][b] = c;
        m = multiply3(r, m);
    }
    let q = point3(m, p);
    for i in 0..3 {
        m[i][3] = p[i] + translation[i] - q[i];
    }
    m
}
/// Per-instance offsets use an orthonormal frame extracted from the current
/// placement (prior local scale is not applied to translation). XYZ scale is
/// always along the instance axes; rotation/translation can be Local or World.
/// Positive scales and rigid rotations keep an orthogonal placement orthogonal.
fn instance_offset3(matrix:Matrix3,anchor:[f64;3],pivot:[f64;3],translation:[f64;3],rotation:[f64;3],uniform:f64,axes:[f64;3],local:bool)->Result<Matrix3>{
    if !local&&axes==[1.;3]{return Ok(multiply3(around3(pivot,translation,rotation,uniform),matrix));}
    if translation==[0.;3]&&rotation==[0.;3]&&uniform==1.&&axes==[1.;3]{return Ok(matrix);}
    use crate::curve3d as curve;
    let mut basis=[[0.;3];3];
    for (i,b) in basis.iter_mut().enumerate(){
        let v=[matrix[0][i],matrix[1][i],matrix[2][i]];
        let length=curve::dot(v,v).sqrt();
        if !length.is_finite()||length<1e-9{return Err(error("INVALID_MOGRAPH_TRANSFORM","modifiers","Local axes require a nonsingular instance frame"));}
        *b=v.map(|x|x/length);
    }
    if curve::dot(basis[0],basis[1]).abs()>1e-9||curve::dot(basis[0],basis[2]).abs()>1e-9||curve::dot(basis[1],basis[2]).abs()>1e-9{
        return Err(error("INVALID_MOGRAPH_TRANSFORM","modifiers","Local offsets or axis scaling cannot use a sheared instance frame"));
    }
    let mut scaled=matrix;
    // Scaling changes each column without moving its evaluated local pivot.
    for i in 0..3 {for j in 0..3{scaled[j][i]*=axes[i]*uniform;}}
    let scaled_pivot=point3(scaled,anchor);
    for i in 0..3{scaled[i][3]+=pivot[i]-scaled_pivot[i];}
    if !local{return Ok(multiply3(around3(pivot,translation,rotation,1.),scaled));}
    let mut frame=IDENTITY3;
    let mut inverse=IDENTITY3;
    for i in 0..3{for j in 0..3{frame[j][i]=basis[i][j];inverse[i][j]=basis[i][j];}}
    let local_rotation=around3([0.;3],[0.;3],rotation,1.);
    let mut world_rotation=multiply3(multiply3(frame,local_rotation),inverse);
    let world_translation=point3(frame,translation);
    let q=point3(world_rotation,pivot);
    for i in 0..3{world_rotation[i][3]=pivot[i]+world_translation[i]-q[i];}
    Ok(multiply3(world_rotation,scaled))
}
/// World-space post-transform; uniform scales preserve an exact similarity transform.
pub fn instances3(l: &Layer, time: Time, anchor: [f64; 3]) -> Result<Vec<(Matrix3, f64)>> {
    instances3_in(None,l,time,anchor)
}
pub fn instances3_in(doc:Option<&Document>,l:&Layer,time:Time,anchor:[f64;3])->Result<Vec<(Matrix3,f64)>>{
    Ok(instances3_with_source_delay(doc,l,time,anchor)?.into_iter().map(|(m,a,_)|(m,a)).collect())
}
/// Separate inherited mesh-clock lane. Existing stage control/field samples
/// stay on their original incoming-instance clock; only source motion
/// accumulates distribution copy rank and downstream per-instance rank.
/// Ordinary non-MoGraph 3D modifiers retain exactly the previous behavior.
pub(crate) fn instances3_with_source_delay(doc:Option<&Document>,l:&Layer,time:Time,anchor:[f64;3])->Result<Vec<(Matrix3,f64,f64)>>{
    use crate::mograph::{self,Node};
    let inherit_mesh=crate::mograph3d::generator(l);
    let mut out = vec![(IDENTITY3, 1., 0.)];
    let mut keys=vec![0u32];
    let Some(stages)=mograph::execution_stages(l)? else{return Ok(Vec::new());};
    for m in stages.into_iter().filter(|m|m.enabled) {
        let copies=mograph::copies(m);
        let limit=if inherit_mesh{crate::mograph3d::MAX_GROUP_INSTANCES}else{MAX_GPU_LAYER_SUBSET_INSTANCES};
        if copies==0||copies>64||out.len().checked_mul(copies as usize).is_none_or(|n|n>limit){return Err(error("LIMIT_EXCEEDED",&l.id,"3D distribution descriptor budget"))}
        let surface_samples=if m.kind=="surface"{crate::mograph3d::surface_samples(doc,m,time)?}else{vec![]};
        let frames=if m.kind=="surface"{surface_samples.iter().map(|sample|sample.frame).collect()}else{crate::mograph3d::path_frames(doc,m,time)?};
        let mut next_keys=vec![];
        let mut next = Vec::new();
        let mut ranks: Vec<usize> = (0..out.len()).collect();
        if m.shuffle {
            ranks.sort_by(|a, b| random(m.seed, *a as u32).total_cmp(&random(m.seed, *b as u32)));
        }
        let mut rank_by_index=vec![0usize;out.len()];
        for (rank,index) in ranks.into_iter().enumerate(){rank_by_index[index]=rank;}
        let authored_delay=m.value("delay",time)?;
        let distribution=mograph::is_distribution(m);
        let source_stagger=inherit_mesh&&m.per_instance&&authored_delay>0.;
        let mut copy_ranks:Vec<u32>=if source_stagger&&distribution{(0..copies).collect()}else{Vec::new()};
        if !copy_ranks.is_empty()&&m.shuffle{
            copy_ranks.sort_by(|a,b|random(m.seed,*a).total_cmp(&random(m.seed,*b)));
        }
        for (i, (matrix, alpha, inherited_delay)) in out.iter().enumerate() {
            let rank = if m.per_instance {
                rank_by_index[i]
            } else {
                0
            };
            let delay = authored_delay * rank as f64;
            let t = (time.seconds() - delay).max(0.);
            let sample = if delay == 0. {
                time
            } else {
                Time::new((t * 1e6).round() as i64, 1000000)?
            };
            let mut values = [0.; 6];
            for (j, p) in ["x", "y", "z", "rotationX", "rotationY", "rotation"]
                .iter()
                .enumerate()
            {
                values[j] = m.value(p, sample)?;
            }
            let pivot = if m.per_instance {
                point3(*matrix, anchor)
            } else {
                anchor
            };
            let w=mograph::weight_at(l,m,sample,point3(*matrix,anchor))?;
            for copy in 0..copies {
                let cell=if let Some(Node::Grid{rows})=m.node{
                    (copy%m.copies,(copy/m.copies)%rows,copy/(m.copies*rows))
                }else{(copy,0,0)};
                let key=if mograph::is_distribution(m){
                    m.id.bytes().fold(keys[i],|h,b|h.wrapping_mul(16777619)^b as u32)
                        .wrapping_mul(7919).wrapping_add(cell.0+64*cell.1+4096*cell.2)
                }else{keys[i]};
                next_keys.push(key);
                let mut v = values;
                let mut scale = m.value("scale", sample)?;
                let instance_axes=inherit_mesh&&m.per_instance&&matches!(m.kind.as_str(),"transform"|"randomize");
                let mut axis_scale=[1.;3];
                match m.kind.as_str() {
                    "radial"=>{
                        let Some(Node::Radial{axis,orient})=m.node else{return Err(error("INVALID_MOGRAPH_RADIAL",&m.id,"Missing typed radial stage"));};
                        let (p,r)=mograph::radial_pose(axis,orient,m.value("radialRadius",sample)?,m.value("radialArc",sample)?,m.value("radialOffset",sample)?,copy,copies);
                        v=[p[0],p[1],p[2],r[0],r[1],r[2]];scale=1.;
                    }
                    "grid"=>{v=[v[0]*cell.0 as f64,v[1]*cell.1 as f64,if cell.2==0{0.}else{v[2]*cell.2 as f64},0.,0.,0.];scale=1.;}
                    "transform" if m.field_id.is_some()=>{v=v.map(|x|x*w);scale=1.+(scale-1.)*w;}
                    "randomize"=>{
                        let seed=m.seed.wrapping_add(if m.per_instance{keys[i]}else{0});
                        for (j,x) in v.iter_mut().enumerate(){*x*=w*(2.*random(seed,j as u32+1)-1.)}
                        scale=1.;
                        if instance_axes{for (j,name) in ["randomScaleX","randomScaleY","randomScaleZ"].into_iter().enumerate(){
                            axis_scale[j]=1.+m.value(name,sample)?*w*(2.*random(seed,j as u32+7)-1.);
                        }}
                    }
                    "array" => {
                        for a in &mut v {
                            *a *= copy as f64;
                        }
                        scale = scale.powi(copy as i32);
                    }
                    "drift" => {
                        for a in &mut v {
                            *a *= t;
                        }
                        scale = 1.;
                    }
                    "wiggle" => {
                        let phase = t * m.value("frequency", sample)?;
                        let seed = m.seed.wrapping_add(if m.per_instance {
                            (i as u32).wrapping_mul(7919)
                        } else {
                            0
                        });
                        for (j, a) in v.iter_mut().enumerate() {
                            *a *= noise(seed.wrapping_add([0, 17, 53, 71, 97, 37][j]), phase);
                        }
                        scale = 1.;
                    }
                    _ => (),
                }
                if instance_axes&&m.kind=="transform"{
                    for (j,name) in ["scaleX","scaleY","scaleZ"].into_iter().enumerate(){axis_scale[j]=1.+(m.value(name,sample)?-1.)*w;}
                }
                let op=if matches!(m.kind.as_str(),"path"|"surface"){*frames.get(copy as usize).ok_or_else(||error("INVALID_MOGRAPH_PATH",&l.id,"Missing spatial frame"))?}
                    else{around3(pivot,[v[0],v[1],v[2]],[v[3],v[4],v[5]],scale)};
                let local=instance_axes&&m.instance_transform_space==Some(InstanceTransformSpace::Local);
                let result=if instance_axes&&(local||axis_scale!=[1.;3]){
                    instance_offset3(*matrix,anchor,pivot,[v[0],v[1],v[2]],[v[3],v[4],v[5]],scale,axis_scale,local)?
                }else{multiply3(op,*matrix)};
                let norm = (0..3)
                    .map(|i| result[i][0] * result[i][0])
                    .sum::<f64>()
                    .sqrt();
                if result
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite() || v.abs() > 1e12)
                    || norm < 1e-9
                {
                    return Err(error(
                        "INVALID_TRANSFORM",
                        "modifiers",
                        "3D modifier transform overflow or singular scale",
                    ));
                }
                let density=if distribution&&m.field_id.is_some(){
                    let weight=mograph::weight_at(l,m,sample,point3(result,anchor))?;
                    if weight>=1.||(weight>0.&&random(m.seed,key)<weight){1.}else{0.}
                }else{1.};
                let surface_gate=if m.kind=="surface"&&surface_samples.get(copy as usize).is_some_and(|sample|!sample.enabled){0.}else{1.};
                next.push((
                    result,
                    alpha*density*surface_gate * match m.kind.as_str(){
                        "array"=>m.value("opacity",sample)?.powi(copy as i32),
                        "grid"|"path"|"surface"|"radial"|"randomize"=>1.,
                        "transform" if m.field_id.is_some()=>1.+(m.value("opacity",sample)?-1.)*w,
                        _=>m.value("opacity",sample)?,
                    },
                    *inherited_delay+if source_stagger {
                        if distribution {
                            authored_delay*copy_ranks.iter().position(|v|*v==copy).unwrap_or(copy as usize)as f64
                        }else{delay}
                    }else{0.},
                ));
            }
        }
        keys=next_keys;
        out = next;
    }
    Ok(out)
}
