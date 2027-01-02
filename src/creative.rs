//! General native creative operations. No inference, shell, or model-chosen file paths.
pub(crate) mod background_review;
pub mod scene_controls;
pub mod procedural_height;
pub mod graph_material;
pub mod curve3d;
pub mod workflow;
use crate::{
    document::{Document, Layer, ProjectItem, Shape, Time, Track},
    error,
    session::Command,
    Result,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const AUDIO_MICROFADES_EXTENSION: &str = "org.aetherflow.audio-microfades.v1";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextStyle {
    pub content: String,
    pub font_id: String,
    pub size: f64,
    #[serde(default)]
    pub tracking: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading: Option<f64>,
    #[serde(default = "white", deserialize_with = "text_srgb_color")]
    pub color: [u8; 4],
    #[serde(default = "start")]
    pub alignment: String,
    #[serde(default = "regular")]
    pub weight: u16,
    #[serde(default = "normal")]
    pub font_style: String,
    #[serde(default)]
    pub stroke_width: f64,
    #[serde(default = "white")]
    pub stroke: [u8; 4],
}
fn text_srgb_color<'de, D>(deserializer: D) -> std::result::Result<[u8; 4], D::Error>
where D: serde::Deserializer<'de> {
    let value = Value::deserialize(deserializer)?;
    let Some(hex) = value.as_str() else {
        return serde_json::from_value(value).map_err(serde::de::Error::custom);
    };
    if !matches!(hex.len(), 7 | 9) || !hex.starts_with('#')
        || !hex.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err(serde::de::Error::custom("Use #RRGGBB or #RRGGBBAA for exact sRGB text color"));
    }
    let mut rgba = [255; 4];
    for (index, channel) in rgba.iter_mut().enumerate().take((hex.len()-1)/2) {
        *channel = u8::from_str_radix(&hex[1+index*2..3+index*2],16)
            .map_err(serde::de::Error::custom)?;
    }
    Ok(rgba)
}

/// Internally tagged Operations deserialize through Serde's content buffer.
/// JSON object keys remain strings in that buffer, unlike direct numeric-key
/// JSON maps. Parse their canonical decimal form explicitly, retaining the
/// native usize map and the existing documented wire object.
fn text_baseline_offsets_wire<'de,D>(deserializer:D)->std::result::Result<BTreeMap<usize,f64>,D::Error>
where D:serde::Deserializer<'de>{
    let wire=BTreeMap::<String,f64>::deserialize(deserializer)?;
    if wire.len()>256{return Err(serde::de::Error::custom("At most 256 character baseline offsets"));}
    wire.into_iter().map(|(key,value)|{
        let index=key.parse::<usize>().map_err(|_|serde::de::Error::custom("Baseline keys must be zero-based canonical decimal Unicode character indices"))?;
        if index.to_string()!=key{return Err(serde::de::Error::custom("Baseline keys must use canonical decimal indices, e.g. \"2\""));}
        if !value.is_finite()||value.abs()>512.{return Err(serde::de::Error::custom("Baseline offset must be a finite number from -512 to 512"));}
        Ok((index,value))
    }).collect()
}

fn white() -> [u8; 4] {
    [255; 4]
}
fn start() -> String {
    "start".into()
}
fn regular() -> u16 {
    400
}
fn normal() -> String {
    "normal".into()
}
// Bounded machine-readable diagnostics for private external trial builds.
pub(crate) fn batch_diagnostics_enabled() -> bool {
    option_env!("AFS_PRIVATE_MCP_BATCH_DIAGNOSTICS")==Some("1")
}
pub(crate) fn batch_operation_kind(op:&Operation)->&'static str {
    match op {
        Operation::Shape{..}=>"shape",
        Operation::ProceduralHeight{..}=>"proceduralHeight",
        Operation::GraphMaterial{..}=>"graphMaterial",
        Operation::AssignExistingMaterial{..}=>"assignExistingMaterial",
        Operation::MaterialInstanceVariation{..}=>"materialInstanceVariation",
        Operation::LightLinkGroup{..}=>"lightLinkGroup",
        Operation::Property{..}=>"property",
        Operation::Transform3d{..}=>"transform3d",
        Operation::Track{..}=>"track",
        Operation::Order{..}=>"order",
        _=>"other",
    }
}
pub(crate) fn batch_index_error(index:usize,kind:&str,e:crate::Error)->crate::Error {
    if !batch_diagnostics_enabled(){return e;}
    let kind=match kind {"shape"=>"shape","property"=>"property","transform3d"=>"transform3d","track"=>"track","order"=>"order",_=>"other"};
    let field=match e.path.as_str() {
        "layer"=> "layer", "compositionId"|"composition"=> "compositionId",
        "property"=>"property","track"=>"track","keys"=>"keys","time"=>"time",
        "value"=>"value","color"=>"color","size"=>"size","shape"=>"shape",
        "source"=>"source","id"=>"id","name"=>"name","position"=>"position",
        "interpolation"=>"interpolation","journal"=>"journal","operation"=>"operation",
        _=>match e.code.as_str(){
            "INVALID_VALUE" if matches!(kind,"property"|"track")=>"value",
            "INVALID_TRACK" if kind=="track"=>"keys",
            "INVALID_TIME" if kind=="track"=>"time",
            "MISSING_OBJECT" if matches!(kind,"property"|"track"|"order")=>"layer",
            _=>"operation",
        },
    };
    let (code,message)=match e.code.as_str(){
        "MISSING_OBJECT" =>("MISSING_OBJECT","A reference does not resolve in this scratch composition."),
        "PERMISSION_DENIED"=>("PERMISSION_DENIED","The operation is outside the current grant."),
        "LIMIT_EXCEEDED"=>("LIMIT_EXCEEDED","The batch exceeds its native bound."),
        "UNSUPPORTED_PROPERTY"=>("UNSUPPORTED_PROPERTY","The selected native property is unsupported."),
        "INVALID_REFERENCE"=>("INVALID_REFERENCE","The operation contains an invalid reference."),
        "INVALID_ARGUMENTS"=>("INVALID_ARGUMENTS","The operation does not match its native schema."),
        "INVALID_VALUE"=>("INVALID_VALUE","The native value has the wrong type or range."),
        "INVALID_TRACK"=>("INVALID_TRACK","The native keyframe track is invalid."),
        "INVALID_TIME"=>("INVALID_TIME","The native keyframe time is invalid."),
        _=>("INVALID_ARGUMENTS","Native validation rejected the operation."),
    };
    error(code,&format!("operations[{index}].{kind}.{field}"),message)
}
pub(crate) fn validate_batch_wire(value:&serde_json::Value)->Result<()> {
    if !batch_diagnostics_enabled() || value["kind"]!="batch"{return Ok(())}
    if let Some(rows)=value["operations"].as_array().filter(|r|r.len()<=32) {
        for (i,row) in rows.iter().enumerate(){
            if let Err(e)=serde_json::from_value::<Operation>(row.clone()){
                let detail=e.to_string();
                let field=if matches!(row["kind"].as_str(),Some("shape"|"property"|"track"|"order")){
                    ["id","name","size","position","color","layer","layers","property","value","track","keys","time","interpolation"]
                      .into_iter().find(|f|detail.starts_with(&format!("missing field `{f}`"))).unwrap_or("operation")
                }else{"operation"};
                return Err(batch_index_error(i,row["kind"].as_str().unwrap_or("other"),
                    error("INVALID_ARGUMENTS",field,"Invalid native shape")));
            }
        }
    }
    Ok(())
}

/// Explicit opt-in for a live, modelable Shape asset. Existing path
/// operations remain ordinary editable vector solids when omitted.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PathSourceKind {
    Solid,
    Shape,
}
pub(crate) fn validate_new_path_ids(doc:&Document,id:&str,asset_id:&str)->Result<()> {
    if id==asset_id || !crate::primitives::object_id_fresh(doc,id)
        || !crate::primitives::object_id_fresh(doc,asset_id) {
        return Err(error("INVALID_REFERENCE","path.assetId","Choose distinct fresh native layer and asset IDs; a path creation cannot replace existing objects."));
    }
    Ok(())
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Operation {
    NullLayer{id:String,asset_id:String,name:String,spatial:bool},
    Anchor3d{layer:String,anchor:[f64;3],time:Time},
    Rigging{layer:String,constraints:Vec<crate::rigging::Constraint>},
    TwoBoneIk{layer:String,constraint:crate::ik::Constraint},
    RemoveTwoBoneIk{layer:String},
    CubeUvPlacement{layer:String,placements:Vec<crate::uv_placement::Placement>},
    WorkflowEdit { edit: Box<workflow::Edit> },
    Path {
        id: String,
        asset_id: String,
        name: String,
        geometry: crate::document::PathGeometryV1,
        size: [f64; 2],
        position: [f64; 2],
        color: [f64; 4],
        #[serde(default, skip_serializing_if="Option::is_none")]
        source_kind: Option<PathSourceKind>,
        #[serde(default)]
        style: Option<crate::document::PathStyleV1>,
    },
    EditPath {
        layer: String,
        asset_id: String,
        geometry: crate::document::PathGeometryV1,
    },
    Reassign {
        layer: String,
        source: String,
    },
    Batch {
        operations: Vec<Operation>,
    },
    Timing {
        layer: String,
        value: Option<crate::document::LayerTiming>,
    },
    AudioMicrofade {
        layer: String,
        #[serde(rename = "fadeInMs")]
        fade_in_ms: u8,
        #[serde(rename = "fadeOutMs")]
        fade_out_ms: u8,
    },
    Blend {
        layer: String,
        value: String,
    },
    /// Same-composition native track matte; null clears the independent link.
    TrackMatte { layer:String, value:Option<crate::document::TrackMatte> },
    PathStyle {
        layer: String,
        value: Option<crate::document::PathStyleV1>,
    },
    Modifiers {
        layer: String,
        value: Vec<crate::modifiers::Modifier>,
    },
    Distribute {
        layers: Vec<String>,
        axis: String,
        start: f64,
        end: f64,
    },
    Instance {
        source: String,
        id: String,
        name: String,
        position: [f64; 2],
    },
    AdjustmentLayer { id:String, name:String },
    /// Append or patch one native supported stock effect without replacing other rows.
    LayerEffect { layer:String, effect_id:String, #[serde(default)] effect_kind:Option<String>, #[serde(default)] enabled:Option<bool>, #[serde(default)] amount:Option<f64>, #[serde(default)] params:std::collections::BTreeMap<String,f64> },
    Shape {
        id: String,
        name: String,
        size: [f64; 2],
        position: [f64; 2],
        color: [f64; 4],
        #[serde(default)]
        shape: Option<Shape>,
    },
    Text {
        id: String,
        name: String,
        position: [f64; 2],
        style: TextStyle,
    },
    TextStyle {
        layer: String,
        style: TextStyle,
    },
    TextContent {
        layer: String,
        content: String,
    },
    TextBaselines {layer:String,#[serde(deserialize_with="text_baseline_offsets_wire")] offsets:BTreeMap<usize,f64>},
    GuideLayer {layer:String,enabled:bool},
    Solo {layer:String,enabled:bool},
    ScaleLink {layer:String,linked:bool},
    Property {
        layer: String,
        property: String,
        value: Value,
    },
    Track {
        layer: String,
        track: Track,
    },
    RemoveTrack {
        layer: String,
        property: String,
    },
    Remove {
        layer: String,
    },
    Duplicate {
        layer: String,
        id: String,
        name: String,
    },
    Order {
        layers: Vec<String>,
    },
    Parent {
        layer: String,
        parent: Option<String>,
        time: Time,
    },
    #[serde(rename="curve3d")]
    Curve3d { settings:Box<curve3d::Settings> },
    #[serde(rename="editCurve3d")]
    EditCurve3d { settings:Box<curve3d::Settings> },
    ProfileSolid { solid:crate::profile_solid::Solid },
    ModelCube { source:String,steps:Vec<crate::quad_model::Step> },
    ExtrudeShape { shape:String, depth:f64 },
    Primitive {
        primitive: String,
    },
    #[serde(rename="object3d")]
    Object3d { object: Box<crate::primitives::ObjectSpec> },
    Camera {
        view: crate::editor_camera::Navigation,
    },
    Light {
        light_kind: crate::scene_lights::Kind,
    },
    LightSettings { layer:String, settings:crate::scene_lights::SettingsEdit },
    RenderSettings { settings:scene_controls::RenderSettingsPatch },
    CameraDofMethod { layer:String, method:crate::scene_render_settings::DepthOfFieldMethod },
    MappedTextMaterial { material:Box<scene_controls::MappedTextMaterial> },
    SurfaceSettings { layer:String, settings:Box<scene_controls::SurfacePatch> },
    ProceduralHeight {layer:String,settings:Box<procedural_height::Settings>},
    GraphMaterial {settings:Box<graph_material::Settings>},
    AssignExistingMaterial {material_id:String,layers:Vec<String>},
    MaterialInstanceVariation{layer:String,value:Option<crate::material_instance_variation::Variation>},
    LightLinkGroup{settings:Box<crate::light_linking::Create>},
    EditDeformation {layer:String,asset_id:String,steps:Vec<crate::deformation::Step>},
    AttachStoneGraph {layer:String,asset_id:String},
    EditRoundedEdgeRelief {layer:String,asset_id:String,enabled:bool,#[serde(default)] linear_levels:Option<[u8;2]>},
    EditStoneModifiers {layer:String,asset_id:String,steps:Vec<crate::stone_modifiers::Step>},
    #[serde(rename = "transform3d")]
    Transform3d {
        layer: String,
        position: [f64; 3],
        rotation: [f64; 3],
        scale: [f64; 3],
    },
    Material {
        layer: String,
        surface: Box<crate::lighting::Surface>,
        light: crate::lighting::Light,
    },
    TextExtrusion {
        layer: String,
        value: Option<crate::text3d::Extrusion>,
    },
    Masks {
        layer: String,
        masks: Vec<crate::document::Mask>,
    },
    Effects {
        layer: String,
        effects: Vec<crate::document::Effect>,
    },
    Align {
        layers: Vec<String>,
        axis: String,
        coordinate: f64,
    },
    Stagger {
        layers: Vec<String>,
        property: String,
        from: Value,
        to: Value,
        start: Time,
        duration: Time,
        step: Time,
        interpolation: String,
    },
}
/// Strict local stock image effect tier: no source IDs, simulations, file bake or plugins outside shipped identity.
pub fn headless_stock_image_effect(kind:&str)->bool {
    use crate::effects as e;
    let native_scalar=matches!(kind,"exposure"|"contrast"|"saturation"|"hue"|"grayscale"|"invert"|"tint"|"curves"|"studio.aetherflow.color-gain"|"studio.aetherflow.invert"|"studio.aetherflow.exposure"|"studio.aetherflow.grayscale"|"studio.aetherflow.contrast"|"studio.aetherflow.saturation"|"studio.aetherflow.tint"|"studio.aetherflow.curves");
    let stock_extra=matches!(kind,"studio.aetherflow.levels"|"studio.aetherflow.hue-saturation"|e::COLOR_BALANCE_ID|e::BRIGHTNESS_CONTRAST_ID|e::VIBRANCE_ID|e::FRACTAL_NOISE_ID|e::GRID_ID|e::GRADIENT_PACKAGE_ID|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise");
    if !native_scalar&&!stock_extra{return workflow::stock_effect(kind).is_ok();}
    // Match Studio's actual backend availability. A known GPU legacy alias
    // requires its registered, enabled exact shipped package, not CPU fallback.
    if native_scalar&&!crate::gpu_effects::is_gpu_effect(kind){return true;}
    let package=crate::plugin_api::external_replacement_for_legacy_effect(kind).unwrap_or(kind);
    if let Some((plugin,true))=crate::plugin_api::external_effect_plugin(package){if let Ok(shader)=crate::plugin_api::load_gpu_effect_shader(&plugin){return crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader);}}
    false
}
/// Native layer settings share Session validation and undo with all other edits.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum LayerSetting {
    GuideLayer {enabled:bool},
    Timing {
        value: Option<crate::document::LayerTiming>,
    },
    AudioMicrofade {
        fade_in_ms: u8,
        fade_out_ms: u8,
    },
    Blend {
        value: String,
    },
    TrackMatte { value:Option<crate::document::TrackMatte> },
    PathStyle {
        value: Option<crate::document::PathStyleV1>,
    },
    Modifiers {
        value: Vec<crate::modifiers::Modifier>,
    },
}
impl Operation {
    pub fn text_preparations(&self) -> usize {
        match self {
            Self::Batch { operations } => operations.iter().map(Self::text_preparations).sum(),
            Self::Text { .. } | Self::TextStyle { .. } | Self::TextContent { .. } | Self::TextBaselines{..} => 1,
            _ => 0,
        }
    }
}
#[derive(Clone)]
pub struct Resources {
    pub root: PathBuf,
    pub fonts: BTreeMap<String, PathBuf>,
    pub references: Vec<crate::creative_knowledge::ApprovedReference>,
    existing_workflows: BTreeMap<String,String>,
}
impl Resources {
    /// Host-side explicit ID enrollment. No model-facing operation can create
    /// this policy. Scope and ownership are rechecked for each invocation.
    pub fn with_existing_workflows(mut self,doc:&Document,comp:&str,ids:&[String],readable:&dyn Fn(&str)->bool)->Result<Self>{
        if ids.len()>8||ids.iter().collect::<std::collections::BTreeSet<_>>().len()!=ids.len(){return Err(error("PERMISSION_DENIED","workflowScope","Choose at most 8 distinct exact workflow IDs"));}
        for wid in ids{workflow::authorize_existing(doc,comp,wid,readable)?;self.existing_workflows.insert(wid.clone(),comp.into());}Ok(self)
    }
    /// Explicit project-owner authorization only. Existing graph IDs are
    /// bounded by the real workflow-book limits and still require the exact
    /// native consumer/typed/source certificate. Never grant a wildcard.
    pub fn with_project_workflows(mut self,doc:&Document,readable:&dyn Fn(&str)->bool)->Result<Self>{
        let book=crate::workflows::read(doc).map_err(|e|error("INVALID_ARGUMENTS","workflowScope",&e))?;
        for w in &book.workflows{
            if let Some(comp)=workflow::project_workflow_owner(doc,w)?{
                if workflow::authorize_existing(doc,&comp,&w.id,readable).is_ok(){
                    self.existing_workflows.insert(w.id.clone(),comp);
                }
            }
        }
        Ok(self)
    }
    pub(crate) fn existing_workflow(&self,comp:&str,wid:&str)->bool{self.existing_workflows.get(wid).map(String::as_str)==Some(comp)}
    pub(crate) fn scope_document(&self,doc:&Document,comp:&str,readable:&dyn Fn(&str)->bool)->Result<Option<Document>>{
        if !self.existing_workflows.values().any(|owner|owner==comp){return Ok(None)}
        let mut next=doc.clone();for(wid,owner)in &self.existing_workflows{if owner==comp{next=workflow::authorize_existing(&next,comp,wid,readable)?;}}Ok(Some(next))
    }
    pub fn with_references(mut self, root: &Path) -> Result<Self> {
        self.references = crate::creative_knowledge::load_references(root)?;
        Ok(self)
    }
    /// Explicit operator startup configuration, never read from model arguments.
    pub fn with_operator_references(self) -> Result<Self> {
        match std::env::var_os("AETHERFLOW_MCP_REFERENCES") {
            Some(root) => self.with_references(Path::new(&root)),
            None => Ok(self),
        }
    }
    pub fn new(root: &Path, fonts: BTreeMap<String, PathBuf>) -> Result<Self> {
        if !root.is_dir()
            || root.canonicalize().ok().as_deref() != Some(root)
            || fonts.len() > 128
            || fonts
                .values()
                .any(|p| !p.is_file() || p.canonicalize().ok().as_deref() != Some(p.as_path()))
        {
            return Err(error(
                "PERMISSION_DENIED",
                "resources",
                "Use a canonical host asset root and at most 128 host-selected regular fonts",
            ));
        }
        Ok(Self {
            root: root.into(),
            fonts,
            references: vec![],
            existing_workflows: Default::default(),
        })
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextAsset {
    pub(crate) item: ProjectItem,
    pub(crate) style: crate::text::TextSource,
    pub(crate) outline: String,
}
/// A stroke needs native path geometry. Use editable cubic controls, not a
/// prerendered image. An ordinary unstroked ellipse can keep its native primitive.
pub fn geometric_primitive_path(ellipse:bool,size:[f64;2])->crate::document::PathGeometryV1 {
    let [w,h]=size;
    let points=if ellipse{
        let [x,y]=[w/2.,h/2.]; let [kx,ky]=[x*0.5522847498307936,y*0.5522847498307936];
        vec![[x,0.],[x-kx,0.],[x+kx,0.],[w,y],[w,y-ky],[w,y+ky],
             [x,h],[x+kx,h],[x-kx,h],[0.,y],[0.,y+ky],[0.,y-ky]]
    } else {
        [[0.,0.],[w,0.],[w,h],[0.,h]].into_iter().flat_map(|p|[p;3]).collect()
    };
    crate::document::PathGeometryV1{version:1, geometry_modifiers: vec![],closed:true,points}
}
pub fn solid(
    id: String,
    name: String,
    size: [f64; 2],
    position: [f64; 2],
    color: [f64; 4],
    shape: Option<Shape>,
) -> Layer {
    // Creation coordinates retain their existing top-left meaning, but the
    // layer uses the same centered pivot as a manually created layer.
    let mut layer: Layer = serde_json::from_value(json!({"id":id,"name":name,"type":"solid","size":size,"position":position,"colorLinear":color,"opacity":1.,"visible":true,"blend":"normal","tracks":[],"shape":shape})).unwrap();
    crate::editor::center_new_layer_anchor(&mut layer);
    layer
}
fn scoped(comp: &str, command: Command) -> Command {
    Command::InComposition {
        composition: comp.into(),
        command: Box::new(command),
    }
}
pub(crate) fn text_style_source(
    style: &TextStyle,
    resources: &Resources,
) -> Result<crate::text::TextSource> {
    if !["start", "middle", "end"].contains(&style.alignment.as_str()) {
        return Err(error(
            "INVALID_TEXT",
            "style.alignment",
            "Text alignment must be start, middle or end",
        ));
    }
    if style.content.len() > 16384
        || !style.size.is_finite()
        || !(1.0..=512.).contains(&style.size)
        || !style.tracking.is_finite()
        || style.tracking.abs() > 512.
        || style.leading.is_some_and(|v| !v.is_finite() || !(1.0..=1080.).contains(&v))
        || !style.stroke_width.is_finite()
        || !(0.0..=64.).contains(&style.stroke_width)
        || !["normal", "italic", "oblique"].contains(&style.font_style.as_str())
        || !(100..=900).contains(&style.weight)
    {
        return Err(error(
            "INVALID_TEXT",
            "style",
            "Invalid native text style or content budget",
        ));
    }
    let font = resources.fonts.get(&style.font_id).ok_or_else(|| {
        error(
            "PERMISSION_DENIED",
            "fontId",
            "Select a host-discovered font ID",
        )
    })?;
    Ok(crate::text::TextSource {
        source: None,
        content: style.content.clone(),
        font: font.to_string_lossy().into(),
        size: style.size,
        spacing: style.tracking,
        leading: style.leading,
        color: style.color,
        alignment: style.alignment.clone(),
        weight: style.weight,
        font_style: style.font_style.clone(),
        stroke_width: style.stroke_width,
        stroke: style.stroke,
        ..Default::default()
    })
}
fn text_asset(
    doc: &Document,
    comp: &str,
    style: &TextStyle,
    resources: &Resources,
) -> Result<TextAsset> {
    let draft = text_style_source(style, resources)?;
    text_asset_from_draft(doc,comp,draft,resources)
}
fn text_asset_from_draft(doc:&Document,comp:&str,draft:crate::text::TextSource,resources:&Resources)->Result<TextAsset>{
    let c = doc
        .compositions
        .iter()
        .find(|c| c.id == comp)
        .ok_or_else(|| error("MISSING_OBJECT", "compositionId", "Composition missing"))?;
    let svg = crate::text::outlined_text(&draft, c.width, c.height)
        .map_err(|e| error("INVALID_TEXT", "style", &e))?;
    if svg.len() > 4 * 1024 * 1024 {
        return Err(error("LIMIT_EXCEEDED", "text", "Outline exceeds 4 MiB"));
    }
    let tree = resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &Default::default())
        .map_err(|e| error("INVALID_TEXT", "outline", &e.to_string()))?;
    // A valid SVG envelope can still contain no glyph paths. Reject that
    // before the new text asset becomes an accepted creative edit.
    fn has_outline(group: &resvg::usvg::Group) -> bool {
        group.children().iter().any(|node| match node {
            resvg::usvg::Node::Path(_) => true,
            resvg::usvg::Node::Group(group) => has_outline(group),
            _ => false,
        })
    }
    if !draft.content.trim().is_empty() && !has_outline(tree.root()) {
        return Err(error("INVALID_TEXT", "style.fontId",
            "The selected font produced no visible outline for this text; choose an available font that can render the exact wording"));
    }
    let id = format!("text-{}", uuid::Uuid::new_v4());
    let path = resources.root.join(format!("{id}.svg"));
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
    f.write_all(svg.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
    let item = ProjectItem {
        id: id.clone(),
        name: draft
            .content
            .lines()
            .next()
            .unwrap_or("Text")
            .chars()
            .take(60)
            .collect(),
        kind: "text".into(),
        size: [tree.size().width() as f64, tree.size().height() as f64],
        color_linear: [1.; 4],
        path: Some(path.to_string_lossy().into()),
        duration: None,
        shape: None,
        path_geometry: None,
        primitive: None,
    };
    Ok(TextAsset {
        item,
        outline: svg,
        style: crate::text::TextSource {
            source: Some(id),
            ..draft
        },
    })
}
/// Exact sRGB hex input is converted by Rust, never by model arithmetic.
/// Existing numeric RGBA arrays retain their native linear-light meaning.
pub fn color_value(value: Value) -> Result<[f64; 4]> {
    let Some(hex) = value.as_str() else {
        return serde_json::from_value(value)
            .map_err(|e| error("INVALID_ARGUMENTS", "value", &e.to_string()));
    };
    if !matches!(hex.len(), 7 | 9)
        || !hex.starts_with('#')
        || !hex.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err(error(
            "INVALID_ARGUMENTS",
            "value",
            "Colour must be #RRGGBB or #RRGGBBAA sRGB hex, or native linear RGBA",
        ));
    }
    let mut rgba = [0., 0., 0., 1.];
    for (index, channel) in rgba.iter_mut().enumerate().take((hex.len() - 1) / 2) {
        let byte = u8::from_str_radix(&hex[1 + index * 2..3 + index * 2], 16)
            .map_err(|e| error("INVALID_ARGUMENTS", "value", &e.to_string()))?;
        let v = f64::from(byte) / 255.;
        *channel = if index == 3 || v <= 0.04045 {
            if index == 3 {
                v
            } else {
                v / 12.92
            }
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
    }
    Ok(rgba)
}

fn track_has_value_change(track:&Track)->bool {
    fn vector(value:&Value) -> Option<Vec<f64>> {
        if let Some(x)=value.as_f64(){return Some(vec![x]);}
        value.as_array()?.iter().map(Value::as_f64).collect()
    }
    track.keys.windows(2).any(|keys| keys[0].time.compare(keys[1].time).is_lt()
        && vector(&keys[0].value).zip(vector(&keys[1].value)).is_some_and(|(a,b)|
            a.len()==b.len() && a.iter().zip(&b).any(|(x,y)|(x-y).abs()>1e-9)))
}

/// Independent absolute translations of existing raw native meshes do not
/// need a separate full-document scratch clone/validation for every move.
/// Certify the exact narrow subset, validate the whole batch once, and fall
/// back to the original sequential path on any uncertainty or rejection.
/// This changes preparation only; owner grant, commit/Undo, review, and
/// final native validation stay on their existing routes.
fn independent_translation_batch(doc:&Document,comp:&str,operations:&[Operation])->Option<Vec<Command>>{
    if operations.len()<2{return None;}
    let c=doc.compositions.iter().find(|c|c.id==comp)?;
    let mut selected=std::collections::BTreeSet::new();
    let mut batch=Vec::with_capacity(operations.len());
    for op in operations{
        let Operation::Transform3d{layer,position,rotation,scale}=op else{return None;};
        if !selected.insert(layer.as_str()){return None;}
        let l=c.layers.iter().find(|l|l.id==*layer)?;
        let t=l.object_transform.as_ref()?;
        if !l.scene_3d||l.camera.is_some()||l.light.is_some()||l.kind=="null"
            ||t.rotation!=*rotation||t.scale!=*scale||!l.tracks.is_empty()||!l.expressions.is_empty()
            ||!l.animation_nodes.is_empty()||!l.modifiers.is_empty()||!l.effects.is_empty()
            ||l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).is_none_or(|a|a.kind!="mesh"||a.primitive.as_ref().is_none_or(|p|p.geometry.is_some()))
            ||crate::parenting3d::link(doc,layer).is_some()||crate::parenting::link(doc,layer).is_some()
            ||crate::rigging::owns(doc,layer)||crate::rigging::references(doc,layer)||crate::ik::participants(doc,layer)
            ||crate::mograph_spatial_publication::member(doc,layer){return None;}
        batch.push(scoped(comp,Command::Transform3d{layer:layer.clone(),position:*position,rotation:*rotation,scale:*scale}));
    }
    for l in &c.layers{
        if crate::parenting3d::link(doc,&l.id).and_then(|p|p.parent).is_some_and(|p|selected.contains(p.as_str()))
            ||crate::parenting::link(doc,&l.id).and_then(|p|p.parent).is_some_and(|p|selected.contains(p.as_str()))
            ||l.modifiers.iter().any(|m|matches!(&m.node,Some(crate::mograph::Node::Input(crate::mograph::Source::Layer(id))|crate::mograph::Node::Path{layer:id,..}|crate::mograph::Node::Surface{layer:id}) if selected.contains(id.as_str()))){return None;}
    }
    // Graph Object Layer owners and consumers may make individual placements
    // dependent. Inspect only the stored ID fields, not arbitrary graph data.
    if let Some(rows)=doc.extensions.get(crate::workflows::EXT).and_then(|v|v.get("workflows")).and_then(Value::as_array){
        if rows.iter().filter_map(|w|w.get("nodes").and_then(Value::as_array)).flatten().any(|n|n.get("object_layer").or_else(||n.get("objectLayer")).and_then(Value::as_str).is_some_and(|id|selected.contains(id))){return None;}
    }
    let mut scratch=crate::session::Session::new(doc.clone()).ok()?;
    scratch.apply(scratch.revision(),&batch).ok()?;
    crate::profile_capture::count("Creative independent translation batches",1);
    Some(batch)
}
pub fn commands(
    doc: &Document,
    comp: &str,
    operation: Operation,
    resources: &Resources,
) -> Result<Vec<Command>> {
    let c = doc
        .compositions
        .iter()
        .find(|c| c.id == comp)
        .ok_or_else(|| error("MISSING_OBJECT", "compositionId", "Composition missing"))?;
    let created_id = match &operation {
        Operation::NullLayer{id,..}|Operation::Path { id, .. }
        | Operation::Instance { id, .. }
        | Operation::Shape { id, .. }
        | Operation::AdjustmentLayer { id, .. }
        | Operation::Text { id, .. }
        | Operation::Duplicate { id, .. } => Some(id),
        Operation::Object3d {object}=>Some(&object.id),
        Operation::Curve3d {settings}=>Some(&settings.id),
        _ => None,
    };
    if created_id.is_some_and(|id| c.layers.iter().any(|layer| &layer.id == id)) {
        return Err(error("INVALID_REFERENCE", "operation.id", "A layer with this ID already exists. Creation cannot replace it. Inspect the existing layer and use a registered existing-layer update operation appropriate to the intended change."));
    }
    let existing = |id: &str| {
        c.layers.iter().find(|l| l.id == id).ok_or_else(|| {
            error(
                "MISSING_OBJECT",
                "layer",
                "Layer not in granted composition",
            )
        })
    };
    let mut result = vec![];
    let command = match operation {
        Operation::Path {
            id,
            asset_id,
            name,
            geometry,
            size,
            position,
            color,
            source_kind,
            style,
        } => {
            validate_new_path_ids(doc,&id,&asset_id)?;
            let mut layer = solid(id, name.clone(), size, position, color, None);
            layer.source = Some(asset_id.clone());
            layer.path_style = Some(style.unwrap_or_else(|| {
                crate::document::PathStyleV1::new_path_default(geometry.closed)
            }));
            let asset = crate::document::ProjectItem {
                id: asset_id,
                name,
                kind: match source_kind.unwrap_or(PathSourceKind::Solid) {
                    PathSourceKind::Solid=>"solid",
                    PathSourceKind::Shape=>"shape",
                }.into(),
                size,
                color_linear: color,
                path_geometry: Some(geometry),
                primitive: None,
                shape: None,
                path: None,
                duration: None,
            };
            return Ok(vec![Command::CreateEditablePath {
                composition: comp.into(),
                asset: Box::new(asset),
                layer: Box::new(layer),
                replace: false,
            }]);
        }
        Operation::EditPath {
            layer,
            asset_id,
            geometry,
        } => {
            if !crate::primitives::object_id_fresh(doc,&asset_id) {
                return Err(error("INVALID_REFERENCE","path.assetId","Path editing forks to a fresh source asset; it cannot overwrite an existing source."));
            }
            let mut target = existing(&layer)?.clone();
            let mut asset = target
                .source
                .as_ref()
                .and_then(|source| {
                    doc.assets
                        .iter()
                        .find(|asset| &asset.id == source && asset.path_geometry.is_some())
                })
                .cloned()
                .ok_or_else(|| {
                    error("UNSUPPORTED_PROPERTY", "path", "Choose a native path layer")
                })?;
            asset.id = asset_id.clone();
            asset.path = None;
            let mut geometry = geometry;
            if asset.kind == "shape" {
                geometry.geometry_modifiers = asset.path_geometry.as_ref().unwrap().geometry_modifiers.clone();
            }
            asset.path_geometry = Some(geometry);
            target.source = Some(asset_id);
            return Ok(vec![Command::CreateEditablePath {
                composition: comp.into(),
                asset: Box::new(asset),
                layer: Box::new(target),
                replace: true,
            }]);
        }
        Operation::Reassign { layer, source } => {
            return Ok(vec![Command::ReassignLayerSource {
                composition: comp.into(),
                layer,
                source,
            }])
        }
        Operation::Batch { operations } => {
            if operations.is_empty()
                || operations.len() > 32
                || operations
                    .iter()
                    .any(|op| matches!(op, Operation::Batch { .. }))
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "operations",
                    "Use 1..32 operations, without nested batches",
                ));
            }
            if let Some(batch)=independent_translation_batch(doc,comp,&operations){return Ok(batch);}
            let mut scratch = crate::session::Session::new(doc.clone())?;
            let mut batch = Vec::new();
            for (i,operation) in operations.into_iter().enumerate() {
                let kind=batch_operation_kind(&operation);
                let commands = commands(scratch.document(), comp, operation, resources)
                    .map_err(|e|batch_index_error(i,kind,e))?;
                if batch.len() + commands.len() > 64 {
                    return Err(error(
                        "LIMIT_EXCEEDED",
                        "journal",
                        "At most 64 native commands in a batch",
                    ));
                }
                scratch.apply(scratch.revision(), &commands)
                    .map_err(|e|batch_index_error(i,kind,e))?;
                batch.extend(commands);
            }
            return Ok(batch);
        }
        Operation::AudioMicrofade {
            layer,
            fade_in_ms,
            fade_out_ms,
        } => {
            existing(&layer)?;
            return Ok(vec![Command::CreativeLayer {
                composition: comp.into(),
                layer,
                setting: LayerSetting::AudioMicrofade {
                    fade_in_ms,
                    fade_out_ms,
                },
            }]);
        }
        Operation::Timing { layer, value } => {
            return Ok(vec![Command::CreativeLayer {
                composition: comp.into(),
                layer,
                setting: LayerSetting::Timing { value },
            }])
        }
        Operation::Blend { layer, value } => {
            return Ok(vec![Command::CreativeLayer {
                composition: comp.into(),
                layer,
                setting: LayerSetting::Blend { value },
            }])
        }
        Operation::TrackMatte {layer,value} => {
            let target=existing(&layer)?;
            if let Some(m)=value.as_ref(){existing(&m.layer)?;}
            if target.matte==value{return Ok(vec![]);}
            return Ok(vec![Command::CreativeLayer{composition:comp.into(),layer,setting:LayerSetting::TrackMatte{value}}]);
        }
        Operation::PathStyle { layer, value } => {
            return Ok(vec![Command::CreativeLayer {
                composition: comp.into(),
                layer,
                setting: LayerSetting::PathStyle { value },
            }])
        }
        Operation::Modifiers { layer, value } => {
            return Ok(vec![Command::CreativeLayer {
                composition: comp.into(),
                layer,
                setting: LayerSetting::Modifiers { value },
            }])
        }
        Operation::Distribute {
            layers,
            axis,
            start,
            end,
        } => {
            if !(2..=64).contains(&layers.len())
                || !["x", "y"].contains(&axis.as_str())
                || !start.is_finite()
                || !end.is_finite()
                || layers
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != layers.len()
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "distribute",
                    "Use 2..64 unique layers, x/y and finite endpoints",
                ));
            }
            let count = layers.len();
            for (index, id) in layers.iter().enumerate() {
                let mut position = existing(id)?.position;
                position[usize::from(axis == "y")] =
                    start + (end - start) * index as f64 / (count - 1) as f64;
                result.push(scoped(
                    comp,
                    Command::Position {
                        layer: id.clone(),
                        value: position,
                    },
                ));
            }
            return Ok(result);
        }
        Operation::Instance {
            source,
            id,
            name,
            position,
        } => {
            let mut view = doc.clone();
            view.active_composition = Some(comp.into());
            let (native_id, Command::ReplaceDocument { document }) =
                crate::editor::instance(&view, &source)?
            else {
                unreachable!()
            };
            let mut value = document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == native_id)
                .unwrap()
                .clone();
            value.id = id;
            value.name = name;
            value.position = position;
            Command::AddSolid {
                value: Box::new(value),
            }
        }
        Operation::TextStyle { layer, style } => {
            let previous = existing(&layer)?.clone();
            let mut source = previous
                .source
                .as_ref()
                .and_then(|id| crate::text::source(doc, id))
                .ok_or_else(|| {
                    error(
                        "INVALID_TEXT",
                        "layer",
                        "Choose a native editable text layer",
                    )
                })?;
            source.source = None;
            let mut desired=text_style_source(&style,resources)?;
            desired.baseline_offsets=source.baseline_offsets.clone();desired.remap_baselines(&source.content);
            if source==desired{return Ok(vec![]);}
            let asset=text_asset_from_draft(doc,comp,desired,resources)?;
            return Ok(vec![Command::CreateEditableText {
                composition: comp.into(),
                layer: Box::new(previous),
                asset: Box::new(asset),
                replace: true,
            }]);
        }
        Operation::TextBaselines{layer,mut offsets}=>{
            let previous=existing(&layer)?.clone();
            if previous.scene_3d||previous.extrusion.is_some(){return Err(error("UNSUPPORTED_PROPERTY","textBaselines","Choose native editable 2D text"));}
            let mut draft=previous.source.as_ref().and_then(|id|crate::text::source(doc,id)).ok_or_else(||error("INVALID_TEXT","layer","Choose native editable text"))?;
            if !resources.fonts.values().any(|path|path.to_string_lossy()==draft.font){return Err(error("PERMISSION_DENIED","font","Original font outside host font catalog"));}
            offsets.retain(|_,v|*v!=0.);if offsets==draft.baseline_offsets{return Ok(vec![]);}
            draft.baseline_offsets=offsets;
            let asset=text_asset_from_draft(doc,comp,draft,resources)?;
            return Ok(vec![Command::CreateEditableText{composition:comp.into(),layer:Box::new(previous),asset:Box::new(asset),replace:true}]);
        }
        Operation::TextContent { layer, content } => {
            let previous = existing(&layer)?;
            let source = previous
                .source
                .as_ref()
                .and_then(|id| crate::text::source(doc, id))
                .ok_or_else(|| error("INVALID_TEXT", "layer", "Choose native editable text"))?;
            if !resources
                .fonts
                .values()
                .any(|path| path.to_string_lossy() == source.font)
            {
                return Err(error(
                    "PERMISSION_DENIED",
                    "font",
                    "Original font is outside the host font catalog",
                ));
            }
            if source.content == content {
                return Ok(vec![]);
            }
            return Ok(vec![Command::SetTextContent {
                value: crate::text::prepare_content(doc, comp, &layer, &content, &resources.root)?,
            }]);
        }
        Operation::AdjustmentLayer {id,name}=>{
            if !crate::primitives::object_id_fresh(doc,&id)||name.trim().is_empty(){return Err(error("INVALID_REFERENCE","operation.id","Adjustment requires fresh unique layer ID and nonempty name"));}
            let mut layer=solid(id.clone(),name,[c.width as f64,c.height as f64],[0.,0.],[0.;4],None);
            layer.kind="adjustment".into();
            // Preserve relative order of all existing layers. Guides must be a top suffix.
            let first_guide=c.layer_order.iter().position(|v|c.layers.iter().any(|l|l.id==*v&&l.guide_layer)).unwrap_or(c.layer_order.len());
            if c.layer_order[first_guide..].iter().any(|v|!c.layers.iter().any(|l|l.id==*v&&l.guide_layer)){return Err(error("UNSUPPORTED_PROPERTY","layerOrder","Place existing Guide layers above artwork first; no existing layers were moved"));}
            let mut order=c.layer_order.clone();order.insert(first_guide,id);
            return Ok(vec![scoped(comp,Command::AddSolid{value:Box::new(layer)}),scoped(comp,Command::LayerOrder{value:order})]);
        }
        Operation::LayerEffect{layer,effect_id,effect_kind,enabled,amount,params}=>{
            let l=existing(&layer)?;
            if l.guide_layer||l.scene_3d||l.light.is_some()||l.camera.is_some()||l.kind=="null"{return Err(error("UNSUPPORTED_PROPERTY","layer","Choose a native 2D artwork or adjustment layer, not Guide, light, camera, null or 3D mesh"));}
            if effect_id.is_empty()||effect_id.len()>128||params.len()>64{return Err(error("INVALID_VALUE","effectId","Use 1..128 byte stable ID and up to 64 scalar parameters"));}
            let mut effects=l.effects.clone();
            let effect=if let Some(i)=effects.iter().position(|e|e.id.as_deref()==Some(effect_id.as_str())){
                if effect_kind.as_ref().is_some_and(|kind|kind!=&effects[i].kind){return Err(error("INVALID_REFERENCE","effectKind","Existing effect kind cannot be replaced"));}
                &mut effects[i]
            }else{
                let kind=effect_kind.as_deref().ok_or_else(||error("MISSING_OBJECT","effectId","Choose an existing effect ID or supply stock effectKind for append"))?;
                if effects.len()>=64{return Err(error("LIMIT_EXCEEDED","effects","Maximum 64 native effects"));}
                let mut new=crate::effects::new_effect(kind);new.id=Some(effect_id.clone());effects.push(new);effects.last_mut().unwrap()
            };
            if effect.simulation_bake.is_some()||effect.sprite_source.is_some()||effect.emitter_source.is_some()||effect.curve_emitter.is_some()||effect.particle_appearance.is_some()||effect.particle_over_life.is_some()||!effect.rain_inputs.is_empty(){return Err(error("UNSUPPORTED_PROPERTY","effectKind","Stateful or resource-bound effect cannot be modified by the shared static Image bridge"));}
            if effect.kind!=crate::volume::KIND&&!headless_stock_image_effect(&effect.kind){return Err(error("UNSUPPORTED_PROPERTY","effectKind","Choose an exact enrolled stock Image effect or native Density 3D; inspect effects.inspect for exact IDs"));}
            if let Some(v)=enabled{effect.enabled=v;}
            if let Some(v)=amount{if effect.animation.contains_key("amount")||effect.expressions.contains_key("amount"){return Err(error("UNSUPPORTED_PROPERTY","amount","Animated/expression-driven parameter cannot be overwritten by a parked edit"));}effect.amount=v;}
            for key in params.keys(){if effect.animation.contains_key(key)||effect.expressions.contains_key(key){return Err(error("UNSUPPORTED_PROPERTY","params","Animated/expression-driven parameter cannot be overwritten by a parked edit"));}}
            if effect.kind==crate::volume::KIND{workflow::volume_parameters(effect,&params)?;}else{effect.params.extend(params);}
            if !crate::effects::valid(effect){return Err(error("INVALID_VALUE","params","Outside exact native effect parameter ranges; inspect effect defaults and bounds"));}
            return Ok(vec![Command::SetCreativeStack{composition:comp.into(),layer,masks:None,effects:Some(effects)}]);
        }
        Operation::Shape {
            id,
            name,
            size,
            position,
            color,
            shape,
        } => Command::AddSolid {
            value: Box::new(solid(id, name, size, position, color, shape)),
        },
        Operation::Text {
            id,
            name,
            position,
            style,
        } => {
            let asset = text_asset(doc, comp, &style, resources)?;
            let mut layer = solid(id, name, asset.item.size, position, [1.; 4], None);
            layer.source = Some(asset.item.id.clone());
            return Ok(vec![Command::CreateEditableText {
                composition: comp.into(),
                layer: Box::new(layer),
                asset: Box::new(asset),
                replace: false,
            }]);
        }
        Operation::GuideLayer{layer,enabled}=>{
            existing(&layer)?;
            return Ok(vec![Command::CreativeLayer{composition:comp.into(),layer,setting:LayerSetting::GuideLayer{enabled}}]);
        }
        Operation::Solo{layer,enabled}=>{
            let l=existing(&layer)?;
            if l.camera.is_some()||l.light.is_some()||l.guide_layer||l.kind=="null"{return Err(error("UNSUPPORTED_PROPERTY","layer","Choose ordinary visible artwork for native Solo; Guide, camera, light and null are not Solo targets"));}
            Command::Solo{layer,value:enabled}
        }
        Operation::ScaleLink{layer,linked}=>{
            let l=existing(&layer)?;
            if l.camera.is_some()||l.light.is_some()||l.kind=="null"{return Err(error("UNSUPPORTED_PROPERTY","layer","Choose a native artwork transform for Scale Link"));}
            Command::ScaleLink{layer,linked}
        }
        Operation::Property {
            layer,
            property,
            value,
        } => {
            existing(&layer)?;
            match property.as_str() {
                "name" => Command::Name {
                    layer,
                    value: serde_json::from_value(value)
                        .map_err(|e| error("INVALID_ARGUMENTS", "value", &e.to_string()))?,
                },
                "color" => Command::Color {
                    layer,
                    value: color_value(value)?,
                },
                "size" => Command::Size {
                    layer,
                    value: serde_json::from_value(value)
                        .map_err(|e| error("INVALID_ARGUMENTS", "value", &e.to_string()))?,
                },
                "visible" => Command::Visible {
                    layer,
                    value: serde_json::from_value(value)
                        .map_err(|e| error("INVALID_ARGUMENTS", "value", &e.to_string()))?,
                },
                _ => Command::Property {
                    layer,
                    property,
                    value,
                },
            }
        }
        Operation::Track { layer, track } => {
            existing(&layer)?;
            if cfg!(all(debug_assertions, target_os = "macos"))
                && option_env!("AFS_PRIVATE_QWEN_WARM_BASELINE")==Some("1")
                && matches!(track.property.as_str(),"position"|"scale"|"rotation")
                && !track_has_value_change(&track)
            {
                return Err(error("NO_EFFECTIVE_MOTION","operation.track.keys[].value",
                    "No movement: use at least two distinct keyframe values at increasing times. Position/scale use [x,y]; position values are absolute composition pixels, not offsets."));
            }
            Command::Track {
                layer,
                value: track,
            }
        }
        Operation::RemoveTrack { layer, property } => {
            existing(&layer)?;
            Command::RemoveTrack { layer, property }
        }
        Operation::Remove { layer } => {
            existing(&layer)?;
            Command::RemoveLayer { layer }
        }
        Operation::Duplicate { layer, id, name } => {
            let mut value = existing(&layer)?.clone();
            value.id = id;
            value.name = name;
            Command::AddSolid {
                value: Box::new(value),
            }
        }
        Operation::Order { layers } => Command::LayerOrder { value: layers },
        Operation::NullLayer{id,asset_id,name,spatial}=>{
            validate_new_path_ids(doc,&id,&asset_id)?;
            if name.trim().is_empty()||name.chars().count()>256||name.chars().any(char::is_control){return Err(error("INVALID_VALUE","name","Choose a visible native Null name"));}
            return Ok(vec![Command::CreateNativeNull{composition:comp.into(),layer_id:id,asset_id,name,spatial}]);
        }
        Operation::Rigging{layer,constraints}=>{
            existing(&layer)?;for r in &constraints{existing(r.source())?;}
            return Ok(vec![Command::SetRigging{composition:comp.into(),layer,constraints}]);
        }
        Operation::TwoBoneIk{layer,constraint}=>{
            existing(&layer)?;existing(&constraint.middle)?;existing(&constraint.target)?;existing(&constraint.pole)?;
            return Ok(vec![Command::SetTwoBoneIk{composition:comp.into(),layer,constraint:Some(constraint)}]);
        }
        Operation::RemoveTwoBoneIk{layer}=>{
            existing(&layer)?;
            return Ok(vec![Command::SetTwoBoneIk{composition:comp.into(),layer,constraint:None}]);
        }
        Operation::Anchor3d{layer,anchor,time}=>{
            existing(&layer)?;
            return Ok(vec![Command::SetAnchor3d{composition:comp.into(),layer,anchor,time}]);
        }
        Operation::CubeUvPlacement{layer,placements}=>{existing(&layer)?;return Ok(vec![Command::SetCubeUvPlacement{composition:comp.into(),layer,placements}]);}
        Operation::Parent {
            layer,
            parent,
            time,
        } => {
            existing(&layer)?;
            if let Some(id) = &parent {
                existing(id)?;
            }
            return Ok(vec![Command::ParentLayer {
                composition: comp.into(),
                layer,
                parent,
                time,
            }]);
        }
        Operation::Curve3d{settings}=>{
            settings.validate_new_ids(doc)?;
            return Ok(vec![Command::CreativeCurve3d{composition:comp.into(),settings,edit:false}]);
        }
        Operation::EditCurve3d{settings}=>{
            curve3d::edit_dependencies(doc,comp,&settings)?;
            return Ok(vec![Command::CreativeCurve3d{composition:comp.into(),settings,edit:true}]);
        }
        Operation::ProfileSolid{solid}=>{
            curve3d::validate_sweep(doc,&solid)?;
            Command::ProfileSolid{solid}
        },
        Operation::ModelCube{source,steps}=>Command::ModelCube{source,steps},
        Operation::ExtrudeShape{shape,depth}=>Command::ExtrudeShape{shape,depth},
        Operation::Primitive { primitive } => Command::AddPrimitive { kind: primitive },
        Operation::Object3d{object}=>{
            if let crate::primitives::ObjectGeometry::ProfileSolid{solid}=&object.geometry {curve3d::validate_sweep(doc,solid)?;}
            Command::CreateNativeObject3d{object}
        },
        Operation::Camera { view } => Command::CameraFromView { view },
        Operation::Light { light_kind } => Command::AddSceneLight { kind: light_kind },
        Operation::CameraDofMethod{layer,method}=>{
            let target=existing(&layer)?;
            if target.camera.is_none(){return Err(error("INVALID_PROPERTY","cameraDofMethod","Choose an existing native camera"));}
            return Ok(vec![Command::CreativeCameraDofMethod{composition:comp.into(),layer,method}])
        }
        Operation::RenderSettings {settings}=>{
            settings.apply(&c.render_engine)?;
            return Ok(vec![Command::CreativeRenderSettings{composition:comp.into(),settings}])
        }
        Operation::MappedTextMaterial {material}=>{
            existing(&material.layer)?;
            return Ok(vec![Command::CreativeMappedTextMaterial{composition:comp.into(),material}])
        }
        Operation::SurfaceSettings {layer,settings}=>{
            existing(&layer)?;
            return Ok(vec![Command::CreativeSurfaceSettings{composition:comp.into(),layer,settings}])
        }
        Operation::LightLinkGroup{settings}=>{
            settings.settings(comp)?;
            for id in settings.lights.iter().chain(&settings.receivers){existing(id)?;}
            return Ok(vec![Command::CreativeLightLinkGroup{composition:comp.into(),settings,group_id:uuid::Uuid::new_v4().to_string()}])
        }
        Operation::WorkflowEdit{edit}=>{return Ok(vec![if resources.existing_workflow(comp,&edit.workflow_id){Command::CreativeWorkflowEditAuthorizedExisting{composition:comp.into(),edit}}else{Command::CreativeWorkflowEdit{composition:comp.into(),edit}}]);}
        Operation::AttachStoneGraph{layer,asset_id}=>{
            existing(&layer)?;let(old,base)=crate::stone_modifiers::editable_source(doc,comp,&layer)?;
            if !crate::primitives::object_id_fresh(doc,&asset_id){return Err(error("INVALID_REFERENCE","assetId","Attach geometry graph forks a fresh source"))}
            return Ok(vec![Command::CreativeAttachStoneGraph{composition:comp.into(),layer,asset_id,expected_source:old,expected_base:base}]);
        }
        Operation::EditRoundedEdgeRelief{layer,asset_id,enabled,linear_levels}=>{
            existing(&layer)?;let(old,solid)=crate::profile_solid::editable_edge_relief(doc,comp,&layer)?;
            if !crate::primitives::object_id_fresh(doc,&asset_id){return Err(error("INVALID_REFERENCE","assetId","Edge relief edit forks fresh source"))}
            return Ok(vec![Command::CreativeEditRoundedEdgeRelief{composition:comp.into(),layer,asset_id,expected_source:old,expected_solid:solid,enabled,linear_levels}]);
        }
        Operation::EditStoneModifiers{layer,asset_id,steps}=>{
            existing(&layer)?;let(old,base)=crate::stone_modifiers::editable_source(doc,comp,&layer)?;
            if !crate::primitives::object_id_fresh(doc,&asset_id){return Err(error("INVALID_REFERENCE","assetId","Stone editing forks a fresh source"))}
            crate::stone_modifiers::Stack{source:base.clone(),steps:steps.clone()}.validate()?;
            return Ok(vec![Command::CreativeEditStoneModifiers{composition:comp.into(),layer,asset_id,expected_source:old,expected_base:base,steps}]);
        }
        Operation::EditDeformation{layer,asset_id,steps}=>{
            existing(&layer)?;
            let (old,base)=crate::deformation::editable_native_source(doc,comp,&layer)?;
            if !crate::primitives::object_id_fresh(doc,&asset_id){return Err(error("INVALID_REFERENCE","assetId","Deformation editing forks a fresh source"));}
            crate::deformation::Stack{source:crate::deformation::Source::Native{source:base.clone()},steps:steps.clone()}.validate()?;
            return Ok(vec![Command::CreativeEditDeformation{composition:comp.into(),layer,asset_id,expected_source:old,expected_base:base,steps}]);
        }
        Operation::AssignExistingMaterial{material_id,layers}=>{
            for id in &layers{existing(id)?;}
            return Ok(vec![Command::CreativeAssignExistingMaterial{composition:comp.into(),material_id,layers}]);
        }
        Operation::MaterialInstanceVariation{layer,value}=>{existing(&layer)?;return Ok(vec![Command::CreativeMaterialInstanceVariation{composition:comp.into(),layer,value}]);}
        Operation::GraphMaterial{settings}=>{
            settings.validate()?;for id in &settings.layers{existing(id)?;}
            return Ok(vec![Command::CreativeGraphMaterial{composition:comp.into(),settings,workflow_id:format!("creative-material-{}",uuid::Uuid::new_v4())}]);
        }
        Operation::ProceduralHeight{layer,settings}=>{
            existing(&layer)?;
            settings.validate()?;
            return Ok(vec![Command::CreativeProceduralHeight{composition:comp.into(),layer,settings,
                workflow_id:format!("creative-height-{}",uuid::Uuid::new_v4())}])
        }
        Operation::LightSettings {layer,settings}=>{
            let source=existing(&layer)?.light.as_ref().ok_or_else(||error("INVALID_VALUE","layer","Choose an existing native light layer"))?;
            Command::LightSettings{layer,value:settings.apply(source)?}
        },
        Operation::Transform3d { layer, position, rotation, scale } => {
            existing(&layer)?;
            Command::Transform3d { layer, position, rotation, scale }
        }
        Operation::Material {
            layer,
            surface,
            light,
        } => {
            existing(&layer)?;
            Command::Material {
                layer,
                surface: *surface,
                light,
            }
        }
        Operation::TextExtrusion { layer, value } => {
            existing(&layer)?;
            Command::TextExtrusion { layer, value }
        }
        Operation::Masks { layer, masks } => {
            existing(&layer)?;
            return Ok(vec![Command::SetCreativeStack {
                composition: comp.into(),
                layer,
                masks: Some(masks),
                effects: None,
            }]);
        }
        Operation::Effects { layer, effects } => {
            existing(&layer)?;
            return Ok(vec![Command::SetCreativeStack {
                composition: comp.into(),
                layer,
                masks: None,
                effects: Some(effects),
            }]);
        }
        Operation::Align {
            layers,
            axis,
            coordinate,
        } => {
            if !["x", "y"].contains(&axis.as_str()) || !coordinate.is_finite() {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "align",
                    "Choose x/y and a finite composition coordinate",
                ));
            }
            for id in layers {
                let mut pos = existing(&id)?.position;
                pos[usize::from(axis == "y")] = coordinate;
                result.push(scoped(
                    comp,
                    Command::Position {
                        layer: id,
                        value: pos,
                    },
                ));
            }
            return bounded(result);
        }
        Operation::Stagger {
            layers,
            property,
            from,
            to,
            start,
            duration,
            step,
            interpolation,
        } => {
            for (index, id) in layers.into_iter().enumerate() {
                existing(&id)?;
                let t = add_time(
                    start,
                    Time::wide(step.num as i128 * index as i128, step.den as i128)?,
                )?;
                let end = add_time(t, duration)?;
                result.push(scoped(
                    comp,
                    Command::Track {
                        layer: id,
                        value: Track {
                            property: property.clone(),
                            interpolation: interpolation.clone(),
                            keys: vec![
                                crate::document::Key {
                                    time: t,
                                    value: from.clone(),
                                    tangents: None,
                                },
                                crate::document::Key {
                                    time: end,
                                    value: to.clone(),
                                    tangents: None,
                                },
                            ],
                        },
                    },
                ));
            }
            return bounded(result);
        }
    };
    Ok(vec![scoped(comp, command)])
}
fn bounded(commands: Vec<Command>) -> Result<Vec<Command>> {
    if commands.is_empty() || commands.len() > 64 {
        Err(error("LIMIT_EXCEEDED", "operations", "Use 1..64 layers"))
    } else {
        Ok(commands)
    }
}
pub fn apply(doc: &mut Document, command: &Command) -> Result<bool> {
    match command {
        Command::CreateEditablePath {
            composition,
            asset,
            layer,
            replace,
        } => {
            if !matches!(asset.kind.as_str(), "solid" | "shape")
                || asset.path_geometry.is_none()
                || asset.path.is_some()
                || asset.shape.is_some()
                || asset.primitive.is_some()
                || layer.source.as_deref() != Some(asset.id.as_str())
                || layer.shape.is_some()
                || layer.kind != "solid"
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "path",
                    "Use native vector geometry without file-backed or primitive sources",
                ));
            }
            let comp = doc
                .compositions
                .iter_mut()
                .find(|c| c.id == *composition)
                .ok_or_else(|| error("MISSING_OBJECT", "composition", "Composition missing"))?;
            if *replace {
                let current = comp
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .ok_or_else(|| error("MISSING_OBJECT", "layer", "Path layer missing"))?;
                if current.path_style.is_none() {
                    return Err(error(
                        "UNSUPPORTED_PROPERTY",
                        "path",
                        "Choose an editable native path layer",
                    ));
                }
                *current = layer.as_ref().clone();
            } else {
                comp.layers.push(layer.as_ref().clone());
                comp.layer_order.push(layer.id.clone());
            }
            doc.assets.push(asset.as_ref().clone());
            for feature in ["project-items.v1", "path-strokes.v1", "transform-2d.v1"] {
                crate::editor::feature(doc, feature);
            }
            if asset.kind == "shape" {
                crate::editor::feature(doc, crate::shape_contents::FEATURE);
            }
        }
        Command::ReassignLayerSource {
            composition,
            layer,
            source,
        } => {
            let mut view = doc.clone();
            view.active_composition = Some(composition.clone());
            let (id, Command::ReplaceDocument { document }) =
                crate::editor::instance(&view, source)?
            else {
                unreachable!()
            };
            let fresh = document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap();
            let target = crate::session::scoped::layer_mut(doc, composition, layer)?;
            if target.scene_3d
                || target.camera.is_some()
                || target.light.is_some()
                || fresh.scene_3d
                || target.kind != "solid"
                || fresh.kind != "solid"
            {
                return Err(error("UNSUPPORTED_PROPERTY","source","Source reassignment currently supports compatible 2D media/path/composition layers"));
            }
            target.source = fresh.source.clone();
            target.size = fresh.size;
            target.color_linear = fresh.color_linear;
            target.shape = fresh.shape.clone();
            target.path_style = fresh.path_style.clone();
            for feature in &document.required_features {
                crate::editor::feature(doc, feature);
            }
        }
        Command::CreativeLayer {
            composition,
            layer,
            setting,
        } => {
            if let LayerSetting::GuideLayer{enabled}=setting{
                let old=doc.active_composition.clone();let mut view=doc.clone();view.active_composition=Some(composition.clone());
                let mut next=crate::guide_layer::set(&view,layer,*enabled)?;next.active_composition=old;next.validate()?;*doc=next;return Ok(true);
            }
            if let LayerSetting::AudioMicrofade {
                fade_in_ms,
                fade_out_ms,
            } = setting
            {
                let target = crate::session::scoped::layer_mut(doc, composition, layer)?;
                let source = target.source.clone();
                let timing = target.timing.clone();
                let is_media = doc.assets.iter().any(|asset| {
                    Some(&asset.id) == source.as_ref()
                        && matches!(asset.kind.as_str(), "video" | "audio")
                });
                if !is_media
                    || timing.is_none_or(|t| {
                        t.out_point.seconds() - t.in_point.seconds()
                            <= f64::from(u16::from(*fade_in_ms) + u16::from(*fade_out_ms)) / 1000.
                    })
                    || *fade_in_ms > 25
                    || *fade_out_ms > 25
                {
                    return Err(error(
                        "INVALID_VALUE",
                        layer,
                        "Audio microfades require timed media and supported durations of 0–25 ms",
                    ));
                }
                let fades = doc
                    .extensions
                    .entry(AUDIO_MICROFADES_EXTENSION.into())
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .ok_or_else(|| {
                        error("INVALID_VALUE", layer, "Invalid project audio microfades")
                    })?;
                if *fade_in_ms == 0 && *fade_out_ms == 0 {
                    fades.remove(layer);
                } else {
                    fades.insert(layer.clone(), json!([fade_in_ms, fade_out_ms]));
                }
                return Ok(true);
            }
            // Use the same independent matte-link contract as native Timeline.
            // Assigning a new source hides only that source in the normal stack;
            // clearing a link never silently changes another layer visibility.
            if let LayerSetting::TrackMatte{value}=setting {
                let c=doc.compositions.iter_mut().find(|c|c.id==*composition).ok_or_else(||error("MISSING_OBJECT","composition","Composition missing"))?;
                let target=c.layers.iter().position(|l|l.id==*layer).ok_or_else(||error("MISSING_OBJECT","layer","Layer not in composition"))?;
                if let Some(m)=value {
                    if !crate::document::MATTE_MODES.contains(&m.mode.as_str()) || m.layer==*layer {return Err(error("INVALID_REFERENCE","trackMatte","Choose a distinct native layer and supported matte mode"));}
                    let source=c.layers.iter().position(|l|l.id==m.layer).ok_or_else(||error("INVALID_REFERENCE","trackMatte","Matte source must belong to the same composition"))?;
                    if c.layers[target].kind!="solid" || c.layers[source].kind!="solid" {return Err(error("UNSUPPORTED_PROPERTY","trackMatte","Choose native renderable layers, not controllers or adjustment layers"));}
                    if c.layers[target].matte.as_ref().is_none_or(|old|old.layer!=m.layer){c.layers[source].visible=false;}
                }
                c.layers[target].matte=value.clone();
                crate::editor::feature(doc,"blend-mattes.v1");
                return Ok(true);
            }
            let target = crate::session::scoped::layer_mut(doc, composition, layer)?;
            let features: &[&str] = match setting {
                LayerSetting::AudioMicrofade { .. } | LayerSetting::TrackMatte{..} | LayerSetting::GuideLayer{..} => unreachable!(),
                LayerSetting::Timing { value } => {
                    target.timing = value.clone();
                    &["layer-timing.v1"]
                }
                LayerSetting::Blend { value } => {
                    target.blend = value.clone();
                    if crate::document::expanded_blend_mode(value) { &["blend-mattes.v1",crate::document::EXPANDED_BLEND_FEATURE] } else { &["blend-mattes.v1"] }
                }
                LayerSetting::PathStyle { value } => {
                    let inherited_local=target.path_style.as_ref().and_then(|s|s.instance_geometry_modifiers.clone());
                    target.path_style = value.clone();
                    if let Some(style)=target.path_style.as_mut(){
                        if style.instance_geometry_modifiers.is_none(){style.instance_geometry_modifiers=inherited_local;}
                        if style.instance_geometry_modifiers.is_some(){
                            &["path-strokes.v1",crate::shape_contents::INSTANCE_FEATURE,crate::shape_contents::ANIMATION_FEATURE]
                        }else{&["path-strokes.v1"]}
                    }else{&["path-strokes.v1"]}
                }
                LayerSetting::Modifiers { value } => {
                    target.modifiers = value.clone();
                    if target.scene_3d {
                        &["layer-modifiers.v1", "layer-modifiers-3d.v1"]
                    } else {
                        &["layer-modifiers.v1"]
                    }
                }
            };
            for feature in features {
                crate::editor::feature(doc, feature);
            }
        }
        Command::Transform3d { layer, position, rotation, scale } => {
            use crate::document::OBJECT_PROPERTIES;
            let item = doc.composition_mut().layers.iter_mut()
                .find(|item| &item.id == layer)
                .ok_or_else(|| error("MISSING_OBJECT", "layer", "Layer not found"))?;
            // Edit only an already-native 3D layer. This cannot promote 2D
            // content, create a scene, change the anchor, or change animation.
            let transform = item.object_transform.as_mut()
                .ok_or_else(|| error("INVALID_PROPERTY", "layer", "Layer has no native 3D transform"))?;
            for (index, value) in position.iter().chain(rotation).chain(scale).enumerate() {
                crate::document::property_value(OBJECT_PROPERTIES[index], &serde_json::json!(value))?;
            }
            transform.position = *position;
            transform.rotation = *rotation;
            transform.scale = *scale;
        }
        Command::InComposition {
            composition,
            command,
        } => {
            if !matches!(
                command.as_ref(),
                Command::AddSolid { .. }
                    | Command::RemoveLayer { .. }
                    | Command::Name { .. }
                    | Command::Color { .. }
                    | Command::Size { .. }
                    | Command::Visible { .. }
                    | Command::Solo { .. }
                    | Command::ScaleLink { .. }
                    | Command::Position { .. }
                    | Command::Opacity { .. }
                    | Command::Property { .. }
                    | Command::Track { .. }
                    | Command::RemoveTrack { .. }
                    | Command::LayerOrder { .. }
                    | Command::ProfileSolid { .. }
                    | Command::ModelCube { .. }
                    | Command::ExtrudeShape { .. }
                    | Command::AddPrimitive { .. }
                    | Command::CreateNativeObject3d { .. }
                    | Command::CameraFromView { .. }
                    | Command::AddSceneLight { .. }
                    | Command::LightSettings { .. }
                    | Command::Transform3d { .. }
                    | Command::Material { .. }
                    | Command::TextExtrusion { .. }
            ) {
                return Err(error(
                    "UNSUPPORTED_PROPERTY",
                    "command",
                    "Only native creative commands may be composition-scoped",
                ));
            }
            let old = doc.active_composition.clone();
            let mut next = doc.clone();
            next.active_composition = Some(composition.clone());
            next.compositions
                .iter()
                .find(|c| c.id == *composition)
                .ok_or_else(|| error("MISSING_OBJECT", "composition", "Composition missing"))?;
            if let Command::AddSolid { value } = command.as_ref() {
                if value.kind=="adjustment"{crate::editor::feature(&mut next,"adjustment-layers.v1");}
                if !value.transform.is_default() {
                    crate::editor::feature(&mut next, "transform-2d.v1");
                }
                if let Some(source) = &value.source {
                    crate::editor::feature(&mut next, "project-items.v1");
                    if next.compositions.iter().any(|c| c.id == *source) {
                        crate::editor::feature(&mut next, "composition-instances.v1");
                    }
                    if next
                        .assets
                        .iter()
                        .any(|a| a.id == *source && a.path_geometry.is_some())
                    {
                        crate::editor::feature(&mut next, "path-strokes.v1");
                    }
                }
                if value.shape.is_some() {
                    crate::editor::feature(&mut next, "shape-masks.v1");
                }
                if value.shape.as_ref().is_some_and(|s| s.kind == "bezier") {
                    crate::editor::feature(&mut next, "bezier-paths.v1");
                }
            }
            if let Command::Track { value, .. } = command.as_ref() {
                if value.interpolation != "linear" {
                    crate::editor::feature(&mut next, "eased-tracks.v1");
                }
                if value.interpolation == "weighted" || value.keys.iter().any(|k| k.tangents.is_some()) {
                    crate::editor::feature(&mut next, "weighted-tangents.v1");
                }
                if value.has_side_modes() {
                    crate::editor::feature(&mut next, "per-key-interpolation.v1");
                }
            }
            let mut scratch = crate::session::Session::new(next)?;
            scratch.apply(0, &[command.as_ref().clone()])?;
            *doc = scratch.snapshot().document;
            doc.active_composition = old;
        }
        Command::CreateEditableText {
            composition,
            layer,
            asset,
            replace,
        } => {
            doc.compositions
                .iter()
                .find(|c| c.id == *composition)
                .ok_or_else(|| error("MISSING_OBJECT", "composition", "Composition missing"))?;
            let expected = &asset.outline;
            let path = Path::new(
                asset
                    .item
                    .path
                    .as_deref()
                    .ok_or_else(|| error("INVALID_TEXT", "outline", "Outline path missing"))?,
            );
            let meta = std::fs::symlink_metadata(path)
                .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
            if !meta.is_file()
                || meta.len() > 4 * 1024 * 1024
                || std::fs::read(path)
                    .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?
                    != expected.as_bytes()
            {
                return Err(error(
                    "TEXT_ASSET_CONFLICT",
                    "outline",
                    "Portable outline changed before commit",
                ));
            }
            doc.assets.push(asset.item.clone());
            doc.extensions
                .entry(crate::text::EXT.into())
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or_else(|| {
                    error(
                        "INVALID_TEXT",
                        "metadata",
                        "Text metadata must be an object",
                    )
                })?
                .insert(
                    asset.item.id.clone(),
                    serde_json::to_value(&asset.style).unwrap(),
                );
            let c = doc
                .compositions
                .iter_mut()
                .find(|c| c.id == *composition)
                .unwrap();
            if *replace {
                let target = c
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .ok_or_else(|| error("MISSING_OBJECT", "layer", "Text target was removed"))?;
                target.source = Some(asset.item.id.clone());
                target.size = asset.item.size;
            } else {
                c.layer_order.push(layer.id.clone());
                c.layers.push(layer.as_ref().clone());
            }
            for f in ["live-text.v1", "project-items.v1", "media-sources.v1", "transform-2d.v1"] {
                crate::editor::feature(doc, f);
            }
            if !asset.style.baseline_offsets.is_empty(){crate::editor::feature(doc,crate::text::BASELINE_FEATURE);}
            if !asset.style.gap_adjustments.is_empty(){crate::editor::feature(doc,crate::text::GAP_FEATURE);}
            if !asset.style.synthesis.is_default(){crate::editor::feature(doc,crate::text::SYNTHESIS_FEATURE);}
        }
        Command::CreateNativeNull{composition,layer_id,asset_id,name,spatial}=>{
            let old=doc.active_composition.clone();let mut scoped=doc.clone();
            if !scoped.compositions.iter().any(|c|c.id==*composition){return Err(error("MISSING_OBJECT","composition","Composition missing"));}
            scoped.active_composition=Some(composition.clone());
            if name.trim().is_empty()||name.chars().count()>256||name.chars().any(char::is_control){return Err(error("INVALID_VALUE","name","Choose a visible native Null name"));}
            let (_,Command::ReplaceDocument{document:mut next})=crate::editor::new_null_named(&scoped,asset_id,layer_id,name)?else{unreachable!()};
            if *spatial{next=crate::scene3d::toggle(&next,std::slice::from_ref(layer_id),true)?;}
            next.active_composition=old;*doc=next;
        }
        Command::SetRigging{composition,layer,constraints}=>{*doc=crate::rigging::assign(doc,composition,layer,constraints.clone())?;}
        Command::SetTwoBoneIk{composition,layer,constraint}=>{*doc=crate::ik::assign(doc,composition,layer,constraint.clone())?;}
        Command::SetAnchor3d{composition,layer,anchor,time}=>{
            let old=doc.active_composition.clone();let mut scoped=doc.clone();
            if !scoped.compositions.iter().any(|c|c.id==*composition){return Err(error("MISSING_OBJECT","composition","Composition missing"));}
            scoped.active_composition=Some(composition.clone());
            let mut next=crate::scene3d::set_anchor_preserving_pose(&scoped,layer,*anchor,*time)?;
            next.active_composition=old;*doc=next;
        }
        Command::SetCubeUvPlacement{composition,layer,placements}=>{*doc=crate::uv_placement::assign(doc,composition,layer,placements.clone())?;}
        Command::ParentLayer {
            composition,
            layer,
            parent,
            time,
        } => {
            let old = doc.active_composition.clone();
            let mut next = doc.clone();
            next.active_composition = Some(composition.clone());
            let child=next.compositions.iter().find(|c|c.id==*composition).and_then(|c|c.layers.iter().find(|l|l.id==*layer)).ok_or_else(||error("MISSING_OBJECT","layer","Layer missing"))?;
            next=if child.scene_3d{crate::parenting3d::assign(&next,layer,parent.as_deref(),*time)?}else{crate::parenting::assign(&next,layer,parent.as_deref(),*time)?};
            next.active_composition = old;
            *doc = next;
        }
        Command::CreativeCameraDofMethod{composition,layer,method}=>{
            crate::scene_render_settings::set_camera_dof_method(doc,composition,layer,*method)?;
        }
        Command::CreativeRenderSettings {composition,settings}=>{
            let c=doc.compositions.iter_mut().find(|c|&c.id==composition).ok_or_else(||error("MISSING_OBJECT","composition","Composition missing"))?;
            c.render_engine=settings.apply(&c.render_engine)?;
            let tone=!c.render_engine.tone_mapping.is_default();let gamut=c.render_engine.tone_mapping.gamut_compression;let mapped_secondary=c.render_engine.preview.mapped_secondary||c.render_engine.final_render.mapped_secondary;let directional_diffuse=c.render_engine.preview.directional_diffuse_transport||c.render_engine.final_render.directional_diffuse_transport;let diffuse_gi_denoise=c.render_engine.preview.diffuse_gi_denoise||c.render_engine.final_render.diffuse_gi_denoise;let diffuse_paths=c.render_engine.preview.diffuse_path_samples>0||c.render_engine.final_render.diffuse_path_samples>0;let bounded_dispatch=c.render_engine.preview.bounded_scene_dispatch||c.render_engine.final_render.bounded_scene_dispatch;let wavefront=c.render_engine.preview.wavefront_diffuse_gi||c.render_engine.final_render.wavefront_diffuse_gi;let banded=c.render_engine.preview.wavefront_banded_residency||c.render_engine.final_render.wavefront_banded_residency;let local_shadow=c.render_engine.preview.local_opaque_shadow_acceleration||c.render_engine.final_render.local_opaque_shadow_acceleration;
            let custom_engine=!c.render_engine.engine.is_default();
            if !c.render_engine.is_default(){crate::editor::feature(doc,"render-engine-properties.v1");}
            if custom_engine{crate::editor::feature(doc,crate::scene_render_settings::ENGINE_FEATURE);}
            if tone{crate::editor::feature(doc,crate::color_finishing::TONE_FEATURE);}
            if gamut{crate::editor::feature(doc,crate::color_finishing::GAMUT_FEATURE);}
            if mapped_secondary{crate::editor::feature(doc,crate::scene_render_settings::MAPPED_SECONDARY_FEATURE);}
            if directional_diffuse{crate::editor::feature(doc,crate::scene_render_settings::DIRECTIONAL_DIFFUSE_FEATURE);}
            if diffuse_gi_denoise{crate::editor::feature(doc,crate::scene_render_settings::DIFFUSE_GI_DENOISE_FEATURE);}
            if bounded_dispatch{crate::editor::feature(doc,crate::scene_render_settings::BOUNDED_SCENE_DISPATCH_FEATURE);}
            if wavefront{crate::editor::feature(doc,crate::scene_render_settings::WAVEFRONT_DIFFUSE_GI_FEATURE);}
            if banded{crate::editor::feature(doc,crate::scene_render_settings::WAVEFRONT_BANDED_RESIDENCY_FEATURE);}
            if local_shadow{crate::editor::feature(doc,crate::scene_render_settings::LOCAL_OPAQUE_SHADOW_FEATURE);}
            if diffuse_paths{crate::editor::feature(doc,crate::scene_render_settings::DIFFUSE_PATH_SAMPLES_FEATURE);}
            if let Some(e)=&settings.environment{e.apply(doc,composition)?;}
        }
        Command::CreativeMappedTextMaterial {composition,material}=>{
            *doc=scene_controls::bind_text_material(doc,composition,material)?;
        }
        Command::CreativeSurfaceSettings {composition,layer,settings}=>{
            *doc=scene_controls::set_mesh_surface(doc,composition,layer,settings)?;
        }
        Command::CreativeLightLinkGroup{composition,settings,group_id}=>{*doc=crate::light_linking::create(doc,composition,settings,group_id)?;}
        Command::CreativeCurve3d{composition,settings,edit}=>{*doc=curve3d::apply(doc,composition,settings,*edit)?;}
        Command::CreativeWorkflowEditAuthorizedExisting{composition,edit}=>{*doc=workflow::apply_authorized_existing(doc,composition,edit)?;}
        Command::CreativeWorkflowEdit{composition,edit}=>{*doc=workflow::apply(doc,composition,edit)?;}
        Command::CreativeAttachStoneGraph{composition,layer,asset_id,expected_source,expected_base}=>{*doc=crate::modeling_nodes::fork_source_graph(doc,composition,layer,asset_id,expected_source,expected_base)?;}
        Command::CreativeEditRoundedEdgeRelief{composition,layer,asset_id,expected_source,expected_solid,enabled,linear_levels}=>{*doc=crate::profile_solid::fork_edge_relief(doc,composition,layer,asset_id,expected_source,expected_solid,*enabled,*linear_levels)?;}
        Command::CreativeEditStoneModifiers{composition,layer,asset_id,expected_source,expected_base,steps}=>{
            let mut next=crate::stone_modifiers::fork_edit(doc,composition,layer,asset_id,expected_source,expected_base,steps)?;
            if crate::modeling_nodes::source_workflow(doc,expected_source).is_some(){
                next=crate::modeling_nodes::attach_source_graph(&next,asset_id).map_err(|e|crate::geometry::invalid(&e))?.0;
                crate::project_folders::organize_workflow_items(doc,&mut next).map_err(|e|crate::geometry::invalid(&e))?;
            }
            *doc=next;
        }
        Command::CreativeEditDeformation{composition,layer,asset_id,expected_source,expected_base,steps}=>{*doc=crate::deformation::fork_native_edit(doc,composition,layer,asset_id,expected_source,expected_base,steps)?;}
        Command::CreativeGraphMaterial{composition,settings,workflow_id}=>{*doc=graph_material::apply(doc,composition,settings,workflow_id)?;}
        Command::CreativeAssignExistingMaterial{composition,material_id,layers}=>{*doc=workflow::assign_existing_material(doc,composition,material_id,layers)?;}
        Command::CreativeMaterialInstanceVariation{composition,layer,value}=>{let mut scoped=doc.clone();let active=scoped.active_composition.clone();scoped.active_composition=Some(composition.clone());let mut next=crate::material_instance_variation::set(&scoped,layer,value.clone())?;next.active_composition=active;*doc=next;}
        Command::CreativeProceduralHeight{composition,layer,settings,workflow_id}=>{
            *doc=procedural_height::apply(doc,composition,layer,settings,workflow_id)?;
        }
        Command::SetCreativeStack {
            composition,
            layer,
            masks,
            effects,
        } => {
            let l = crate::session::scoped::layer_mut(doc, composition, layer)?;
            let adjustment_masks = l.kind == "adjustment" && masks.as_ref().is_some_and(|m| !m.is_empty());
            if let Some(v) = masks {
                l.masks = v.clone();
            }
            if let Some(v) = effects {
                let had_roto = l.effects.iter().any(|effect| effect.kind == "roto_brush");
                let has_roto = v.iter().any(|effect| effect.kind == "roto_brush");
                l.effects = v.clone();
                crate::editor::ensure_effect_ids(l);
                if had_roto != has_roto {
                    crate::roto::detach_layer_subjects(doc, composition, layer)?;
                }
            }
            if let Some(v)=effects{
                // Match the real native UI authoring feature admission, not a
                // document-parser exception. The actual typed effect is still
                // validated by the normal document transaction.
                for effect in v.iter().filter(|e|crate::volume::uses_new_controls(e)){
                    let mut checked=effect.clone();workflow::volume_parameters(&mut checked,&effect.params)?;
                    crate::editor::admit_particle_appearance_features(doc,effect);
                }
            }
            if effects.is_some() {
                for f in [
                    "image-effects.v1",
                    "color-effects.v1",
                    "effect-identities.v1",
                ] {
                    crate::editor::feature(doc, f);
                }
            }
            if adjustment_masks {
                crate::editor::feature(doc, "masked-adjustment-layers.v1");
            }
            if masks.as_ref().is_some_and(|m|m.iter().any(|m|m.feather_y.is_some())) {
                crate::editor::feature(doc,crate::mask_animation::FEATURE_FEATHER_AXES);
            }
            if masks.is_some() {
                crate::editor::feature(doc, "shape-masks.v1");
                crate::editor::feature(doc, "mask-identities.v1");
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn add_time(a: Time, b: Time) -> Result<Time> {
    let a = a.validated()?;
    let b = b.validated()?;
    Time::wide(
        a.num as i128 * b.den as i128 + b.num as i128 * a.den as i128,
        a.den as i128 * b.den as i128,
    )
}

/// Deterministic geometry warnings. Samples are explicitly not continuous motion certification.
/// Optional geometric intent. No overlap/spacing judgement is inferred automatically.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum LayoutCheck {
    Alignment {
        layers: Vec<String>,
        axis: String,
        tolerance: f64,
    },
    Spacing {
        layers: Vec<String>,
        axis: String,
        tolerance: f64,
    },
    Overlap {
        layers: Vec<String>,
    },
}
pub fn layout_diagnostics(value: &mut Value, checks: &[LayoutCheck]) -> Result<()> {
    if checks.len() > 32 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "checks",
            "At most 32 layout checks",
        ));
    }
    let mut findings = Vec::new();
    let mut pair_comparisons = 0;
    for check in checks {
        let (ids, axis, tolerance) = match check {
            LayoutCheck::Alignment {
                layers,
                axis,
                tolerance,
            }
            | LayoutCheck::Spacing {
                layers,
                axis,
                tolerance,
            } => (layers, Some(axis), *tolerance),
            LayoutCheck::Overlap { layers } => (layers, None, 0.),
        };
        if !(2..=32).contains(&ids.len())
            || !tolerance.is_finite()
            || tolerance < 0.
            || axis.is_some_and(|a| a != "x" && a != "y")
        {
            return Err(error(
                "INVALID_ARGUMENTS",
                "checks",
                "Use 2..32 unique layers, x/y axis and nonnegative finite pixel tolerance",
            ));
        }
        if matches!(check, LayoutCheck::Overlap { .. }) {
            pair_comparisons +=
                ids.len() * (ids.len() - 1) / 2 * value["frames"].as_array().unwrap().len();
            if pair_comparisons > 8192 {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "checks",
                    "At most 8192 sampled overlap pair comparisons per diagnostic request",
                ));
            }
        }
        let unique: std::collections::BTreeSet<_> = ids.iter().collect();
        if unique.len() != ids.len() {
            return Err(error(
                "INVALID_ARGUMENTS",
                "layers",
                "Duplicate diagnostic layer",
            ));
        }
        for frame in value["frames"].as_array().unwrap() {
            let mut bounds = Vec::new();
            for id in ids {
                let m = value["measurements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|m| m["layerId"] == id.as_str() && m["frame"] == *frame)
                    .ok_or_else(|| {
                        error(
                            "UNSUPPORTED_DIAGNOSTIC",
                            "layers",
                            "Requested layer has no sampled 2D geometry",
                        )
                    })?;
                let b = m["bounds"].as_array().unwrap();
                bounds.push([
                    b[0].as_f64().unwrap(),
                    b[1].as_f64().unwrap(),
                    b[2].as_f64().unwrap(),
                    b[3].as_f64().unwrap(),
                ]);
            }
            let a = usize::from(axis.is_some_and(|a| a == "y"));
            match check {
                LayoutCheck::Alignment { .. } => {
                    let centers: Vec<_> = bounds.iter().map(|b| (b[a] + b[a + 2]) * 0.5).collect();
                    let spread = centers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                        - centers.iter().copied().fold(f64::INFINITY, f64::min);
                    if spread > tolerance {
                        findings.push(json!({"severity":"warning","code":"ALIGNMENT","layers":ids,"frame":frame,"centerSpreadPixels":spread,"tolerance":tolerance}));
                    }
                }
                LayoutCheck::Spacing { .. } => {
                    bounds.sort_by(|x, y| x[a].total_cmp(&y[a]));
                    let gaps: Vec<_> = bounds.windows(2).map(|p| p[1][a] - p[0][a + 2]).collect();
                    let spread = gaps.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                        - gaps.iter().copied().fold(f64::INFINITY, f64::min);
                    if spread > tolerance {
                        findings.push(json!({"severity":"warning","code":"INCONSISTENT_SPACING","layers":ids,"frame":frame,"gapsPixels":gaps,"gapSpreadPixels":spread,"tolerance":tolerance}));
                    }
                }
                LayoutCheck::Overlap { .. } => {
                    for i in 0..bounds.len() {
                        for j in i + 1..bounds.len() {
                            let x = bounds[i];
                            let y = bounds[j];
                            let area = (x[2].min(y[2]) - x[0].max(y[0])).max(0.)
                                * (x[3].min(y[3]) - x[1].max(y[1])).max(0.);
                            if area > 0. {
                                findings.push(json!({"severity":"warning","code":"REQUESTED_NO_OVERLAP","layers":[ids[i],ids[j]],"frame":frame,"sourceAabbIntersectionPixelsSquared":area}));
                            }
                        }
                    }
                }
            }
        }
    }
    value["issues"].as_array_mut().unwrap().extend(findings);
    Ok(())
}
pub fn diagnostics(doc: &Document, comp: &str, frames: &[i64], margin: f64) -> Result<Value> {
    if frames.is_empty() || frames.len() > 16 || !margin.is_finite() || margin < 0. {
        return Err(error(
            "INVALID_ARGUMENTS",
            "frames",
            "Use 1..16 frame samples and a nonnegative safe margin",
        ));
    }
    let mut view = doc.clone();
    view.active_composition = Some(comp.into());
    let c = view
        .compositions
        .iter()
        .find(|c| c.id == comp)
        .ok_or_else(|| error("MISSING_OBJECT", "compositionId", "Composition missing"))?;
    let mut issues = vec![];
    let mut measurements = vec![];
    for frame in frames {
        let time = crate::evaluate::frame_time(c, *frame)?;
        for layer in &c.layers {
            if !layer.visible
                || layer.scene_3d
                || layer.kind == "camera"
                || layer.kind == "light"
                || layer
                    .source
                    .as_ref()
                    .and_then(|id| view.assets.iter().find(|a| a.id == *id))
                    .is_some_and(|a| a.kind == "audio")
            {
                continue;
            }
            let world = crate::parenting::world(&view, layer, time)?;
            let size = crate::evaluate::source_material(&view, layer).0;
            let corners = [[0., 0.], [size[0], 0.], [size[0], size[1]], [0., size[1]]]
                .map(|p| crate::parenting::point(world, p));
            let minx = corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
            let miny = corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            let maxx = corners
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max);
            let maxy = corners
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max);
            measurements
                .push(json!({"layerId":layer.id,"frame":frame,"bounds":[minx,miny,maxx,maxy]}));
            if minx < 0. || miny < 0. || maxx > c.width as f64 || maxy > c.height as f64 {
                issues.push(json!({"severity":"warning","code":"OUTSIDE_COMPOSITION","layerId":layer.id,"frame":frame,"bounds":[minx,miny,maxx,maxy],"meaning":"Unmasked source geometry; offscreen animation may be intentional"}));
            }
            if margin > 0.
                && (minx < margin
                    || miny < margin
                    || maxx > c.width as f64 - margin
                    || maxy > c.height as f64 - margin)
            {
                issues.push(json!({"severity":"warning","code":"SAFE_AREA","layerId":layer.id,"frame":frame}));
            }
            if let Some(source) = layer
                .source
                .as_ref()
                .and_then(|id| crate::text::source(&view, id))
            {
                if !Path::new(&source.font).is_file() {
                    issues.push(json!({"severity":"warning","code":"FONT_UNAVAILABLE_FOR_EDIT","layerId":layer.id}));
                }
            }
        }
    }
    for layer in &c.layers {
        if let Some(asset) = layer
            .source
            .as_ref()
            .and_then(|id| view.assets.iter().find(|a| a.id == *id))
        {
            if asset.path.as_ref().is_some_and(|p| !Path::new(p).is_file()) {
                issues.push(json!({"severity":"error","code":"MISSING_ASSET","layerId":layer.id,"assetId":asset.id}));
            }
        }
        for track in &layer.tracks {
            for key in &track.keys {
                if key.time.compare(Time { num: 0, den: 1 }).is_lt()
                    || key.time.compare(c.duration).is_gt()
                {
                    issues.push(json!({"severity":"error","code":"KEY_OUTSIDE_DURATION","layerId":layer.id,"property":track.property,"time":key.time}));
                }
            }
        }
    }
    let validation = doc.validate();
    if let Err(e) = validation {
        issues.push(json!({"severity":"error","code":e.code,"message":e.message}));
    }
    Ok(
        json!({"compositionId":comp,"frames":frames,"analysis":"sampled unmasked 2D source geometry; excludes effects, masks, occlusion and 3D; intentional overlap/offscreen motion allowed; not aesthetic or continuous temporal certification","issues":issues,"boundsFormat":"xyxy","measurements":measurements,"validDocument":doc.validate().is_ok()}),
    )
}

/// Bounded host font catalog. Files are read only; no font is embedded or installed.
pub fn system_fonts() -> BTreeMap<String, PathBuf> {
    let dirs = if cfg!(target_os = "windows") {
        vec![PathBuf::from("C:/Windows/Fonts")]
    } else {
        vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/System/Library/Fonts/Supplemental"),
            PathBuf::from("/Library/Fonts"),
        ]
    };
    let mut result = BTreeMap::new();
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut paths = entries.flatten().map(|e| e.path()).collect::<Vec<_>>();
            paths.sort();
            for p in paths {
                if result.len() >= 128 {
                    break;
                }
                if !p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_lowercase().as_str()))
                {
                    continue;
                }
                if let Ok(path) = p.canonicalize() {
                    if !path.is_file() {
                        continue;
                    }
                    let id = p
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() {
                                c.to_ascii_lowercase()
                            } else {
                                '-'
                            }
                        })
                        .collect::<String>();
                    result.entry(id).or_insert(path);
                }
            }
        }
    }
    result
}

/// Optional host-selected source files, imported once before exposing tools.
/// No tool accepts a path or mutates this enrollment.
pub fn import_operator_assets(doc: &mut Document, root: &Path) -> Result<Vec<String>> {
    let Some(path) = std::env::var_os("AETHERFLOW_MCP_ASSETS") else {
        return Ok(vec![]);
    };
    let path = Path::new(&path);
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| error("ASSET_IO", "manifest", &e.to_string()))?;
    if !meta.is_file() || meta.len() > 65536 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "assets",
            "Host manifest must be a regular JSON path array at most 64 KiB",
        ));
    }
    let paths: Vec<PathBuf> = serde_json::from_slice(
        &std::fs::read(path).map_err(|e| error("ASSET_IO", "manifest", &e.to_string()))?,
    )
    .map_err(|e| error("INVALID_ARGUMENTS", "assets", &e.to_string()))?;
    if paths.len() > 16 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "assets",
            "At most 16 host-selected source files",
        ));
    }
    let mut total = 0;
    for source in &paths {
        let meta = std::fs::symlink_metadata(source)
            .map_err(|e| error("ASSET_IO", "source", &e.to_string()))?;
        total += meta.len();
        if !meta.is_file()
            || source.canonicalize().ok().as_deref() != Some(source.as_path())
            || meta.len() > 67108864
            || total > 268435456
        {
            return Err(error(
                "PERMISSION_DENIED",
                "assets",
                "Canonical regular host files only, at most 64 MiB each and 256 MiB total",
            ));
        }
    }
    let mut next = doc.clone();
    let mut ids = Vec::new();
    for source in paths {
        let id = format!("import-{}", uuid::Uuid::new_v4());
        next.assets
            .push(crate::media::import(&source, root, id.clone())?);
        ids.push(id);
    }
    if !ids.is_empty() {
        crate::editor::feature(&mut next, "project-items.v1");
        crate::editor::feature(&mut next, "media-sources.v1");
    }
    next.validate()?;
    *doc = next;
    Ok(ids)
}

#[cfg(test)]
mod color_contract_tests {
    use super::*;
    #[test]
    fn native_creation_centers_anchor_without_moving_placement() {
        let doc = crate::editor::blank();
        let comp = doc.composition().id.clone();
        let root = std::env::temp_dir().canonicalize().unwrap();
        let resources = Resources::new(&root, Default::default()).unwrap();
        let op = Operation::Shape {
            id: "centered-creative-shape".into(), name: "Centered".into(),
            size: [80., 40.], position: [300., 120.], color: [1.; 4],
            shape: None,
        };
        let command = commands(&doc, &comp, op, &resources).unwrap();
        let mut session = crate::session::Session::new(doc).unwrap();
        session.apply_named(0, &command, "Create centered shape").unwrap();
        let l = session.document().composition().layers.iter().find(|l| l.id == "centered-creative-shape").unwrap();
        assert_eq!(l.transform.anchor, [40., 20.]);
        assert_eq!(l.position, [340., 140.]);
        assert_eq!([l.position[0]-l.transform.anchor[0], l.position[1]-l.transform.anchor[1]], [300.,120.]);
    }
    #[test]
    fn exact_srgb_hex_and_native_linear_rgba_are_distinct() {
        let teal = color_value(json!("#008080")).unwrap();
        assert_eq!(teal[0], 0.);
        assert!((teal[1] - 0.21586050011389926).abs() < 1e-15);
        assert_eq!(teal[1], teal[2]);
        assert_eq!(teal[3], 1.);
        assert_eq!(
            color_value(json!([0., 0.5, 0.5, 1.])).unwrap(),
            [0., 0.5, 0.5, 1.]
        );
        assert_eq!(
            color_value(json!("#AaBBcc80")).unwrap(),
            color_value(json!("#aabbcc80")).unwrap()
        );
        assert_eq!(color_value(json!("#ffffff00")).unwrap(), [1., 1., 1., 0.]);
        assert_eq!(color_value(json!("#00000080")).unwrap()[3], 128.0 / 255.0);
        assert!((color_value(json!("#0A0A0A")).unwrap()[0] - 0.003035269835488375).abs() < 1e-15);
        assert!((color_value(json!("#0B0B0B")).unwrap()[0] - 0.003346535763899161).abs() < 1e-15);
    }
    #[test]
    fn malformed_hex_is_rejected_without_guessing() {
        for value in [
            json!("teal"),
            json!("008080"),
            json!("#080"),
            json!("#008080f"),
            json!("#008080ff00"),
            json!("#00zz80"),
            json!("#ééé"),
            json!(null),
            json!([0., 0., 1.]),
        ] {
            assert_eq!(color_value(value).unwrap_err().code, "INVALID_ARGUMENTS");
        }
    }
    #[test]
    fn color_command_uses_exact_hex_and_rejects_invalid_input() {
        let doc = crate::editor::blank();
        let comp = doc.composition();
        let root = std::env::temp_dir().canonicalize().unwrap();
        let resources = Resources::new(&root, Default::default()).unwrap();
        let operation = |value| Operation::Property {
            layer: comp.layers[0].id.clone(),
            property: "color".into(),
            value,
        };
        let command = commands(&doc, &comp.id, operation(json!("#008080")), &resources).unwrap();
        let mut session = crate::session::Session::new(doc.clone()).unwrap();
        session.apply_named(0, &command, "Exact swatch").unwrap();
        let mut expected = doc.clone();
        expected.composition_mut().layers[0].color_linear =
            [0., 0.21586050011389926, 0.21586050011389926, 1.];
        assert_eq!(*session.document(), expected);
        assert_eq!(session.history().actions.len(), 1);
        session.undo(session.revision()).unwrap();
        assert_eq!(*session.document(), doc);
        assert!(commands(&doc, &comp.id, operation(json!("#broken")), &resources).is_err());
    }
}
