//! Project-level, portable node workflows. Editing never changes a composition.
use crate::{
    document::{Document, Effect, Time},
    editor, node_graph as graph,
    session::Command,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const EXT: &str = "org.aetherflow.workflows";
type WResult<T> = Result<T, String>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub node: String,
    pub port: String,
}
/// Typed edge from an image-producing workflow node into a Composition
/// Input's canonical timeline-layer socket. `connection_id` survives source
/// edits so the corresponding timeline instance keeps its authored state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineLink {
    pub connection_id: String,
    pub node: String,
    pub port: String,
}
/// A picture segment measured in integer ticks of the workflow's output FPS.
/// Source time advances at 1x in seconds, independently of source frame rate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub trim: u32,
    pub frames: u32,
}
/// Per-input timing adjustment for a duration-following Sequencer slot. The
/// offset is measured in the workflow output FPS; source in/out remains full.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequencerSlot {
    #[serde(default)]
    pub frame_offset: i64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct SequencerTiming {
    pub start: Time,
    pub end: Time,
    pub source_duration: Time,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub offset: [f64; 2],
    pub transform: crate::document::Transform,
    #[serde(default = "full_opacity")]
    pub opacity: f64,
}
fn full_opacity() -> f64 {
    1.
}
impl Default for Instance {
    fn default() -> Self {
        Self {
            offset: [0.; 2],
            transform: Default::default(),
            opacity: 1.,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Manual authoring state; never inferred from the selected render engine.
    #[serde(default, skip_serializing_if = "is_unmuted")]
    pub muted: bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub light_link:Option<crate::light_linking::Settings>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub light_graph:Option<crate::light_graph::Settings>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub modeling:Option<crate::modeling_nodes::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::agents::nodes::Settings>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub motion: Option<crate::animation_nodes::Motion>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub motion_target_3d: Option<bool>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub object_geometry: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<crate::lighting::Surface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::generation::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps: Option<crate::texture_maps::Settings>,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub position: [f32; 2],
    pub item: Option<String>,
    pub item_name: String,
    pub item_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_layer: Option<String>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub object_instances: bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub object_mesh_instances: bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub density_target:Option<String>,
    /// Optional graph-owned Surface target socket bound to one stable native placement stage.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub target_geometry_stage:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub collection_seeds:Option<crate::mograph_collections::Seeds>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub collection_spatial_transform:Option<crate::mograph_collection_transform::SpatialTransform>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub primitive_source:Option<crate::primitive_workflow::Spec>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub curve_profile:Option<crate::curve_profile_workflow::Spec>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub material_face_selection:bool,
    pub effect: Option<Effect>,
    pub inputs: Vec<Option<Link>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline_inputs: Vec<Option<TimelineLink>>,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub sequence_audio: bool,
    #[serde(default)]
    pub overlap_frames: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequencer_slots: Vec<SequencerSlot>,
    #[serde(default)]
    pub instance: Instance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_style: Option<crate::text::TextSource>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption_key: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Optional bounded texture canvas for image branches in a native mixed
    /// geometry workflow. The native composition output keeps width/height.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub texture_resolution: Option<[u32;2]>,
    pub fps: u32,
    pub frames: u32,
    pub nodes: Vec<Node>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub version: u32,
    pub workflows: Vec<Workflow>,
}

pub const MATERIAL_TEXTURE_EXTENT_FEATURE:&str="workflow-material-texture-extent.v1";
pub fn material_image_extent(w:&Workflow)->[u32;2]{w.texture_resolution.unwrap_or([w.width,w.height])}
fn image_branch_canvas(w:&Workflow,node:&str)->Workflow{
    let mut b=w.clone();
    if let Some([width,height])=w.texture_resolution{
        // Preserve native 3D-to-image preview output and composition timing;
        // the independent extent is only the ordinary image/texture branch.
        let upstream=workflow_upstream_nodes(w,node);
        let spatial=crate::render_3d_image::has_branch(w,node)||w.nodes.iter().any(|n|upstream.contains(&n.id)&&(n.object_geometry||n.object_instances||n.modeling.is_some()));
        if !spatial{b.width=width;b.height=height;b.texture_resolution=None;}
    }
    b
}
pub const MANUAL_MUTE_FEATURE: &str = "workflow-node-mute.v1";
fn is_unmuted(v: &bool) -> bool { !*v }

/// A mute is a typed bypass only where the node represents a compatible
/// unary operation. Source, sink and ambiguous operations remain visibly
/// unavailable; no synthetic pixels or previously generated result is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualAvailability { Active, Bypass, Unavailable }
pub fn manual_availability(node: &Node) -> ManualAvailability {
    if !node.muted { return ManualAvailability::Active; }
    if node.kind=="uv_placement"&&node.inputs.len()==1&&node.inputs[0].is_some()&&node.timeline_inputs.is_empty(){return ManualAvailability::Bypass;}
    if node.kind=="texture_displace"&&node.inputs.len()==2&&node.inputs[0].is_some()&&node.timeline_inputs.is_empty(){return ManualAvailability::Bypass;}
    if node.kind=="set_material"&&(2..=3).contains(&node.inputs.len())&&node.inputs[0].is_some()&&node.timeline_inputs.is_empty(){return ManualAvailability::Bypass;}
    if crate::modeling_nodes::optional_face_override(node)&&node.inputs[0].is_some()&&node.timeline_inputs.is_empty(){return ManualAvailability::Bypass;}
    if matches!(node.kind.as_str(), "effect" | "layer_transform" |
        "animation_sine" | "animation_noise" | "animation_linear" |
        "remesh" | "smooth_subdivision" | "inset_face" | "extrude_face" | "twist_geometry" | "bend_geometry" |
        "fracture_chip" | "edge_bevel" | "surface_deform" | "fractal_deform" | "fissure_groove" |
        "directional_facet" | "fracture_shoulder")
        && node.inputs.len()==1 && node.timeline_inputs.is_empty()
        && node.inputs[0].is_some() {
        ManualAvailability::Bypass
    } else { ManualAvailability::Unavailable }
}
fn unavailable(node:&Node, port:&str)->String {
    format!("{} is muted; {} output is unavailable",node.name,port)
}
/// Resolve an authored output without altering its settings or wires. Every
/// hop is checked; an animation Motion port is never mistaken for Layer.
pub(crate) fn effective_link(w:&Workflow, link:&Link)->WResult<Link>{
    let mut current=link.clone();let mut seen=BTreeSet::new();
    loop {
        if !seen.insert(current.node.clone()){return Err("Muted connection cycle".into());}
        let n=w.nodes.iter().find(|n|n.id==current.node).ok_or("Missing connected node")?;
        if !source_has_port(n,&current.port){return Err("Missing connected output port".into());}
        if !n.muted{return Ok(current);}
        if manual_availability(n)!=ManualAvailability::Bypass{return Err(unavailable(n,&current.port));}
        let upstream=n.inputs[0].as_ref().unwrap();
        let in_ty=inputs(n)[0];
        let out_ty=if current.port=="Image"&&outputs(n).contains(&"Layer") {"Layer"} else {current.port.as_str()};
        if !matches!(out_ty,"Geometry"|"Image"|"Layer") || !port_compatible(in_ty,out_ty)
            || !port_compatible(in_ty,&upstream.port) {
            return Err(unavailable(n,&current.port));
        }
        current=upstream.clone();
    }
}
/// Branch-local effective program. Retain all reachable nodes and native port
/// types, removing only compatible muted operations from the evaluation copy.
pub(crate) fn effective_workflow(w:&Workflow, root:&str)->WResult<Workflow>{
    if !w.nodes.iter().any(|n|n.muted){return Ok(w.clone());}
    let mut pending=vec![root.to_owned()];let mut retained=BTreeMap::new();
    while let Some(id)=pending.pop(){
        if retained.contains_key(&id){continue;}
        let mut n=w.nodes.iter().find(|n|n.id==id).ok_or("Missing branch node")?.clone();
        if n.muted{return Err(unavailable(&n,"selected"));}
        let direct_motion_target=n.motion_target_3d.is_some();
        for slot in &mut n.inputs{
            let Some(link)=slot.as_mut()else{continue};
            // A direct Object channel has an optional authored Motion
            // provider; mute removes that operation rather than its layer.
            if direct_motion_target&&crate::motion_math::scalar_port(&link.port)&&crate::motion_math::provider(w,link).is_ok_and(|p|p.is_none()){
                *slot=None;continue;
            }
            *link=effective_link(w,link)?;pending.push(link.node.clone());
        }
        for link in n.timeline_inputs.iter_mut().flatten(){
            let resolved=effective_link(w,&Link{node:link.node.clone(),port:link.port.clone()})?;
            link.node=resolved.node;link.port=resolved.port;pending.push(link.node.clone());
        }
        retained.insert(id,n);
    }
    let mut result=w.clone();
    result.nodes=w.nodes.iter().filter_map(|n|retained.remove(&n.id)).collect();
    Ok(result)
}

pub const TIMELINE_BRIDGES_EXT: &str = "org.aetherflow.workflow-timeline-bridges";
pub const TIMELINE_BRIDGES_FEATURE: &str = "workflow-timeline.v1";
pub const NATIVE_PRIMITIVE_TIMELINE_FEATURE: &str = "workflow-native-primitive-timeline.v1";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineBridgeBook {
    pub version: u32,
    pub bridges: Vec<TimelineBridge>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineBridge {
    pub connection_id: String,
    pub workflow_id: String,
    pub target_node: String,
    pub input: usize,
    pub target_composition: String,
    pub source_node: String,
    pub source_port: String,
    pub generated_composition: String,
    pub layer_id: String,
    /// Explicit native Geometry attachment. This references the existing
    /// graph-owned primitive mesh directly, never a flattened precomp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_asset: Option<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub native_lights:Vec<crate::light_graph::LayerMember>,
    /// Existing, independently editable native members. No generated layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native_spatial_members: Vec<crate::mograph_spatial_publication::Member>,
    /// Optional one-layer wrapper that applies a graph-output instance which
    /// the generated graph composition cannot represent itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_composition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_layer: Option<String>,
    /// Digest of the upstream render semantics, excluding editor position.
    #[serde(default)]
    pub source_fingerprint: String,
    /// Workflow source node to stable child timeline layer identity.
    #[serde(default)]
    pub child_layers: std::collections::BTreeMap<String, String>,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            version: 1,
            workflows: vec![new_workflow("workflow-1", "Workflow 1")],
        }
    }
}
pub fn new_workflow(id: &str, name: &str) -> Workflow {
    Workflow {
        id: id.into(),
        name: name.into(),
        width: crate::editor::DEFAULT_CANVAS_EXTENT[0],
        height: crate::editor::DEFAULT_CANVAS_EXTENT[1],
        texture_resolution: None,
        fps: 24,
        frames: 96,
        nodes: vec![],
    }
}
// Immutable parsed workflow view, used only by native material-map consumers.
 // Exact extension value comparison is the validity witness, never a revision
 // guess or mutable document pointer. One bounded per-thread entry.
 thread_local! {
    static MATERIAL_WORKFLOW_BOOK: std::cell::RefCell<Option<(serde_json::Value,std::sync::Arc<Book>)>> = const { std::cell::RefCell::new(None) };
 }
// A paint pass may ask hundreds of immutable layers about their graph
// dependencies. Within a synchronous borrow of the exact Document, compare
// and decode the book once, not independently for every cage/vertex. The
// address is only an identity inside the bounded borrow and never survives
// the callback; an owned/modified document or next frame must revalidate.
thread_local! {
    static SCOPED_MATERIAL_BOOK: std::cell::RefCell<Option<(*const Document,std::sync::Arc<Book>)>> = const {std::cell::RefCell::new(None)};
}
struct ScopedMaterialBookRestore(Option<(*const Document,std::sync::Arc<Book>)>);
impl Drop for ScopedMaterialBookRestore{
    fn drop(&mut self){SCOPED_MATERIAL_BOOK.with(|c|*c.borrow_mut()=self.0.take());}
}
pub fn with_material_book_scope<R>(doc:&Document,paint:impl FnOnce(&Document)->R)->R{
    let _restore=begin_material_preparation_scope(doc);
    paint(doc)
}
// Only an immutable borrowed document, within this render call, can use
// address identity. Nested cloned source documents receive their own scope.
// A dropped scope restores the previous context on both error and unwind.
#[derive(Clone,PartialEq)]
struct BranchRequest{workflow:String,node:String,port:String,role:String,time:Time,with_mips:bool,registry:u64,equivalent_still:bool}
#[derive(Clone)]
struct BranchWitness{request:BranchRequest,key:Vec<u8>,files:Vec<(std::path::PathBuf,String)>}
type ScopedContext=(*const Document,Vec<(Vec<String>,[u8;32])>,Vec<BranchWitness>);
thread_local!{
    static SCOPED_CONTEXT:std::cell::RefCell<Option<ScopedContext>>=const{std::cell::RefCell::new(None)};
}
pub(crate) struct MaterialPreparationScope<'a>{
    _book:ScopedMaterialBookRestore,prior:Option<ScopedContext>,_doc:std::marker::PhantomData<&'a Document>,
}
impl Drop for MaterialPreparationScope<'_>{fn drop(&mut self){SCOPED_CONTEXT.with(|c|*c.borrow_mut()=self.prior.take());}}
pub(crate) fn begin_material_preparation_scope(doc:&Document)->MaterialPreparationScope<'_>{
    let book=read_material_book(doc).ok();
    let prior_book=SCOPED_MATERIAL_BOOK.with(|c|c.replace(book.map(|book|(doc as *const _,book))));
    let prior=SCOPED_CONTEXT.with(|c|c.replace(Some((doc as *const _,Vec::new(),Vec::new()))));
    MaterialPreparationScope{_book:ScopedMaterialBookRestore(prior_book),prior,_doc:std::marker::PhantomData}
}
// Only workflows borrowed directly from the scope-owned parsed Book
// can use its immutable identity. Effective per-instance clones, synthetic
// canonical graphs and caller-built workflows stay on the normal path.
fn scoped_branch_request(doc:&Document,w:&Workflow,node:&str,port:&str,role:&str,time:Time,with_mips:bool,registry:u64,equivalent_still:bool)->Option<BranchRequest>{
    SCOPED_MATERIAL_BOOK.with(|c|c.borrow().as_ref().filter(|(owner,book)|std::ptr::eq(*owner,doc)&&book.workflows.iter().any(|original|std::ptr::eq(original,w))).map(|_|BranchRequest{workflow:w.id.clone(),node:node.into(),port:port.into(),role:role.into(),time,with_mips,registry,equivalent_still}))
}
fn scoped_branch_get(doc:&Document,request:&BranchRequest)->Option<Vec<u8>>{
    let witness=SCOPED_CONTEXT.with(|c|c.borrow().as_ref().filter(|(owner,_,_)|std::ptr::eq(*owner,doc))
        .and_then(|(_,_,entries)|entries.iter().find(|e|&e.request==request).cloned()))?;
    // Do not reuse a mutable external still/video identity even within one
    // render; verify the exact existing native path/mtime/ctime/inode witness.
    if witness.files.iter().any(|(path,key)|crate::media::gpu_source_cache_key(path).ok().as_ref()!=Some(key)){return None;}
    crate::profile_capture::count("3D scoped image branch witness hit",1);
    Some(witness.key)
}
fn scoped_branch_put(doc:&Document,request:BranchRequest,key:&[u8],files:Vec<(std::path::PathBuf,String)>){
    if files.len()>64||files.iter().any(|(path,k)|path.as_os_str().len()>2048||k.len()>4096)||key.len()>256{return;}
    SCOPED_CONTEXT.with(|c|{let mut c=c.borrow_mut();if let Some((_,_,entries))=c.as_mut().filter(|(owner,_,_)|std::ptr::eq(*owner,doc)){
        entries.retain(|e|e.request!=request);if entries.len()>=64{entries.remove(0);}entries.push(BranchWitness{request,key:key.to_vec(),files});
    }});
}
fn scoped_material_context(doc:&Document,comps:&BTreeSet<String>)->Option<[u8;32]>{
    SCOPED_CONTEXT.with(|c|c.borrow().as_ref().filter(|(owner,_,_)|std::ptr::eq(*owner,doc))
        .and_then(|(_,entries,_)|entries.iter().find(|(ids,_)|ids.len()==comps.len()&&ids.iter().zip(comps).all(|(a,b)|a==b))).map(|(_,digest)|*digest))
}
fn note_scoped_material_context(doc:&Document,comps:&BTreeSet<String>,digest:[u8;32]){
    // No external media content is cached here: each graph fingerprint
    // separately rechecks file identity and role/time. Limit context names.
    if comps.len()>128||comps.iter().any(|id|id.len()>256){return;}
    SCOPED_CONTEXT.with(|c|{
        let mut c=c.borrow_mut();if let Some((owner,entries,_))=c.as_mut().filter(|(owner,_,_)|std::ptr::eq(*owner,doc)){
            let _=owner;if entries.len()>=16{entries.remove(0);}entries.push((comps.iter().cloned().collect(),digest));
        }
    });
}
// This comparison also preserves signed floating-point zero and number
// representation; a cache hit cannot normalize a newly authored scalar.
fn exact_workflow_json(a:&serde_json::Value,b:&serde_json::Value)->bool{
    use serde_json::Value;
    match (a,b){
        (Value::Number(a),Value::Number(b)) if a.is_f64()&&b.is_f64()=>a.as_f64().map(f64::to_bits)==b.as_f64().map(f64::to_bits),
        (Value::Array(a),Value::Array(b))=>a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|exact_workflow_json(a,b)),
        (Value::Object(a),Value::Object(b))=>a.len()==b.len()&&a.iter().all(|(k,v)|b.get(k).is_some_and(|w|exact_workflow_json(v,w))),
        _=>a==b
    }
}
 pub(crate) fn read_material_book(doc:&Document)->WResult<std::sync::Arc<Book>> {
    if let Some(book)=SCOPED_MATERIAL_BOOK.with(|c|c.borrow().as_ref().filter(|(owner,_)|std::ptr::eq(*owner,doc)).map(|(_,book)|book.clone())){
        crate::profile_capture::count("3D scoped immutable workflow book hit",1);
        return Ok(book);
    }
    let Some(value)=doc.extensions.get(EXT) else {return decode_workflow_book(doc).map(std::sync::Arc::new);};
    if let Some(book)=MATERIAL_WORKFLOW_BOOK.with(|c|c.borrow().as_ref()
        .filter(|(key,_)|exact_workflow_json(key,value)).map(|(_,book)|book.clone())) {
        crate::profile_capture::count("3D material parsed workflow book hit",1);return Ok(book);
    }
    let book=std::sync::Arc::new(decode_workflow_book(doc)?);
    // Bound CPU retention. Oversized project values remain on original route.
    if serde_json::to_vec(value).is_ok_and(|v|v.len()<=4*1024*1024) {
        MATERIAL_WORKFLOW_BOOK.with(|c|*c.borrow_mut()=Some((value.clone(),book.clone())));
    }
    crate::profile_capture::count("3D material parsed workflow book miss",1);
    Ok(book)
 }
/// Read-only parsed graph view; editors must clone before modifying it.
pub fn shared_book(doc:&Document)->WResult<std::sync::Arc<Book>>{read_material_book(doc)}
pub fn read(doc: &Document) -> WResult<Book> {
    read_material_book(doc).map(|book|book.as_ref().clone())
}
fn decode_workflow_book(doc: &Document) -> WResult<Book> {
    match doc.extensions.get(EXT) {
        Some(v) => {
            let mut book: Book = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
            // Legacy WAN nodes had no input sockets. New sockets are optional.
            for workflow in &mut book.workflows {
                for node in &mut workflow.nodes {
                    if matches!(
                        node.kind.as_str(),
                        "wan_video_generate" | "wan_fast_video_generate"
                    ) {
                        if let Some(settings) = &mut node.generation {
                            settings.video_workflow = Some(if node.kind == "wan_video_generate" {
                                crate::generation::VideoWorkflow::WanLegacy
                            } else {
                                crate::generation::VideoWorkflow::WanFast
                            });
                        }
                        node.kind = "video_generate".into();
                    }
                    expand_material_optional_inputs(node);
                    if crate::generation::is_video_kind(&node.kind) && node.inputs.is_empty() {
                        let count = node
                            .generation
                            .as_ref()
                            .and_then(|s| crate::generation::video_provider(&node.kind, s))
                            .map_or(2, |p| p.inputs.len());
                        node.inputs.resize(count, None);
                    }
                }
            }
            Ok(book)
        }
        None => Ok(Book::default()),
    }
}

/// A narrow local shader parameter mutation. Its only writable field is one
/// numeric stock effect parameter on a pure named material provider graph.
#[derive(Clone,Debug)]
pub struct ShaderNumericChange{
    pub workflow:String,pub node:String,pub parameter:String,pub expected:Option<f64>,pub value:f64
}
pub const FRACTAL_MATERIAL_FEATURE:&str="fractal-material-noise.v1";
fn extended_fractal(n:&Node)->bool{n.effect.as_ref().is_some_and(|e|e.kind==crate::effects::FRACTAL_NOISE_ID&&(e.params.get("fractal_type").is_some_and(|v|*v>=9.)||e.params.get("tile_cells").is_some_and(|v|*v!=0.)||e.params.get("output_low").is_some_and(|v|*v!=0.)||e.params.get("output_high").is_some_and(|v|*v!=1.)||e.params.get("evolution_rate").is_some_and(|v|*v!=0.)||e.animation.keys().chain(e.expressions.keys()).any(|k|matches!(k.as_str(),"tile_cells"|"output_low"|"output_high"|"evolution_rate"))||e.animation.get("fractal_type").is_some_and(|a|a.keys.iter().any(|k|k.value.as_f64().is_some_and(|v|v>=9.)))))}
pub fn stock_shader_numeric_effect(e:&Effect)->bool{
    (crate::effects::grid_opaque_mask(e)||matches!(e.kind.as_str(),"turbulence_noise"|"voronoi"|"gradient"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.fractal-noise"|"com.aetherflow.builtin.gradient"|"levels"|"studio.aetherflow.levels"|"invert"|"exposure"|"brightness_contrast"|"studio.aetherflow.invert"|"studio.aetherflow.exposure"|"com.aetherflow.builtin.brightness-contrast"))
        &&e.expressions.is_empty()&&e.simulation_bake.is_none()&&e.sprite_source.is_none()&&e.emitter_source.is_none()&&e.curve_emitter.is_none()&&e.particle_appearance.is_none()&&e.particle_over_life.is_none()&&e.rain_inputs.is_empty()
}
/// Infer a change only when the entire authored book differs in exactly one
/// scalar field. Changes to dimensions, links, names, owner or other nodes
/// keep the normal workflow transaction.
pub fn infer_shader_numeric_change(before:&Book,after:&Book,workflow:&str,node:&str)->Option<ShaderNumericChange>{
    let old=before.workflows.iter().find(|w|w.id==workflow)?.nodes.iter().find(|n|n.id==node)?.effect.as_ref()?;
    let new=after.workflows.iter().find(|w|w.id==workflow)?.nodes.iter().find(|n|n.id==node)?.effect.as_ref()?;
    if !stock_shader_numeric_effect(old)||!stock_shader_numeric_effect(new){return None;}
    let changes=old.params.keys().chain(new.params.keys()).collect::<BTreeSet<_>>().into_iter().filter(|k|old.params.get(*k).map(|v|v.to_bits())!=new.params.get(*k).map(|v|v.to_bits())).collect::<Vec<_>>();
    if changes.len()!=1{return None;}
    let parameter=changes[0];let value=*new.params.get(parameter)?;
    if old.animation.contains_key(parameter)||old.expressions.contains_key(parameter)||!crate::effects::valid(new){return None;}
    let mut expected=before.clone();
    expected.workflows.iter_mut().find(|w|w.id==workflow)?.nodes.iter_mut().find(|n|n.id==node)?.effect.as_mut()?.params.insert(parameter.clone(),value);
    if serde_json::to_vec(&expected).ok()!=serde_json::to_vec(after).ok(){return None;}
    Some(ShaderNumericChange{workflow:workflow.into(),node:node.into(),parameter:parameter.clone(),expected:old.params.get(parameter).copied(),value})
}
/// Prepare a validated-session mutation, preserving every unrelated authored
/// JSON value. Callers must still run the full document invariant gate before
/// publishing. Unsupported graphs return None; stale or invalid values fail.
pub(crate) fn shader_numeric_candidate(doc:&Document,edit:&ShaderNumericChange)->crate::Result<Option<Document>>{
    let fail=|message:&str|crate::error("INVALID_SHADER_PARAMETER",&edit.node,message);
    let book=read_material_book(doc).map_err(|e|fail(&e))?;
    let Some(w)=book.workflows.iter().find(|w|w.id==edit.workflow)else{return Err(fail("Missing shader workflow"));};
    let Some(n)=w.nodes.iter().find(|n|n.id==edit.node)else{return Err(fail("Missing shader node"));};
    let Some(old)=n.effect.as_ref().filter(|e|n.kind=="effect"&&stock_shader_numeric_effect(e))else{return Ok(None);};
    // A shader provider, not a modeling/animation/timeline graph.
    if !doc.required_features.iter().any(|f|f=="composition-instances.v1")
        || !crate::text3d::materials::list(doc).values().any(|m|m.graph.as_ref().is_some_and(|g|g.workflow==w.id))
        || timeline_bridges(doc).map_err(|e|fail(&e))?.bridges.iter().any(|b|b.workflow_id==w.id)
        || w.nodes.iter().any(|n|{
            n.object_layer.is_some()||n.motion.is_some()||n.motion_target_3d.is_some()||n.object_geometry||n.object_instances||n.object_mesh_instances||
            n.agent.is_some()||n.generation.is_some()||n.modeling.is_some()||n.light_link.is_some()||n.primitive_source.is_some()||n.material_face_selection||
            !n.timeline_inputs.is_empty()||!n.segments.is_empty()||!n.sequencer_slots.is_empty()||n.caption_style.is_some()||!n.caption_key.is_empty()||
            !matches!(n.kind.as_str(),"object"|"effect"|"texture_maps"|"composite"|"matte"|"canvas"|"material")||
            n.item.as_ref().is_some_and(|id|!doc.assets.iter().any(|a|a.id==*id&&matches!(a.kind.as_str(),"image"|"solid")))
        }){return Ok(None);}
    if old.params.get(&edit.parameter).map(|v|v.to_bits())!=edit.expected.map(f64::to_bits){return Err(fail("Authored shader value changed"));}
    if old.animation.contains_key(&edit.parameter)||old.expressions.contains_key(&edit.parameter){return Ok(None);}
    if !edit.value.is_finite()||edit.parameter=="amount"||!crate::effects::parameter_bounds(old,&edit.parameter).is_some_and(|r|r.contains(&edit.value)){return Err(fail("Invalid stock shader parameter or value"));}
    let mut changed=old.clone();changed.params.insert(edit.parameter.clone(),edit.value);
    if !crate::effects::valid(&changed){return Err(fail("Invalid shader settings"));}
    let mut next=doc.clone();
    let raw=next.extensions.get_mut(EXT).and_then(|v|v.get_mut("workflows")).and_then(|v|v.as_array_mut()).and_then(|ws|ws.iter_mut().find(|v|v.get("id").and_then(|v|v.as_str())==Some(edit.workflow.as_str())))
        .and_then(|v|v.get_mut("nodes")).and_then(|v|v.as_array_mut()).and_then(|ns|ns.iter_mut().find(|v|v.get("id").and_then(|v|v.as_str())==Some(edit.node.as_str())))
        .and_then(|n|n.get_mut("effect")).and_then(|e|e.as_object_mut()).ok_or_else(||fail("Missing authored effect record"))?;
    let params=raw.entry("params").or_insert_with(||serde_json::json!({})).as_object_mut().ok_or_else(||fail("Invalid authored parameter record"))?;
    params.insert(edit.parameter.clone(),serde_json::json!(edit.value));
    if changed.kind==crate::effects::FRACTAL_NOISE_ID{editor::feature(&mut next,FRACTAL_MATERIAL_FEATURE);}
    if crate::effects::grid_uses_new_controls(&changed){editor::feature(&mut next,crate::effects::GRID_MATERIAL_FEATURE);}
    Ok(Some(next))
}

/// Reconcile legacy graph-output instances after opening a project. The caller
/// receives an in-memory migration candidate and must expose it as an unsaved,
/// undoable edit; this function never writes the source project.
pub fn reconcile_graph_output_instances_for_open(doc: &Document) -> WResult<Option<Document>> {
    let bridges = timeline_bridges(doc)?.bridges;
    let book = read(doc)?;
    let mut next = doc.clone();
    let mut changed = false;
    for bridge in bridges {
        let Some(workflow) = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
        else {
            continue;
        };
        let Some(source) = workflow
            .nodes
            .iter()
            .find(|node| node.id == bridge.source_node)
        else {
            continue;
        };
        let resolved=effective_link(workflow,&Link{node:source.id.clone(),port:bridge.source_port.clone()})?;
        let source=workflow.nodes.iter().find(|n|n.id==resolved.node).ok_or("Missing effective bridge output")?;
        if !graph_output_instance_kind(&source.kind)
            || source.instance == Instance::default()
            || bridge.instance_composition.is_some()
            || bridge.instance_layer.is_some()
        {
            continue;
        }
        next = connect_timeline_input(
            &next,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )?;
        changed = true;
    }
    Ok(changed.then_some(next))
}
fn reconcile_motion_links(doc:&mut Document,book:&Book)->WResult<()>{
    use crate::animation_nodes::Owner;
    let mut target_ops:BTreeMap<(String,String),Vec<crate::animation_nodes::Motion>>=BTreeMap::new();
    let mut claimed=BTreeSet::new();
    for w in &book.workflows{
        for n in w.nodes.iter().filter(|n|!n.muted&&n.motion_target_3d.is_some()&&n.inputs.iter().any(Option::is_some)){
            let comp=n.item.as_ref().ok_or("Object composition missing")?;
            let layer=n.object_layer.as_ref().ok_or("Object layer missing")?;
            let current=doc.compositions.iter().find(|c|&c.id==comp).and_then(|c|c.layers.iter().find(|l|&l.id==layer)).ok_or("Motion Object target layer missing")?;
            if Some(current.scene_3d)!=n.motion_target_3d{return Err("Object target dimensionality changed; rebind compatible Motion ports".into());}
            for (i,link) in n.inputs.iter().enumerate().filter_map(|(i,l)|l.as_ref().map(|l|(i,l))){
                let port=inputs(n)[i];
                if n.object_mesh_instances&&matches!(port,"Geometry"|"Density"|"Target Geometry"|"Geometry Collection"|"Material Collection")||crate::mograph_instance_2d::is_node(n)&&matches!(port,"Layer"|"Object Collection"){continue;}
                let (target,axis)=motion_channel(port).ok_or("Invalid Motion target port")?;
                if !claimed.insert((comp.clone(),layer.clone(),port)){return Err(format!("Multiple Object nodes drive the same {port} channel"));}
                if !crate::motion_math::scalar_port(&link.port){return Err("Object channel requires a scalar Motion output or X/Y/Z component".into());}
                let Some(mut motion)=crate::motion_math::provider(w,link)?else{continue};
                motion.target=target;motion.axis=axis;
                motion.owner=Some(Owner{workflow:w.id.clone(),object:n.id.clone(),port:port.into()});
                target_ops.entry((comp.clone(),layer.clone())).or_default().push(motion);
            }
        }
    }
    for c in &mut doc.compositions{for l in &mut c.layers{
        l.animation_nodes.retain(|m|m.owner.is_none());
        if let Some(ops)=target_ops.remove(&(c.id.clone(),l.id.clone())){
            if l.animation_nodes.len()+ops.len()>32{return Err("Layer exceeds 32 procedural animation operations".into());}
            l.animation_nodes.extend(ops);
        }
    }}
    Ok(())
}

pub fn store(doc: &mut Document, book: &Book) -> WResult<()> {
    let bridges = timeline_bridges(doc)?.bridges;
    let mut next = doc.clone();
    let previous=read(doc).ok();
    // Ordinary legacy books retain the same store path and representation.
    let mut authored=std::borrow::Cow::Borrowed(book);
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_instance_source::is_node){
        crate::mograph_instance_source::sync(&mut next,authored.to_mut())?;
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_instance_2d::is_node){crate::mograph_instance_2d::sync(&mut next,authored.to_mut())?;}
    let book=authored.as_ref();
    store_raw(&mut next, book)?;
    crate::text3d::materials::sync_graph_names(&mut next,previous.as_ref(),book).map_err(|e|e.to_string())?;
    reconcile_motion_links(&mut next,book)?;
    if bridges.is_empty() {
        crate::project_folders::organize_workflow_items(doc,&mut next)?;
        *doc = next;
        return Ok(());
    }
    let current = read(&next)?;
    for bridge in bridges {
        let link = current
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .and_then(|workflow| {
                workflow
                    .nodes
                    .iter()
                    .find(|node| node.id == bridge.target_node)
            })
            .and_then(|node| node.timeline_inputs.get(bridge.input))
            .and_then(Option::as_ref)
            .filter(|link| link.connection_id == bridge.connection_id)
            .ok_or(
                "Disconnect timeline layers through their socket before editing this workflow",
            )?;
        let workflow = current
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .unwrap();
        if !bridge_matches_target_settings(&next, &bridge)
            || timeline_source_fingerprint(&next, workflow, &link.node)?
                != bridge.source_fingerprint
        {
            let refreshed = connect_timeline_input(
                &next,
                &bridge.workflow_id,
                &bridge.target_node,
                bridge.input,
                &link.node,
                &link.port,
            )?;
            next = refreshed;
        }
    }
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    *doc = next;
    Ok(())
}

fn bridge_matches_target_settings(doc: &Document, bridge: &TimelineBridge) -> bool {
    if bridge.native_asset.is_some() || !bridge.native_lights.is_empty() || !bridge.native_spatial_members.is_empty() {
        return doc.compositions.iter().any(|c| c.id == bridge.target_composition);
    }
    let find = |id: &str| doc.compositions.iter().find(|comp| comp.id == id);
    let (Some(target), Some(generated)) = (
        find(&bridge.target_composition),
        find(&bridge.generated_composition),
    ) else {
        return false;
    };
    (
        target.width,
        target.height,
        target.fps,
        target.duration,
        &target.working_space,
        &target.coverage,
    ) == (
        generated.width,
        generated.height,
        generated.fps,
        generated.duration,
        &generated.working_space,
        &generated.coverage,
    )
}

/// Append a host-constructed disjoint procedural Height workflow without
/// reauthoring existing motion/timeline bridges. The caller supplies no
/// graph references or resources; document-wide ID collisions fail closed.
pub(crate) fn append_private_height_workflow(doc:&mut Document,workflow:Workflow)->WResult<()>{
    let mut book=read(doc)?;
    if book.workflows.iter().any(|w|w.id==workflow.id||w.nodes.iter().any(|n|workflow.nodes.iter().any(|other|n.id==other.id))){
        return Err("Private procedural Height graph ID already exists".into())
    }
    if workflow.nodes.len()!=2 || workflow.nodes.iter().any(|n|n.item.is_some()||n.object_layer.is_some()
        || !n.timeline_inputs.is_empty()||!matches!(n.kind.as_str(),"effect"|"image_output")){
        return Err("Invalid private procedural Height graph".into())
    }
    book.workflows.push(workflow);
    store_raw(doc,&book)
}

pub(crate) fn append_light_link_workflow(doc:&mut Document,w:Workflow)->WResult<()>{
    let mut b=read(doc)?;
    if w.nodes.len()!=1||w.nodes[0].kind!="light_link"||b.workflows.iter().any(|q|q.id==w.id||q.nodes.iter().any(|n|n.id==w.nodes[0].id)){
        return Err("Invalid private Light Linking provider identity".into())
    }
    b.workflows.push(w);store_raw(doc,&b)
}
fn uses_curve_profile_links(book:&Book)->bool{
    book.workflows.iter().any(|w|w.nodes.iter().flat_map(|n|n.inputs.iter().flatten())
        .any(|l|l.port=="Profile"&&w.nodes.iter().any(|n|n.id==l.node&&n.kind=="curve_guide")))
}
pub(crate) fn uses_decorative_bevel_links(doc:&Document,book:&Book)->bool{
    book.workflows.iter().any(|w|w.nodes.iter().filter(|n|crate::modeling_nodes::custom_bevel_socket(n)).any(|n|{
        let Some(crate::modeling_nodes::Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{segments,..}})=&n.modeling else{return false;};
        let Some(l)=n.inputs.get(1).and_then(Option::as_ref)else{return false;};
        w.nodes.iter().find(|p|p.id==l.node).and_then(|p|p.item.as_deref()).is_some_and(|id|crate::stone_modifiers::sample_bevel_profile(doc,id,*segments).is_ok_and(|s|s.requires_local))
    }))
}
pub const MAX_WORKFLOW_NODES: usize = 128;
pub const MAX_WORKFLOWS: usize = 128;
// Bound aggregate authored topology (twice the old 32×64 absolute ceiling).
// Independent workflows do not allocate every runtime graph eagerly; the
// chosen branch still needs the real CPU pixel/GPU residency admission.
pub const MAX_WORKFLOW_BOOK_NODES: usize = 4096;
fn store_raw(doc: &mut Document, book: &Book) -> WResult<()> {
    check_with_canvas_feature(book, document_has_gpu_large_canvas(doc))?;
    if book.workflows.len()>32||book.workflows.iter().any(|w|w.nodes.len()>64){editor::feature(doc,crate::node_graph::EXPANDED_GRAPH_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.light_graph.is_some()){editor::feature(doc,crate::light_graph::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(uses_emission_mask_socket){editor::feature(doc,crate::lighting::EMISSION_MASK_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(uses_sss_image_sockets){editor::feature(doc,crate::lighting::SUBSURFACE_IMAGE_MAPS_FEATURE);}
    if uses_curve_profile_links(book){editor::feature(doc,crate::curve3d::PROFILE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="profile_collection"){editor::feature(doc,crate::profile_collection::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fill_profile"){editor::feature(doc,crate::profile_solid::FILL_FEATURE);}
    crate::primitive_workflow::sync(doc,book)?;
    crate::curve_profile_workflow::sync(doc,book)?;
    if !doc.required_features.iter().any(|f|f==crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE)&&uses_decorative_bevel_links(doc,book){editor::feature(doc,crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.muted){editor::feature(doc,MANUAL_MUTE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_workflow::is_bridge){editor::feature(doc,crate::mograph_workflow::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.effect.as_ref().is_some_and(|e|e.kind==crate::effects::FRACTAL_NOISE_ID)){editor::feature(doc,FRACTAL_MATERIAL_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.effect.as_ref().is_some_and(crate::effects::grid_uses_new_controls)){editor::feature(doc,crate::effects::GRID_MATERIAL_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|crate::volume_graph::is_node(n)||n.effect.as_ref().is_some_and(crate::volume::uses_new_controls)){editor::feature(doc,crate::volume_graph::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind==crate::render_3d_image::KIND){editor::feature(doc,crate::render_3d_image::FEATURE);}
    crate::modeling_nodes::sync_source_graphs(doc,book)?;
    crate::modeling_nodes::sync_object_layer_geometry(doc,book)?;
    crate::live_geometry_output::sync(doc,book)?;
    crate::volume_graph::sync(doc,book)?;
    crate::mograph_geometry::sync(doc,book)?;
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.object_geometry){
        editor::feature(doc,crate::modeling_nodes::OBJECT_LAYER_GEOMETRY_FEATURE);
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.light_link.is_some()){editor::feature(doc,crate::light_linking::FEATURE);}
    crate::light_linking::validate_book(doc,book).map_err(|e|e.to_string())?;
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind==crate::volume_to_mesh::KIND){editor::feature(doc,crate::volume_to_mesh::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="water_surface"){editor::feature(doc,crate::water_surface::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.modeling.is_some()){editor::feature(doc,crate::geometry::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="boolean_geometry"){editor::feature(doc,crate::boolean_geometry::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(&n.modeling,Some(crate::modeling_nodes::Settings::Boolean{settings}) if settings.rectilinear)){editor::feature(doc,crate::boolean_geometry::RECTILINEAR_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(&n.modeling,Some(crate::modeling_nodes::Settings::Boolean{settings}) if settings.manifold)){editor::feature(doc,crate::boolean_geometry::MANIFOLD_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::ExtrudeCaps{..}))){editor::feature(doc,crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::node_uses_cap_flare){editor::feature(doc,crate::quad_model::CAP_FLARE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::InsetCaps{..}))){editor::feature(doc,crate::quad_model::INTERACTIVE_INSET_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::optional_face_override){editor::feature(doc,crate::modeling_nodes::FACE_OVERRIDE_FEATURE);}
    if book.workflows.iter().any(|w|w.nodes.iter().any(|n|crate::modeling_nodes::contextual_face_edit(w,n))){editor::feature(doc,crate::modeling_nodes::LIVE_CUBE_FACE_EDITS_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::Remesh{..}))){editor::feature(doc,crate::remesh_geometry::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::Deform{..}))){editor::feature(doc,crate::deformation::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fractal_deform"){editor::feature(doc,crate::fractal_deform::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="uv_placement"){editor::feature(doc,crate::geometry_uv::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="texture_displace"){editor::feature(doc,crate::texture_displace::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::FractalDeform{settings})if settings.high_detail)){editor::feature(doc,crate::fractal_deform::HIGH_DETAIL_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="rounded_edge_cap_bevel_profile"){editor::feature(doc,crate::profile_solid::EDGE_RELIEF_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.kind.as_str(),"rounded_cap_bevel_profile"|"rounded_edge_cap_bevel_profile")){editor::feature(doc,crate::profile_solid::ROUNDED_CAP_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::custom_bevel_socket){editor::feature(doc,crate::stone_modifiers::CUSTOM_BEVEL_PROFILE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::StoneModifier{step}) if step.segmented_bevel())){editor::feature(doc,crate::stone_modifiers::SEGMENTED_BEVEL_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::StoneModifier{..}))){editor::feature(doc,crate::stone_modifiers::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="directional_facet"){editor::feature(doc,crate::stone_modifiers::FACET_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fracture_shoulder"){editor::feature(doc,crate::stone_modifiers::SHOULDER_FEATURE);}
    if book.workflows.iter().any(|w|w.nodes.iter().filter(|n|n.kind=="fracture_shoulder").count()>1){editor::feature(doc,crate::stone_modifiers::MULTI_SHOULDER_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::StoneModifier{step}) if step.planar_fissure())){editor::feature(doc,crate::stone_modifiers::PLANAR_FISSURE_FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fissure_groove"){editor::feature(doc,crate::stone_modifiers::FISSURE_FEATURE);}
    if book.workflows.iter().flat_map(|w| &w.nodes).any(|n|n.kind=="composite" && crate::document::expanded_blend_mode(&n.mode)) { editor::feature(doc, crate::document::EXPANDED_BLEND_FEATURE); }
    if book.workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.mapping.uses_axis_addressing()) {
        editor::feature(doc, "texture-axis-address.v1");
    }
    if book.workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.mapping.rotation_degrees!=0.) {
        editor::feature(doc, "texture-uv-rotation.v1");
    }
    for s in book.workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()){crate::lighting::enroll_transport(doc,s);}
    for w in &book.workflows {for n in w.nodes.iter().filter(|n|matches!(n.kind.as_str(),"material"|"mesh_material")){
        if let Ok(surface)=material_surface(doc,w,n){if surface.mapping.triplanar(){editor::feature(doc,"triplanar-graph.v1");crate::lighting::enroll_transport(doc,&surface);}else if crate::lighting::mapped_subsurface(&surface)||crate::lighting::subsurface_image_maps(&surface)||crate::lighting::emission_mask(&surface){crate::lighting::enroll_transport(doc,&surface);}}
    }}
    if book.workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.transmission>0.) {
        crate::lighting::enroll_transmission_features(doc);
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.motion.is_some()||n.motion_target_3d.is_some()){editor::feature(doc,"animation-nodes.v1");}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.motion.as_ref().is_some_and(|m|m.kind.math())){editor::feature(doc,crate::motion_math::FEATURE);}
    if has_effect_formulas(book) {
        editor::feature(doc, "effect-expressions.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.material.is_some())
    {
        editor::feature(doc, "material-node.v1");
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="material"){editor::feature(doc,"material-channel-graph.v1");}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n| (n.kind=="mesh_material"&&n.inputs.iter().skip(1).any(Option::is_some)) || (n.kind=="material"&&n.inputs.iter().any(Option::is_some))){
            editor::feature(doc,IMAGE_REFERENCE_FEATURE);
        }
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.generation.is_some())
    {
        editor::feature(doc, "generation-nodes.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.maps.is_some())
    {
        editor::feature(doc, "texture-maps.v1");
    }
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.maps.as_ref().is_some_and(|m|m.relief.is_some())){editor::feature(doc,crate::texture_maps::RELIEF_FEATURE);}
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|node| node.timeline_inputs.iter().any(Option::is_some))
    {
        editor::feature(doc, TIMELINE_BRIDGES_FEATURE);
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|node| matches!(node.kind.as_str(), "agent" | "resource_ref"))
    {
        editor::feature(doc, "agent-nodes.v1");
    }
    crate::mograph_instance_source::sync_targets(doc,book)?;
    // Unused optional sockets serialize in the existing six-port form. The
    // reader expands to eight for artist editing; old readers see unchanged
    // material graphs unless the explicitly enrolled feature is actually used.
    let mut persisted=book.clone();
    for n in persisted.workflows.iter_mut().flat_map(|w|&mut w.nodes){trim_material_optional_inputs(n);}
    doc.extensions.insert(
        EXT.into(),
        serde_json::to_value(&persisted).map_err(|e| e.to_string())?,
    );
    editor::feature(doc, "workflows.v1");
    if book.workflows.iter().any(|w|w.texture_resolution.is_some()){editor::feature(doc,MATERIAL_TEXTURE_EXTENT_FEATURE);}
    crate::geometry_material::sync(doc,book)?;
    crate::lighting::enroll_stone_cap_height(doc);
    if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|crate::mograph_collections::collection(n)||n.collection_seeds.is_some()){editor::feature(doc,crate::mograph_collections::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_collection_transform::kind){editor::feature(doc,crate::mograph_collection_transform::FEATURE);}
    if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_collections::uses_expanded){editor::feature(doc,crate::mograph_collections::EXPANDED_FEATURE);}
    crate::mograph_collection_geometry::sync(doc,book)?;
    crate::mograph_collections::enroll_mapped(doc,book)?;
    crate::mograph_collections::validate(doc,book)?;
    crate::mograph_graph_density::sync(doc,book)?;
    Ok(())
}

fn collect_composition_dependencies(
    doc: &Document,
    id: &str,
    depth: usize,
    visiting: &mut BTreeSet<String>,
    collected: &mut BTreeSet<String>,
) -> WResult<()> {
    const MAX_COMPOSITION_DEPTH: usize = 8;
    const MAX_COMPOSITION_COUNT: usize = 32;
    if depth > MAX_COMPOSITION_DEPTH {
        return Err("Timeline source composition nesting exceeds eight levels".into());
    }
    if visiting.contains(id) {
        return Err("Timeline source compositions contain a cycle".into());
    }
    if collected.contains(id) {
        return Ok(());
    }
    let composition = doc
        .compositions
        .iter()
        .find(|composition| composition.id == id)
        .ok_or("Timeline source composition no longer exists")?;
    visiting.insert(id.into());
    for child in composition
        .layers
        .iter()
        .filter_map(|layer| layer.source.as_deref())
    {
        if doc
            .compositions
            .iter()
            .any(|composition| composition.id == child)
        {
            collect_composition_dependencies(doc, child, depth + 1, visiting, collected)?;
        }
    }
    visiting.remove(id);
    collected.insert(id.into());
    if collected.len() > MAX_COMPOSITION_COUNT {
        return Err("Timeline source references too many compositions".into());
    }
    Ok(())
}

fn timeline_source_fingerprint(
    doc: &Document,
    workflow: &Workflow,
    source_node: &str,
) -> WResult<String> {
    let reachable = workflow_upstream_nodes(workflow, source_node);
    let nodes: Vec<_> = workflow
        .nodes
        .iter()
        .filter(|node| reachable.contains(&node.id))
        .map(|node| {
            let mut node = node.clone();
            node.position = [0.0, 0.0];
            node.timeline_inputs.clear();
            node
        })
        .collect();
    // Compilation also consumes workflow-level output settings. Keep them in
    // the bridge fingerprint so a rename or canvas/timing setting edit does
    // not leave the materialized timeline composition stale.
    // Bump this whenever the timeline bridge compiler changes output semantics.
    // Older saved fingerprints then refresh on the next workflow store instead
    // of silently keeping a graph compiled without output-instance handling.
    const BRIDGE_COMPILER_SEMANTICS: &str = "graph-output-instance-wrapper-v1";
    let mut bytes = serde_json::to_vec(&(
        BRIDGE_COMPILER_SEMANTICS,
        &workflow.name,
        workflow.width,
        workflow.height,
        workflow.fps,
        workflow.frames,
        &nodes,
        composition_dependency_fingerprint(doc, workflow, &reachable)?,
    ))
    .map_err(|error| error.to_string())?;
    for node in nodes.iter().filter(|node| node.object_layer.is_some()) {
        let layer = selected_object_layer(doc, node)?.ok_or("Selected layer is missing")?;
        bytes.extend(serde_json::to_vec(layer).map_err(|error| error.to_string())?);
    }
    let digest = crate::particle_bake::sha256(&bytes);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn composition_dependency_fingerprint(
    doc: &Document,
    workflow: &Workflow,
    reachable: &BTreeSet<String>,
) -> WResult<Vec<(crate::document::Composition, Option<graph::Graph>)>> {
    let mut collected = BTreeSet::new();
    for node in workflow
        .nodes
        .iter()
        .filter(|node| reachable.contains(&node.id))
        .filter(|node| matches!(node.kind.as_str(), "object" | "composition" | "precomp"))
    {
        let source = if node.object_layer.is_some() {
            selected_object_layer(doc, node)?.and_then(|layer| layer.source.as_deref())
        } else {
            node.item.as_deref()
        };
        if let Some(id) = source.filter(|id| {
            doc.compositions
                .iter()
                .any(|composition| composition.id == *id)
        }) {
            collect_composition_dependencies(doc, id, 1, &mut BTreeSet::new(), &mut collected)?;
        }
    }
    collected
        .into_iter()
        .map(|id| {
            let composition = doc
                .compositions
                .iter()
                .find(|composition| composition.id == id)
                .ok_or("Timeline source composition no longer exists")?
                .clone();
            let graph = graph::get_for_composition(doc, &id).map(|mut graph| {
                for node in &mut graph.nodes {
                    node.position = [0.0, 0.0];
                }
                graph
            });
            Ok((composition, graph))
        })
        .collect()
}

/// The unique explicitly attached native layer, never an implicit/hidden
/// target or an arbitrary instance of the same mesh.
pub fn attached_primitive_layer(doc:&Document,workflow:&str,node:&str,composition:&str)->WResult<Option<String>>{
    let mut records=timeline_bridges(doc)?.bridges.into_iter().filter(|b|
        b.workflow_id==workflow && b.source_node==node && b.target_composition==composition && b.native_asset.is_some());
    let Some(record)=records.next() else{return Ok(None)};
    if records.next().is_some(){return Err("Ambiguous native Primitive attachment".into());}
    let layer=doc.compositions.iter().find(|c|c.id==composition)
        .and_then(|c|c.layers.iter().find(|l|l.id==record.layer_id))
        .filter(|l|l.scene_3d&&l.object_transform.is_some()&&l.source==record.native_asset)
        .ok_or("Native Primitive attachment layer missing or incompatible")?;
    Ok(Some(layer.id.clone()))
}
pub fn timeline_bridges(doc: &Document) -> WResult<TimelineBridgeBook> {
    match doc.extensions.get(TIMELINE_BRIDGES_EXT) {
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string()),
        None => Ok(TimelineBridgeBook {
            version: 1,
            bridges: vec![],
        }),
    }
}

/// True only for the synthetic solid backing a standalone pattern node in a
/// bridge-owned compiled composition. Its identity and graph provenance are
/// both checked so ordinary user solids with similar names remain assets.
pub fn is_generated_pattern_carrier(doc: &Document, layer_id: &str) -> bool {
    let Ok(bridges) = timeline_bridges(doc) else {
        return false;
    };
    let Ok(book) = read(doc) else { return false };
    bridges.bridges.iter().any(|bridge| {
        let Some(graph) = graph::get_for_composition(doc, &bridge.generated_composition) else {
            return false;
        };
        let Some(carrier) = graph.nodes.iter().find(|node| {
            node.kind == "source"
                && node.layer.as_deref() == Some(layer_id)
                && node.id.ends_with(".pattern-base")
        }) else {
            return false;
        };
        let owner_id = carrier.id.trim_end_matches(".pattern-base");
        book.workflows
            .iter()
            .find(|w| w.id == bridge.workflow_id)
            .and_then(|w| w.nodes.iter().find(|n| n.id == owner_id))
            .is_some_and(|owner| {
                standalone_pattern(owner) && owner.inputs.first().is_none_or(Option::is_none)
            })
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEffectEdit {
    pub graph_node_id: String,
    pub before: Effect,
    pub after: Effect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEffectOwner {
    pub workflow_id: String,
    pub node_id: String,
}

struct ResolvedTimelineEffectOwner {
    owner: TimelineEffectOwner,
    canonical: Effect,
    mirror: Effect,
}

fn resolve_timeline_effect_owner(
    doc: &Document,
    generated_composition: &str,
    graph_node_id: &str,
) -> WResult<Option<ResolvedTimelineEffectOwner>> {
    let bridge_book = timeline_bridges(doc)?;
    let bridges: Vec<_> = bridge_book
        .bridges
        .iter()
        .filter(|bridge| bridge.generated_composition == generated_composition)
        .collect();
    if bridges.is_empty() {
        return Ok(None);
    }
    if bridges.len() != 1 {
        return Err(
            "Generated composition has multiple workflow bridge owners; reconnect the workflow timeline input".into(),
        );
    }
    validate_timeline_bridges(doc).map_err(|error| error.to_string())?;
    let mirror = graph::get_for_composition(doc, generated_composition)
        .and_then(|graph| {
            graph
                .nodes
                .into_iter()
                .find(|node| node.id == graph_node_id && node.kind == "effect")
        })
        .and_then(|node| node.effect)
        .ok_or(
            "Generated workflow graph effect is missing; reconnect the workflow timeline input",
        )?;
    let book = read(doc)?;
    let bridge = bridges[0];
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == bridge.workflow_id)
        .ok_or("Generated workflow effect has no canonical workflow owner")?;
    let reachable = workflow_upstream_nodes(workflow, &bridge.source_node);
    let node = workflow
        .nodes
        .iter()
        .find(|node| node.id == graph_node_id && node.kind == "effect")
        .filter(|node| reachable.contains(&node.id))
        .ok_or("Generated effect mirror has no reachable workflow owner; reconnect the workflow timeline input")?;
    let canonical = node
        .effect
        .clone()
        .ok_or("Generated effect mirror has no canonical workflow effect")?;
    Ok(Some(ResolvedTimelineEffectOwner {
        owner: TimelineEffectOwner {
            workflow_id: bridge.workflow_id.clone(),
            node_id: node.id.clone(),
        },
        canonical,
        mirror,
    }))
}

/// Resolve an inline effect in a generated timeline graph for Inspector
/// authoring. Returns `None` for ordinary/manual compositions and refuses
/// stale mirror state rather than enabling a key toggle against it.
pub fn timeline_effect_owner(
    doc: &Document,
    generated_composition: &str,
    graph_node_id: &str,
) -> WResult<Option<TimelineEffectOwner>> {
    let Some(resolved) = resolve_timeline_effect_owner(doc, generated_composition, graph_node_id)?
    else {
        return Ok(None);
    };
    if resolved.mirror != resolved.canonical {
        return Err(
            "Workflow effect mirror is stale; rebuild or reopen the timeline before editing".into(),
        );
    }
    Ok(Some(resolved.owner))
}

/// Apply edits from a generated timeline composition's inline effect mirrors
/// to its canonical workflow node, then rebuild the mirror through the normal
/// workflow store path. The composition/node pair is the persisted mirror
/// identity; bridge reachability proves that the graph node ID is owned by
/// the source workflow branch. Manual graphs deliberately return `Ok(None)`.
pub fn write_through_timeline_effect(
    doc: &Document,
    generated_composition: &str,
    edits: &[TimelineEffectEdit],
) -> WResult<Option<Document>> {
    if edits.is_empty() {
        return Ok(None);
    }
    let book = read(doc)?;
    let mut owners = BTreeMap::new();
    let mut edit_ids = BTreeSet::new();
    for edit in edits {
        if !edit_ids.insert(edit.graph_node_id.as_str()) {
            return Err("Duplicate generated effect edit identity".into());
        }
        let Some(resolved) =
            resolve_timeline_effect_owner(doc, generated_composition, &edit.graph_node_id)?
        else {
            return Ok(None);
        };
        if resolved.mirror != edit.after {
            return Err(format!(
                "Generated effect mirror {} does not match the edit candidate; rebuild or reopen the timeline before editing",
                edit.graph_node_id
            ));
        }
        let key = (resolved.owner.workflow_id, resolved.owner.node_id);
        owners.insert(key, edit);
    }
    let mut updated = book;
    for ((workflow_id, node_id), edit) in owners {
        let canonical = updated
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == workflow_id)
            .and_then(|workflow| workflow.nodes.iter_mut().find(|node| node.id == node_id))
            .and_then(|node| node.effect.as_mut())
            .ok_or("Generated effect mirror has no canonical workflow effect")?;
        if canonical != &edit.before {
            return Err(format!(
                "Workflow effect {} changed since this mirror was built; rebuild or reopen the timeline before editing",
                edit.graph_node_id
            ));
        }
        let mut canonical_after = edit.after.clone();
        canonical_after.id = canonical.id.clone();
        *canonical = canonical_after;
    }

    let mut next = doc.clone();
    store(&mut next, &updated)?;
    Ok(Some(next))
}

fn store_timeline_bridges(doc: &mut Document, bridges: &TimelineBridgeBook) -> WResult<()> {
    if bridges.bridges.iter().any(|b|b.native_asset.is_some()){
        editor::feature(doc,NATIVE_PRIMITIVE_TIMELINE_FEATURE);
    }else{
        doc.required_features.retain(|f|f!=NATIVE_PRIMITIVE_TIMELINE_FEATURE);
    }
    if bridges.bridges.iter().any(|b|!b.native_spatial_members.is_empty()){editor::feature(doc,crate::mograph_spatial_publication::FEATURE)}else{doc.required_features.retain(|f|f!=crate::mograph_spatial_publication::FEATURE);}
    if bridges.bridges.is_empty() {
        doc.extensions.remove(TIMELINE_BRIDGES_EXT);
        doc.required_features
            .retain(|feature| feature != TIMELINE_BRIDGES_FEATURE);
    } else {
        doc.extensions.insert(
            TIMELINE_BRIDGES_EXT.into(),
            serde_json::to_value(bridges).map_err(|e| e.to_string())?,
        );
        editor::feature(doc, TIMELINE_BRIDGES_FEATURE);
    }
    Ok(())
}

fn validate_timeline_bridges(doc: &Document) -> crate::Result<()> {
    let book = read(doc).map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?;
    let linked: Vec<_> = book
        .workflows
        .iter()
        .flat_map(|workflow| {
            workflow
                .nodes
                .iter()
                .enumerate()
                .flat_map(move |(node_index, node)| {
                    node.timeline_inputs
                        .iter()
                        .enumerate()
                        .filter_map(move |(input, link)| {
                            link.as_ref()
                                .map(|link| (workflow, node_index, node, input, link))
                        })
                })
        })
        .collect();
    let has_extension = doc.extensions.contains_key(TIMELINE_BRIDGES_EXT);
    let has_feature = doc
        .required_features
        .iter()
        .any(|feature| feature == TIMELINE_BRIDGES_FEATURE);
    if linked.is_empty() && !has_extension {
        if has_feature || doc.required_features.iter().any(|f|f==crate::mograph_spatial_publication::FEATURE) {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                TIMELINE_BRIDGES_FEATURE,
                "timeline bridge feature has no bridge records",
            ));
        }
        return Ok(());
    }
    if !has_feature {
        return Err(crate::error(
            "MISSING_FEATURE",
            TIMELINE_BRIDGES_EXT,
            "workflow-timeline.v1 required",
        ));
    }
    let bridges = timeline_bridges(doc)
        .map_err(|e| crate::error("INVALID_WORKFLOW_BRIDGE", TIMELINE_BRIDGES_EXT, &e))?;
    if bridges.version != 1 || bridges.bridges.len() != linked.len() {
        return Err(crate::error(
            "INVALID_WORKFLOW_BRIDGE",
            TIMELINE_BRIDGES_EXT,
            &format!(
                "unsupported version {} or bridge/link count mismatch ({} records, {} links)",
                bridges.version,
                bridges.bridges.len(),
                linked.len()
            ),
        ));
    }
    let mut connection_ids = BTreeSet::new();
    let mut layer_ids = BTreeSet::new();
    let mut native_attachments = BTreeSet::new();
    let mut light_sources=BTreeSet::new();
    let mut light_layers=BTreeSet::new();
    let mut spatial_layers=BTreeSet::new();
    let spatial_feature=doc.required_features.iter().any(|f|f==crate::mograph_spatial_publication::FEATURE);
    if spatial_feature!=bridges.bridges.iter().any(|b|!b.native_spatial_members.is_empty()){return Err(crate::error("INVALID_WORKFLOW_BRIDGE",TIMELINE_BRIDGES_EXT,"Native spatial publication feature must match actual ledger"));}
    let mut wrapper_ids = BTreeSet::new();
    let mut wrapper_layer_ids = BTreeSet::new();
    for bridge in &bridges.bridges {
        if !connection_ids.insert(bridge.connection_id.as_str())
            || !layer_ids.insert(bridge.layer_id.as_str())
            || bridge.connection_id.is_empty()
            || bridge.connection_id.len() > 128
            || bridge.layer_id.is_empty()
            || bridge.layer_id.len() > 128
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                TIMELINE_BRIDGES_EXT,
                "duplicate or invalid bridge identity",
            ));
        }
        let workflow = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.workflow_id,
                    "workflow missing",
                )
            })?;
        let target = workflow
            .nodes
            .iter()
            .find(|node| node.id == bridge.target_node && node.kind == "composition")
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.target_node,
                    "Composition Input missing",
                )
            })?;
        let linked_input = target
            .timeline_inputs
            .get(bridge.input)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "timeline socket missing",
                )
            })?;
        if linked_input.connection_id != bridge.connection_id
            || linked_input.node != bridge.source_node
            || linked_input.port != bridge.source_port
            || target.item.as_deref() != Some(bridge.target_composition.as_str())
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &bridge.connection_id,
                "bridge identity does not match its workflow socket",
            ));
        }
        let target_comp = doc
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.target_composition,
                    "target composition missing",
                )
            })?;
        if usize::from(bridge.native_asset.is_some()) + usize::from(!bridge.native_lights.is_empty()) + usize::from(!bridge.native_spatial_members.is_empty()) > 1{
            return Err(crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,"Distinct native Primitive, Light and Collection ownership cannot share one attachment record"));
        }
        if let Some(asset)=bridge.native_asset.as_deref(){
            let source=workflow.nodes.iter().find(|n|n.id==bridge.source_node);
            let valid=doc.required_features.iter().any(|f|f==NATIVE_PRIMITIVE_TIMELINE_FEATURE)
                && bridge.source_port=="Geometry" && bridge.generated_composition.is_empty()
                && bridge.instance_composition.is_none() && bridge.instance_layer.is_none() && bridge.child_layers.is_empty()
                && source.is_some_and(|n|n.primitive_source.is_some()&&!n.muted&&n.item.as_deref()==Some(asset))
                && native_attachments.insert((bridge.target_composition.as_str(),asset))
                && target_comp.layers.iter().any(|l|l.id==bridge.layer_id&&l.scene_3d
                    && l.object_transform.is_some()&&l.source.as_deref()==Some(asset))
                && !graph::get_for_composition(doc,&bridge.target_composition).is_some_and(|g|g.enabled);
            if !valid{return Err(crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,"Invalid or duplicate native Primitive attachment"));}
            continue;
        }
        if !bridge.native_lights.is_empty(){
            if !doc.required_features.iter().any(|f|f==crate::light_graph::FEATURE)
                || !matches!(bridge.source_port.as_str(),"Light"|"Light Collection")
                || !bridge.generated_composition.is_empty()||bridge.instance_composition.is_some()||bridge.instance_layer.is_some()||!bridge.child_layers.is_empty()
                || !bridge.native_lights.iter().all(|m|light_sources.insert((bridge.workflow_id.as_str(),m.node.as_str()))&&light_layers.insert(m.layer.as_str()))
            {return Err(crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,"Invalid or duplicate native Light ownership"));}
            crate::light_graph::validate_attachment(doc,workflow,bridge).map_err(|e|crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,&e))?;
            continue;
        }
        if !bridge.native_spatial_members.is_empty(){
            if !bridge.generated_composition.is_empty()||bridge.instance_composition.is_some()||bridge.instance_layer.is_some()||!bridge.child_layers.is_empty()
                ||bridge.native_spatial_members[0].layer!=bridge.layer_id
                ||bridge.native_spatial_members.iter().any(|m|!spatial_layers.insert(m.layer.as_str())||bridges.bridges.iter().any(|b|b.connection_id!=bridge.connection_id&&(b.layer_id==m.layer||b.native_lights.iter().any(|light|light.layer==m.layer)))){
                return Err(crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,"Invalid duplicate native spatial membership"));
            }
            crate::mograph_spatial_publication::validate_attachment(doc,workflow,bridge).map_err(|e|crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,&e))?;
            continue;
        }
        let render_source = bridge
            .instance_composition
            .as_deref()
            .unwrap_or(&bridge.generated_composition);
        if bridge.instance_composition.is_some() != bridge.instance_layer.is_some()
            || !target_comp.layers.iter().any(|layer| {
                layer.id == bridge.layer_id && layer.source.as_deref() == Some(render_source)
            })
            || !doc
                .compositions
                .iter()
                .any(|composition| composition.id == bridge.generated_composition)
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &bridge.connection_id,
                "generated timeline layer or backing composition missing",
            ));
        }
        if let (Some(wrapper_id), Some(inner_layer_id)) = (
            bridge.instance_composition.as_deref(),
            bridge.instance_layer.as_deref(),
        ) {
            if wrapper_id.is_empty()
                || wrapper_id.len() > 128
                || inner_layer_id.is_empty()
                || inner_layer_id.len() > 128
                || !wrapper_ids.insert(wrapper_id)
                || !wrapper_layer_ids.insert(inner_layer_id)
                || layer_ids.contains(inner_layer_id)
                || inner_layer_id == bridge.layer_id
                || wrapper_id == bridge.generated_composition
                || wrapper_id == bridge.target_composition
                || !doc.compositions.iter().any(|wrapper| {
                    wrapper.id == wrapper_id
                        && wrapper.layers.len() == 1
                        && wrapper.layer_order.len() == 1
                        && wrapper.layer_order[0] == inner_layer_id
                        && wrapper.layers.iter().any(|layer| {
                            layer.id == inner_layer_id
                                && layer.source.as_deref()
                                    == Some(bridge.generated_composition.as_str())
                        })
                })
            {
                return Err(crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "graph-output instance wrapper is missing or malformed",
                ));
            }
            let source_node = workflow
                .nodes
                .iter()
                .find(|node| node.id == bridge.source_node)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        &bridge.source_node,
                        "instance wrapper source node is missing",
                    )
                })?;
            let effective=effective_link(workflow,&Link{node:source_node.id.clone(),port:bridge.source_port.clone()}).map_err(|e|crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,&e))?;
            let source_node=workflow.nodes.iter().find(|node|node.id==effective.node).ok_or_else(||crate::error("INVALID_WORKFLOW_BRIDGE",&bridge.connection_id,"Missing effective bridge source"))?;
            let generated = doc
                .compositions
                .iter()
                .find(|composition| composition.id == bridge.generated_composition)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        &bridge.generated_composition,
                        "generated composition missing",
                    )
                })?;
            let wrapper = doc
                .compositions
                .iter()
                .find(|composition| composition.id == wrapper_id)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        wrapper_id,
                        "instance wrapper composition missing",
                    )
                })?;
            let inner = wrapper.layers.first().ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    wrapper_id,
                    "instance wrapper layer missing",
                )
            })?;
            let expected_position = [
                (wrapper.width as f64 - generated.width as f64) / 2.
                    + source_node.instance.offset[0],
                (wrapper.height as f64 - generated.height as f64) / 2.
                    + source_node.instance.offset[1],
            ];
            if wrapper.width != generated.width
                || wrapper.height != generated.height
                || inner.position != expected_position
                || inner.transform != source_node.instance.transform
                || inner.opacity != source_node.instance.opacity
            {
                return Err(crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "graph-output wrapper does not match its canonical source instance",
                ));
            }
        }
    }
    for (workflow, _, node, input, link) in linked {
        let record = bridges.bridges.iter().find(|bridge| {
            bridge.workflow_id == workflow.id
                && bridge.target_node == node.id
                && bridge.input == input
                && bridge.connection_id == link.connection_id
        });
        if record.is_none() {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &node.id,
                "timeline socket has no materialized bridge",
            ));
        }
    }
    Ok(())
}
fn has_effect_formulas(book: &Book) -> bool {
    book.workflows
        .iter()
        .flat_map(|workflow| &workflow.nodes)
        .filter_map(|node| node.effect.as_ref())
        .any(|effect| !effect.expressions.is_empty())
}

fn uses_sss_image_sockets(n:&Node)->bool{n.kind=="material"&&n.inputs.iter().skip(6).take(2).any(Option::is_some)}
fn uses_emission_mask_socket(n:&Node)->bool{n.kind=="material"&&n.inputs.get(8).is_some_and(Option::is_some)}
fn expand_material_optional_inputs(n:&mut Node){if n.kind=="material"&&(n.inputs.is_empty()||matches!(n.inputs.len(),6|8)){n.inputs.resize(9,None);}}
fn trim_material_optional_inputs(n:&mut Node){if n.kind=="material"&&n.inputs.len()==9&&!uses_emission_mask_socket(n){n.inputs.truncate(8);}if n.kind=="material"&&n.inputs.len()==8&&!uses_sss_image_sockets(n){n.inputs.truncate(6);}}
pub fn validate(doc: &Document) -> crate::Result<()> {
    let validation_book=read_material_book(doc).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
    if (validation_book.workflows.len()>32||validation_book.workflows.iter().any(|w|w.nodes.len()>64))&&!doc.required_features.iter().any(|f|f==crate::node_graph::EXPANDED_GRAPH_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Expanded workflow requires expanded-node-graph-capacity.v1"));}
    if !doc.required_features.iter().any(|f|f==crate::lighting::EMISSION_MASK_FEATURE)&&validation_book.workflows.iter().flat_map(|w|&w.nodes).any(uses_emission_mask_socket){return Err(crate::error("MISSING_FEATURE",EXT,"Emission Mask socket requires material-emission-mask.v1"));}
    if !doc.required_features.iter().any(|f|f==crate::lighting::SUBSURFACE_IMAGE_MAPS_FEATURE)&&validation_book.workflows.iter().flat_map(|w|&w.nodes).any(uses_sss_image_sockets){return Err(crate::error("MISSING_FEATURE",EXT,"Subsurface image sockets require subsurface-image-maps.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::volume_graph::FEATURE)&&validation_book.workflows.iter().flat_map(|w|&w.nodes).any(|n|crate::volume_graph::is_node(n)||n.effect.as_ref().is_some_and(crate::volume::uses_new_controls)){return Err(crate::error("MISSING_FEATURE",EXT,"Volume Field graph requires workflow-volume-field.v1"));}
    crate::render_3d_image::validate(doc,validation_book.as_ref()).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::render_3d_image::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind==crate::render_3d_image::KIND){return Err(crate::error("MISSING_FEATURE",EXT,"Render 3D to Image requires workflow-render-3d-image.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::volume_to_mesh::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind==crate::volume_to_mesh::KIND){return Err(crate::error("MISSING_FEATURE",EXT,"Volume to Mesh requires native-volume-to-mesh.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::water_surface::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="water_surface"){return Err(crate::error("MISSING_FEATURE",EXT,"Water Surface requires native-water-surface.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::remesh_geometry::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="remesh"){return Err(crate::error("MISSING_FEATURE",EXT,"Remesh requires geometry-remesh.v1"));}
    if doc.extensions.contains_key(EXT){let b=validation_book.as_ref();crate::primitive_workflow::validate(doc,b).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;crate::curve_profile_workflow::validate(doc,b).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::mograph_workflow::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(crate::mograph_workflow::is_bridge){return Err(crate::error("MISSING_FEATURE",EXT,"Native MoGraph Workflow requires mograph-workflow-bridge.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::SHOULDER_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fracture_shoulder"){return Err(crate::error("MISSING_FEATURE",EXT,"Fracture Shoulder requires stone-fracture-shoulder.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::MULTI_SHOULDER_FEATURE)&&validation_book.as_ref().workflows.iter().any(|w|w.nodes.iter().filter(|n|n.kind=="fracture_shoulder").count()>1){return Err(crate::error("MISSING_FEATURE",EXT,"Multiple Fracture Shoulders require stone-multi-fracture-shoulder.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::FACET_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="directional_facet"){return Err(crate::error("MISSING_FEATURE",EXT,"Directional Facet requires stone-directional-facet.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::fractal_deform::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fractal_deform"){return Err(crate::error("MISSING_FEATURE",EXT,"Fractal Deform requires native-fractal-deform.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::geometry_uv::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="uv_placement"){return Err(crate::error("MISSING_FEATURE",EXT,"UV Placement requires geometry-uv-placement-node.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::texture_displace::FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="texture_displace"){return Err(crate::error("MISSING_FEATURE",EXT,"Texture Displace requires native-still-texture-displace.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::fractal_deform::HIGH_DETAIL_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::FractalDeform{settings})if settings.high_detail)){return Err(crate::error("MISSING_FEATURE",EXT,"High Detail Fractal Deform requires native-fractal-deform-high-detail.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::PLANAR_FISSURE_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::StoneModifier{step}) if step.planar_fissure())){return Err(crate::error("MISSING_FEATURE",EXT,"Planar Fissure requires stone-planar-fissure.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::FISSURE_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fissure_groove"){return Err(crate::error("MISSING_FEATURE",EXT,"Fissure requires stone-fissure-groove.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::DECORATIVE_BEVEL_PROFILE_FEATURE)&&uses_decorative_bevel_links(doc,validation_book.as_ref()){return Err(crate::error("MISSING_FEATURE",EXT,"Decorative monotone bevel requires decorative-monotone-bevel-profile.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::CUSTOM_BEVEL_PROFILE_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::custom_bevel_socket){return Err(crate::error("MISSING_FEATURE",EXT,"Custom Edge Bevel Profile requires cube-edge-bevel-profile.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::SEGMENTED_BEVEL_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::StoneModifier{step}) if step.segmented_bevel())){return Err(crate::error("MISSING_FEATURE",EXT,"Segmented Edge Bevel requires segmented-cube-edge-bevel.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::stone_modifiers::FEATURE)
        &&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::StoneModifier{..}))){return Err(crate::error("MISSING_FEATURE",EXT,"Stone modifiers require stone-geometry-modifiers.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::profile_solid::EDGE_RELIEF_FEATURE)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="rounded_edge_cap_bevel_profile"){return Err(crate::error("MISSING_FEATURE",EXT,"Sharper local edge relief requires rounded-cap-edge-relief.v1"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::profile_solid::ROUNDED_CAP_FEATURE)
        &&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.kind.as_str(),"rounded_cap_bevel_profile"|"rounded_edge_cap_bevel_profile")){
        return Err(crate::error("MISSING_FEATURE",EXT,"Dense rounded cap requires rounded-cap-relief.v1"));
    }
    if doc.extensions.contains_key(EXT) && !doc.required_features.iter().any(|f|f==crate::lighting::HOLDOUT_FEATURE)
        && validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes)
            .filter_map(|n|n.material.as_ref()).any(|m|m.model==crate::lighting::Model::Holdout){
        return Err(crate::error("MISSING_FEATURE",EXT,"geometry-holdout.v1 required"));
    }
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::deformation::FEATURE)
        &&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling.as_ref(),Some(crate::modeling_nodes::Settings::Deform{..}))){
        return Err(crate::error("MISSING_FEATURE",EXT,"Twist/Bend requires geometry-twist-bend.v1"));
    }
    if doc.extensions.contains_key(EXT)&&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.maps.bump.is_some_and(|b|!b.valid())||m.maps.bump.is_some()&&!doc.required_features.iter().any(|f|f==crate::surface_bump::FEATURE)){return Err(crate::error("INVALID_MATERIAL",EXT,"Bounded Shader Bump and surface-gradient-bump.v1 required"));}
    if doc.extensions.contains_key(EXT)&&!doc.required_features.iter().any(|f|f==crate::surface_bump::RESIDUAL_FEATURE)
        &&validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.maps.bump.is_some()&&m.maps.displacement!=0.){
            return Err(crate::error("MISSING_FEATURE",EXT,"Combined true Height and shader Bump requires surface-gradient-bump-residual.v1"));
    }
    if doc.extensions.contains_key(EXT) && !doc.required_features.iter().any(|f|f==crate::lighting::CAVITY_FEATURE)
        && validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes)
            .filter_map(|n|n.material.as_ref()).any(|m|m.maps.cavity_strength.is_some()){
        return Err(crate::error("MISSING_FEATURE",EXT,"local-cavity-visibility.v1 required"));
    }
    if doc.extensions.contains_key(EXT) && !doc.required_features.iter().any(|f|f=="triplanar-graph.v1") &&
        validation_book.as_ref().workflows.iter()
            .flat_map(|w|&w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.mapping.triplanar()){
        return Err(crate::error("MISSING_FEATURE",EXT,"Triplanar graph projection requires triplanar-graph.v1"));
    }
    // This field is a native unshared mesh material during the first tier.
    // Do not accept a serialized workflow value that the graph renderer
    // would silently flatten or ignore.
    if doc.extensions.contains_key(EXT) &&
        validation_book.as_ref().workflows.iter()
            .flat_map(|w|&w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.object_field.is_some()) {
        return Err(crate::error("UNSUPPORTED_MATERIAL",EXT,"Object-space fields require the direct native mesh surface; graph admission is not yet qualified"));
    }

    if doc.extensions.contains_key(EXT) && !doc.required_features.iter().any(|f|f==crate::document::EXPANDED_BLEND_FEATURE)
        && validation_book.as_ref().workflows.iter()
            .flat_map(|w|&w.nodes).any(|n|n.kind=="composite" && crate::document::expanded_blend_mode(&n.mode)) {
        return Err(crate::error("MISSING_FEATURE", EXT, "expanded-blend-modes.v1 required"));
    }

    if doc.extensions.contains_key(EXT)
        && validation_book.as_ref()
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| matches!(n.kind.as_str(), "agent" | "resource_ref"))
        && !doc.required_features.iter().any(|f| f == "agent-nodes.v1")
    {
        return Err(crate::error(
            "MISSING_FEATURE",
            EXT,
            "agent-nodes.v1 required",
        ));
    }

    if doc.extensions.contains_key(EXT) {
        if validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.motion.is_some()||n.motion_target_3d.is_some())&&!doc.required_features.iter().any(|f|f=="animation-nodes.v1"){return Err(crate::error("MISSING_FEATURE",EXT,"animation-nodes.v1 required"));}
        if validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.motion.as_ref().is_some_and(|m|m.kind.math()))&&!doc.required_features.iter().any(|f|f==crate::motion_math::FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"motion-math.v1 required"));}
        if validation_book.as_ref()
            .workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.mapping.uses_axis_addressing())
            && !doc.required_features.iter().any(|f|f=="texture-axis-address.v1") {
            return Err(crate::error("MISSING_FEATURE", EXT, "texture-axis-address.v1 required"));
        }
        if validation_book.as_ref()
            .workflows.iter().flat_map(|w| &w.nodes).filter_map(|n|n.material.as_ref()).any(|m|m.mapping.rotation_degrees!=0.)
            && !doc.required_features.iter().any(|f|f=="texture-uv-rotation.v1") {
            return Err(crate::error("MISSING_FEATURE", EXT, "texture-uv-rotation.v1 required"));
        }
        if validation_book.as_ref()
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.material.is_some())
            && !doc
                .required_features
                .iter()
                .any(|f| f == "material-node.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "material-node.v1 required",
            ));
        }
        if validation_book.as_ref()
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.generation.is_some())
            && !doc
                .required_features
                .iter()
                .any(|f| f == "generation-nodes.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "generation-nodes.v1 required",
            ));
        }
        if !doc.required_features.iter().any(|f| f == "workflows.v1") {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "workflows.v1 required",
            ));
        }
        if validation_book.as_ref()
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.maps.is_some())
            && !doc.required_features.iter().any(|f| f == "texture-maps.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "texture-maps.v1 required",
            ));
        }
        if validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.maps.as_ref().is_some_and(|m|m.relief.is_some())) && !doc.required_features.iter().any(|f|f==crate::texture_maps::RELIEF_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"texture-maps-multiscale-relief.v1 required"));}
        if validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(extended_fractal)&&!doc.required_features.iter().any(|f|f==FRACTAL_MATERIAL_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"fractal-material-noise.v1 required"));}
        if validation_book.as_ref().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.effect.as_ref().is_some_and(crate::effects::grid_uses_new_controls))&&!doc.required_features.iter().any(|f|f==crate::effects::GRID_MATERIAL_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"grid-material-mask.v1 required"));}
        let book = validation_book.as_ref();
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="boolean_geometry")&&!doc.required_features.iter().any(|f|f==crate::boolean_geometry::FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Boolean requires native-convex-boolean.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(&n.modeling,Some(crate::modeling_nodes::Settings::Boolean{settings}) if settings.rectilinear))&&!doc.required_features.iter().any(|f|f==crate::boolean_geometry::RECTILINEAR_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Rectilinear Boolean requires native-rectilinear-boolean.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(&n.modeling,Some(crate::modeling_nodes::Settings::Boolean{settings}) if settings.manifold))&&!doc.required_features.iter().any(|f|f==crate::boolean_geometry::MANIFOLD_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Manifold Boolean requires native-manifold-boolean.v1"));}
        if uses_curve_profile_links(&book)&&!doc.required_features.iter().any(|f|f==crate::curve3d::PROFILE_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Live Curve3D Profile links require curve3d-live-profile.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="profile_collection")&&!doc.required_features.iter().any(|f|f==crate::profile_collection::FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Profile Collection requires profile-collection.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.kind=="fill_profile")&&!doc.required_features.iter().any(|f|f==crate::profile_solid::FILL_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Fill Profile requires native-profile-fill.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.muted) && !doc.required_features.iter().any(|f|f==MANUAL_MUTE_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Muted nodes require workflow-node-mute.v1"));}
        if has_effect_formulas(&book)
            && !doc
                .required_features
                .iter()
                .any(|f| f == "effect-expressions.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "effect-expressions.v1 required",
            ));
        }
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::ExtrudeCaps{..})))&&!doc.required_features.iter().any(|f|f==crate::quad_model::INTERACTIVE_EXTRUDE_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Independent cap transforms require native-cube-cap-transforms.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::node_uses_cap_flare)&&!doc.required_features.iter().any(|f|f==crate::quad_model::CAP_FLARE_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Expanded native caps require native-cube-cap-flare.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|matches!(n.modeling,Some(crate::modeling_nodes::Settings::InsetCaps{..})))&&!doc.required_features.iter().any(|f|f==crate::quad_model::INTERACTIVE_INSET_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Independent cap insets require native-cube-cap-insets.v1"));}
        if book.workflows.iter().flat_map(|w|&w.nodes).any(crate::modeling_nodes::optional_face_override)&&!doc.required_features.iter().any(|f|f==crate::modeling_nodes::FACE_OVERRIDE_FEATURE){return Err(crate::error("MISSING_FEATURE",EXT,"Native Face Selection override requires cube-face-selection-override.v1"));}
        check_with_canvas_feature(&book, document_has_gpu_large_canvas(doc))
            .map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?;
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.muted||n.motion.as_ref().is_some_and(|m|m.kind.math())) {
            let mut reconciled=doc.clone();
            reconcile_motion_links(&mut reconciled,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
            if doc.compositions.iter().flat_map(|c|&c.layers).map(|l|&l.animation_nodes)
                .ne(reconciled.compositions.iter().flat_map(|c|&c.layers).map(|l|&l.animation_nodes)){
                return Err(crate::error("INVALID_WORKFLOW",EXT,"Workflow and materialized Motion operations disagree"));
            }
        }
        if book.workflows.iter().flat_map(|w|&w.nodes).any(|n|n.light_graph.is_some())&&!doc.required_features.iter().any(|f|f==crate::light_graph::FEATURE){
            return Err(crate::error("MISSING_FEATURE",EXT,"Native Light workflows require workflow-light-collection.v1"));
        }
        if book.workflows.iter().any(|w|w.texture_resolution.is_some())&&!doc.required_features.iter().any(|f|f==MATERIAL_TEXTURE_EXTENT_FEATURE){
            return Err(crate::error("MISSING_FEATURE",EXT,"Independent Material texture extent requires its feature marker"));
        }
        crate::light_linking::validate_book(doc,&book)?;
        crate::modeling_nodes::validate_object_layer_geometry(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::live_geometry_output::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::volume_graph::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::geometry_material::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_instance_source::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_instance_2d::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_collection_geometry::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_collections::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_geometry::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
        crate::mograph_graph_density::validate(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
    }
    if !doc.extensions.contains_key(EXT)&&doc.compositions.iter().flat_map(|c|&c.layers).flat_map(|l|&l.modifiers).any(|m|m.surface_density_workflow.is_some()){return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing live Density workflow"));}
    if doc.extensions.contains_key(crate::mograph_collection_geometry::EXT)&&!doc.extensions.contains_key(EXT){return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing modeled Collection workflow"));}
    if doc.extensions.contains_key(crate::geometry_material::INSTANCE_EXT)&&!doc.extensions.contains_key(EXT){return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing native Instance material workflow"));}
    if doc.extensions.contains_key(crate::volume_graph::EXT)&&!doc.extensions.contains_key(EXT){return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing live Volume workflow"));}
    if doc.extensions.contains_key(crate::live_geometry_output::EXT)&&!doc.extensions.contains_key(EXT){return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing live Geometry output workflow"));}
    if doc.extensions.contains_key(crate::mograph_geometry::EXT)&&!doc.extensions.contains_key(EXT){
        return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing native MoGraph Geometry workflow"));
    }
    if doc.extensions.contains_key(crate::modeling_nodes::OBJECT_LAYER_GEOMETRY_EXT)&&!doc.extensions.contains_key(EXT){
        return Err(crate::error("INVALID_WORKFLOW",EXT,"Missing Object Layer Geometry workflow"));
    }
    if doc.extensions.contains_key(crate::modeling_nodes::SOURCE_GRAPH_EXT){
        let book=validation_book.as_ref();
        crate::modeling_nodes::validate_source_graphs(doc,&book).map_err(|e|crate::error("INVALID_WORKFLOW",EXT,&e))?;
    }
    validate_timeline_bridges(doc)?;
    Ok(())
}
const MOTION_2D_PORTS:[&str;6]=["Position X","Position Y","Rotation Z","Scale X","Scale Y","Opacity"];
const MOTION_3D_PORTS:[&str;10]=["Position X","Position Y","Position Z","Rotation X","Rotation Y","Rotation Z","Scale X","Scale Y","Scale Z","Opacity"];
fn motion_channel(port:&str)->Option<(crate::animation_nodes::Target,crate::animation_nodes::Axis)>{
    use crate::animation_nodes::{Target,Axis};
    Some(match port{
        "Position X"=>(Target::Position,Axis::X),"Position Y"=>(Target::Position,Axis::Y),"Position Z"=>(Target::Position,Axis::Z),
        "Rotation X"=>(Target::Rotation,Axis::X),"Rotation Y"=>(Target::Rotation,Axis::Y),"Rotation Z"=>(Target::Rotation,Axis::Z),
        "Scale X"=>(Target::Scale,Axis::X),"Scale Y"=>(Target::Scale,Axis::Y),"Scale Z"=>(Target::Scale,Axis::Z),
        "Opacity"=>(Target::Opacity,Axis::X),_=>return None,
    })
}
/// Bind the existing layer by stable ID. A changed dimensionality cannot
/// discard connected axes silently.
pub fn bind_object_layer(doc:&Document,node:&mut Node,layer:Option<&str>)->WResult<()>{
    if let (Some(comp),Some(id))=(node.item.as_deref(),layer){if crate::render_3d_image::for_layer(doc,comp,id).is_some(){return Err("Live Render 3D Image is an output-only layer; edit its upstream Image graph instead".into())}}
    if crate::mograph_instance_2d::is_instance(node){return Err("Instance is bound by its source input, not the layer selector".into())}
    if node.primitive_source.is_some(){return Err("Native 3D Primitive is a graph-owned source, not a timeline layer binding".into())}
    if node.kind!="object"{return Err("Expected Object node".into());}
    let previous=inputs(node);
    let spatial=if let Some(id)=layer{
        let value=doc.compositions.iter().find(|c|Some(&c.id)==node.item.as_ref()).and_then(|c|c.layers.iter().find(|l|l.id==id)).ok_or("Missing selected composition layer")?;
        Some(value.scene_3d)
    }else{None};
    let mut next=node.clone();
    next.object_layer=layer.map(str::to_owned);
    next.object_instances=layer.zip(node.item.as_deref()).is_some_and(|(id,c)|crate::mograph_workflow::object_eligible(doc,c,id));
    if layer!=node.object_layer.as_deref(){next.density_target=None;}
    next.object_mesh_instances=layer.zip(node.item.as_deref()).is_some_and(|(id,c)|crate::mograph_geometry::eligible(doc,c,id));
    next.motion_target_3d=spatial;
    next.object_geometry=layer.is_some_and(|id|crate::modeling_nodes::can_bind_object_geometry(doc,&next,id));
    if let Some(id)=layer {
        next.name=doc.compositions.iter().find(|c|Some(&c.id)==node.item.as_ref()).and_then(|c|c.layers.iter().find(|l|l.id==id)).unwrap().name.clone();
    }
    let ports=inputs(&next);
    let mut connections=vec![None;ports.len()];
    for (i,old) in previous.iter().enumerate(){if let Some(link)=node.inputs.get(i).and_then(Option::as_ref){
        let target=ports.iter().position(|p|p==old).ok_or("Disconnect incompatible Motion input before changing Object target")?;
        connections[target]=Some(link.clone());
    }}
    next.inputs=connections;*node=next;Ok(())
}

pub fn inputs(node: &Node) -> Vec<&'static str> {
    if let Some(ports)=crate::volume_graph::inputs(node){return ports;}
    if let Some(ports)=crate::light_graph::inputs(node){return ports;}
    if crate::mograph_collection_transform::kind(node){return crate::mograph_collection_transform::ports(node);}
    if node.kind==crate::render_3d_image::KIND{return vec!["Geometry or Instances"];}
    if let Some(m)=node.motion.as_ref().filter(|m|m.kind.math()){return crate::motion_math::inputs(m);}
    if crate::mograph_instance_2d::is_node(node){let mut ports=vec!["Layer"];if node.collection_seeds.is_some(){ports.push("Object Collection");}return ports;}
    if crate::mograph_instance_source::is_node(node){let mut ports=vec!["Geometry"];if node.target_geometry_stage.is_some(){ports.push("Target Geometry");}if node.density_target.is_some(){ports.push("Density");}if node.collection_seeds.is_some(){ports.extend(["Geometry Collection","Material Collection"]);}return ports;}
    if node.kind==crate::mograph_workflow::OUTPUT{return vec!["Instances"]}
    if node.kind=="object" {if let Some(spatial)=node.motion_target_3d{
        let mut ports=if spatial{MOTION_3D_PORTS.to_vec()}else{MOTION_2D_PORTS.to_vec()};
        if node.object_mesh_instances{ports.push("Geometry");if node.density_target.is_some(){ports.push("Density");}}
        return ports;
    }}
    match node.kind.as_str() {
        "agent" => vec![
            "CompositionRef",
            "LayerRef",
            "AssetRef",
            "Data",
            "Text",
            "Image",
        ],
        "resource_ref" | "light_link" => vec![],
        "curve_guide"|"curve_profile_2d"|"water_surface"=>vec![],
        "object_collection"=>["Layer A","Layer B","Layer C","Layer D","Layer E","Layer F","Layer G","Layer H"][..node.inputs.len().clamp(4,8)].to_vec(),
        "geometry_collection"=>["Geometry A","Geometry B","Geometry C","Geometry D","Geometry E","Geometry F","Geometry G","Geometry H"][..node.inputs.len().clamp(4,8)].to_vec(),
        "material_collection"=>["Material A","Material B","Material C","Material D","Material E","Material F","Material G","Material H"][..node.inputs.len().clamp(4,8)].to_vec(),
        "profile_collection"=>vec!["Profile A","Profile B","Profile C","Profile D"],
        "boolean_geometry"=>if let Some(crate::modeling_nodes::Settings::Boolean{settings})=&node.modeling{
            ["Geometry A","Geometry B","Geometry C","Geometry D","Geometry E","Geometry F","Geometry G","Geometry H"][..(2+settings.extra_transforms.len()).min(8)].to_vec()
        }else{vec!["Geometry A","Geometry B"]},
        "texture_displace"=>vec!["Geometry","Image"],
        "uv_placement"=>vec!["Geometry"],
        "sweep_profile"=>vec!["Profile","Curve3D"],
        "fill_profile"|"revolve_profile"|"bevel_profile"|"rounded_bevel_profile"|"rounded_cap_bevel_profile"|"rounded_edge_cap_bevel_profile"|"profile_extrude"=>vec!["Profile"],
        "edge_bevel" if crate::modeling_nodes::custom_bevel_socket(node)=>vec!["Geometry","Bevel Profile"],
        "face_selection"|"remesh"|"smooth_subdivision"|"twist_geometry"|"bend_geometry"|"fracture_chip"|"edge_bevel"|"surface_deform"|"fractal_deform"|"fissure_groove"|"directional_facet"|"fracture_shoulder"=>vec!["Geometry"],
        "inset_face"|"extrude_face"=>if crate::modeling_nodes::embedded_faces(node).is_some()&&!crate::modeling_nodes::optional_face_override(node){vec!["Geometry"]}else{vec!["Geometry","Face Selection"]},
        "set_material"=>if node.material_face_selection{vec!["Geometry","Material","Face Selection"]}else{vec!["Geometry","Material"]},
        "mesh_material" => vec![
            "Geometry",
            "Image",
            "Normal",
            "Roughness",
            "Metallic",
            "Occlusion",
            "Material",
            "Height",
        ],
        "material" => vec!["Image","Normal","Roughness","Metallic","Occlusion","Height",crate::lighting::SSS_STRENGTH_ROLE,crate::lighting::SSS_TINT_ROLE,crate::lighting::EMISSION_MASK_ROLE],
        "object" | "text_input" | "captions" | "image_generate" | "hdri_generate" => {
            vec![]
        }
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => node
            .generation
            .as_ref()
            .and_then(|s| crate::generation::video_provider(&node.kind, s))
            .map_or_else(
                || vec!["Image", "Text"],
                |p| p.inputs.iter().map(|i| i.port_type).collect(),
            ),
        "caption_style" | "caption_publish" => vec!["Captions"],
        "layer_transform" | "animation_sine" | "animation_noise" | "animation_linear" => vec!["Layer"],
        // Composition's generic inputs are read-only legacy overlays.
        "composition" => vec!["Image"; node.inputs.len()],
        "sequence" | "sequencer" | "layer_stack" | "precomp" => {
            vec!["Layer"; node.inputs.len()]
        }
        "scene" => (0..node.inputs.len())
            .map(|index| {
                if index % 2 == 0 {
                    "Geometry"
                } else {
                    "Material"
                }
            })
            .collect(),
        "composite" | "matte" => vec!["Image", "Image"],
        "audio_output" => vec!["Audio"],
        "geometry_output" => vec!["Geometry"],
        _ => vec!["Image"],
    }
}
pub fn outputs(node: &Node) -> Vec<&'static str> {
    if let Some(ports)=crate::volume_graph::outputs(node){return ports;}
    if let Some(ports)=crate::light_graph::outputs(node){return ports;}
    if node.kind==crate::mograph_collection_transform::THREE{return vec!["Geometry Collection"];}
    if node.kind==crate::mograph_collection_transform::TWO{return vec!["Object Collection"];}
    if node.kind==crate::render_3d_image::KIND{return vec!["Image"];}
    if let Some(m)=node.motion.as_ref().filter(|m|m.kind.math()){return crate::motion_math::outputs(m);}
    if crate::mograph_instance_2d::is_instance(node){return vec!["Instances"];}
    if node.kind==crate::mograph_workflow::OUTPUT{return vec!["Layer"]}
    if node.kind=="object"&&(node.object_geometry||node.object_instances){
        let mut ports=vec!["Layer"];
        if node.object_geometry{ports.push("Geometry");}
        if node.object_instances{ports.push("Instances");}
        return ports;
    }
    match node.kind.as_str() {
        "agent" => vec!["CompositionRef", "LayerRef", "AssetRef", "Text", "Data"],
        "resource_ref" => {
            if node.object_layer.is_some() {
                vec!["LayerRef"]
            } else if node.item_kind == "composition" || node.item.is_none() {
                vec!["CompositionRef"]
            } else {
                vec!["AssetRef"]
            }
        }
        "light_link"=>vec![],
        "set_material"=>vec!["Geometry"],
        "mesh_material" => vec!["Image"],
        "curve_guide"=>vec!["Curve3D","Profile"],
        "curve_profile_2d"=>vec!["Profile"],
        "water_surface"=>vec!["Geometry"],
        "profile_collection"=>vec!["Profile Collection"],
        "object_collection"=>vec!["Object Collection"],
        "geometry_collection"=>vec!["Geometry Collection"],
        "material_collection"=>vec!["Material Collection"],
        "boolean_geometry"=>vec!["Geometry"],
        "texture_displace"=>vec!["Geometry"],
        "uv_placement"=>vec!["Geometry"],
        "sweep_profile"|"fill_profile"|"revolve_profile"|"bevel_profile"|"rounded_bevel_profile"|"rounded_cap_bevel_profile"|"rounded_edge_cap_bevel_profile"|"profile_extrude"|"inset_face"|"extrude_face"|"remesh"|"smooth_subdivision"|"twist_geometry"|"bend_geometry"|"fracture_chip"|"edge_bevel"|"surface_deform"|"fractal_deform"|"fissure_groove"|"directional_facet"|"fracture_shoulder"=>vec!["Geometry"],
        "face_selection"=>vec!["Face Selection"],
        "material" => vec!["Material"],
        "scene" => vec!["Image"],
        "image_generate" | "hdri_generate" => vec!["Image"],
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => {
            vec!["Layer", "Video"]
        }
        "texture_maps" => crate::texture_maps::PORTS.to_vec(),
        "captions" | "caption_style" => vec!["Captions"],
        // Project objects become layer instances at the node-graph boundary.
        // Their underlying pixels remain usable by image-processing nodes via
        // the Layer-to-Image compatibility rule below.
        "text_input" => vec!["Layer", "Text"],
        "object" => match node.item_kind.as_str() {
            "text" => vec!["Layer", "Text"],
            "audio" => vec!["Audio"],
            "video" => vec!["Layer", "Audio", "Video"],
            "mesh" => vec!["Layer", "Geometry"],
            "shape"=>vec!["Layer","Profile"],
            _ => vec!["Layer"],
        },
        "composition" | "sequence" | "sequencer" | "layer_stack" | "precomp"
        | "layer_transform" => vec!["Layer"],
        "animation_sine" | "animation_noise" | "animation_linear" => vec!["Motion","Layer"],
        "effect" | "composite" | "matte" | "canvas" => vec!["Image"],
        _ => vec![],
    }
}

/// Layer outputs carry an object instance, including image and video media.
/// Image-processing nodes may consume the rendered pixels of that instance.
fn port_compatible(input: &str, output: &str) -> bool {
    input == output
        || (matches!(input,"Light A"|"Light B"|"Light C"|"Light D"|"Light E"|"Light F"|"Light G"|"Light H")&&output=="Light")
        || (input=="Geometry or Instances"&&matches!(output,"Geometry"|"Instances"))
        || (motion_channel(input).is_some()&&crate::motion_math::scalar_port(output))
        || (crate::motion_math::math_input(input)&&crate::motion_math::signal_port(output))
        || (crate::motion_math::scalar_input(input)&&crate::motion_math::scalar_port(output))
        || (input=="Bevel Profile"&&matches!(output,"Profile"|"Curve3D"))
        || (input=="Density"&&output=="Image")
        || (matches!(input,"Layer A"|"Layer B"|"Layer C"|"Layer D"|"Layer E"|"Layer F"|"Layer G"|"Layer H")&&output=="Layer")
        || (matches!(input,"Material A"|"Material B"|"Material C"|"Material D"|"Material E"|"Material F"|"Material G"|"Material H")&&output=="Material")
        || (matches!(input,"Geometry A"|"Geometry B"|"Geometry C"|"Geometry D"|"Geometry E"|"Geometry F"|"Geometry G"|"Geometry H"|"Target Geometry")&&output=="Geometry")
        || (matches!(input,"Profile A"|"Profile B"|"Profile C"|"Profile D")&&output=="Profile")
        || (input == "Image" && output == "Layer")
        || (input == "Layer" && output == "Image")
}

pub fn source_has_port(node: &Node, port: &str) -> bool {
    outputs(node).contains(&port)
        // Read old saved connections; new Object nodes expose Layer only.
        || (port == "Image" && outputs(node).contains(&"Layer"))
}

/// A rendered image reference is project-scoped, not a node ID guessed
/// across every workflow. JSON tuple is unambiguous even if authored IDs
/// contain separator characters. The legacy unique-node spelling stays readable.
pub const IMAGE_REFERENCE_FEATURE:&str="shader-image-references.v2";
pub fn image_reference(workflow:&str,node:&str,port:&str)->String{
    format!("workflow:v2:{}",serde_json::json!([workflow,node,if port=="Layer"{"Image"}else{port}]))
}
pub fn image_reference_scoped(reference:&str)->bool{reference.starts_with("workflow:v2:")||crate::material_instance_variation::is_reference(reference)}
pub fn resolve_image_reference<'a>(book:&'a Book,reference:&str)->WResult<(&'a Workflow,&'a Node,String)>{
    let (workflow,node,mut port)=if let Some([workflow,node,port,_owner])=crate::material_instance_variation::reference_parts(reference){
        let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing Material Instance workflow")?;
        let n=w.nodes.iter().find(|n|n.id==node).ok_or("Missing Material Instance source node")?;
        (w,n,port)
    }else if let Some(rest)=reference.strip_prefix("workflow:v2:"){
        let [workflow,node,port]:[String;3]=serde_json::from_str(rest).map_err(|_|"Invalid scoped workflow image reference")?;
        let w=book.workflows.iter().find(|w|w.id==workflow).ok_or("Missing shader image workflow")?;
        let n=w.nodes.iter().find(|n|n.id==node).ok_or("Missing shader image node")?;
        (w,n,port)
    }else{
        let mut parts=reference.splitn(3,':');
        if parts.next()!=Some("workflow"){return Err("Invalid workflow image reference".into());}
        let id=parts.next().filter(|id|!id.is_empty()).ok_or("Missing workflow node ID")?;
        let port=parts.next().unwrap_or("Image").to_owned();
        let mut found=book.workflows.iter().flat_map(|w|w.nodes.iter().filter(|n|n.id==id).map(move|n|(w,n)));
        let (w,n)=found.next().ok_or("Missing workflow image node")?;
        if found.next().is_some(){return Err("Legacy shader map node ID is ambiguous; relink the exact workflow source".into());}
        (w,n,port)
    };
    if port=="Layer"{port="Image".into();}
    if port!="Image"&&!crate::texture_maps::PORTS.contains(&port.as_str()){return Err("Invalid workflow image port".into());}
    if !source_has_port(node,&port){return Err("Shader image port is not supplied by this node".into());}
    effective_link(workflow,&Link{node:node.id.clone(),port:port.clone()})?;
    Ok((workflow,node,port))
}
pub fn shader_image_source_port(node:&Node,role:&str)->Option<&'static str>{
    if role=="Material"{return (node.kind=="material").then_some("Material");}
    if !matches!(role,"Image"|"Normal"|"Roughness"|"Metallic"|"Occlusion"|"Height"|crate::lighting::SSS_STRENGTH_ROLE|crate::lighting::SSS_TINT_ROLE|crate::lighting::EMISSION_MASK_ROLE){return None;}
    if let Some(port)=crate::texture_maps::PORTS.iter().copied().find(|p|*p==role&&source_has_port(node,p)){return Some(port);}
    if !source_has_port(node,"Image"){return None;}
    if node.kind=="object"&&matches!(node.item_kind.as_str(),"mesh"|"audio"){return None;}
    Some("Image")
}
pub fn image_source_role_compatible(source:&str,destination:&str)->bool{
    (source=="Image"||source==destination)&&(destination=="Image"||crate::texture_maps::PORTS.contains(&destination)||matches!(destination,crate::lighting::SSS_STRENGTH_ROLE|crate::lighting::SSS_TINT_ROLE|crate::lighting::EMISSION_MASK_ROLE))
}

/// Change workflow atomically; occupied incompatible slots are never discarded.
pub fn select_video_workflow(
    node: &mut Node,
    workflow: crate::generation::VideoWorkflow,
) -> WResult<()> {
    if !crate::generation::is_video_kind(&node.kind) {
        return Err("Select a Video Generation node".into());
    }
    let provider = crate::generation::VIDEO_PROVIDERS
        .iter()
        .find(|p| p.id == workflow)
        .unwrap();
    for (index, link) in node.inputs.iter().enumerate() {
        if link.is_some()
            && provider
                .inputs
                .get(index)
                .is_none_or(|input| !input.supported)
        {
            return Err("Disconnect incompatible inputs before changing video workflow".into());
        }
    }
    let settings = node.generation.as_mut().ok_or("Video settings missing")?;
    settings.video_workflow = Some(workflow);
    node.kind = "video_generate".into();
    node.inputs.resize(provider.inputs.len(), None);
    // Keep authored controls and versions. Unsupported recipes remain editable and
    // generation readiness reports their incompatibility without losing values.
    Ok(())
}

pub fn new_node(w: &Workflow, kind: &str) -> Node {
    let object_mode=match kind{"object_layer"=>Some("objectLayer"),"project_source"=>Some("projectSource"),"primitive_source"=>Some("primitiveSource"),"instance_source"=>Some(crate::mograph_instance_source::MODE),_=>None};
    let range_selection=kind=="select_faces";
    let profile_selection=kind=="select_profile_regions";
    let kind=if object_mode.is_some(){"object"}else if range_selection||profile_selection{"face_selection"}else{kind};
    let mut i = 1;
    while w.nodes.iter().any(|n| n.id == format!("node-{i}")) {
        i += 1;
    }
    let field=kind==crate::volume_graph::FIELD;
    let effect = if field {let mut e=crate::effects::new_effect(crate::volume::KIND);e.params.insert("depth_clip".into(),1.);Some(e)} else {kind.strip_prefix("effect:").map(crate::effects::new_effect)};
    let kind = if effect.is_some()&&!field { "effect" } else { kind };
    let legacy_workflow = match kind {
        "wan_video_generate" => Some(crate::generation::VideoWorkflow::WanLegacy),
        "wan_fast_video_generate" => Some(crate::generation::VideoWorkflow::WanFast),
        _ => None,
    };
    let kind = if legacy_workflow.is_some() {
        "video_generate"
    } else {
        kind
    };
    let name = effect
        .as_ref()
        .map_or_else(
            || {
                std::borrow::Cow::Borrowed(match kind {
                    "agent" => "Agent",
                    "resource_ref" => "Resource Reference",
                    "image_generate" => "Image Generator",
                    "hdri_generate" => "HDRI Generator",
                    "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => {
                        "Video Generation"
                    }
                    "texture_maps" => "Generate Texture Maps",
                    "mesh_material" => "Mesh Material",
                    "set_material"=>"Set Material",
                    "light_link" => "Light Linking",
                    "light_directional"=>"Directional Light",
                    "light_point"=>"Point Light",
                    "light_spot"=>"Spotlight",
                    "light_area"=>"Area Light",
                    "light_ambient"=>"Ambient Light",
                    "light_collection"=>"Light Collection",
                    "light_collection_transform"=>"Light Collection Transform",
                    "curve_guide"=>"Curve3D Guide",
                    "water_surface"=>"Water Surface",
                    crate::volume_to_mesh::KIND=>"Volume to Mesh",
                    "curve_profile_2d"=>"2D Curve Profile",
                    "profile_collection"=>"Profile Collection",
                    "geometry_collection_transform"|"object_collection_transform"=>"Transform Collection",
                    "object_collection"=>"Object Collection",
                    "geometry_collection"=>"Geometry Collection",
                    "material_collection"=>"Material Collection",
                    "sweep_profile"=>"Sweep",
                    "boolean_geometry"=>"Boolean",
                    "fill_profile"=>"Fill Profile",
                    "revolve_profile"=>"Revolve",
                    "bevel_profile"=>"Bevel Profile",
                    "rounded_bevel_profile"=>"Rounded Bevel Profile",
                    "rounded_edge_cap_bevel_profile"=>"Rounded Profile / Sharper Edge Relief",
                    "rounded_cap_bevel_profile"=>"Rounded Profile / Dense Cap",
                    "profile_extrude"=>"Extrude Profile",
                    "face_selection"=>"Face Selection",
                    "inset_face"=>"Inset Face",
                    "extrude_face"=>"Extrude Face",
                    "remesh"=>"Remesh",
                    "smooth_subdivision"=>"Smooth Subdivision",
                    "fracture_chip"=>"Fracture / Chip",
                    "edge_bevel"=>"Edge Bevel",
                    "surface_deform"=>"Surface Deform",
                    "fractal_deform"=>"Fractal Deform",
                    "texture_displace"=>"Texture Displace",
                    "uv_placement"=>"UV Placement",
                    "directional_facet"=>"Directional Facet / Ledge",
                    "fracture_shoulder"=>"Fracture Shoulder",
                    "fissure_groove"=>"Fissure / Groove",
                    "twist_geometry"=>"Twist",
                    "bend_geometry"=>"Bend",
                    "material" => "Material",
                    "scene" => "Shared 3D Scene",
                    "render_3d_image" => "Render 3D to Image",
                    "captions" => "Caption Source",
                    "caption_style" => "Caption Style",
                    "caption_publish" => "Publish Captions",
                    "object" => "Object",
                    "text_input" => "Text Input",
                    "layer_transform" => "Layer Transform",
                    "animation_sine" => "Sine Motion",
                    "animation_noise" => "Noise Motion",
                    "animation_linear" => "Linear Motion",
                    "motion_value" => "Motion Value",
                    "motion_vector" => "Motion Vector",
                    "motion_math" => "Motion Math",
                    "composition" => "Composition Input",
                    "sequence" => "Picture Sequence",
                    "sequencer" => "Sequencer",
                    "layer_stack" => "Layer Stack",
                    "mograph_layer" => "MoGraph Layer Output",
                    "precomp" => "Pre-comp",
                    "canvas" => "Composition",
                    "render_output" => "Render",
                    "image_output" => "Viewer",
                    "composite" => "Composite",
                    "matte" => "Matte",
                    "audio_output" => "Audio Output",
                    "geometry_output" => "3D Output",
                    _ => "Image Output",
                })
            },
            |effect| crate::effects::display_name(&effect.kind),
        )
        .into_owned();
    let mut n = Node {
        muted:false,
        light_link:(kind=="light_link").then(Default::default),
        light_graph:crate::light_graph::defaults(kind),
        modeling:crate::modeling_nodes::defaults(kind),
        motion:crate::animation_nodes::Kind::from_node(kind).map(crate::animation_nodes::Motion::new),
        motion_target_3d:None,
        object_geometry:false,
        agent: (kind == "agent").then(Default::default),
        material: ["mesh_material", "material"]
            .contains(&kind)
            .then(|| crate::lighting::Surface {
                color: [1.; 3],
                model: crate::lighting::Model::MetallicRoughness,
                smooth: true,
                ..Default::default()
            }),
        generation: [
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
        ]
        .contains(&kind)
        .then(|| {
            if crate::generation::is_video_kind(kind) {
                crate::generation::Settings {
                    width: 832,
                    height: 480,
                    video: Some(Default::default()),
                    video_workflow: Some(
                        legacy_workflow.unwrap_or(crate::generation::VideoWorkflow::WanFast),
                    ),
                    ..Default::default()
                }
            } else {
                Default::default()
            }
        }),
        maps: (kind == "texture_maps").then(Default::default),
        id: format!("node-{i}"),
        name: match object_mode{Some("objectLayer")=>"Object Layer".into(),Some("projectSource")=>"Project Item / Source".into(),Some(crate::mograph_instance_source::MODE)=>"Instance".into(),_ if kind==crate::volume_graph::FIELD=>"Density 3D Field".into(),_ if kind==crate::volume_graph::RENDER=>"Render Volume".into(),_ if range_selection=>"Select Faces".into(),_ if profile_selection=>"Select Profile Regions".into(),_=>name},
        kind: kind.into(),
        position: [
            40. + (w.nodes.len() % 3) as f32 * 220.,
            45. + (w.nodes.len() / 3) as f32 * 130.,
        ],
        item: None,
        item_name: String::new(),
        item_kind: String::new(),
        object_layer: None,
        object_instances: false,
        object_mesh_instances:false,
        density_target:None,
        target_geometry_stage:(object_mode==Some(crate::mograph_instance_source::MODE)).then(||"array-1".to_owned()),
        collection_seeds:None,
        collection_spatial_transform:matches!(kind,"geometry_collection_transform"|"object_collection_transform").then(Default::default),
        primitive_source:None,
        curve_profile:None,
        material_face_selection:false,
        effect,
        inputs: if kind == "sequence"
            || kind == "sequencer"
            || kind == "layer_stack"
            || kind == "precomp"
        {
            vec![None; 3]
        } else if kind == "scene" || crate::generation::is_video_kind(kind) {
            vec![None; 2]
        } else {
            vec![]
        },
        timeline_inputs: if kind == "composition" {
            vec![None]
        } else {
            vec![]
        },
        segments: if kind == "sequence" {
            vec![
                Segment {
                    trim: 0,
                    frames: 24
                };
                3
            ]
        } else {
            vec![]
        },
        sequence_audio: false,
        overlap_frames: 0,
        sequencer_slots: if kind == "sequencer" {
            vec![SequencerSlot::default(); 3]
        } else {
            vec![]
        },
        instance: Instance::default(),
        caption_style: if kind == "caption_style" {
            Some(crate::text::TextSource {
                size: 48.,
                alignment: "middle".into(),
                ..Default::default()
            })
        } else {
            None
        },
        caption_key: if kind == "caption_publish" {
            format!(
                "publication-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
        } else {
            String::new()
        },
        mode: if let Some(mode)=object_mode{mode}else if range_selection{"rootFaceRange"}else if profile_selection{"profileRegionRange"}else if kind == "matte" {
            "alpha"
        } else if kind == "captions" {
            "current"
        } else {
            "normal"
        }
        .into(),
    };
    if object_mode==Some("primitiveSource"){crate::primitive_workflow::init(&mut n);}
    if kind=="curve_profile_2d"{crate::curve_profile_workflow::init(&mut n);}
    if profile_selection{n.modeling=Some(crate::modeling_nodes::Settings::ProfileRegions{regions:vec![crate::face_materials::ProfileRegion::Front]});}
    n.inputs = vec![None; inputs(&n).len()];
    if matches!(kind,"inset_face"|"extrude_face"){crate::modeling_nodes::expose_face_override(&mut n).expect("native face operation defaults");}
    n
}
pub fn bind(doc: &Document, node: &mut Node, id: &str) -> WResult<()> {
    if crate::mograph_instance_2d::is_instance(node){return Err("Instance is bound by its source input, not the item selector".into())}
    if node.curve_profile.is_some(){return Err("Graph-owned 2D Curve Profile cannot be rebound".into())}
    if node.primitive_source.is_some()&&node.item.as_deref()!=Some(id){return Err("Graph-owned 3D Primitive cannot be rebound to another asset".into())}
    if node.item.as_deref() != Some(id) && node.timeline_inputs.iter().any(Option::is_some) {
        return Err(
            "Disconnect this Composition Input's timeline layers before rebinding it".into(),
        );
    }
    let (name, kind) = if let Some(a) = doc.assets.iter().find(|a| a.id == id) {
        (a.name.clone(), a.kind.clone())
    } else if let Some(c) = doc.compositions.iter().find(|c| c.id == id) {
        (c.name.clone(), "composition".into())
    } else {
        return Err("Project item no longer exists".into());
    };
    if node.kind=="curve_guide" && (kind!="null"||doc.extensions.get(crate::curve3d::EXT).and_then(|v|v.get(id)).is_none()){
        return Err("Choose a native Curve3D project item".into());
    }
    if node.kind=="object" && ((node.mode=="objectLayer"&&kind!="composition")||(node.mode=="projectSource"&&kind=="composition")){return Err("Select the matching composition or raw Project Item source".into());}
    if ["composition", "precomp", "captions", "caption_publish"].contains(&node.kind.as_str())
        && kind != "composition"
    {
        return Err("Choose a composition for this input".into());
    }
    if node.kind == "text_input" && kind != "text" {
        return Err("Choose an editable text asset".into());
    }
    if node.item.as_deref() != Some(id) {
        if node.motion_target_3d.is_some() && node.inputs.iter().any(Option::is_some){return Err("Disconnect Motion inputs before changing composition".into());}
        node.object_layer = None;
        node.object_instances=false;
        node.object_mesh_instances=false;
        node.density_target=None;
        node.motion_target_3d=None;
        node.object_geometry=false;
        if node.kind=="object"{node.inputs.clear();}
    }
    node.item = Some(id.into());
    node.item_name = name.clone();
    node.item_kind = kind;
    node.name = name;
    Ok(())
}

/// Layers that can be evaluated independently of the source composition's
/// camera, parent chain, and track-matte stack.
pub fn object_layer_supported(doc: &Document, layer: &crate::document::Layer) -> bool {
    (!layer.scene_3d || layer.object_transform.is_some() && crate::parenting3d::link(doc,&layer.id).is_none())
        && layer.camera.is_none()
        && layer.light.is_none()
        && layer.matte.is_none()
        && layer.kind != "null"
        && crate::parenting::link(doc, &layer.id).is_none()
        && !layer.source.as_deref().is_some_and(|id| {
            doc.assets
                .iter()
                .any(|item| item.id == id && item.kind == "audio")
        })
}

fn selected_object_layer<'a>(
    doc: &'a Document,
    node: &Node,
) -> WResult<Option<&'a crate::document::Layer>> {
    let Some(id) = node.object_layer.as_deref() else {
        return Ok(None);
    };
    let layer = doc
        .compositions
        .iter()
        .find(|comp| Some(&comp.id) == node.item.as_ref())
        .and_then(|comp| comp.layers.iter().find(|layer| layer.id == id))
        .ok_or_else(|| format!("Choose a replacement layer for {}", node.name))?;
    if !object_layer_supported(doc, layer) {
        return Err("The selected layer needs its source composition to render".into());
    }
    Ok(Some(layer))
}

fn add_bound_layer(doc: &mut Document, node: &Node, source: &str) -> WResult<String> {
    if let Some(mut layer) = selected_object_layer(doc, node)?.cloned() {
        let original_id=layer.id.clone();
        for m in &mut layer.animation_nodes{m.owner=None;}
        layer.id = editor::unique_layer_id(doc);
        let id = layer.id.clone();
        let duration = doc.composition().duration;
        if layer.timing.is_none()
            && layer
                .tracks
                .iter()
                .flat_map(|track| &track.keys)
                .any(|key| key.time.compare(duration).is_gt())
        {
            let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
            layer.timing = Some(crate::document::LayerTiming {
                start: zero,
                in_point: zero,
                out_point: duration,
            });
            editor::feature(doc, "layer-timing.v1");
        }
        if let Some(timing) = &mut layer.timing {
            if timing.in_point.compare(duration).is_ge() {
                return Err("The selected layer starts outside the output duration".into());
            }
            if timing.out_point.compare(duration).is_gt() {
                timing.out_point = duration;
            }
        }
        let composition = doc.composition_mut();
        composition.layers.push(layer);
        composition.layer_order.push(id.clone());
        if crate::lighting::surface(doc,&original_id).is_some() {
            crate::lighting::copy_surface(doc,&original_id,&id).map_err(|e|e.to_string())?;
        }
        return Ok(id);
    }
    let (id, Command::ReplaceDocument { document }) =
        editor::instance(doc, source).map_err(|error| error.to_string())?
    else {
        unreachable!()
    };
    *doc = document;
    if let Some(spec)=&node.primitive_source{crate::primitive_workflow::initialize_layer(doc,&id,spec)?;}
    Ok(id)
}

fn apply_instance_transform(layer: &mut crate::document::Layer, node: &Node) {
    for axis in 0..2 {
        layer.position[axis] += node.instance.offset[axis];
    }
    if node.object_layer.is_some() {
        let mut transform = node.instance.clone();
        transform.offset = [0.; 2];
        apply_layer_transform(layer, &transform);
    } else {
        layer.transform = node.instance.transform.clone();
        layer.opacity = node.instance.opacity;
    }
}

fn apply_layer_transform(layer: &mut crate::document::Layer, instance: &Instance) {
    for axis in 0..2 {
        layer.position[axis] += instance.offset[axis];
        layer.transform.anchor[axis] += instance.transform.anchor[axis];
        layer.transform.scale[axis] *= instance.transform.scale[axis];
    }
    layer.transform.rotation += instance.transform.rotation;
    layer.opacity *= instance.opacity;
}

fn direct_visual_source(node: &Node) -> bool {
    matches!(
        node.kind.as_str(),
        "object"
            | "text_input"
            | "composition"
            | "image_generate"
            | "hdri_generate"
            | "video_generate"
            | "wan_video_generate"
            | "wan_fast_video_generate"
    )
}

fn add_time(left: Time, right: Time) -> WResult<Time> {
    Time::wide(
        left.num as i128 * right.den as i128 + right.num as i128 * left.den as i128,
        left.den as i128 * right.den as i128,
    )
    .map_err(|error| error.to_string())
}

/// Resolve the exact duration-following schedule for a Sequencer node.
/// Offsets are relative to each slot's natural cumulative start and expressed
/// in workflow-output frames. A negative start is retained so the source is
/// naturally clipped by the generated composition's time-zero boundary.
pub fn sequencer_schedule(
    doc: &Document,
    workflow: &Workflow,
    node: &Node,
) -> WResult<Vec<SequencerTiming>> {
    if node.kind != "sequencer"
        || node.inputs.is_empty()
        || node.inputs.len() > 8
        || node.sequencer_slots.len() != node.inputs.len()
        || workflow.fps == 0
    {
        return Err("Sequencer inputs or timing settings are invalid".into());
    }
    let mut cursor = Time::new(0, 1).map_err(|error| error.to_string())?;
    let mut schedule = Vec::with_capacity(node.inputs.len());
    for (link, slot) in node.inputs.iter().zip(&node.sequencer_slots) {
        if !(-216000..=216000).contains(&slot.frame_offset) {
            return Err("Sequencer frame offset exceeds 216000 frames".into());
        }
        let link = link.as_ref().ok_or("Connect every Sequencer input")?;
        let source_node = workflow
            .nodes
            .iter()
            .find(|source| source.id == link.node && source.kind == "composition")
            .ok_or("Sequencer accepts Composition Input sources in this version")?;
        let source_id = source_node
            .item
            .as_deref()
            .ok_or("Relink Sequencer source")?;
        let source = doc
            .compositions
            .iter()
            .find(|composition| composition.id == source_id)
            .ok_or("Sequencer source composition no longer exists")?;
        let source_duration = source
            .duration
            .validated()
            .map_err(|error| error.to_string())?;
        if source_duration.num <= 0 {
            return Err("Sequencer source composition duration must be positive".into());
        }
        let offset =
            Time::new(slot.frame_offset, workflow.fps as i64).map_err(|error| error.to_string())?;
        let start = add_time(cursor, offset)?;
        let end = add_time(start, source_duration)?;
        schedule.push(SequencerTiming {
            start,
            end,
            source_duration,
        });
        cursor = add_time(cursor, source_duration)?;
    }
    let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
    let duration = schedule
        .iter()
        .map(|timing| timing.end)
        .max_by(|left, right| left.compare(*right))
        .ok_or("Sequencer has no inputs")?;
    if duration.compare(zero).is_le() || duration.seconds() > 3600. {
        return Err("Sequencer output duration must be positive and at most one hour".into());
    }
    Ok(schedule)
}

pub fn sequencer_duration(schedule: &[SequencerTiming]) -> WResult<Time> {
    schedule
        .iter()
        .map(|timing| timing.end)
        .max_by(|left, right| left.compare(*right))
        .filter(|duration| duration.num > 0 && duration.seconds() <= 3600.)
        .ok_or_else(|| "Sequencer output duration must be positive and at most one hour".into())
}

/// Move a Sequencer slot while keeping its source connection and frame offset
/// attached as one authored item.
pub fn reorder_sequencer_slots(node: &mut Node, from: usize, to: usize) -> WResult<()> {
    if node.kind != "sequencer"
        || node.inputs.len() != node.sequencer_slots.len()
        || from >= node.inputs.len()
        || to >= node.inputs.len()
    {
        return Err("Invalid Sequencer slot reorder".into());
    }
    if from != to {
        let input = node.inputs.remove(from);
        node.inputs.insert(to, input);
        let slot = node.sequencer_slots.remove(from);
        node.sequencer_slots.insert(to, slot);
    }
    Ok(())
}

/// Move a Pre-comp input row while keeping each source connection attached to
/// its row. Empty slots are movable too, so users can rearrange connections
/// before the nested stack is complete.
pub fn reorder_precomp_inputs(node: &mut Node, from: usize, to: usize) -> WResult<()> {
    if node.kind != "precomp" || from >= node.inputs.len() || to >= node.inputs.len() {
        return Err("Invalid Pre-comp input reorder".into());
    }
    if from != to {
        let input = node.inputs.remove(from);
        node.inputs.insert(to, input);
    }
    Ok(())
}

fn reachable_nodes(w: &Workflow, start: &str) -> WResult<BTreeSet<String>> {
    let mut reachable = BTreeSet::new();
    visit(w, start, &mut BTreeSet::new(), &mut reachable, true)?;
    Ok(reachable)
}

fn validate_timeline_source(
    doc: &Document,
    w: &Workflow,
    source: &str,
) -> WResult<BTreeSet<String>> {
    let reachable = reachable_nodes(w, source)?;
    if reachable.len() >= MAX_WORKFLOW_NODES {
        return Err("Timeline source graph is too large to add its output socket".into());
    }
    for id in &reachable {
        let node = w
            .nodes
            .iter()
            .find(|node| &node.id == id)
            .ok_or("Missing source node")?;
        match node.kind.as_str() {
            "object" | "text_input" => {
                let id = node
                    .item
                    .as_deref()
                    .ok_or_else(|| format!("Relink Object input: {}", node.item_name))?;
                if doc.compositions.iter().any(|comp| comp.id == id) {
                    selected_object_layer(doc, node)?;
                } else if !doc.assets.iter().any(|item| {
                    item.id == id
                        && matches!(
                            item.kind.as_str(),
                            "image" | "video" | "solid" | "vector" | "text" | "mesh"
                        )
                }) {
                    return Err("Choose a visual project item for this timeline layer".into());
                }
            }
            "effect" | "composite" | "matte" | "canvas" | "sequence" | "layer_stack" | "scene"
            | "mesh_material" | "layer_transform" | "animation_sine" | "animation_noise" | "animation_linear" | "motion_value" | "motion_vector" | "motion_math" => {}
            "precomp" => {
                // A Pre-comp stack is editable in place; spare/empty sockets are
                // valid so users can disconnect or reorder layers without
                // invalidating the whole graph.
            }
            "image_generate"
            | "hdri_generate"
            | "video_generate"
            | "wan_video_generate"
            | "wan_fast_video_generate" => {
                let selected = node
                    .item
                    .as_deref()
                    .ok_or("Generate an output in this node's inspector first")?;
                let is_selected_version = node
                    .generation
                    .as_ref()
                    .is_some_and(|settings| settings.versions.iter().any(|v| v.asset == selected));
                if !is_selected_version {
                    return Err(
                        "Select a saved generated version in this node's inspector first".into(),
                    );
                }
                let asset = doc
                    .assets
                    .iter()
                    .find(|asset| asset.id == selected)
                    .ok_or("Selected generated version is missing")?;
                if asset.kind
                    != if crate::generation::is_video_kind(&node.kind) {
                        "video"
                    } else {
                        "image"
                    }
                {
                    return Err("Selected generated version is not a visual image asset".into());
                }
            }
            "composition" => {
                node.item
                    .as_deref()
                    .filter(|source| doc.compositions.iter().any(|comp| &comp.id == source))
                    .ok_or("Relink Composition Input source")?;
            }
            "sequencer" => {
                if node.inputs.is_empty() || node.inputs.iter().any(Option::is_none) {
                    return Err("Connect every Sequencer input".into());
                }
            }
            _ => {
                return Err(format!(
                    "{} cannot feed a Composition Input timeline layer yet",
                    node.name
                ));
            }
        }
    }
    Ok(reachable)
}

fn stack_for_timeline_input(graph: &graph::Graph) -> WResult<Option<String>> {
    if !graph.enabled {
        return Ok(None);
    }
    let mut outputs = graph.nodes.iter().filter(|node| node.kind == "output");
    let output = outputs
        .next()
        .ok_or("Enabled composition graph has no output")?;
    if outputs.next().is_some() {
        return Err("Enabled composition graph has multiple outputs".into());
    }
    fn walk<'a>(
        graph: &'a graph::Graph,
        id: &str,
        seen: &mut BTreeSet<String>,
        stacks: &mut Vec<&'a str>,
    ) {
        if !seen.insert(id.to_owned()) {
            return;
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            if node.kind == "composition_stack" {
                stacks.push(&node.id);
            }
            for input in [&node.source, &node.secondary].into_iter().flatten() {
                walk(graph, input, seen, stacks);
            }
        }
    }
    let mut stacks = Vec::new();
    walk(graph, &output.id, &mut BTreeSet::new(), &mut stacks);
    if stacks.len() != 1 {
        return Err(
            "Enable a single reachable Timeline Stack before connecting workflow layers".into(),
        );
    }
    Ok(stacks.first().map(|id| (*id).to_owned()))
}

fn unique_workflow_node_id(w: &Workflow, prefix: &str) -> String {
    let mut suffix = 1usize;
    loop {
        let candidate = format!("{prefix}-{suffix}");
        if w.nodes.iter().all(|node| node.id != candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn stable_child_layers(
    doc: &Document,
    built: &Document,
    generated_id: &str,
    bridge: &TimelineBridge,
    reachable: &BTreeSet<String>,
) -> WResult<(
    crate::document::Composition,
    graph::Graph,
    std::collections::BTreeMap<String, String>,
)> {
    let mut composition = built
        .compositions
        .iter()
        .find(|composition| composition.id == generated_id)
        .cloned()
        .ok_or("Workflow build did not produce its composition")?;
    let mut child_layers = std::collections::BTreeMap::new();
    let compiled_map = built
        .extensions
        .get("org.aetherflow.node-instances.v1")
        .and_then(serde_json::Value::as_object);
    let mut child_graph = graph::get_for_composition(built, generated_id).unwrap_or_default();

    // A generated composition's source-layer effects are authored on the
    // materialized child layer, not on the inline Workflow effect node. Carry
    // them forward only when both the old graph and this new compiler result
    // prove the same Workflow node -> layer identity.
    let prior_composition = if bridge.generated_composition.is_empty() {
        None
    } else {
        Some(
            doc.compositions
                .iter()
                .find(|composition| composition.id == bridge.generated_composition)
                .ok_or(
                    "Cannot refresh workflow bridge: its previous generated composition is missing",
                )?,
        )
    };
    let prior_graph = prior_composition
        .and_then(|_| graph::get_for_composition(doc, &bridge.generated_composition));
    let mut prior_source_layers = BTreeMap::<String, String>::new();
    let mut prior_layer_owners = BTreeMap::<String, String>::new();
    let mut prior_effects = BTreeMap::<String, Vec<Effect>>::new();
    if let Some(prior_composition) = prior_composition {
        let has_effects = prior_composition
            .layers
            .iter()
            .any(|layer| !layer.effects.is_empty());
        if has_effects && prior_graph.is_none() {
            return Err(
                "Cannot safely refresh workflow bridge: child effect ownership is unavailable; reconnect the timeline input after exporting its layer effects".into(),
            );
        }
        if let Some(prior_graph) = prior_graph.as_ref() {
            for node in prior_graph
                .nodes
                .iter()
                .filter(|node| node.kind == "source")
            {
                let Some(layer_id) = node.layer.as_ref() else {
                    continue;
                };
                if !prior_composition
                    .layers
                    .iter()
                    .any(|layer| &layer.id == layer_id)
                {
                    continue;
                }
                if let Some(ledger_layer) = bridge.child_layers.get(&node.id) {
                    if ledger_layer != layer_id {
                        return Err(format!(
                            "Cannot safely refresh workflow child {}: its stored layer mapping is stale; reconnect the timeline input",
                            node.id
                        ));
                    }
                }
                if let Some(previous) =
                    prior_source_layers.insert(node.id.clone(), layer_id.clone())
                {
                    if previous != *layer_id {
                        return Err(format!(
                            "Cannot safely refresh workflow child {}: its generated source mapping is ambiguous; reconnect the timeline input",
                            node.id
                        ));
                    }
                }
                if let Some(previous) = prior_layer_owners.insert(layer_id.clone(), node.id.clone())
                {
                    if previous != node.id {
                        return Err(format!(
                            "Cannot safely refresh workflow layer {}: multiple generated source nodes claim it; reconnect the timeline input",
                            layer_id
                        ));
                    }
                }
            }
        }
        for (node_id, layer_id) in &bridge.child_layers {
            if !prior_composition
                .layers
                .iter()
                .any(|layer| &layer.id == layer_id)
            {
                continue;
            }
            if prior_source_layers.get(node_id) != Some(layer_id) {
                return Err(format!(
                    "Cannot safely refresh workflow child {node_id}: its stored layer mapping has no matching generated source; reconnect the timeline input"
                ));
            }
        }
        for layer in prior_composition
            .layers
            .iter()
            .filter(|layer| !layer.effects.is_empty())
        {
            let node_id = prior_layer_owners.get(&layer.id).ok_or_else(|| {
                format!(
                    "Cannot safely refresh workflow layer {}: its effect stack has no proven source owner; reconnect the timeline input after exporting its layer effects",
                    layer.id
                )
            })?;
            if bridge
                .child_layers
                .get(node_id)
                .is_some_and(|mapped| mapped != &layer.id)
            {
                return Err(format!(
                    "Cannot safely refresh workflow child {node_id}: its stored layer mapping is stale; reconnect the timeline input"
                ));
            }
            if reachable.contains(node_id) {
                let compiled_id = compiled_map
                    .and_then(|map| map.get(node_id))
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        format!(
                            "Cannot safely refresh workflow child {node_id}: its edited layer is no longer a compiled source; remove or export its layer effects first"
                        )
                    })?;
                let new_source_matches = child_graph.nodes.iter().any(|node| {
                    node.id == *node_id
                        && node.kind == "source"
                        && node.layer.as_deref() == Some(compiled_id)
                });
                if !new_source_matches
                    || !composition
                        .layers
                        .iter()
                        .any(|candidate| candidate.id == compiled_id)
                {
                    return Err(format!(
                        "Cannot safely refresh workflow child {node_id}: the new compiled source does not match its edited layer; reconnect the timeline input"
                    ));
                }
                prior_effects.insert(node_id.clone(), layer.effects.clone());
            }
        }
    }
    let mut remap = std::collections::BTreeMap::new();
    let mut used: BTreeSet<String> = doc
        .assets
        .iter()
        .map(|asset| asset.id.clone())
        .chain(std::iter::once(doc.document_id.clone()))
        .chain(
            doc.compositions
                .iter()
                .filter(|candidate| candidate.id != bridge.generated_composition)
                .flat_map(|composition| {
                    std::iter::once(composition.id.clone())
                        .chain(composition.layers.iter().map(|layer| layer.id.clone()))
                }),
        )
        .chain(
            built
                .compositions
                .iter()
                .filter(|composition| composition.id != generated_id)
                .flat_map(|composition| {
                    std::iter::once(composition.id.clone())
                        .chain(composition.layers.iter().map(|layer| layer.id.clone()))
                }),
        )
        .collect();
    used.insert(generated_id.to_owned());
    for node_id in reachable {
        let Some(old_id) = compiled_map
            .and_then(|map| map.get(node_id))
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let stable = if let Some(stable) = bridge.child_layers.get(node_id) {
            stable.clone()
        } else if let Some(stable) = prior_source_layers.get(node_id) {
            stable.clone()
        } else {
            let mut serial = 1u64;
            loop {
                let candidate = format!("solid-{serial}");
                if used.insert(candidate.clone()) {
                    break candidate;
                }
                serial += 1;
            }
        };
        remap.insert(old_id.to_owned(), stable.clone());
        child_layers.insert(node_id.clone(), stable);
    }
    for layer in &mut composition.layers {
        if let Some(stable) = remap.get(&layer.id) {
            layer.id = stable.clone();
        }
    }
    for id in &mut composition.layer_order {
        if let Some(stable) = remap.get(id) {
            *id = stable.clone();
        }
    }
    for node in &mut child_graph.nodes {
        if let Some(layer) = node.layer.as_mut() {
            if let Some(stable) = remap.get(layer) {
                *layer = stable.clone();
            }
        }
        for binding in &mut node.layer_inputs {
            if let Some(stable) = remap.get(&binding.layer_id) {
                binding.layer_id = stable.clone();
            }
        }
    }
    let stable_effects: BTreeMap<_, _> = prior_effects
        .into_iter()
        .filter_map(|(node_id, effects)| {
            child_layers
                .get(&node_id)
                .map(|layer_id| (layer_id.clone(), effects))
        })
        .collect();
    for layer in &mut composition.layers {
        if let Some(effects) = stable_effects.get(&layer.id) {
            layer.effects = effects.clone();
        }
    }
    Ok((composition, child_graph, child_layers))
}

/// Materialize one Image connection from a workflow into a canonical timeline
/// layer on a bound Composition Input. Replacing a connection on the same
/// socket preserves the connection, child-composition and timeline-layer IDs.
pub fn connect_timeline_input(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    input: usize,
    source_node: &str,
    source_port: &str,
) -> WResult<Document> {
    if input >= 8 || !matches!(source_port, "Layer" | "Image" | "Geometry" | "Light" | "Light Collection" | "Object Collection" | "Geometry Collection") {
        return Err("Composition Layers accepts up to eight layer-compatible sources".into());
    }
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let wi = book
        .workflows
        .iter()
        .position(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let workflow = &mut book.workflows[wi];
    let target_index = workflow
        .nodes
        .iter()
        .position(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let target_composition = workflow.nodes[target_index]
        .item
        .clone()
        .ok_or("Bind the Composition Input to a composition first")?;
    if !doc
        .compositions
        .iter()
        .any(|composition| composition.id == target_composition)
    {
        return Err("Bound composition no longer exists".into());
    }
    let source_index = workflow
        .nodes
        .iter()
        .position(|node| node.id == source_node)
        .ok_or("Source node missing")?;
    if !source_has_port(&workflow.nodes[source_index], source_port) {
        return Err("Source output socket does not exist".into());
    }
    if source_port=="Geometry" && (workflow.nodes[source_index].primitive_source.is_none()||workflow.nodes[source_index].muted){
        return Err("Connect an unmuted graph-owned 3D Primitive Geometry; other Geometry producers use a live 3D Output".into());
    }
    let native_light=matches!(source_port,"Light"|"Light Collection");
    let native_spatial=crate::mograph_spatial_publication::is_port(source_port);
    let reachable=if native_spatial{BTreeSet::new()}else if native_light{
        crate::light_graph::members(workflow,source_node)?;
        reachable_nodes(workflow,source_node)?
    }else{validate_timeline_source(doc,workflow,source_node)?};
    let mut bridges = timeline_bridges(doc)?;
    if bridges.version != 1 {
        return Err("Unsupported timeline bridge version".into());
    }
    let old_link = workflow.nodes[target_index]
        .timeline_inputs
        .get(input)
        .and_then(Option::as_ref)
        .cloned();
    let existing_index = bridges.bridges.iter().position(|bridge| {
        bridge.workflow_id == workflow_id
            && bridge.target_node == target_node
            && bridge.input == input
    });
    let connection_id = if let Some(link) = &old_link {
        if let Some(index) = existing_index {
            if bridges.bridges[index].connection_id != link.connection_id {
                return Err("Timeline socket bridge identity is inconsistent".into());
            }
        }
        link.connection_id.clone()
    } else {
        if existing_index.is_some() {
            return Err("Timeline bridge exists without its workflow socket".into());
        }
        let mut n = 1usize;
        while bridges
            .bridges
            .iter()
            .any(|bridge| bridge.connection_id == format!("timeline-bridge-{n}"))
        {
            n += 1;
        }
        format!("timeline-bridge-{n}")
    };
    let prior = existing_index.map(|index| bridges.bridges[index].clone());
    if prior
        .as_ref()
        .is_some_and(|bridge| bridge.target_composition != target_composition)
    {
        return Err("Disconnect this timeline layer before rebinding its Composition Input".into());
    }
    if workflow.nodes[target_index].timeline_inputs.len() <= input {
        workflow.nodes[target_index]
            .timeline_inputs
            .resize(input + 1, None);
    }
    workflow.nodes[target_index].timeline_inputs[input] = Some(TimelineLink {
        connection_id: connection_id.clone(),
        node: source_node.into(),
        port: source_port.into(),
    });
    if source_port=="Geometry"{
        let source=workflow.nodes[source_index].clone();
        let asset=source.item.clone().ok_or("Missing graph-owned native Primitive")?;
        if prior.as_ref().is_some_and(|b|b.native_asset.as_ref()!=Some(&asset)){
            return Err("Disconnect the existing timeline socket before attaching native Geometry".into());
        }
        let target=doc.compositions.iter().find(|c|c.id==target_composition).unwrap();
        // Native shared-scene lighting must not be flattened by a separate
        // explicit image-composition graph. Fail closed on that legacy route.
        if graph::get_for_composition(doc,&target_composition).is_some_and(|g|g.enabled){
            return Err("Native Primitive attachment requires the ordinary Timeline compositor, not an enabled Image composition graph".into());
        }
        let layer_id=if let Some(prior)=&prior{
            prior.layer_id.clone()
        }else if let Some(id)=crate::mograph_instance_source::adopt_hidden_primitive_target(&mut next,workflow_id,source_node,&target_composition)?{
            id
        }else{
            if target.layers.iter().any(|layer|layer.source.as_deref()==Some(asset.as_str())){
                return Err("This Primitive already has a native layer in the composition; use its existing Object Layer".into());
            }
            let active=next.active_composition.clone();
            next.active_composition=Some(target_composition.clone());
            let id=add_bound_layer(&mut next,&source,&asset)?;
            next.active_composition=active;
            id
        };
        let record=TimelineBridge{
            connection_id,workflow_id:workflow_id.into(),target_node:target_node.into(),input,target_composition,
            source_node:source_node.into(),source_port:source_port.into(),generated_composition:String::new(),
            layer_id,native_asset:Some(asset),native_lights:vec![],native_spatial_members:vec![],instance_composition:None,instance_layer:None,
            source_fingerprint:timeline_source_fingerprint(&next,workflow,source_node)?,child_layers:Default::default(),
        };
        if let Some(index)=existing_index{bridges.bridges[index]=record;}else{bridges.bridges.push(record);}
        // Install native attachment provenance before sync_targets, which
        // otherwise observes neither the hidden nor the newly visible owner.
        store_timeline_bridges(&mut next,&bridges)?;
        store_raw(&mut next,&book)?;
        crate::project_folders::organize_workflow_items(doc,&mut next)?;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    if prior.as_ref().is_some_and(|b|b.native_asset.is_some()){
        return Err("Disconnect the native Geometry attachment before replacing it with Layer or Image".into());
    }
    if native_light{
        if prior.as_ref().is_some_and(|b|b.native_lights.is_empty()){
            return Err("Disconnect existing timeline socket before publishing native Lights".into());
        }
        if graph::get_for_composition(doc,&target_composition).is_some_and(|g|g.enabled){
            return Err("Native Light Collection requires ordinary Timeline compositor, not an enabled Image graph".into());
        }
        let desired=crate::light_graph::members(workflow,source_node)?;
        if bridges.bridges.iter().filter(|b|b.connection_id!=connection_id&&b.workflow_id==workflow_id).any(|b|
            b.native_lights.iter().any(|row|desired.iter().any(|m|m.node==row.node))){
            return Err("One Light node may have only one native Composition attachment; use a different source for another light".into());
        }
        let previous=prior.as_ref().map(|b|b.native_lights.as_slice()).unwrap_or(&[]);
        let members=crate::light_graph::publish(&mut next,workflow,source_node,&target_composition,previous)?;
        let record=TimelineBridge{
            connection_id,workflow_id:workflow_id.into(),target_node:target_node.into(),input,target_composition,
            source_node:source_node.into(),source_port:source_port.into(),generated_composition:String::new(),
            layer_id:members[0].layer.clone(),native_asset:None,native_lights:members,native_spatial_members:vec![],instance_composition:None,instance_layer:None,
            source_fingerprint:timeline_source_fingerprint(&next,workflow,source_node)?,child_layers:Default::default(),
        };
        if let Some(index)=existing_index{bridges.bridges[index]=record;}else{bridges.bridges.push(record);}
        store_raw(&mut next,&book)?;
        store_timeline_bridges(&mut next,&bridges)?;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    if native_spatial {
        if prior.as_ref().is_some_and(|b|b.native_spatial_members.is_empty()){return Err("Disconnect the existing timeline socket before attaching a native Collection".into());}
        let t=Time{num:0,den:1};
        let prepared=crate::mograph_spatial_publication::prepare(&next,workflow,source_node,source_port,&target_composition,t)?;
        if bridges.bridges.iter().filter(|b|b.connection_id!=connection_id).any(|b|prepared.members.iter().any(|m|m.layer==b.layer_id||b.native_lights.iter().any(|light|light.layer==m.layer)||b.native_spatial_members.iter().any(|old|old.layer==m.layer))){
            return Err("A native member can have only one Composition Collection attachment".into());
        }
        let record=TimelineBridge{
            connection_id,workflow_id:workflow_id.into(),target_node:target_node.into(),input,target_composition,
            source_node:source_node.into(),source_port:source_port.into(),generated_composition:String::new(),
            layer_id:prepared.members[0].layer.clone(),native_asset:None,native_lights:vec![],native_spatial_members:prepared.members,instance_composition:None,instance_layer:None,
            source_fingerprint:timeline_source_fingerprint(&next,workflow,source_node)?,child_layers:Default::default(),
        };
        if let Some(index)=existing_index{bridges.bridges[index]=record}else{bridges.bridges.push(record)}
        store_raw(&mut next,&book)?;
        store_timeline_bridges(&mut next,&bridges)?;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    if prior.as_ref().is_some_and(|b|!b.native_lights.is_empty()){
        return Err("Disconnect native Lights before replacing them with Image or Layer".into());
    }
    if prior.as_ref().is_some_and(|b|!b.native_spatial_members.is_empty()){return Err("Disconnect native Collection before replacing its socket".into());}
    let target = doc
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .unwrap();
    let settings = (
        target.width,
        target.height,
        target.fps,
        target.duration,
        target.working_space.clone(),
        target.coverage.clone(),
    );
    let target_graph = graph::get_for_composition(doc, &target_composition).unwrap_or_default();
    let stack_id = stack_for_timeline_input(&target_graph)?;

    let mut branch = Workflow {
        id: workflow.id.clone(),
        name: workflow.name.clone(),
        width: settings.0,
        height: settings.1,
        texture_resolution: None,
        fps: ((settings.2.num as f64 / settings.2.den as f64).round() as u32).clamp(1, 240),
        frames: ((settings.3.num as f64 / settings.3.den as f64)
            * ((settings.2.num as f64 / settings.2.den as f64).round()))
        .ceil()
        .clamp(1., 216000.) as u32,
        nodes: workflow
            .nodes
            .iter()
            .filter(|node| reachable.contains(&node.id))
            .cloned()
            .collect(),
    };
    for node in &mut branch.nodes {
        node.timeline_inputs.clear();
    }
    let mut sink = new_node(&branch, "render_output");
    sink.id = unique_workflow_node_id(&branch, &format!("bridge-output-{}", connection_id));
    sink.inputs = vec![Some(Link {
        node: source_node.into(),
        // A project object exposes its comp-instance as Layer, while the
        // temporary render sink consumes the source's pixels as Image.
        port: if source_port == "Layer" {
            "Layer"
        } else {
            source_port
        }
        .into(),
    })];
    let sink_id = sink.id.clone();
    branch.nodes.push(sink);
    // The ordinary workflow compiler validates its output document. A bridge
    // being refreshed must not carry the prior bridge ledger into this
    // temporary, timeline-link-free compilation document.
    let mut build_doc = doc.clone();
    build_doc.extensions.remove(TIMELINE_BRIDGES_EXT);
    build_doc
        .required_features
        .retain(|feature| feature != TIMELINE_BRIDGES_FEATURE&&feature!=crate::mograph_spatial_publication::FEATURE);
    // The temporary compiler retains unrelated workflows for material
    // dependencies. Their authored Timeline links must not outlive the
    // deliberately removed bridge ledger in this disposable document.
    let mut temporary_book = read(&build_doc)?;
    for workflow in &mut temporary_book.workflows {
        for node in &mut workflow.nodes {
            node.timeline_inputs.clear();
        }
    }
    build_doc.extensions.insert(EXT.into(), serde_json::to_value(&temporary_book).map_err(|e| e.to_string())?);
    let (built, compiled_id) = build(&build_doc, &branch, &sink_id)?;
    let temporary = TimelineBridge {
        native_spatial_members: vec![],
        connection_id: connection_id.clone(),
        workflow_id: workflow_id.into(),
        target_node: target_node.into(),
        input,
        target_composition: target_composition.clone(),
        source_node: source_node.into(),
        source_port: source_port.into(),
        generated_composition: prior
            .as_ref()
            .map(|bridge| bridge.generated_composition.clone())
            .unwrap_or_default(),
        layer_id: prior
            .as_ref()
            .map(|bridge| bridge.layer_id.clone())
            .unwrap_or_default(),
        native_asset: None,
        native_lights:vec![],
        instance_composition: prior
            .as_ref()
            .and_then(|bridge| bridge.instance_composition.clone()),
        instance_layer: prior
            .as_ref()
            .and_then(|bridge| bridge.instance_layer.clone()),
        source_fingerprint: prior
            .as_ref()
            .map(|bridge| bridge.source_fingerprint.clone())
            .unwrap_or_default(),
        child_layers: prior
            .as_ref()
            .map(|bridge| bridge.child_layers.clone())
            .unwrap_or_default(),
    };
    let (mut generated, child_graph, child_layers) =
        stable_child_layers(doc, &built, &compiled_id, &temporary, &reachable)?;
    // Workflow sources such as Pre-comp create project compositions of their
    // own. The bridge stores the compiled output composition separately, so
    // retain any newly materialized nested compositions it references too.
    let nested_compositions: Vec<_> = built
        .compositions
        .iter()
        .filter(|composition| {
            composition.id != compiled_id
                && !next
                    .compositions
                    .iter()
                    .any(|existing| existing.id == composition.id)
        })
        .cloned()
        .collect();
    next.compositions.extend(nested_compositions);
    for feature in &built.required_features {
        editor::feature(&mut next, feature);
    }
    generated.id = if let Some(prior) = &prior {
        prior.generated_composition.clone()
    } else {
        compiled_id.clone()
    };
    generated.width = settings.0;
    generated.height = settings.1;
    generated.fps = settings.2;
    generated.duration = settings.3;
    generated.working_space = settings.4;
    generated.coverage = settings.5;
    if generated
        .layers
        .iter()
        .any(|layer| !layer.transform.is_default())
    {
        // The temporary workflow build owns its own feature list; this bridge
        // copies only its generated composition into the live project. Admit
        // the transform feature on the destination before validating it.
        editor::feature(&mut next, "transform-2d.v1");
    }
    let generated_id = generated.id.clone();
    if let Some(index) = next
        .compositions
        .iter()
        .position(|composition| composition.id == generated_id)
    {
        next.compositions[index] = generated;
    } else {
        next.compositions.push(generated);
    }
    if child_graph.nodes.is_empty() {
        next.extensions
            .get_mut(graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
            .map(|graphs| graphs.remove(&compiled_id));
    } else {
        graph::store_for_composition(&mut next, &generated_id, &child_graph);
        if compiled_id != generated_id {
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(&compiled_id);
            }
        }
    }
    let source_node_id = source_node.to_string();
    let source_node = &workflow.nodes[source_index];
    let effective_output=effective_link(workflow,&Link{node:source_node.id.clone(),port:source_port.into()})?;
    let source_node=workflow.nodes.iter().find(|n|n.id==effective_output.node).ok_or("Missing effective output")?;
    let wants_instance_wrapper = graph_output_instance_kind(&source_node.kind)
        && source_node.instance != Instance::default();
    let old_instance_composition = prior
        .as_ref()
        .and_then(|bridge| bridge.instance_composition.clone());
    let (instance_composition, instance_layer) = update_timeline_instance_wrapper(
        &mut next,
        &generated_id,
        source_node,
        prior.as_ref(),
        wants_instance_wrapper,
    )?;
    let render_source = instance_composition.as_deref().unwrap_or(&generated_id);
    let layer_id = if let Some(prior) = &prior {
        prior.layer_id.clone()
    } else {
        let active = next.active_composition.clone();
        next.active_composition = Some(target_composition.clone());
        let (layer_id, Command::ReplaceDocument { document }) =
            editor::centered_instance(&next, &generated_id).map_err(|error| error.to_string())?
        else {
            return Err("Could not create timeline instance".into());
        };
        next = document;
        next.active_composition = active;
        if let Some(layer) = next
            .compositions
            .iter_mut()
            .find(|composition| composition.id == target_composition)
            .and_then(|composition| {
                composition
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
            })
        {
            layer.name = workflow.nodes[source_index].name.clone();
            layer.source = Some(render_source.to_string());
        }
        if let Some(stack_id) = stack_id {
            let mut target_graph =
                graph::get_for_composition(&next, &target_composition).unwrap_or_default();
            let mut input_node = graph::new_node(&target_graph, "layer_input");
            let mut suffix = 1usize;
            loop {
                let candidate = format!("timeline-input-{}-{suffix}", connection_id);
                if target_graph.nodes.iter().all(|node| node.id != candidate) {
                    input_node.id = candidate;
                    break;
                }
                suffix += 1;
            }
            input_node.layer = Some(layer_id.clone());
            let input_node_id = input_node.id.clone();
            target_graph.nodes.push(input_node);
            let stack = target_graph
                .nodes
                .iter_mut()
                .find(|node| node.id == stack_id)
                .ok_or("Timeline Stack missing")?;
            stack.layer_inputs.push(graph::LayerInputBinding {
                layer_id: layer_id.clone(),
                node_id: input_node_id,
            });
            graph::store_for_composition(&mut next, &target_composition, &target_graph);
        }
        layer_id
    };
    if let Some(layer) = next
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .and_then(|composition| {
            composition
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
        })
    {
        // Only the source edge is bridge-owned. Position, transform, opacity,
        // timing, masks, effects, and all other user row edits remain intact.
        layer.source = Some(render_source.to_string());
    } else {
        return Err("Timeline bridge layer disappeared during update".into());
    }
    if let Some(old_wrapper) = old_instance_composition.as_deref() {
        if instance_composition.as_deref() != Some(old_wrapper)
            && !composition_is_referenced(&next, old_wrapper, Some(&connection_id))?
        {
            next.compositions
                .retain(|composition| composition.id != old_wrapper);
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(old_wrapper);
            }
        }
    }
    editor::feature(&mut next, "composition-instances.v1");
    let record = TimelineBridge {
        native_spatial_members: vec![],
        connection_id,
        workflow_id: workflow_id.into(),
        target_node: target_node.into(),
        input,
        target_composition,
        source_node: source_node_id.clone(),
        source_port: source_port.into(),
        generated_composition: generated_id,
        layer_id,
        native_asset: None,
        native_lights:vec![],
        instance_composition,
        instance_layer,
        source_fingerprint: timeline_source_fingerprint(&next, workflow, &source_node_id)?,
        child_layers,
    };
    if let Some(index) = existing_index {
        bridges.bridges[index] = record;
    } else {
        bridges.bridges.push(record);
    }
    store_raw(&mut next, &book)?;
    store_timeline_bridges(&mut next, &bridges)?;
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

fn graph_output_instance_kind(kind: &str) -> bool {
    matches!(
        kind,
        "effect" | "composite" | "matte" | "canvas" | "layer_stack"
    )
}

fn update_timeline_instance_wrapper(
    doc: &mut Document,
    generated_id: &str,
    source: &Node,
    prior: Option<&TimelineBridge>,
    wanted: bool,
) -> WResult<(Option<String>, Option<String>)> {
    let prior_ids = prior.and_then(|bridge| {
        bridge
            .instance_composition
            .as_deref()
            .zip(bridge.instance_layer.as_deref())
    });
    if let Some(bridge) = prior {
        if bridge.instance_composition.is_some() != bridge.instance_layer.is_some() {
            return Err("Timeline instance wrapper identity is incomplete".into());
        }
    }
    if !wanted {
        return Ok((None, None));
    }

    let base = doc
        .compositions
        .iter()
        .find(|composition| composition.id == generated_id)
        .cloned()
        .ok_or("Generated timeline composition missing")?;
    let (wrapper_id, inner_layer_id) = if let Some((wrapper_id, layer_id)) = prior_ids {
        (wrapper_id.to_string(), layer_id.to_string())
    } else {
        let wrapper_id = editor::unique_layer_id(doc);
        let mut wrapper = base.clone();
        wrapper.id = wrapper_id.clone();
        wrapper.name = format!("{} · Instance", source.name);
        wrapper.layers.clear();
        wrapper.layer_order.clear();
        doc.compositions.push(wrapper);
        let previous_active = doc.active_composition.clone();
        doc.active_composition = Some(wrapper_id.clone());
        let created = editor::instance(doc, generated_id).map_err(|error| error.to_string());
        let (inner_layer_id, Command::ReplaceDocument { document }) = created? else {
            return Err("Could not create graph-output instance wrapper".into());
        };
        *doc = document;
        doc.active_composition = previous_active;
        (wrapper_id, inner_layer_id)
    };

    let wrapper = doc
        .compositions
        .iter_mut()
        .find(|composition| composition.id == wrapper_id)
        .ok_or("Timeline instance wrapper composition missing")?;
    wrapper.name = format!("{} · Instance", source.name);
    wrapper.width = base.width;
    wrapper.height = base.height;
    wrapper.fps = base.fps;
    wrapper.duration = base.duration;
    wrapper.working_space = base.working_space;
    wrapper.coverage = base.coverage;
    let wrapper_size = [wrapper.width as f64, wrapper.height as f64];
    let inner = wrapper
        .layers
        .iter_mut()
        .find(|layer| layer.id == inner_layer_id)
        .ok_or("Timeline instance wrapper layer missing")?;
    inner.source = Some(generated_id.to_string());
    inner.position = [
        (wrapper_size[0] - base.width as f64) / 2. + source.instance.offset[0],
        (wrapper_size[1] - base.height as f64) / 2. + source.instance.offset[1],
    ];
    inner.transform = source.instance.transform.clone();
    inner.opacity = source.instance.opacity;
    editor::feature(doc, "composition-instances.v1");
    if !source.instance.transform.is_default() {
        editor::feature(doc, "transform-2d.v1");
    }
    Ok((Some(wrapper_id), Some(inner_layer_id)))
}

fn composition_is_referenced(
    doc: &Document,
    id: &str,
    replaced_connection: Option<&str>,
) -> WResult<bool> {
    Ok(doc.active_composition.as_deref() == Some(id)
        || doc
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .any(|layer| layer.source.as_deref() == Some(id))
        || read(doc)?
            .workflows
            .iter()
            .flat_map(|workflow| &workflow.nodes)
            .any(|node| node.item.as_deref() == Some(id))
        || timeline_bridges(doc)?.bridges.iter().any(|bridge| {
            Some(bridge.connection_id.as_str()) != replaced_connection
                && (bridge.generated_composition == id
                    || bridge.instance_composition.as_deref() == Some(id))
        }))
}

/// Remove a linked timeline layer and its workflow edge as one document edit.
pub fn disconnect_timeline_input(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    input: usize,
) -> WResult<Document> {
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let workflow = book
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let node = workflow
        .nodes
        .iter_mut()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let link = node
        .timeline_inputs
        .get_mut(input)
        .and_then(Option::take)
        .ok_or("Timeline socket is not connected")?;
    let mut bridges = timeline_bridges(doc)?;
    let index = bridges
        .bridges
        .iter()
        .position(|bridge| bridge.connection_id == link.connection_id)
        .ok_or("Timeline bridge record missing")?;
    let bridge = bridges.bridges.remove(index);
    if !bridge.native_lights.is_empty(){
        for row in &bridge.native_lights{crate::light_graph::retire(&mut next,workflow,&bridge.target_composition,row)?;}
        store_raw(&mut next,&book)?;
        store_timeline_bridges(&mut next,&bridges)?;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    if !bridge.native_spatial_members.is_empty(){
        // Existing native layers, local keys, assets and order are not ours to remove.
        store_raw(&mut next,&book)?;
        store_timeline_bridges(&mut next,&bridges)?;
        next.validate().map_err(|e|e.to_string())?;
        return Ok(next);
    }
    // A generated bridge output can be selected in the Composition viewer.
    // That editor selection is not an independent project owner: once the
    // connection is removed, return the viewer to its Composition Input.
    if next.active_composition.as_deref() == Some(bridge.generated_composition.as_str())
        || bridge
            .instance_composition
            .as_deref()
            .is_some_and(|id| next.active_composition.as_deref() == Some(id))
    {
        next.active_composition = Some(bridge.target_composition.clone());
    }
    let parenting = crate::parenting::active(doc)
        && (crate::parenting::link(doc, &bridge.layer_id).is_some()
            || doc
                .compositions
                .iter()
                .find(|composition| composition.id == bridge.target_composition)
                .is_some_and(|composition| {
                    composition.layers.iter().any(|layer| {
                        crate::parenting::link(doc, &layer.id)
                            .and_then(|link| link.parent)
                            .as_deref()
                            == Some(bridge.layer_id.as_str())
                    })
                }));
    if parenting {
        return Err(
            "Detach parenting relationships before disconnecting this timeline layer".into(),
        );
    }
    let demoted=if let Some(asset)=bridge.native_asset.as_deref(){
        crate::mograph_instance_source::demote_attached_primitive_target(&mut next,&bridge.workflow_id,&bridge.source_node,&bridge.target_composition,asset,&bridge.layer_id)?
    }else{false};
    if !demoted{
        if let Some(composition) = next
            .compositions
            .iter_mut()
            .find(|composition| composition.id == bridge.target_composition)
        {
            composition.layers.retain(|layer| layer.id != bridge.layer_id);
            composition.layer_order.retain(|id| id != &bridge.layer_id);
        }
    }
    if let Some(instance_composition) = bridge.instance_composition.as_deref() {
        if !composition_is_referenced(&next, instance_composition, Some(&bridge.connection_id))? {
            next.compositions
                .retain(|composition| composition.id != instance_composition);
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(instance_composition);
            }
        }
    }
    if bridge.native_asset.is_some(){crate::lighting::prune(&mut next);}
    let still_referenced = next
        .compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .any(|layer| layer.source.as_deref() == Some(bridge.generated_composition.as_str()))
        || next.active_composition.as_deref() == Some(bridge.generated_composition.as_str())
        || read(&next)?
            .workflows
            .iter()
            .flat_map(|workflow| &workflow.nodes)
            .any(|node| node.item.as_deref() == Some(bridge.generated_composition.as_str()));
    if bridge.native_asset.is_none() && !still_referenced {
        next.compositions
            .retain(|composition| composition.id != bridge.generated_composition);
        if let Some(graphs) = next
            .extensions
            .get_mut(graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
        {
            graphs.remove(&bridge.generated_composition);
        }
    }
    if let Some(target_graph) = graph::get_for_composition(&next, &bridge.target_composition) {
        let mut target_graph = target_graph;
        let input_ids: BTreeSet<String> = target_graph
            .nodes
            .iter()
            .filter(|node| {
                node.kind == "layer_input"
                    && node.layer.as_deref() == Some(bridge.layer_id.as_str())
            })
            .map(|node| node.id.clone())
            .collect();
        target_graph
            .nodes
            .retain(|node| !input_ids.contains(&node.id));
        for node in &mut target_graph.nodes {
            node.layer_inputs
                .retain(|binding| binding.layer_id != bridge.layer_id);
        }
        graph::store_for_composition(&mut next, &bridge.target_composition, &target_graph);
    }
    if bridge.native_asset.is_some(){
        // Hidden Surface ownership now replaces this native bridge; publish
        // the removal before target reconciliation, all on this clone.
        store_timeline_bridges(&mut next,&bridges)?;
        store_raw(&mut next,&book)?;
    }else{
        store_raw(&mut next,&book)?;
        store_timeline_bridges(&mut next,&bridges)?;
    }
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Convert one persisted legacy Composition Input overlay into a canonical
/// editable timeline instance without changing the saved workflow on failure.
pub fn convert_overlay_to_timeline(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    overlay_input: usize,
    timeline_input: usize,
) -> WResult<Document> {
    let book = read(doc)?;
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let target = workflow
        .nodes
        .iter()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let link = target
        .inputs
        .get(overlay_input)
        .and_then(Option::as_ref)
        .ok_or("Legacy overlay input is not connected")?
        .clone();
    let mut next = connect_timeline_input(
        doc,
        workflow_id,
        target_node,
        timeline_input,
        &link.node,
        &link.port,
    )?;
    let mut updated = read(&next)?;
    let target = updated
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .and_then(|workflow| {
            workflow
                .nodes
                .iter_mut()
                .find(|node| node.id == target_node)
        })
        .ok_or("Composition Input missing")?;
    let overlay = target
        .inputs
        .get_mut(overlay_input)
        .ok_or("Legacy overlay input is missing")?;
    if overlay.as_ref() != Some(&link) {
        return Err("Legacy overlay changed during conversion".into());
    }
    *overlay = None;
    store(&mut next, &updated)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Remove a canonical parent layer and its workflow socket together when it
/// is owned by a timeline bridge. Ordinary duplicated layers are left alone.
pub fn remove_timeline_layer(
    doc: &Document,
    target_composition: &str,
    layer_id: &str,
) -> WResult<Document> {
    let bridges = timeline_bridges(doc)?;
    if bridges.bridges.iter().any(|b|b.target_composition==target_composition&&b.native_lights.iter().any(|m|m.layer==layer_id)){
        return Err("Disconnect the Light Collection cable to remove its native members; edit individual membership in the graph".into());
    }
    if bridges.bridges.iter().any(|b|b.target_composition==target_composition&&b.native_spatial_members.iter().any(|m|m.layer==layer_id)){
        return Err("Detach the native Collection or remove its membership before deleting this layer".into());
    }
    let Some(bridge) = bridges.bridges.iter().find(|bridge| {
        bridge.target_composition == target_composition && bridge.layer_id == layer_id
    }) else {
        return Ok(doc.clone());
    };
    disconnect_timeline_input(doc, &bridge.workflow_id, &bridge.target_node, bridge.input)
}

/// Delete one workflow node and atomically clear bridges it owns. Connections
/// from the deleted node are disconnected, leaving downstream sockets empty.
pub fn remove_workflow_node(doc: &Document, workflow_id: &str, node_id: &str) -> WResult<Document> {
    let mut next = doc.clone();
    let bridge_book = timeline_bridges(doc)?;
    let workflow_book = read(doc)?;
    let owned: Vec<(String, usize)> = bridge_book
        .bridges
        .into_iter()
        .filter_map(|bridge| {
            if bridge.workflow_id != workflow_id {
                return None;
            }
            let affects_bridge = bridge.target_node == node_id
                || workflow_book
                    .workflows
                    .iter()
                    .find(|workflow| workflow.id == workflow_id)
                    .is_some_and(|workflow| {
                        workflow_upstream_nodes(workflow, &bridge.source_node).contains(node_id)
                    });
            affects_bridge.then_some((bridge.target_node, bridge.input))
        })
        .collect();
    for (target, input) in owned {
        next = disconnect_timeline_input(&next, workflow_id, &target, input)?;
    }
    // A graph material node owns one visible library identity. Deleting
    // that node explicitly retires all linked bindings before validation.
    next=crate::text3d::materials::delete_graph_bindings(&next,workflow_id,node_id).map_err(|e|e.to_string())?;
    let mut book = read(&next)?;
    let workflow = book
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    if !workflow.nodes.iter().any(|node| node.id == node_id) {
        return Err("Node missing".into());
    }
    workflow.nodes.retain(|node| node.id != node_id);
    for node in &mut workflow.nodes {
        for input in &mut node.inputs {
            if input.as_ref().is_some_and(|link| link.node == node_id) {
                *input = None;
            }
        }
        for input in &mut node.timeline_inputs {
            if input.as_ref().is_some_and(|link| link.node == node_id) {
                *input = None;
            }
        }
    }
    store_raw(&mut next, &book)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Reorder Composition Input socket values to match the canonical timeline
/// order for bridge-owned rows. Only occupied bridge sockets are permuted;
/// empty sockets and ordinary, unlinked timeline rows keep their positions.
/// Connection IDs and generated layer identities remain unchanged.
pub fn sync_timeline_input_order(doc: &Document, target_composition: &str) -> WResult<Document> {
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let mut bridges = timeline_bridges(doc)?;
    let order: BTreeMap<_, _> = doc
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .ok_or("Target composition missing")?
        .layer_order
        .iter()
        .enumerate()
        .map(|(index, layer_id)| (layer_id.clone(), index))
        .collect();

    let mut by_target = BTreeMap::<(String, String), Vec<usize>>::new();
    for (index, bridge) in bridges.bridges.iter().enumerate() {
        if bridge.target_composition == target_composition {
            by_target
                .entry((bridge.workflow_id.clone(), bridge.target_node.clone()))
                .or_default()
                .push(index);
        }
    }
    for ((workflow_id, target_node), bridge_indexes) in by_target {
        let workflow = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == workflow_id)
            .ok_or("Bridge workflow missing")?;
        let node = workflow
            .nodes
            .iter_mut()
            .find(|node| node.id == target_node && node.kind == "composition")
            .ok_or("Bridge Composition Input missing")?;
        let mut slots: Vec<_> = bridge_indexes
            .iter()
            .map(|index| bridges.bridges[*index].input)
            .collect();
        slots.sort_unstable();
        let mut links: Vec<_> = bridge_indexes
            .iter()
            .map(|index| {
                let bridge = &bridges.bridges[*index];
                let link = node
                    .timeline_inputs
                    .get(bridge.input)
                    .and_then(Option::as_ref)
                    .ok_or("Bridge socket link missing")?;
                if link.connection_id != bridge.connection_id {
                    return Err("Bridge socket identity mismatch".into());
                }
                Ok((
                    order.get(&bridge.layer_id).copied().unwrap_or(usize::MAX),
                    link.clone(),
                    *index,
                ))
            })
            .collect::<WResult<_>>()?;
        links.sort_by_key(|(rank, _, _)| *rank);
        for (slot, (_, link, bridge_index)) in slots.into_iter().zip(links) {
            if node.timeline_inputs.len() <= slot {
                node.timeline_inputs.resize(slot + 1, None);
            }
            node.timeline_inputs[slot] = Some(link);
            bridges.bridges[bridge_index].input = slot;
        }
    }
    store_raw(&mut next, &book)?;
    store_timeline_bridges(&mut next, &bridges)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Swap two rows in a Composition Input's visible canonical stack. Rows can be
/// either bridge-owned connected layers or existing layers in the bound
/// composition. Connected socket identities follow their layer IDs afterward.
pub fn reorder_composition_rows(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    from: usize,
    to: usize,
) -> WResult<Document> {
    if from == to {
        return Ok(doc.clone());
    }
    let book = read(doc)?;
    let node = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .and_then(|workflow| {
            workflow
                .nodes
                .iter()
                .find(|node| node.id == target_node && node.kind == "composition")
        })
        .ok_or("Composition Input missing")?;
    let composition_id = node.item.as_deref().ok_or("Bind a composition first")?;
    let mut reordered = doc.clone();
    let composition = reordered
        .compositions
        .iter_mut()
        .find(|composition| composition.id == composition_id)
        .ok_or("Bound composition missing")?;
    if from >= composition.layer_order.len() || to >= composition.layer_order.len() {
        return Err("Composition stack row is out of range".into());
    }
    let moved = composition.layer_order.remove(from);
    composition.layer_order.insert(to, moved);
    sync_timeline_input_order(&reordered, composition_id)
}

/// Swap two connected Composition Input sockets and their canonical timeline
/// rows. Retained for callers that address the older socket-index interface.
pub fn reorder_timeline_inputs(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    from: usize,
    to: usize,
) -> WResult<Document> {
    if from == to {
        return Ok(doc.clone());
    }
    let book = read(doc)?;
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let node = workflow
        .nodes
        .iter()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let first = node
        .timeline_inputs
        .get(from)
        .and_then(Option::as_ref)
        .ok_or("Source Layers socket is not connected")?;
    let second = node
        .timeline_inputs
        .get(to)
        .and_then(Option::as_ref)
        .ok_or("Destination Layers socket is not connected")?;
    let bridges = timeline_bridges(doc)?;
    let layer_for = |connection_id: &str| {
        bridges
            .bridges
            .iter()
            .find(|bridge| bridge.connection_id == connection_id)
            .map(|bridge| (bridge.target_composition.clone(), bridge.layer_id.clone()))
            .ok_or_else(|| "Timeline bridge record missing".to_string())
    };
    let (target_composition, first_layer) = layer_for(&first.connection_id)?;
    let (second_composition, second_layer) = layer_for(&second.connection_id)?;
    if target_composition != second_composition {
        return Err("Connected sockets target different compositions".into());
    }
    let mut reordered = doc.clone();
    let composition = reordered
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .ok_or("Target composition missing")?;
    let first_position = composition
        .layer_order
        .iter()
        .position(|layer_id| layer_id == &first_layer)
        .ok_or("First linked timeline row is missing")?;
    let second_position = composition
        .layer_order
        .iter()
        .position(|layer_id| layer_id == &second_layer)
        .ok_or("Second linked timeline row is missing")?;
    composition
        .layer_order
        .swap(first_position, second_position);
    sync_timeline_input_order(&reordered, &target_composition)
}

fn workflow_upstream_nodes(workflow: &Workflow, start: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![start.to_owned()];
    while let Some(id) = pending.pop() {
        if !found.insert(id.clone()) {
            continue;
        }
        if let Some(node) = workflow.nodes.iter().find(|node| node.id == id) {
            pending.extend(node.inputs.iter().flatten().map(|link| link.node.clone()));
            pending.extend(
                node.timeline_inputs
                    .iter()
                    .flatten()
                    .map(|link| link.node.clone()),
            );
        }
    }
    found
}
/// Persistent workflow-image residency is only admitted for source graphs
/// whose complete live dependencies are provably represented. More complex
/// graphs and external plugins still render correctly, without stale reuse.
// Stable source-context digest, memoized by exact value equality. The
// cache never assumes that a changed revision, camera or time is harmless:
// only viewport outside the proven reachable source comps and parenting links
// outside their complete layer sets are omitted.
type MaterialContextSnapshot=(Vec<String>,std::collections::BTreeMap<String,serde_json::Value>,[u8;32]);
thread_local! {
    static MATERIAL_CONTEXT: std::cell::RefCell<Option<MaterialContextSnapshot>>=const {std::cell::RefCell::new(None)};
}
fn material_branch_context_key(doc:&Document,comps:&BTreeSet<String>)->Option<[u8;32]> {
    if let Some(digest)=scoped_material_context(doc,comps){
        crate::profile_capture::count("3D scoped immutable source context hit",1);return Some(digest);
    }
    let _profile=crate::profile_capture::scope("3D / source context witness");
    use std::borrow::Cow;
    let source_layers: BTreeSet<&str>=doc.compositions.iter().filter(|c|comps.contains(&c.id))
        .flat_map(|c|c.layers.iter().map(|l|l.id.as_str())).collect();
    let mut extensions=std::collections::BTreeMap::<&str,Cow<'_,serde_json::Value>>::new();
    for (key,value) in &doc.extensions {
        match key.as_str(){
            // Exact effective node values witness owner overrides; static
            // source context is already certified to exclude 3D materials.
            crate::material_instance_variation::EXT=>continue,
            crate::scene_stage_cache::REQUEST if value.as_str()==Some(doc.composition().id.as_str())=>continue,
            "org.aetherflow.viewport-projection"=>{
                if value.get("composition").and_then(|v|v.as_str()).is_some_and(|id|!comps.contains(id)){continue;}
                extensions.insert(key,Cow::Borrowed(value));
            },
            crate::parenting::EXT=>{
                if let Some(links)=value.as_object(){
                    let filtered=links.iter().filter(|(id,_)|source_layers.contains(id.as_str()))
                        .map(|(id,value)|(id.clone(),value.clone())).collect::<serde_json::Map<_,_>>();
                    if !filtered.is_empty(){extensions.insert(key,Cow::Owned(serde_json::Value::Object(filtered)));}
                }else{return None;}
            },
            _=>{extensions.insert(key,Cow::Borrowed(value));},
        }
    }
    let features=doc.required_features.iter().filter(|f|!matches!(f.as_str(),
        "directional-diffuse-transport.v1"|"diffuse-gi-denoise.v1"|"diffuse-path-samples.v1")
        &&(f.as_str()!="layer-parenting.v1"||extensions.contains_key(crate::parenting::EXT)))
        .collect::<Vec<_>>();
    if let Some(digest)=MATERIAL_CONTEXT.with(|c|c.borrow().as_ref().filter(|(fs,es,_)|
        fs.len()==features.len()&&fs.iter().zip(&features).all(|(a,b)|a==*b)
        &&es.len()==extensions.len()&&extensions.iter().all(|(k,v)|es.get(*k)==Some(v.as_ref())))
        .map(|(_,_,digest)|*digest)){
        crate::profile_capture::count("3D exact material source context digest hit",1);
        note_scoped_material_context(doc,comps,digest);
        return Some(digest);
    }
    let bytes=serde_json::to_vec(&(&features,&extensions)).ok()?;
    let digest=crate::particle_bake::sha256(&bytes);
    if bytes.len()<=4*1024*1024{
        MATERIAL_CONTEXT.with(|c|*c.borrow_mut()=Some((features.into_iter().cloned().collect(),
            extensions.into_iter().map(|(k,v)|(k.to_owned(),v.into_owned())).collect(),digest)));
    }
    crate::profile_capture::count("3D exact material source context digest miss",1);
    note_scoped_material_context(doc,comps,digest);
    Some(digest)
}
/// Exact duplicate still source / native Texture Maps branch witness. The
/// ordinary fingerprint includes workflow/node IDs (necessary for arbitrary
/// graphs); a root still or exactly one stock Texture Maps node on that
/// still has no owner-dependent inputs, motion or expressions. Certify
/// against fresh native node templates, then normalize ONLY presentation
/// identities in a detached key copy. Keep asset ID, file identity,
/// dimensions, authored settings, port/role, sampled clock and registry in
/// the existing complete image-branch fingerprint. Never change evaluation.
pub(crate) fn equivalent_still_map_branch_key(
    doc:&Document,w:&Workflow,node:&str,port:&str,role:&str,time:Time,with_mips:bool,registry:u64
)->Option<Vec<u8>>{
    let request=scoped_branch_request(doc,w,node,port,role,time,with_mips,registry,true);
    if let Some(hit)=request.as_ref().and_then(|r|scoped_branch_get(doc,r)){return Some(hit);}
    if crate::project_color::active(doc){return None;}
    let last=w.nodes.iter().find(|n|n.id==node)?;
    let (source,map)=if last.kind=="texture_maps"{
        if !crate::texture_maps::PORTS.contains(&port)||last.inputs.len()!=1{return None;}
        let link=last.inputs[0].as_ref()?;
        if link.port!="Image"{return None;}
        (w.nodes.iter().find(|n|n.id==link.node)?,Some(last))
    }else if port=="Image"{(last,None)}else{return None;};
    if source.kind!="object"||source.mode!="projectSource"{return None;}
    let asset=doc.assets.iter().find(|a|source.item.as_deref()==Some(a.id.as_str())&&a.kind=="image")?;
    // New node defaults include all supported and reserved graph fields.
    // Equality rejects unfamiliar fields and any nondefault source transform,
    // binding, timing, effect, motion, mute, or graph-domain flags.
    let mut expected=new_node(w,"project_source");
    bind(doc,&mut expected,&asset.id).ok()?;
    let mut canonical_source=source.clone();
    canonical_source.id=expected.id.clone();canonical_source.name=expected.name.clone();canonical_source.position=expected.position;
    if canonical_source!=expected{return None;}
    canonical_source.id="still".into();canonical_source.name="still".into();canonical_source.position=[0.;2];
    let mut branch=w.clone();branch.id="exact-native-still-source".into();branch.name=branch.id.clone();
    branch.nodes=vec![canonical_source];
    let output=if let Some(map)=map{
        let mut expected=new_node(w,"texture_maps");
        expected.maps=Some(map.maps.as_ref()?.clone());
        expected.inputs=vec![Some(Link{node:"still".into(),port:"Image".into()})];
        let mut canonical=map.clone();canonical.id=expected.id.clone();canonical.name=expected.name.clone();canonical.position=expected.position;
        canonical.inputs=expected.inputs.clone();
        if canonical!=expected{return None;}
        canonical.id="maps".into();canonical.name="maps".into();canonical.position=[0.;2];
        branch.nodes.push(canonical);"maps"
    }else{"still"};
    let witness=request.as_ref().and_then(|_|{let path=std::path::PathBuf::from(asset.path.as_deref()?);let before=crate::media::gpu_source_cache_key(&path).ok()?;Some((path,before))});
    let key=image_branch_cache_key(doc,&branch,output,port,role,time,with_mips,registry)?;
    let mut out=b"exact-native-still-map-branch-v1:".to_vec();out.extend(key);
    if let (Some(r),Some((path,before)))=(request,witness){if crate::media::gpu_source_cache_key(&path).ok().as_ref()==Some(&before){scoped_branch_put(doc,r,&out,vec![(path,before)]);}}
    Some(out)
}

#[cfg(any(test,afs_atlas_qualification))]
#[cfg_attr(test,test)]
pub fn exact_still_map_branch_identity_excludes_only_proven_graph_labels(){
    let mut doc=editor::blank();
    let dir=std::env::temp_dir().join(format!("af-atlas-key-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let image=dir.join("source.png");
    image::RgbaImage::from_pixel(8,8,image::Rgba([65,120,182,255])).save(&image).unwrap();
    let source_item=crate::document::ProjectItem{
        path_geometry:None,primitive:None,shape:None,path:Some(image.to_str().unwrap().into()),duration:None,
        id:"atlas-key-still".into(),name:"Certified image".into(),kind:"image".into(),size:[8.,8.],color_linear:[1.;4],
    };
    doc.assets.push(source_item.clone());
    let mut other=source_item;other.id="atlas-key-other".into();doc.assets.push(other);
    let mk=|id:&str,asset:&str|{
        let mut w=new_workflow(id,id);
        let mut source=new_node(&w,"project_source");bind(&doc,&mut source,asset).unwrap();
        source.id=format!("{id}-source");let source_id=source.id.clone();w.nodes.push(source);
        let mut map=new_node(&w,"texture_maps");map.id=format!("{id}-map");
        map.inputs=vec![Some(Link{node:source_id,port:"Image".into()})];w.nodes.push(map);
        w
    };
    let a=mk("a","atlas-key-still");let b=mk("b","atlas-key-still");
    let key=|w:&Workflow,role:&str,time:Time,mips:bool|equivalent_still_map_branch_key(&doc,w,&w.nodes[1].id,role,role,time,mips,12).unwrap();
    let t=Time::new(0,1).unwrap();let original=key(&a,"Normal",t,false);
    assert_eq!(original,key(&b,"Normal",t,false));
    let mut changed=b.clone();changed.nodes[1].maps.as_mut().unwrap().normal_strength=1.8;
    assert_ne!(original,key(&changed,"Normal",t,false));
    assert_ne!(original,key(&mk("c","atlas-key-other"),"Normal",t,false));
    assert_ne!(original,key(&b,"Roughness",t,false));
    assert_ne!(original,key(&b,"Normal",Time::new(1,1).unwrap(),false));
    assert_ne!(original,key(&b,"Normal",t,true));
    changed=b;changed.nodes[0].instance.offset=[1.,0.];
    assert!(equivalent_still_map_branch_key(&doc,&changed,&changed.nodes[1].id,"Normal","Normal",t,false,12).is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}
#[cfg(any(test,afs_atlas_qualification))]
#[cfg_attr(test,test)]
#[cfg_attr(test,ignore="Exact copied WAYOBIKAL revision104 fixture")]
pub fn wayobikal_four_independent_graph_labels_have_exact_shared_provider_content(){
    let path=std::env::var_os("AF_ATLAS_IDENTITY_FIXTURE").expect("copied rev104 fixture");
    let doc=crate::storage::open(std::path::Path::new(&path)).unwrap();
    let book=read(&doc).unwrap();let mut keys=Vec::new();
    for w in &book.workflows{
        if let Some(node)=w.nodes.iter().find(|n|n.kind=="texture_maps"){
            let t=Time::new(0,1).unwrap();
            keys.push(equivalent_still_map_branch_key(&doc,w,&node.id,"Normal","Normal",t,false,1).expect("certified actual direct still map"));
        }
    }
    assert_eq!(keys.len(),4);assert!(keys.iter().all(|k|k==&keys[0]));
}

pub(crate) fn image_branch_cache_key(doc:&Document,w:&Workflow,node:&str,port:&str,role:&str,time:Time,with_mips:bool,registry:u64)->Option<Vec<u8>>{
    let request=scoped_branch_request(doc,w,node,port,role,time,with_mips,registry,false);
    if let Some(hit)=request.as_ref().and_then(|r|scoped_branch_get(doc,r)){return Some(hit);}
    let _profile=crate::profile_capture::scope("3D / image branch witness");
    fn effect_ok(e:&Effect)->bool{
        e.expressions.is_empty()&&e.simulation_bake.is_none()&&e.sprite_source.is_none()&&e.emitter_source.is_none()&&e.curve_emitter.is_none()
            &&(crate::effects::grid_opaque_mask(e)||matches!(e.kind.as_str(),"gradient"|"voronoi"|"turbulence_noise"|"invert"|"exposure"|"brightness_contrast"|"levels"|"curves"|"studio.aetherflow.levels"
             |"com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.fractal-noise"))
    }
    fn source(doc:&Document,id:&str,assets:&mut BTreeSet<String>,comps:&mut BTreeSet<String>,path:&mut BTreeSet<String>)->Option<()>{
        if let Some(asset)=doc.assets.iter().find(|a|a.id==id){
            if !matches!(asset.kind.as_str(),"image"|"video"|"solid")&&crate::text_animation::material_source_identity(doc,asset).is_none(){return None;}
            assets.insert(id.into());return Some(());
        }
        if comps.contains(id){return Some(());}
        let comp=doc.compositions.iter().find(|c|c.id==id)?;
        if path.len()>=8||!path.insert(id.into())||graph::get_for_composition(doc,id).is_some(){return None;}
        for l in &comp.layers{
            if l.scene_3d||l.extrusion.is_some()||l.material.is_some()||l.shape.is_some()||l.path_style.is_some()||
               !l.expressions.is_empty()||!l.animation_nodes.is_empty()||!l.modifiers.is_empty()||l.render_time.is_some()||
               l.effects.iter().any(|e|!effect_ok(e)){return None;}
            if let Some(id)=l.source.as_deref(){if doc.assets.iter().any(|a|a.id==id&&a.kind=="text")&&!crate::text_animation::eligible(doc,l){return None;}source(doc,id,assets,comps,path)?;}
            else if l.kind!="solid"{return None;}
        }
        path.remove(id);comps.insert(id.into());Some(())
    }
    let reachable=workflow_upstream_nodes(w,node);
    let mut assets=BTreeSet::new();let mut comps=BTreeSet::new();
    let mut nodes=Vec::new();
    for n in w.nodes.iter().filter(|n|reachable.contains(&n.id)){
        if !matches!(n.kind.as_str(),"object"|"composition"|"image_generate"|"hdri_generate"|"effect"|"composite"|"matte"|"canvas"|"texture_maps")
             ||n.object_layer.is_some()||n.motion.is_some()||n.effect.as_ref().is_some_and(|e|!effect_ok(e)){return None;}
        if let Some(id)=&n.item{source(doc,id,&mut assets,&mut comps,&mut BTreeSet::new())?;}
        let mut n=n.clone();n.position=[0.;2];nodes.push(n);
    }
    let mut media=Vec::new();
    for id in assets{
        let a=doc.assets.iter().find(|a|a.id==id)?;
        let key=if matches!(a.kind.as_str(),"image"|"video"){
            Some(crate::media::gpu_source_cache_key(std::path::Path::new(a.path.as_deref()?)).ok()?)
        }else if a.kind=="text"{
            let (svg,font)=crate::text_animation::material_source_identity(doc,a)?;
            Some(serde_json::to_string(&(svg,font)).ok()?)
        }else{None};
        media.push((a,key));
    }
    // Only complete, whitelisted image branches reached this point. The
    // transient viewport projection applies solely to the composition named
    // by that extension; source compositions retain their exact dependency.
    // Parenting validation confines links to layers in the same composition.
    // Keep parenting values for every reachable source layer, even unused
    // ancestors. All other global extensions preserve conservative identity.
    let context=material_branch_context_key(doc,&comps)?;
    let comps=doc.compositions.iter().filter(|c|comps.contains(&c.id)).collect::<Vec<_>>();
    let bytes=serde_json::to_vec(&(
        "shader-rendered-map-cache-v3",(&doc.document_id,context),
        (&w.id,material_image_extent(w)[0],material_image_extent(w)[1],w.fps,w.frames), (node,port,role,time,with_mips,registry),
        nodes,&media,comps)).ok()?;
    // Keep a compact exact source witness rather than a revision guess or
    // target camera pose. Global extensions intentionally overinvalidate.
    let key=crate::particle_bake::sha256(&bytes).to_vec();
    if let Some(r)=request{
        // Text source identity includes external font/SVG assets; leave that
        // path uncached here until their complete live witnesses are exposed.
        if !media.iter().any(|(a,_)|a.kind=="text"){
            let files=media.iter().filter_map(|(a,k)|a.path.as_ref().zip(k.as_ref()).map(|(p,k)|(std::path::PathBuf::from(p),k.clone()))).collect();
            scoped_branch_put(doc,r,&key,files);
        }
    }
    Some(key)
}

/// A deliberately small time-invariance certificate for pure procedural
/// material graphs. The pre-existing exact-time key remains the fallback;
/// no source assets, compositions, timeline links, arbitrary external effects,
/// expressions, or unknown graph operations are allowed. The stock shader
/// byte check protects developer builds as well as signed host builds.
fn procedural_material_time_invariant(w:&Workflow,node:&str,time:Time,stock:&mut impl FnMut(&str)->bool)->bool{
    if time.num<0||time.den<=0||w.fps==0||w.frames==0
        ||i128::from(time.num)*i128::from(w.fps)>=i128::from(time.den)*i128::from(w.frames)
        ||w.nodes.iter().any(|n|n.muted){return false;}
    let reachable=workflow_upstream_nodes(w,node);
    if reachable.is_empty(){return false;}
    for id in reachable{
        let Some(n)=w.nodes.iter().find(|n|n.id==id)else{return false;};
        if !matches!(n.kind.as_str(),"effect"|"composite"|"canvas"|"texture_maps")
            ||n.item.is_some()||n.object_layer.is_some()||n.object_geometry||n.object_instances
            ||n.object_mesh_instances||n.primitive_source.is_some()||n.motion.is_some()||n.motion_target_3d.is_some()
            ||n.generation.is_some()||n.agent.is_some()||n.modeling.is_some()||n.material.is_some()
            ||!n.timeline_inputs.is_empty()||!n.segments.is_empty()||!n.sequencer_slots.is_empty()
            ||n.instance!=Instance::default(){return false;}
        if n.kind=="effect"{
            let Some(e)=&n.effect else{return false;};
            if !e.animation.is_empty()||!e.expressions.is_empty()||e.simulation_bake.is_some()
                ||e.sprite_source.is_some()||e.emitter_source.is_some()||e.curve_emitter.is_some()
                ||e.particle_appearance.is_some()||e.particle_over_life.is_some()||!e.rain_inputs.is_empty(){return false;}
            // The exact bundled Voronoi/turbulence shaders use time only in
            // time_seconds * speed. Require explicit positive zero, never
            // assume that an omitted/default speed is stationary.
            let package=crate::plugin_api::external_replacement_for_legacy_effect(&e.kind).unwrap_or(&e.kind);
            match package{
                "com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"=>{
                    if e.params.get("speed").is_none_or(|v|v.to_bits()!=0){return false;}
                },
                "com.aetherflow.builtin.fractal-noise"=>{if e.params.get("evolution_rate").is_none_or(|v|v.to_bits()!=0){return false;}},
                "com.aetherflow.builtin.gradient"|"studio.aetherflow.levels"=>{},
                "com.aetherflow.builtin.grid" if crate::effects::grid_opaque_mask(e)=>{},
                _=>return false,
            }
            if !stock(package){return false;}
        }else if n.effect.is_some(){return false;}
    }
    true
}

/// Canonicalize only the cache-key clock, never the authored/evaluated time.
/// Existing graph/document/registry/backend cache identity and bounds still
/// apply. Reject any active project-color transform until native parity for
/// that route is independently qualified.
pub(crate) fn static_procedural_material_time(doc:&Document,w:&Workflow,node:&str,time:Time,registry:u64)->Option<Time>{
    if crate::project_color::active(doc){return None;}
    let mut checked=std::collections::BTreeMap::new();
    let mut stock=|id:&str|*checked.entry(id.to_owned()).or_insert_with(||{
        let Some((plugin,true))=crate::plugin_api::external_effect_plugin(id)else{return false;};
        crate::plugin_api::load_gpu_effect_shader(&plugin).is_ok_and(|shader|
            crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader))
    });
    if procedural_material_time_invariant(w,node,time,&mut stock)
        &&crate::plugin_api::external_effect_generation()==Some(registry){
        Some(Time{num:0,den:1})
    }else{None}
}

/// Resident scene stage accepts only material branches whose external inputs
/// are static image assets and whose exact Q4 dependency witness exists.
/// Reject source compositions (including graph bridges to the host comp),
/// timeline links, generated/agent/motion data, and unknown item kinds.
pub(crate) fn static_scene_branch_witness(doc:&Document,w:&Workflow,node:&str,port:&str,role:&str,time:Time,with_mips:bool,registry:u64)->Option<Vec<u8>>{
    let reachable=workflow_upstream_nodes(w,node);
    for id in reachable{
        let n=w.nodes.iter().find(|n|n.id==id)?;
        if n.object_layer.is_some()||n.motion.is_some()||n.agent.is_some()||n.generation.is_some()
            ||n.effect.as_ref().is_some_and(|e|!e.animation.is_empty())
            ||!n.timeline_inputs.is_empty()||!matches!(n.kind.as_str(),"object"|"effect"|"composite"|"matte"|"canvas"|"texture_maps"){return None;}
        if let Some(id)=&n.item{
            let a=doc.assets.iter().find(|a|&a.id==id)?;
            if !matches!(a.kind.as_str(),"image"|"solid")||a.kind=="image"&&a.path.is_none(){return None;}
        }
    }
    image_branch_cache_key(doc,w,node,port,role,time,with_mips,registry)
}

fn standalone_pattern(node: &Node) -> bool {
    node.effect.as_ref().is_some_and(|effect| {
        crate::effects::grid_opaque_mask(effect)||matches!(
            effect.kind.as_str(),
            "density3d"
                | "voronoi"
                | "gradient"
                | "turbulence_noise"
                | "com.aetherflow.builtin.voronoi-noise"
                | "com.aetherflow.builtin.gradient"
                | "com.aetherflow.builtin.turbulence-noise"
                | "com.aetherflow.builtin.fractal-noise"
        )
    })
}

fn visit(
    w: &Workflow,
    id: &str,
    path: &mut BTreeSet<String>,
    done: &mut BTreeSet<String>,
    complete: bool,
) -> WResult<()> {
    if done.contains(id) {
        return Ok(());
    }
    if !path.insert(id.into()) {
        return Err("Connection would create a cycle".into());
    }
    let n = w.nodes.iter().find(|n| n.id == id).ok_or("Missing node")?;
    for (index, input) in n.inputs.iter().enumerate() {
        match input {
            Some(link) => {
                let from = w
                    .nodes
                    .iter()
                    .find(|n| n.id == link.node)
                    .ok_or("Missing connected node")?;
                if !source_has_port(from, &link.port)
                    || !(port_compatible(inputs(n)[index], &link.port)
                        || (index==0&&matches!(n.kind.as_str(),"fill_profile"|"profile_extrude"|"bevel_profile")&&link.port=="Profile Collection")
                        || ["image_output", "render_output"].contains(&n.kind.as_str())
                            && crate::texture_maps::PORTS.contains(&link.port.as_str())
                        || (n.kind=="mesh_material"&&matches!(index,1|2|3|4|5|7)||n.kind=="material")
                            &&matches!(link.port.as_str(),"Image"|"Layer")
                            &&shader_image_source_port(from,inputs(n)[index]).is_some())
                {
                    return Err("Socket types do not match".into());
                }
                if ((n.modeling.is_some()&&n.kind!="uv_placement")||matches!(n.kind.as_str(),"geometry_collection"|"instance_source"))&&workflow_upstream_nodes(w,&link.node).iter().any(|id|w.nodes.iter().any(|x|&x.id==id&&x.kind=="uv_placement")){return Err("UV Placement is a terminal geometry edit before Set Material/3D Output; downstream modeling and instance providers are not yet supported".into());}
                if n.kind=="texture_displace"&&index==1&&(from.kind!="object"||from.item_kind!="image"){return Err("Texture Displace requires a native still Image item, not another image effect or composition".into());}
                if matches!(n.kind.as_str(),"inset_face"|"extrude_face")&&index==1&&matches!(&from.modeling,Some(crate::modeling_nodes::Settings::ProfileRegions{..})){return Err("Extrude/Inset Faces require Select Faces on native Cube root regions, not Profile Regions".into());}
                crate::mograph_workflow::checked_edge(n,from,&link.port)?;
                crate::render_3d_image::check_edge(n,from,&link.port)?;
                visit(w, &link.node, path, done, complete)?;
            }
            None if complete
                && n.kind != "composition"
                && n.kind != "precomp"
                && n.kind != "agent"
                && !(index==1&&crate::modeling_nodes::optional_face_override(n))
                && !(n.kind=="texture_displace"&&index==1&&n.muted)
                && !(n.kind=="profile_collection"&&index>=2)
                && !(index>=2&&matches!(&n.modeling,Some(crate::modeling_nodes::Settings::Boolean{settings}) if settings.rectilinear||settings.manifold))
                && !(n.kind=="light_collection"||n.kind=="light_collection_transform"&&index>0)
                && !crate::mograph_collections::collection(n)
                && !(crate::mograph_collection_transform::kind(n)&&index>0)
                && n.motion.is_none() && n.motion_target_3d.is_none()
                && !crate::generation::is_video_kind(&n.kind)
                && !standalone_pattern(n)
                && !(n.kind == "mesh_material" && index > 0) && n.kind != "material" =>
            {
                return Err(format!("Connect {} input", n.name));
            }
            None => (),
        }
    }
    for link in n.timeline_inputs.iter().flatten() {
        let from = w
            .nodes
            .iter()
            .find(|node| node.id == link.node)
            .ok_or("Missing timeline source node")?;
        if link.connection_id.is_empty()
            || link.connection_id.len() > 128
            || !link
                .connection_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
            || !source_has_port(from, &link.port)
            || !(matches!(link.port.as_str(), "Image" | "Layer" | "Light" | "Light Collection" | "Object Collection" | "Geometry Collection")
                || link.port=="Geometry" && from.primitive_source.is_some()&&!from.muted)
            || n.kind != "composition"
        {
            return Err(
                "Composition Layers sockets require a Composition Input and layer-compatible output".into(),
            );
        }
        visit(w, &link.node, path, done, complete)?;
    }
    path.remove(id);
    done.insert(id.into());
    Ok(())
}
pub fn check(book: &Book) -> WResult<()> {
    check_with_canvas_feature(book, false)
}

/// Validate a workflow using the canvas capability of its containing project.
/// Standalone workflow books and presets continue to use [`check`] and retain
/// the historical 2,073,600-pixel limit.
pub(crate) fn check_with_canvas_feature(book: &Book, gpu_large_canvas: bool) -> WResult<()> {
    if book.version != 1 || book.workflows.is_empty() || book.workflows.len() > MAX_WORKFLOWS {
        return Err("Unsupported workflow format or workspace limit (128)".into());
    }
    if book.workflows.iter().map(|w|w.nodes.len()).try_fold(0usize,usize::checked_add).is_none_or(|n|n>MAX_WORKFLOW_BOOK_NODES){
        return Err("Project workflow book exceeds 4096 authored nodes; split into smaller project books or reference texture compositions".into());
    }
    let mut ids = BTreeSet::new();
    for w in &book.workflows {
        if w.id.is_empty()
            || !ids.insert(&w.id)
            || w.name.len() > 256
            || w.nodes.len() > MAX_WORKFLOW_NODES
            || w.width == 0
            || w.height == 0
            || !workflow_canvas_is_admitted(w, gpu_large_canvas)
            || !(1..=240).contains(&w.fps)
            || w.frames == 0
            || w.frames > 216000
            || w.frames as f64 / w.fps as f64 > 3600.
        {
            return Err("Workflow names, nodes or output settings exceed limits".into());
        }
        if w.texture_resolution.is_some_and(|extent|extent.iter().any(|v|!(16..=1024).contains(v))){
            return Err("Material texture resolution must be 16–1024 per axis".into());
        }
        crate::geometry_material::check_workflow(w)?;
        crate::render_3d_image::check(w)?;
        crate::volume_graph::check(w)?;
        let mut nodes = BTreeSet::new();
        let mut caption_owners = BTreeSet::new();
        for n in &w.nodes {
            crate::modeling_nodes::validate(n)?;
            crate::mograph_collection_transform::validate(n)?;
            crate::primitive_workflow::check_node(n)?;
            crate::curve_profile_workflow::check_node(n)?;
            if (n.kind=="light_link")!=n.light_link.is_some(){return Err("Invalid Light Linking provider".into())}
            crate::light_graph::check_node(n)?;
            if n.id.is_empty()
                || !nodes.insert(&n.id)
                || n.name.len() > 256
                || !n.position.iter().all(|v| v.is_finite() && v.abs() < 1e7)
                || ![
                    "agent",
                    "resource_ref",
                    "light_link",
                    "light_directional","light_point","light_spot","light_area","light_ambient","light_collection","light_collection_transform",
                    "texture_maps",
                    "mesh_material","set_material",
                    "curve_profile_2d","curve_guide","water_surface","profile_collection","object_collection","geometry_collection","material_collection","geometry_collection_transform","object_collection_transform","boolean_geometry","fill_profile","sweep_profile","revolve_profile","bevel_profile","rounded_bevel_profile","rounded_cap_bevel_profile","rounded_edge_cap_bevel_profile",
                    "profile_extrude","face_selection","inset_face","extrude_face","remesh","smooth_subdivision","twist_geometry","bend_geometry","fracture_chip","edge_bevel","surface_deform","fractal_deform","texture_displace","uv_placement","fissure_groove","directional_facet","fracture_shoulder",
                    "material",
                    "scene",
                    "render_3d_image",
                    crate::volume_graph::FIELD,
                    crate::volume_graph::RENDER,
                    crate::volume_to_mesh::KIND,
                    "image_generate",
                    "hdri_generate",
                    "video_generate",
                    "wan_video_generate",
                    "wan_fast_video_generate",
                    "object",
                    "text_input",
                    "layer_transform",
                    "animation_sine",
                    "animation_noise",
                    "animation_linear",
                    "motion_value", "motion_vector", "motion_math",
                    "captions",
                    "caption_style",
                    "caption_publish",
                    "composition",
                    "sequence",
                    "sequencer",
                    "layer_stack",
                    "mograph_layer",
                    "precomp",
                    "canvas",
                    "render_output",
                    "effect",
                    "composite",
                    "matte",
                    "image_output",
                    "audio_output",
                    "geometry_output",
                ]
                .contains(&n.kind.as_str())
                || (n.object_instances&&(n.kind!="object"||n.object_layer.is_none()))
                || (n.object_layer.is_some()
                    && (!matches!(n.kind.as_str(), "object" | "resource_ref")
                        || n.item_kind != "composition"))
                || (n.density_target.is_some()&&!n.object_mesh_instances)
                || (n.target_geometry_stage.is_some()&&!crate::mograph_instance_source::is_node(n))
                || (n.object_mesh_instances&&(!n.object_instances||n.motion_target_3d!=Some(true)))
                || n.inputs.len() > if n.object_mesh_instances{12}else if n.motion_target_3d==Some(true)||n.kind==crate::mograph_collection_transform::THREE{10}else if n.kind=="material"{9}else{8}
                || (n.motion_target_3d.is_some()&&(n.kind!="object"||n.object_layer.is_none()))
                || (n.object_geometry&&(n.kind!="object"||n.item_kind!="composition"||n.object_layer.is_none()||n.motion_target_3d!=Some(true)))
                || n.inputs.len() != inputs(n).len()
                || n.timeline_inputs.len() > 8
                || (!n.timeline_inputs.is_empty() && n.kind != "composition")
            {
                return Err("Invalid workflow node".into());
            }
            match (crate::animation_nodes::Kind::from_node(&n.kind),&n.motion){
                (Some(kind),Some(m)) if m.kind==kind&&m.owner.is_none()&&m.expression.is_none()&&m.valid()=>{
                    if kind.math(){crate::motion_math::validate_node(w,n)?;}
                    else if let Some(link)=n.inputs.first().and_then(Option::as_ref){
                        let source=w.nodes.iter().find(|s|s.id==link.node).ok_or("Missing animation source")?;
                        if !(direct_visual_source(source)||source.motion.is_some()) || (source.kind=="composition"&&!source.inputs.is_empty()){
                            return Err("Motion requires a direct Object, Text Input, Composition Input, generated image or another Motion node".into());
                        }
                    }
                }
                (None,None)=>(),
                _=>return Err("Invalid procedural motion settings".into()),
            }
            if let Some(settings) = &n.agent {
                if n.kind != "agent" {
                    return Err("Agent settings on non-agent node".into());
                }
                settings.validate()?;
            } else if n.kind == "agent" {
                return Err("Agent settings missing".into());
            }
            if n.kind == "caption_publish" && !caption_owners.insert(&n.caption_key) {
                return Err("Duplicate caption publication identity".into());
            }
            if n.caption_key.len() > 128
                || (n.kind == "caption_publish" && n.caption_key.is_empty())
                || (n.kind != "caption_publish" && !n.caption_key.is_empty())
            {
                return Err("Invalid caption publication identity".into());
            }
            if n.kind == "caption_style" {
                let style = n
                    .caption_style
                    .as_ref()
                    .ok_or("Caption Style settings missing")?;
                if !style.size.is_finite()
                    || !(1.0..=2048.0).contains(&style.size)
                    || !style.spacing.is_finite()
                    || style.spacing.abs() > 1000.
                    || !style.stroke_width.is_finite()
                    || !(0.0..=100.0).contains(&style.stroke_width)
                    || style.font.len() > 4096
                    || style.source.is_some()
                {
                    return Err("Invalid caption style".into());
                }
            } else if n.caption_style.is_some() {
                return Err("Caption style belongs to a Caption Style node".into());
            }
            if !n.instance.opacity.is_finite() || !(0.0..=1.0).contains(&n.instance.opacity) {
                return Err("Invalid instance opacity".into());
            }
            let tr = &n.instance.transform;
            if !n
                .instance
                .offset
                .iter()
                .chain(tr.anchor.iter())
                .all(|v| v.is_finite() && v.abs() <= 100000.)
                || !tr.rotation.is_finite()
                || tr.rotation.abs() > 100000.
                || !tr
                    .scale
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.001 && *v <= 1000.)
            {
                return Err("Invalid local instance transform".into());
            }
            if n.kind == "layer_stack" && n.inputs.is_empty() {
                return Err("Layer Stack needs an input".into());
            }
            if n.kind == "layer_transform" {
                if let Some(link) = n.inputs.first().and_then(Option::as_ref) {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Layer Transform source")?;
                    if !direct_visual_source(source)
                        || (source.kind == "composition" && !source.inputs.is_empty())
                    {
                        return Err("Layer Transform needs a direct Object, Text Input, Composition Input, or generated image".into());
                    }
                }
            }
            if n.kind == "precomp" {
                if n.inputs.is_empty() {
                    return Err("Pre-comp needs at least one Layer input".into());
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Pre-comp layer source")?;
                    if !matches!(link.port.as_str(), "Layer" | "Image")
                        || !direct_visual_source(source)
                    {
                        return Err(
                            "Pre-comp accepts direct Object, Text Input, Composition Input, and generated image sources".into(),
                        );
                    }
                }
            }
            if n.kind == "sequence" {
                if n.segments.is_empty()
                    || n.segments.len() != n.inputs.len()
                    || n.segments.iter().any(|s| s.frames == 0 || s.trim > 216000)
                    || n.segments.iter().any(|s| n.overlap_frames > s.frames / 2)
                    || n.segments
                        .iter()
                        .map(|s| s.frames as u64)
                        .sum::<u64>()
                        .saturating_sub(
                            n.overlap_frames as u64 * n.segments.len().saturating_sub(1) as u64,
                        )
                        > w.frames as u64
                {
                    return Err(
                        "Sequence needs 1–8 positive segments fitting the output duration".into(),
                    );
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|s| s.id == link.node)
                        .ok_or("Missing segment source")?;
                    if !direct_visual_source(source) || source.inputs.iter().any(Option::is_some) {
                        return Err("Sequence segments require direct project inputs; compose processing into a source composition first".into());
                    }
                }
            } else if n.kind == "sequencer" {
                if n.inputs.is_empty()
                    || n.sequencer_slots.len() != n.inputs.len()
                    || n.sequencer_slots
                        .iter()
                        .any(|slot| !(-216000..=216000).contains(&slot.frame_offset))
                    || !n.segments.is_empty()
                    || n.sequence_audio
                    || n.overlap_frames != 0
                {
                    return Err("Sequencer needs 1–8 inputs with bounded frame offsets".into());
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Sequencer source")?;
                    if source.kind != "composition" {
                        return Err("Sequencer currently accepts Composition Input sources".into());
                    }
                }
            } else if !n.sequencer_slots.is_empty()
                || !n.segments.is_empty()
                || n.sequence_audio
                || n.overlap_frames != 0
            {
                return Err("Segment settings belong to Sequence nodes".into());
            }
            if [
                "image_generate",
                "hdri_generate",
                "video_generate",
                "wan_video_generate",
                "wan_fast_video_generate",
            ]
            .contains(&n.kind.as_str())
                != n.generation.is_some()
                || n.generation.as_ref().is_some_and(|s| {
                    !s.valid() || (crate::generation::is_video_kind(&n.kind)) != s.video.is_some()
                })
            {
                return Err("Invalid generator settings".into());
            }
            if n.inputs.iter().flatten().any(|link|w.nodes.iter().find(|node|node.id==link.node)
                .and_then(|node|node.material.as_ref()).is_some_and(|s|s.model==crate::lighting::Model::Holdout)){
                return Err("Assign Geometry Holdout to native 3D composition objects; graph image/Scene consumers are not yet supported".into());
            }
            if let Some(m) = &n.material {
                if m.model==crate::lighting::Model::Holdout && (n.kind!="material"||n.inputs.iter().any(Option::is_some)||!crate::lighting::holdout_surface_compatible(m)){
                    return Err("Geometry Holdout is a standalone untextured Material provider, assigned to a native 3D object".into());
                }
                m.mapping.validate().map_err(|e| e.to_string())?;
                if !m
                    .color
                    .iter()
                    .all(|v| v.is_finite() && (0. ..=1.).contains(v))
                    || !crate::lighting::valid_medium(m)
                    || !m.maps.valid_cavity()||m.maps.chip_cap_subdivisions.is_some_and(|n|n>4)
                    || ![m.roughness, m.metallic, m.specular, m.transmission]
                        .iter()
                        .all(|v| v.is_finite() && (0. ..=1.).contains(v))
                    || !(1. ..=3.).contains(&m.ior)
                    || !m.emission.is_finite()
                    || !(0. ..=8.).contains(&m.emission)
                    || !m.maps.displacement.is_finite()
                    || m.maps.displacement.abs() > 100.
                    || m.texture.is_some()
                    || !m.maps.recipes.is_empty()
                    || !m.maps.workflow.is_empty()
                    || m.maps.normal.is_some()
                    || m.maps.roughness.is_some()
                    || m.maps.metallic.is_some()
                    || m.maps.occlusion.is_some()
                    || m.maps.height.is_some()
                {
                    return Err(
                        "Invalid material controls; textures must use input connections".into(),
                    );
                }
            }
            if ["mesh_material", "material"].contains(&n.kind.as_str()) == n.material.is_none() {
                return Err("Invalid material node settings".into());
            }
            if (n.kind == "texture_maps") != n.maps.is_some()
                || n.maps.as_ref().is_some_and(|s| !s.valid())
            {
                return Err("Invalid texture-map settings".into());
            }
            if n.kind == "effect"
                && !n
                    .effect
                    .as_ref()
                    .is_some_and(|e| e.kind != "roto_brush" && crate::effects::valid(e))
            {
                return Err("Invalid effect".into());
            }
            if (n.kind == "composite" && !crate::document::BLEND_MODES.contains(&n.mode.as_str()))
                || (n.kind == "matte" && !crate::document::MATTE_MODES.contains(&n.mode.as_str()))
            {
                return Err("Invalid blend or matte mode".into());
            }
        }
        for n in &w.nodes {
            visit(w, &n.id, &mut BTreeSet::new(), &mut BTreeSet::new(), false)?;
        }
    }
    Ok(())
}

fn workflow_canvas_is_admitted(workflow: &Workflow, gpu_large_canvas: bool) -> bool {
    let pixels = u64::from(workflow.width) * u64::from(workflow.height);
    if gpu_large_canvas {
        workflow.width <= crate::document::MAX_GPU_CANVAS_DIMENSION
            && workflow.height <= crate::document::MAX_GPU_CANVAS_DIMENSION
            && pixels <= crate::document::MAX_GPU_CANVAS_PIXELS
    } else {
        pixels <= crate::document::MAX_PIXELS as u64
    }
}

fn document_has_gpu_large_canvas(doc: &Document) -> bool {
    doc.required_features
        .iter()
        .any(|feature| feature == "gpu-large-canvas.v1")
}
pub fn connect(w: &mut Workflow, to: &str, input: usize, link: Option<Link>) -> WResult<()> {
    connect_with_canvas_feature(w, to, input, link, false)
}

/// Connect nodes while preserving the containing project's declared canvas
/// capability. Use this from document-backed editors; standalone workflow
/// editing should keep using [`connect`].
pub fn connect_in_document(
    doc: &Document,
    w: &mut Workflow,
    to: &str,
    input: usize,
    link: Option<Link>,
) -> WResult<()> {
    if input==1&&w.nodes.iter().any(|n|n.id==to&&n.kind=="texture_displace"){
        if let Some(l)=link.as_ref(){let source=w.nodes.iter().find(|n|n.id==l.node).ok_or("Missing Texture Displace still Image source")?;
            if source.kind!="object"||source.item_kind!="image"{return Err("Texture Displace first tier requires a native still Image project item, not a procedural/video/composition image branch".into())}
            let mut settings=crate::texture_displace::Settings::default();settings.asset=source.item.clone().ok_or("Relink still Image")?;
            crate::texture_displace::source_item(doc,&settings).map_err(|e|e.to_string())?;
        }
    }
    // Check only the new wire. Existing authored links survive a guide
    // becoming open or nonplanar; its Profile readiness then fails instead.
    let custom=input==1&&w.nodes.iter().any(|n|n.id==to&&crate::modeling_nodes::custom_bevel_socket(n));
    if custom{
        if let Some(l)=link.as_ref(){
            let producer=w.nodes.iter().find(|n|n.id==l.node).ok_or("Missing Bevel Profile source")?;
            let target=w.nodes.iter().find(|n|n.id==to).ok_or("Missing Edge Bevel")?;
            let Some(crate::modeling_nodes::Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{segments,..}})=&target.modeling else{return Err("Missing Edge Bevel controls".into());};
            if !(1..=5).contains(segments){return Err("Custom Bevel Profile needs Resolution 2–5; reduce higher Resolution before connecting".into());}
            // A valid custom profile has at least two genuine sections.
            // Try the minimum only on this new wire; never change authored
            // values on rejection, disconnection or merely exposing a socket.
            let resolved=(*segments).max(2);
            let id=producer.item.as_deref().ok_or("Choose native open Bevel Profile source")?;
            if let Some(spec)=&producer.curve_profile{
                let wanted=spec.asset(id)?;let mut preview=doc.clone();
                if let Some(a)=preview.assets.iter_mut().find(|a|a.id==id){*a=wanted;}else{preview.assets.push(wanted);}
                crate::stone_modifiers::validate_bevel_profile(&preview,id,resolved).map_err(|e|e.to_string())?;
            }else{crate::stone_modifiers::validate_bevel_profile(doc,id,resolved).map_err(|e|e.to_string())?;}
            // The cable and resolution commit are one native graph change.
            // The normal typed/cyclic/canvas validation runs on the trial.
            let mut next=w.clone();
            let target=next.nodes.iter_mut().find(|n|n.id==to).ok_or("Missing Edge Bevel")?;
            let Some(crate::modeling_nodes::Settings::StoneModifier{step:crate::stone_modifiers::Step::EdgeBevel{segments,..}})=&mut target.modeling else{return Err("Missing Edge Bevel controls".into());};
            *segments=resolved;
            connect_with_canvas_feature(&mut next,to,input,link,document_has_gpu_large_canvas(doc))?;
            *w=next;
            return Ok(());
        }
    }
    if let Some(l)=link.as_ref().filter(|l|l.port=="Profile"&&!custom){
        if w.nodes.iter().any(|n|n.id==l.node&&n.curve_profile.as_ref().is_some_and(|s|!s.closed)){return Err("Close the 2D Curve Profile before connecting native solid consumers".into());}
        if let Some(guide)=w.nodes.iter().find(|n|n.id==l.node&&n.kind=="curve_guide"){
            let source=guide.item.as_deref().ok_or("Choose a closed native Curve3D profile")?;
            crate::curve3d::profile_at(doc,source,crate::document::Time::new(0,1).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        }
    }
    connect_with_canvas_feature(w, to, input, link, document_has_gpu_large_canvas(doc))
}

fn connect_with_canvas_feature(
    w: &mut Workflow,
    to: &str,
    input: usize,
    link: Option<Link>,
    gpu_large_canvas: bool,
) -> WResult<()> {
    let mut next = w.clone();
    let n = next
        .nodes
        .iter_mut()
        .find(|n| n.id == to)
        .ok_or("Node missing")?;
    if link.is_some() && crate::generation::is_video_kind(&n.kind) {
        let provider = n
            .generation
            .as_ref()
            .and_then(|s| crate::generation::video_provider(&n.kind, s))
            .ok_or("Video workflow missing")?;
        if provider
            .inputs
            .get(input)
            .is_some_and(|slot| !slot.supported)
        {
            return Err("The selected video workflow does not support this input".into());
        }
    }
    let slot = n.inputs.get_mut(input).ok_or("Input missing")?;
    *slot = link;
    check_with_canvas_feature(
        &Book {
            version: 1,
            workflows: vec![next.clone()],
        },
        gpu_large_canvas,
    )?;
    *w = next;
    Ok(())
}
/// Presets contain graph/settings and source slots, never local paths or project IDs.
pub fn preset(w: &Workflow) -> WResult<Vec<u8>> {
    if w.nodes.iter().any(crate::mograph_instance_2d::is_instance){return Err("Native Instance is project-bound; add a fresh Instance in the target workflow".into())}
    if w.nodes.iter().any(|n|n.curve_profile.is_some()){return Err("Graph-owned 2D Curve Profile is project-bound; duplicate the workflow locally".into());}
    if w.nodes.iter().any(|n|n.primitive_source.is_some()){return Err("Graph-owned 3D Primitive is project-bound; save the project or duplicate the workflow locally".into());}
    if w.nodes.iter().any(|n|n.object_geometry||n.object_mesh_instances){return Err("Object Layer Geometry is project-bound; use the source workflow or a Project Item / Source preset".into());}
    let mut w = w.clone();
    for n in &mut w.nodes {
        trim_material_optional_inputs(n);
        n.item = None;
        n.object_layer = None;
        n.timeline_inputs.clear();
        if let Some(style) = &mut n.caption_style {
            if !style.font.starts_with("/System/Library/Fonts/") {
                style.font.clear();
            }
            style.source = None;
            style.content.clear();
        }
    }
    serde_json::to_vec_pretty(
        &serde_json::json!({"format":"aetherflow.workflow","version":1,"workflow":w}),
    )
    .map_err(|e| e.to_string())
}
pub fn import(bytes: &[u8], doc: &Document) -> WResult<Workflow> {
    if bytes.len() > 1_048_576 {
        return Err("Workflow preset exceeds 1 MiB".into());
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preset {
        format: String,
        version: u32,
        workflow: Workflow,
    }
    let p: Preset = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if p.format != "aetherflow.workflow" || p.version != 1 {
        return Err("Unsupported workflow preset".into());
    }
    let mut w = p.workflow;
    for n in &mut w.nodes {
        expand_material_optional_inputs(n);
        n.item = None;
        n.object_layer = None;
        n.timeline_inputs.clear();
        // Workflow packages have no project-owned generated assets. Keep the recipe,
        // never rebind retained version IDs to unrelated assets in another project.
        if let Some(settings) = n.generation.as_mut() {
            settings.versions.clear();
        }
        if [
            "object",
            "text_input",
            "composition",
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
        ]
        .contains(&n.kind.as_str())
        {
            let matches: Vec<_> = doc
                .assets
                .iter()
                .filter(|a| a.name == n.item_name && a.kind == n.item_kind)
                .map(|a| a.id.clone())
                .chain(
                    doc.compositions
                        .iter()
                        .filter(|c| n.item_kind == "composition" && c.name == n.item_name)
                        .map(|c| c.id.clone()),
                )
                .collect();
            if matches.len() == 1 {
                n.item = matches.first().cloned();
            }
        }
    }
    check(&Book {
        version: 1,
        workflows: vec![w.clone()],
    })?;
    Ok(w)
}
/// An empty FLUX generator is an explicitly provisional image source, not a
/// generated version. Never hide a missing selected asset, a failed relink, or
/// a missing selection among recorded versions behind the placeholder.
pub fn flux_placeholder(node: &Node) -> bool {
    node.kind == "image_generate"
        && node.item.is_none()
        && node.generation.as_ref().is_some_and(|settings| {
            settings.versions.is_empty()
                && crate::generation::effective_image_workflow(settings)
                    .is_ok_and(|workflow| workflow == crate::generation::ImageWorkflow::Flux2Klein)
        })
}

/// Resolve the initial material workflow: image items or one Texture Maps stage.
/// No export, asset creation or inference occurs during this pure compilation.
fn dormant_unconnected_material_controls(surface:&mut crate::lighting::Surface){
    if !surface.maps.has_occlusion_source(){surface.maps.cavity_strength=None;}
    if !surface.maps.has_height_source(){
        // An unplugged Height port cannot generate geometric relief. Keep
        // the authored amount/direction in the graph, so reconnect restores
        // exactly; only this evaluated surface is neutral.
        surface.maps.displacement=0.;
        surface.maps.displacement_direction=Default::default();
        surface.maps.bump=None;
    }
    // No texture channels means there is nothing to project. Preserve
    // authored projection on the graph, not a phantom active certificate.
    if surface.mapping.triplanar()&&surface.texture.is_none()&&surface.maps.is_empty(){
        surface.mapping.projection=crate::mesh_texture::Projection::Uv;
    }
}
/// Validate the Grid-specific branch contract without widening any other
/// stock effect or normal-map admission. Grid is source-free or input-
/// independent when it explicitly writes opaque scalar RGB.
pub(crate) fn contains_grid_branch(w:&Workflow,node:&str)->bool {
    workflow_upstream_nodes(w,node).iter().any(|id|w.nodes.iter().find(|n|&n.id==id).and_then(|n|n.effect.as_ref()).is_some_and(|e|e.kind==crate::effects::GRID_ID))
}
pub(crate) fn certified_grid_branch(w:&Workflow,node:&str)->WResult<()> {
    for id in workflow_upstream_nodes(w,node){
        if let Some(e)=w.nodes.iter().find(|n|n.id==id).and_then(|n|n.effect.as_ref()){
            if e.kind==crate::effects::GRID_ID&&!crate::effects::grid_opaque_mask(e){
                return Err("Grid material inputs require Opaque Grayscale Mask or Random Cell Values, with static parameters; artistic alpha Grid belongs in the Image Viewer".into());
            }
        }
    }
    Ok(())
}
pub(crate) fn material_surface(doc: &Document, w: &Workflow, n: &Node) -> WResult<crate::lighting::Surface> {
    fn image(doc: &Document, w: &Workflow, link: &Link) -> WResult<String> {
        certified_grid_branch(w,&link.node)?;
        let node = w
            .nodes
            .iter()
            .find(|v| v.id == link.node)
            .ok_or("Missing map source")?;
        if matches!(node.kind.as_str(),"object"|"image_generate"|"hdri_generate")
            &&node.instance==Instance::default()&&matches!(link.port.as_str(),"Image"|"Layer")
        {
            if flux_placeholder(node){return Ok(image_reference(&w.id,&node.id,"Image"));}
            if let Some(id)=node.item.as_ref(){
                if doc.assets.iter().any(|a|&a.id==id&&a.kind=="image"){
                    return Ok(id.clone());
                }
            }
        }
        let port=if link.port=="Layer"{"Image"}else{link.port.as_str()};
        if port=="Image"&&shader_image_source_port(node,"Image").is_some()
            ||crate::texture_maps::PORTS.contains(&port)&&source_has_port(node,port){
            return Ok(image_reference(&w.id,&node.id,port));
        }
        Err("Material input must provide a rendered Image or matching numeric map output".into())
    }
    if n.muted{return Err(unavailable(n,"Material"));}
    if w.nodes.iter().any(|n|n.muted){
        let effective=effective_workflow(w,&n.id)?;
        let node=effective.nodes.iter().find(|v|v.id==n.id).ok_or("Missing effective Material")?;
        return material_surface(doc,&effective,node);
    }
    let mut surface = n.material.clone().ok_or("Missing material settings")?;
    if !matches!(n.kind.as_str(),"mesh_material"|"material"){return Err("Expected Material or Mesh Material".into());}
    let is_mesh=n.kind=="mesh_material";
    if surface.model==crate::lighting::Model::Holdout{
        if is_mesh||n.inputs.iter().any(Option::is_some)||!crate::lighting::holdout_surface_compatible(&surface){return Err("Holdout requires a standalone plain Material provider".into());}
        return Ok(surface);
    }
    // Legacy Material nodes had no sockets and could hold a direct authored
    // Surface. Keep that exact behavior for standalone named assignments.
    if !is_mesh && !n.inputs.iter().any(Option::is_some){dormant_unconnected_material_controls(&mut surface);return Ok(surface);}
    let mut provider_has_channels=false;
    if is_mesh {
        if let Some(link) = n.inputs.get(6).and_then(Option::as_ref) {
            let source = w.nodes.iter().find(|v|v.id==link.node&&v.kind=="material").ok_or("Material input must connect a Material node")?;
            if link.port!="Material"{return Err("Material input must use the Material output".into());}
            provider_has_channels=source.inputs.iter().any(Option::is_some);
            surface=material_surface(doc,w,source)?;
            if surface.model==crate::lighting::Model::Holdout{return Err("Geometry Holdout cannot be converted to a Mesh Material image".into());}
        }
        // No connected provider channels means the old Mesh Material local
        // map behavior, including prior projects with a scalar provider.
        if !provider_has_channels {
            let displacement=surface.maps.displacement;let cavity_strength=surface.maps.cavity_strength;let bump=surface.maps.bump;
            let direction=surface.maps.displacement_direction;let chip_cap_subdivisions=surface.maps.chip_cap_subdivisions;
            surface.texture=None;surface.maps=Default::default();surface.maps.displacement=displacement;
            surface.maps.displacement_direction=direction;surface.maps.cavity_strength=cavity_strength;surface.maps.chip_cap_subdivisions=chip_cap_subdivisions;surface.maps.bump=bump;
        }
    }
    surface.model=crate::lighting::Model::MetallicRoughness;
    let cavity_strength=surface.maps.cavity_strength;
    for (index, role) in ["Image","Normal","Roughness","Metallic","Occlusion","Height"].iter().enumerate(){
        let input_index=if is_mesh{if *role=="Height"{7}else{index+1}}else{index};
        let Some(link) = n.inputs.get(input_index).and_then(Option::as_ref) else {continue;};
        // A local connection overrides exactly this role. Other provider
        // channels remain live and shared; no recipe or stale direct map is left.
        surface.maps.workflow.remove(*role);surface.maps.recipes.remove(*role);
        match *role{"Image"=>surface.texture=None,"Normal"=>surface.maps.normal=None,"Roughness"=>surface.maps.roughness=None,"Metallic"=>surface.maps.metallic=None,"Occlusion"=>surface.maps.occlusion=None,"Height"=>surface.maps.height=None,_=>unreachable!()};
        let source = w
            .nodes
            .iter()
            .find(|v| v.id == link.node)
            .ok_or("Missing material input")?;
        if *role=="Normal"&&source.kind!="texture_maps"&&contains_grid_branch(w,&link.node){return Err("Grid scalar mask requires Texture Maps Normal, not direct RGB Normal".into());}
        let id = if source.kind == "texture_maps" {
            if role == &"Image" || &link.port != role {
                return Err("Connect the matching Texture Maps output".into());
            }
            let input = source
                .inputs
                .first()
                .and_then(Option::as_ref)
                .ok_or("Connect the Texture Maps image")?;
            // A provisional FLUX input has no project asset. Evaluate the
            // actual Texture Maps branch instead of applying a recipe to a
            // non-existent image asset (e.g. flat gray produces flat normals).
            let input_id=image(doc,w,input)?;
            if input_id.starts_with("workflow:") {
                image_reference(&w.id,&source.id,&link.port)
            } else {
                surface.maps.recipes.insert(
                    (*role).into(),
                    source.maps.clone().ok_or("Missing map recipe")?,
                );
                input_id
            }
        } else {
            image(doc, w, link)?
        };
        if id.starts_with("workflow:") {
            surface.maps.workflow.insert((*role).into(), id);
        } else {
            match *role {
                "Image" => surface.texture = Some(id),
                "Normal" => surface.maps.normal = Some(id),
                "Roughness" => surface.maps.roughness = Some(id),
                "Metallic" => surface.maps.metallic = Some(id),
                "Occlusion" => surface.maps.occlusion = Some(id),
                "Height" => surface.maps.height = Some(id),
                _ => unreachable!(),
            }
        }
    }
    if !is_mesh{
        for(index,role)in [(6,crate::lighting::SSS_STRENGTH_ROLE),(7,crate::lighting::SSS_TINT_ROLE),(8,crate::lighting::EMISSION_MASK_ROLE)]{
            surface.maps.workflow.remove(role);
            if let Some(link)=n.inputs.get(index).and_then(Option::as_ref){
                let source=w.nodes.iter().find(|v|v.id==link.node).ok_or("Missing material image map source")?;
                if !matches!(link.port.as_str(),"Image"|"Layer")||shader_image_source_port(source,role).is_none(){return Err("SSS Strength, SSS Tint and Emission Mask require an actual Image output, not a numeric Texture Maps role".into())}
                surface.maps.workflow.insert(role.into(),image_reference(&w.id,&source.id,"Image"));
            }
        }
    }
    if crate::lighting::emission_mask(&surface)&&!crate::lighting::emission_mask_compatible(&surface){return Err("Emission Mask requires opaque PBR base and no Height/Bump/displacement, SSS, transmission or object field".into());}
    surface.maps.cavity_strength=if surface.maps.has_occlusion_source(){cavity_strength}else{None};
    dormant_unconnected_material_controls(&mut surface);
    if surface.mapping.triplanar()&&surface.texture.is_none()&&!surface.maps.workflow.contains_key("Image")&&!crate::lighting::scalar_triplanar_height(&surface){
        return Err("Disconnect the remaining triplanar data maps or turn off Triplanar image projection before disconnecting its base Image.".into());
    }
    // A connected but neutral triplanar Height slot has closed projection
    // semantics; only explicit authored amount/direction may move geometry.
    if surface.mapping.triplanar()&&surface.maps.has_height_source()&&surface.maps.displacement==0.&&surface.maps.displacement_direction.is_default(){surface.maps.displacement_direction=crate::lighting::DisplacementDirection::ClosedSurfaceNormal;}
    Ok(surface)
}
/// Materialize only a chosen output in a new composition; other comps remain untouched.
pub fn build(doc: &Document, w: &Workflow, output: &str) -> WResult<(Document, String)> {
    if crate::volume_graph::has_branch(w,output){return Err("Render Volume supports native Image Viewer preview only; live scene publication is not yet qualified".into());}
    if crate::render_3d_image::has_branch(w,output){return Err("Render 3D to Image supports native Image Viewer/effect preview only; same-composition layer publication is unavailable".into())}
    if let Some(route)=crate::live_geometry_output::existing_route(doc,w,output)?{return Ok(route);}
    let (mut next,id)=build_impl(doc,w,output,false)?;
    crate::project_folders::organize_workflow_items(doc,&mut next)?;
    next.validate().map_err(|e|e.to_string())?;
    Ok((next,id))
}
pub fn build_preview(doc: &Document,w:&Workflow,output:&str)->WResult<(Document,String)>{
    if let Some(route)=crate::live_geometry_output::existing_route(doc,w,output)?{return Ok(route);}
    if !crate::render_3d_image::has_branch(w,output){if let Some(result)=crate::mograph_workflow::live_3d_preview(doc,w,output)?{return Ok(result);}}
    build_impl(doc,w,output,true)
}
fn build_impl(doc:&Document,w:&Workflow,output:&str,preview_native:bool)->WResult<(Document,String)> {
    let workflow_book = Book {
        version: 1,
        workflows: vec![w.clone()],
    };
    let needs_gpu_large_canvas =
        u64::from(w.width) * u64::from(w.height) > crate::document::MAX_PIXELS as u64;
    check_with_canvas_feature(&workflow_book, needs_gpu_large_canvas)?;
    let authored=w;
    let effective;
    let w=if authored.nodes.iter().any(|n|n.muted){effective=effective_workflow(authored,output)?;&effective}else{authored};
    let volume_lowered;
    let w=if crate::volume_graph::has_branch(w,output){volume_lowered=crate::volume_graph::lower(w,output)?;&volume_lowered}else{w};
    let (normalized,shaders)=crate::geometry_material::normalize_material_chain(w,output)?;
    let w=&normalized;
    let sink = w
        .nodes
        .iter()
        .find(|n| n.id == output && n.kind.ends_with("_output"))
        .ok_or("Select an output node")?;
    let mut reachable = BTreeSet::new();
    visit(w, output, &mut BTreeSet::new(), &mut reachable, true)?;
    if !preview_native&&w.nodes.iter().any(|n|reachable.contains(&n.id)&&n.kind==crate::mograph_workflow::OUTPUT){return Err("Live MoGraph workflow is preview-only; native timeline publication is not yet qualified".into())}
    // Inputs used only inside a Pre-comp are materialized into that nested
    // project composition instead of leaking duplicate source layers into
    // the workflow's output composition.
    let materialized_children: BTreeSet<String> = w
        .nodes
        .iter()
        .filter(|node| {
            reachable.contains(&node.id)
                && (matches!(node.kind.as_str(), "precomp" | "layer_transform" | "mograph_layer") || node.motion.is_some())
        })
        .flat_map(|node| node.inputs.iter().flatten().map(|link| link.node.clone()))
        .collect();
    let materialized_only_children: BTreeSet<String> = materialized_children
        .iter()
        .filter(|source_id| {
            !w.nodes
                .iter()
                .filter(|node| reachable.contains(&node.id))
                .any(|node| {
                    if matches!(node.kind.as_str(), "precomp" | "layer_transform" | "mograph_layer") || node.motion.is_some() {
                        return false;
                    }
                    node.inputs
                        .iter()
                        .flatten()
                        .any(|link| &link.node == *source_id)
                        || node
                            .timeline_inputs
                            .iter()
                            .flatten()
                            .any(|link| &link.node == *source_id)
                })
        })
        .cloned()
        .collect();
    if w.nodes.iter().any(|node| {
        reachable.contains(&node.id) && matches!(node.kind.as_str(), "agent" | "resource_ref")
    }) {
        return Err("Agent resource outputs are inspected by explicit host execution, never by image evaluation".into());
    }
    let mut next = doc.clone();
    if needs_gpu_large_canvas {
        editor::feature(&mut next, "gpu-large-canvas.v1");
    }
    // The chosen graph may be a live Height branch of a project with
    // other retained graph materials. Never discard those source graphs
    // while building a disposable evaluation composition. Keep the
    // selected graph first, preserving its historical build semantics.
    let mut book=Book{version:1,workflows:vec![authored.clone()]};
    if doc.extensions.contains_key(EXT) {
        book.workflows.extend(read(doc)?.workflows.into_iter().filter(|other|other.id!=w.id));
    }
    store(&mut next,&book)?;
    let prepared;
    let w=if crate::render_3d_image::has_branch(w,output){prepared=crate::render_3d_image::prepare(&mut next,w,output)?;reachable.clear();visit(&prepared,output,&mut BTreeSet::new(),&mut reachable,true)?;&prepared}else{w};
    // Resolve typed modeling branches before the existing mesh-only sink
    // compiler. Keep the persisted Workflow and all source items editable.
    let lowered;
    let w=if w.nodes.iter().any(|n|(n.modeling.is_some()||n.object_geometry)&&reachable.contains(&n.id)){
        lowered=crate::modeling_nodes::lower(&mut next,w,&reachable)?;
        reachable.clear();
        visit(&lowered,output,&mut BTreeSet::new(),&mut reachable,true)?;
        &lowered
    }else{w};
    let mut c = editor::blank().compositions.remove(0);
    c.id = editor::unique_layer_id(&next);
    c.name = w.name.clone();
    c.width = w.width;
    c.height = w.height;
    c.fps = Time::new(w.fps as i64, 1).map_err(|e| e.to_string())?;
    c.duration = Time::new(w.frames as i64, w.fps as i64).map_err(|e| e.to_string())?;
    c.layers.clear();
    c.layer_order.clear();
    let cid = c.id.clone();
    next.compositions.push(c);
    editor::feature(&mut next, "composition-instances.v1");
    next.active_composition = Some(cid.clone());
    let mut g = graph::Graph {
        enabled: true,
        nodes: vec![],
    };
    let mut native_mograph_pairs=BTreeMap::new();
    for n in w.nodes.iter().filter(|n| reachable.contains(&n.id)) {
        if n.object_instances&&materialized_only_children.contains(&n.id){continue}
        let mut gn = graph::new_node(
            &g,
            match n.kind.as_str() {
                "object"
                | "text_input"
                | "composition"
                | "sequence"
                | "sequencer"
                | "precomp"
                | "layer_transform"
                | "animation_sine" | "animation_noise" | "animation_linear" | "motion_value" | "motion_vector" | "motion_math"
                | "image_generate"
                | "hdri_generate"
                | "video_generate"
                | "wan_video_generate"
                | "wan_fast_video_generate"
                | "mesh_material" => "source",
                "image_output" | "render_output" => "output",
                "canvas" | "material" => "passthrough",
                "scene" | "mograph_layer" => "source",
                other => other,
            },
        );
        gn.id = n.id.clone();
        gn.name = n.name.clone();
        gn.position = n.position;
        gn.effect = n.effect.clone();
        gn.mode = n.mode.clone();
        gn.source = n.inputs.first().and_then(|l| {
            l.as_ref().map(|l| {
                if let Some(i) = crate::texture_maps::PORTS.iter().position(|p| *p == l.port) {
                    format!("{}.map.{i}", l.node)
                } else {
                    l.node.clone()
                }
            })
        });
        gn.secondary = n.inputs.get(1).and_then(|l| {
            l.as_ref().map(|l| {
                if let Some(i) = crate::texture_maps::PORTS.iter().position(|p| *p == l.port) {
                    format!("{}.map.{i}", l.node)
                } else {
                    l.node.clone()
                }
            })
        });
        if n.kind==crate::mograph_workflow::OUTPUT {
            let owner=crate::mograph_workflow::materialize(&mut next,w,n,&mut native_mograph_pairs)?;
            gn.source=None;gn.secondary=None;gn.layer=Some(owner);g.nodes.push(gn);continue;
        }
        if n.motion_target_3d.is_some(){gn.source=None;gn.secondary=None;}
        if standalone_pattern(n) && gn.source.is_none() {
            let mut layer = editor::blank().compositions.remove(0).layers.remove(0);
            layer.id = editor::unique_layer_id(&next);
            layer.name = format!("{} base", n.name);
            layer.size = [f64::from(w.width), f64::from(w.height)];
            layer.color_linear = if n.effect.as_ref().is_some_and(|e|e.kind==crate::volume::KIND){[0.;4]}else{[0.,0.,0.,1.]};
            let mut carrier = graph::new_node(&g, "source");
            carrier.id = format!("{}.pattern-base", n.id);
            if w.nodes.iter().any(|node| node.id == carrier.id) {
                return Err("Pattern source identity conflicts with an existing node".into());
            }
            carrier.layer = Some(layer.id.clone());
            gn.source = Some(carrier.id.clone());
            let composition = next.composition_mut();
            composition.layer_order.push(layer.id.clone());
            composition.layers.push(layer);
            g.nodes.push(carrier);
        }
        if n.kind == "texture_maps" {
            for (i, port) in crate::texture_maps::PORTS.iter().enumerate() {
                let mut map = gn.clone();
                map.id = format!("{}.map.{i}", n.id);
                map.kind = "texture_map".into();
                map.mode = (*port).into();
                map.maps = n.maps.clone();
                g.nodes.push(map);
            }
            continue;
        }
        if n.motion.is_some() {
            if n.motion.as_ref().is_some_and(|m|m.kind.math()){continue;}
            if materialized_only_children.contains(&n.id){continue;}
            if !w.nodes.iter().filter(|x|reachable.contains(&x.id)).any(|x|x.inputs.iter().flatten().any(|l|l.node==n.id&&!crate::motion_math::signal_port(&l.port))||x.timeline_inputs.iter().flatten().any(|l|l.node==n.id&&!crate::motion_math::signal_port(&l.port))) {continue;}
            let mut chain=Vec::new();
            let mut source=n;
            while let Some(motion)=&source.motion {
                chain.push(motion.clone());
                if chain.len()>32{return Err("Animation chain exceeds 32 operations".into());}
                let link=source.inputs.first().and_then(Option::as_ref).ok_or("Connect a Layer to Motion")?;
                source=w.nodes.iter().find(|node|node.id==link.node).ok_or("Missing Motion source")?;
            }
            chain.reverse();
            let source_id=source.item.as_deref().ok_or("Relink Motion source")?;
            let layer_id=add_bound_layer(&mut next,source,source_id)?;
            editor::feature(&mut next,"transform-2d.v1");
            {
                let layer=next.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).unwrap();
                apply_instance_transform(layer,source);
            }
            // Mesh assets are intrinsically spatial, while independent bound
            // 3D layers preserve their already-authored transforms and keys.
            if source.item_kind=="mesh" && !next.composition().layers.iter().find(|l|l.id==layer_id).unwrap().scene_3d {
                next=crate::scene3d::toggle(&next,&[layer_id.clone()],true).map_err(|e|e.to_string())?;
                let center=[next.composition().width as f64/2.,next.composition().height as f64/2.,0.];
                next.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).unwrap().object_transform.as_mut().unwrap().position=center;
            }
            let layer=next.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).unwrap();
            if chain.iter().any(|m|!m.applicable(layer.scene_3d)){return Err("Motion axis unavailable on this 2D layer; choose X/Y position or scale, or Z rotation".into());}
            if layer.animation_nodes.len()+chain.len()>32{return Err("Layer animation operation limit reached".into());}
            layer.animation_nodes.extend(chain);
            let map=next.extensions.entry("org.aetherflow.node-instances.v1".into()).or_insert_with(||serde_json::json!({}));
            map.as_object_mut().ok_or("Invalid node instance map")?.insert(n.id.clone(),serde_json::json!(layer_id));
            gn.layer=Some(layer_id);
            gn.source=None;
        }
        if n.kind == "layer_transform" {
            let link = n.inputs[0]
                .as_ref()
                .ok_or("Connect a source to Layer Transform")?;
            let source_node = w
                .nodes
                .iter()
                .find(|source| source.id == link.node)
                .ok_or("Missing Layer Transform source")?;
            let source = source_node
                .item
                .as_deref()
                .ok_or("Relink Layer Transform source")?;
            let layer_id = add_bound_layer(&mut next, source_node, source)?;
            editor::feature(&mut next, "transform-2d.v1");
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .expect("Layer Transform inserted its source layer");
            apply_instance_transform(layer, source_node);
            apply_layer_transform(layer, &n.instance);
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.layer = Some(layer_id);
            gn.source = None;
        }
        if n.kind == "sequence" {
            // Compile to ordinary nested composition instances; no evaluator-side edits.
            let mut sequence = next.composition().clone();
            sequence.id = editor::unique_layer_id(&next);
            sequence.name = n.name.clone();
            sequence.layers.clear();
            sequence.layer_order.clear();
            let sequence_id = sequence.id.clone();
            next.compositions.push(sequence);
            next.active_composition = Some(sequence_id.clone());
            editor::feature(&mut next, "layer-timing.v1");
            let mut cursor = 0u32;
            for (index, (segment, link)) in n.segments.iter().zip(&n.inputs).enumerate() {
                if index > 0 {
                    cursor -= n.overlap_frames;
                }
                let link = link.as_ref().ok_or("Connect every sequence segment")?;
                let source_node = w
                    .nodes
                    .iter()
                    .find(|s| s.id == link.node)
                    .ok_or("Missing segment")?;
                let source = source_node.item.as_ref().ok_or("Relink sequence source")?;
                let end_source =
                    Time::new(segment.trim as i64 + segment.frames as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?;
                if let Some(c) = next.compositions.iter().find(|c| &c.id == source) {
                    if end_source.compare(c.duration).is_gt() {
                        return Err("Sequence trim exceeds source composition duration".into());
                    }
                } else if let Some(a) = next.assets.iter().find(|a| &a.id == source) {
                    if !["image", "video", "solid", "vector", "text"].contains(&a.kind.as_str()) {
                        return Err(
                            "Picture Sequence requires image, video or composition sources".into(),
                        );
                    }
                    if a.duration.is_some_and(|d| end_source.seconds() > d) {
                        return Err("Sequence trim exceeds source media duration".into());
                    }
                }
                let id = add_bound_layer(&mut next, source_node, source)?;
                editor::feature(&mut next, "transform-2d.v1");
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == id)
                    .unwrap();
                apply_instance_transform(layer, source_node);
                layer.timing = Some(crate::document::LayerTiming {
                    start: Time::new(cursor as i64 - segment.trim as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?,
                    in_point: Time::new(cursor as i64, w.fps as i64).map_err(|e| e.to_string())?,
                    out_point: Time::new((cursor + segment.frames) as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?,
                });
                if n.overlap_frames > 0 {
                    if index > 0 {
                        layer.tracks.push(crate::document::Track {
                            property: "opacity".into(),
                            interpolation: "linear".into(),
                            keys: [(cursor, 0.), (cursor + n.overlap_frames, 1.)]
                                .into_iter()
                                .map(|(f, v)| {
                                    Ok(crate::document::Key {
                                        tangents: None,
                                        time: Time::new(f as i64, w.fps as i64)
                                            .map_err(|e| e.to_string())?,
                                        value: serde_json::json!(v * source_node.instance.opacity),
                                    })
                                })
                                .collect::<WResult<Vec<_>>>()?,
                        });
                    }
                    if index + 1 < n.segments.len() {
                        let end = cursor + segment.frames;
                        let fades = next
                            .extensions
                            .entry("org.aetherflow.audio-fades.v1".into())
                            .or_insert_with(|| serde_json::json!({}));
                        fades.as_object_mut().ok_or("Invalid audio fades")?.insert(
                            id,
                            serde_json::json!([
                                (end - n.overlap_frames) as f64 / w.fps as f64,
                                end as f64 / w.fps as f64
                            ]),
                        );
                    }
                }
                cursor += segment.frames;
            }
            next.active_composition = Some(cid.clone());
            let (id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &sequence_id).map_err(|e| e.to_string())?
            else {
                unreachable!()
            };
            next = document;
            gn.layer = Some(id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "sequencer" {
            // A duration-following sequence is represented entirely by
            // ordinary composition instances with exact rational timing.
            let schedule = sequencer_schedule(doc, w, n)?;
            let duration = sequencer_duration(&schedule)?;
            let mut sequence = next.composition().clone();
            sequence.id = editor::unique_layer_id(&next);
            sequence.name = n.name.clone();
            sequence.duration = duration;
            sequence.layers.clear();
            sequence.layer_order.clear();
            let sequence_id = sequence.id.clone();
            next.compositions.push(sequence);
            next.active_composition = Some(sequence_id.clone());
            editor::feature(&mut next, "layer-timing.v1");
            let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
            for (link, timing) in n.inputs.iter().zip(schedule) {
                if timing.end.compare(zero).is_le() {
                    return Err(
                        "A Sequencer slot ending before output time zero is invisible".into(),
                    );
                }
                let link = link.as_ref().ok_or("Connect every Sequencer input")?;
                let source_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == link.node && source.kind == "composition")
                    .ok_or("Sequencer accepts Composition Input sources in this version")?;
                let source = source_node
                    .item
                    .as_deref()
                    .ok_or("Relink Sequencer source")?;
                let (layer_id, Command::ReplaceDocument { document }) =
                    editor::instance(&next, source).map_err(|error| error.to_string())?
                else {
                    unreachable!()
                };
                next = document;
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
                    .ok_or("Sequencer child layer missing")?;
                apply_instance_transform(layer, source_node);
                layer.timing = Some(crate::document::LayerTiming {
                    start: timing.start,
                    in_point: if timing.start.compare(zero).is_lt() {
                        zero
                    } else {
                        timing.start
                    },
                    out_point: timing.end,
                });
            }
            next.active_composition = Some(cid.clone());
            let (layer_id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &sequence_id).map_err(|error| error.to_string())?
            else {
                unreachable!()
            };
            next = document;
            let output = next
                .compositions
                .iter_mut()
                .find(|composition| composition.id == cid)
                .ok_or("Workflow output composition missing")?;
            if duration.compare(output.duration).is_gt() {
                output.duration = duration;
            }
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.layer = Some(layer_id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "precomp" {
            let existing_precomp_id = n.item.as_deref().filter(|id| {
                next.compositions
                    .iter()
                    .any(|composition| composition.id == *id)
            });
            let (mut precomp, precomp_id) = if let Some(id) = existing_precomp_id {
                let composition = next
                    .compositions
                    .iter()
                    .find(|composition| composition.id == id)
                    .cloned()
                    .ok_or("Bound Pre-comp composition missing")?;
                (composition, id.to_owned())
            } else {
                let mut composition = next
                    .compositions
                    .iter()
                    .find(|composition| composition.id == cid)
                    .cloned()
                    .ok_or("Workflow output composition missing")?;
                composition.id = editor::unique_layer_id(&next);
                let id = composition.id.clone();
                (composition, id)
            };
            if existing_precomp_id.is_some() {
                if let Some(source) = n.inputs.iter().flatten().find_map(|link| {
                    w.nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .and_then(|source| source.item.as_deref())
                }) {
                    if source == precomp_id {
                        return Err("A Pre-comp cannot contain itself".into());
                    }
                }
                next.compositions
                    .retain(|composition| composition.id != precomp_id);
            }
            precomp.name = n.name.clone();
            precomp.layers.clear();
            precomp.layer_order.clear();
            next.compositions.push(precomp);
            next.active_composition = Some(precomp_id.clone());
            for link in n.inputs.iter().flatten() {
                let source_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == link.node)
                    .ok_or("Missing Pre-comp layer source")?;
                if !direct_visual_source(source_node) {
                    return Err(
                        "Pre-comp currently accepts Object and Composition Input layers".into(),
                    );
                }
                let source = source_node
                    .item
                    .as_deref()
                    .ok_or_else(|| format!("Relink Pre-comp layer: {}", source_node.name))?;
                let child_id = add_bound_layer(&mut next, source_node, source)?;
                let child = next
                    .compositions
                    .iter_mut()
                    .find(|composition| composition.id == precomp_id)
                    .and_then(|composition| {
                        composition
                            .layers
                            .iter_mut()
                            .find(|layer| layer.id == child_id)
                    })
                    .ok_or("Pre-comp child layer missing")?;
                child.name = source_node.name.clone();
                apply_instance_transform(child, source_node);
            }
            next.active_composition = Some(cid.clone());
            let (layer_id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &precomp_id).map_err(|error| error.to_string())?
            else {
                return Err("Could not create Pre-comp instance".into());
            };
            next = document;
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .ok_or("Pre-comp instance layer missing")?;
            layer.name = n.name.clone();
            for axis in 0..2 {
                layer.position[axis] += n.instance.offset[axis];
            }
            layer.transform = n.instance.transform.clone();
            layer.opacity = n.instance.opacity;
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.kind = "source".into();
            gn.layer = Some(layer_id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "scene" {
            let scene_id = editor::unique_layer_id(&next);
            let mut scene = next.composition().clone();
            scene.id = scene_id.clone();
            scene.name = format!("{} · Scene", n.name);
            scene.layers.clear();
            scene.layer_order.clear();
            next.compositions.push(scene);
            next.active_composition = Some(scene_id.clone());
            editor::feature(&mut next, "scene-3d.v1");
            for pair in n.inputs.chunks_exact(2) {
                let geometry = pair[0].as_ref().ok_or("Connect every scene geometry")?;
                let material = pair[1].as_ref().ok_or("Connect every scene material")?;
                let geometry_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == geometry.node && source.kind == "object")
                    .ok_or("Scene geometry must come from an Object node")?;
                let material_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == material.node && source.kind == "material")
                    .ok_or("Scene material must come from a Material node")?;
                if geometry.port != "Geometry"
                    || material.port != "Material"
                    || geometry_node.item_kind != "mesh"
                {
                    return Err("Scene pairs require mesh Geometry and Material outputs".into());
                }
                let source = geometry_node
                    .item
                    .as_ref()
                    .ok_or("Relink scene geometry Object")?;
                let (layer_id, cmd) = editor::instance(&next, source).map_err(|e| e.to_string())?;
                if let Command::ReplaceDocument { document } = cmd {
                    next = document;
                }
                next = crate::scene3d::toggle(&next, std::slice::from_ref(&layer_id), true)
                    .map_err(|e| e.to_string())?;
                editor::feature(&mut next, "object-transform-3d.v1");
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
                    .ok_or("Scene layer missing")?;
                layer.object_transform = Some(Default::default());
                if next.assets.iter().find(|a|&a.id==source).and_then(crate::geometry::recipe).is_some(){
                    let c=next.composition_mut();
                    let center=[c.width as f64*0.5,c.height as f64*0.5,0.];
                    c.layers.iter_mut().find(|l|l.id==layer_id).unwrap().object_transform.as_mut().unwrap().position=center;
                }
                let shared = material_node
                    .material
                    .clone()
                    .ok_or("Missing scene material settings")?;
                let light = crate::lighting::light(&next);
                crate::lighting::set(&mut next, &layer_id, shared, light)
                    .map_err(|e| e.to_string())?;
            }
            next.active_composition = Some(cid.clone());
            let (wrapper, cmd) = editor::instance(&next, &scene_id).map_err(|e| e.to_string())?;
            if let Command::ReplaceDocument { document } = cmd {
                next = document;
            }
            gn.kind = "source".into();
            gn.layer = Some(wrapper);
            gn.source = None;
            gn.secondary = None;
        }
        if [
            "object",
            "text_input",
            "composition",
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
            "mesh_material",
        ]
        .contains(&n.kind.as_str())
        {
            if materialized_only_children.contains(&n.id) {
                continue;
            }
            let geometry = if n.kind == "mesh_material" {
                let link = n.inputs[0].as_ref().ok_or("Connect mesh geometry")?;
                let node = w
                    .nodes
                    .iter()
                    .find(|v| v.id == link.node && v.kind == "object" && v.item_kind == "mesh")
                    .ok_or("Mesh Material currently accepts a mesh Object geometry output")?;
                Some(node)
            } else {
                None
            };
            if geometry.is_none() && flux_placeholder(n) {
                // This solid belongs only to the compiled branch, not to the
                // authored asset list or generator history. Fill the output
                // canvas at 50% sRGB gray, irrespective of requested size.
                let mut layer = editor::blank().compositions.remove(0).layers.remove(0);
                layer.id = editor::unique_layer_id(&next);
                layer.name = format!("{} · neutral gray placeholder", n.name);
                layer.size = [f64::from(w.width), f64::from(w.height)];
                layer.position = [0., 0.];
                layer.color_linear = [0.2158605001139, 0.2158605001139, 0.2158605001139, 1.];
                apply_instance_transform(&mut layer, n);
                gn.layer = Some(layer.id.clone());
                let composition = next.composition_mut();
                composition.layer_order.push(layer.id.clone());
                composition.layers.push(layer);
                g.nodes.push(gn);
                continue;
            }
            let mut source = geometry.unwrap_or(n).item.clone().ok_or_else(|| {
                if n.generation.is_some() {
                    "Generate an image in this node's inspector first".into()
                } else {
                    format!("Relink Object input: {}", n.item_name)
                }
            })?;
            let mut bound = geometry.unwrap_or(n).clone();
            bind(&next, &mut bound, &source)?;
            if geometry.is_none() && outputs(&bound) != outputs(n) {
                return Err(format!("Relink changed input type: {}", n.name));
            }
            if sink.kind == "audio_output" && bound.item_kind == "video" {
                let mut a = next.assets.iter().find(|a| a.id == source).unwrap().clone();
                a.id = editor::unique_layer_id(&next);
                a.kind = "audio".into();
                a.name = format!("{} Audio", a.name);
                source = a.id.clone();
                next.assets.push(a);
            }
            let id = add_bound_layer(&mut next, &bound, &source)?;
            if sink.kind == "geometry_output" {
                next = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)
                    .map_err(|e| e.to_string())?;
                if next.assets.iter().find(|a|a.id==source).and_then(crate::geometry::recipe).is_some(){
                    let c=next.composition_mut();
                    let center=[c.width as f64*0.5,c.height as f64*0.5,0.];
                    let pose=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
                    pose.position=center;pose.rotation=[15.,25.,0.];
                    let light=crate::lighting::light(&next);
                    let mut surface=crate::lighting::surface(&next,&id).unwrap_or_default();
                    surface.smooth=true;
                    crate::lighting::set(&mut next,&id,surface,light).map_err(|e|e.to_string())?;
                }
            }
            if sink.kind=="geometry_output"{
                if !shaders.is_empty(){crate::geometry_material::assign_preview(&mut next,&authored.id,&shaders,&id)?;}
            }
            editor::feature(&mut next, "transform-2d.v1");
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == id)
                .unwrap();
            apply_instance_transform(layer, &bound);
            if n.kind == "mesh_material" {
                layer.scene_3d = true;
                layer.object_transform = Some(Default::default());
                editor::feature(&mut next, "object-transform-3d.v1");
                editor::feature(&mut next, "scene-3d.v1");
                gn.source = None;
                gn.secondary = None;
                let surface = material_surface(&next, w, n)?;
                // Only opt-in geometric normal displacement requires the
                // certified spatial mesh path; leave legacy world-Z graph
                // layer placement and transform semantics unchanged.
                if !surface.maps.displacement_direction.is_default() {
                    next=crate::scene3d::toggle(&next,std::slice::from_ref(&id),true).map_err(|e|e.to_string())?;
                }
                let light = crate::lighting::light(&next);
                crate::lighting::set(&mut next, &id, surface, light).map_err(|e| e.to_string())?;
            }
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(id));
            gn.layer = Some(id);
        }
        if sink.kind == "image_output" || sink.kind == "render_output" {
            if n.kind == "layer_stack" {
                let links: Vec<_> = n.inputs.iter().flatten().collect();
                let mut previous = links.first().ok_or("Connect Layer Stack")?.node.clone();
                for (i, link) in links.iter().enumerate().skip(1) {
                    let mut mix = graph::new_node(&g, "composite");
                    mix.id = format!("{}-stack-{i}", n.id);
                    mix.source = Some(previous);
                    mix.secondary = Some(link.node.clone());
                    previous = mix.id.clone();
                    g.nodes.push(mix);
                }
                gn.kind = "passthrough".into();
                gn.source = Some(previous);
                gn.secondary = None;
            }
            if n.kind == "composition" {
                let connected: Vec<_> = n.inputs.iter().flatten().collect();
                gn.source = None;
                gn.secondary = None;
                if !connected.is_empty() {
                    gn.id = format!("{}-composition-source", n.id);
                    let mut previous = gn.id.clone();
                    g.nodes.push(gn);
                    for (index, link) in connected.iter().enumerate() {
                        let mut mix = graph::new_node(&g, "composite");
                        mix.id = if index + 1 == connected.len() {
                            n.id.clone()
                        } else {
                            format!("{}-input-{index}", n.id)
                        };
                        mix.name = format!("{} · input {}", n.name, index + 1);
                        mix.source = Some(previous);
                        mix.secondary = Some(link.node.clone());
                        previous = mix.id.clone();
                        g.nodes.push(mix);
                    }
                    continue;
                }
            }
            g.nodes.push(gn);
        }
    }
    if sink.kind == "image_output" || sink.kind == "render_output" {
        graph::store(&mut next, &g);
    }
    let sequences: Vec<_> = w
        .nodes
        .iter()
        .filter(|n| reachable.contains(&n.id) && n.kind == "sequence")
        .collect();
    if !sequences.is_empty() {
        let audible: Vec<_> = sequences.iter().filter(|n| n.sequence_audio).collect();
        if !audible.is_empty() {
            if audible.len() != 1
                || sink
                    .inputs
                    .first()
                    .and_then(Option::as_ref)
                    .is_none_or(|l| l.node != audible[0].id)
            {
                return Err("Audio Sequence must connect directly to Viewer or Render; audio through image processing branches is not supported".into());
            }
            let source_layer = g
                .nodes
                .iter()
                .find(|n| n.id == audible[0].id)
                .and_then(|n| n.layer.clone())
                .ok_or("Missing sequence audio source")?;
            let policy = next
                .extensions
                .entry("org.aetherflow.audio-routing.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            policy
                .as_object_mut()
                .ok_or("Invalid sequence audio routing")?
                .insert(cid.clone(), serde_json::json!([source_layer]));
        } else {
            let policy = next
                .extensions
                .entry("org.aetherflow.picture-only.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            policy
                .as_object_mut()
                .ok_or("Invalid picture-only audio policy")?
                .insert(cid.clone(), serde_json::Value::Bool(true));
        }
    }
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, cid))
}

/// Evaluate one workflow image branch through the normal graph renderer. The
/// temporary output node is local to this evaluation and is never added to the
/// authored workflow.
pub fn evaluate_image_branch(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
) -> WResult<crate::render::Image> {
    evaluate_image_branch_cancelable(doc, w, node_id, port, time, &|| false)
}

pub fn evaluate_image_branch_cancelable(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> WResult<crate::render::Image> {
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut branch = image_branch_canvas(w,node_id);
    // A full book may contain unrelated editable branches. Compile only the
    // reachable branch when a temporary image sink would exceed the authored limit.
    if branch.nodes.len()>=MAX_WORKFLOW_NODES {
        let reachable=reachable_nodes(w,node_id)?;
        if reachable.len()>=MAX_WORKFLOW_NODES{return Err("Selected image branch needs room for an output node; split the branch".into());}
        branch.nodes.retain(|n|reachable.contains(&n.id));
    }
    let mut output = new_node(&branch, "image_output");
    output.inputs = vec![Some(Link {
        node: node_id.into(),
        port: port.into(),
    })];
    let output_id = output.id.clone();
    branch.nodes.push(output);
    let (built, composition) = build_preview(doc, &branch, &output_id)?;
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut isolated = built;
    isolated.active_composition = Some(composition);
    crate::render::at_time_cancelable(&isolated, time, cancelled).map_err(|e| e.to_string())
}

/// Strict resident-GPU evaluation of one workflow image branch, ending at the
/// requested source node/port and preserving the normal Workflow composition
/// semantics without a CPU pixel readback.
pub fn evaluate_image_branch_gpu_cancelable(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> WResult<crate::gpu_frame::GpuFrame> {
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut branch = image_branch_canvas(w,node_id);
    // A full book may contain unrelated editable branches. Compile only the
    // reachable branch when a temporary image sink would exceed the authored limit.
    if branch.nodes.len()>=MAX_WORKFLOW_NODES {
        let reachable=reachable_nodes(w,node_id)?;
        if reachable.len()>=MAX_WORKFLOW_NODES{return Err("Selected image branch needs room for an output node; split the branch".into());}
        branch.nodes.retain(|n|reachable.contains(&n.id));
    }
    let mut output = new_node(&branch, "image_output");
    output.inputs = vec![Some(Link {
        node: node_id.into(),
        port: port.into(),
    })];
    let output_id = output.id.clone();
    branch.nodes.push(output);
    let (built, composition) = build_preview(doc, &branch, &output_id)?;
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut isolated = built;
    isolated.active_composition = Some(composition);
    crate::render::at_time_gpu_cancelable(&isolated, time, cancelled)
        .map_err(|error| error.to_string())
}

/// Material-map cold path only. Source-free stationary stock branches already
/// qualified for the exact time-domain witness may compile against a tiny
/// disposable document instead of repeatedly rebuilding unrelated geometry,
/// timeline bridges and project folders. The native compiler and renderer,
/// actual requested time, output role and working precision are unchanged.
fn detached_static_material_branch(doc:&Document,w:&Workflow,node:&str,port:&str,time:Time)->Option<(Document,Workflow,String)>{
    let registry=crate::plugin_api::external_effect_generation()?;
    static_procedural_material_time(doc,w,node,time,registry)?;
    let reachable=workflow_upstream_nodes(w,node);
    for id in &reachable{
        let n=w.nodes.iter().find(|n|&n.id==id)?;
        // Match the native preview's conservative source-free exclusions.
        if n.light_link.is_some()||n.material_face_selection||n.caption_style.is_some()
            ||!n.caption_key.is_empty()||n.sequence_audio||n.overlap_frames!=0{return None;}
        if n.kind=="effect"&&n.inputs.first().is_none_or(Option::is_none){
            if !standalone_pattern(n)||w.nodes.iter().any(|other|other.id==format!("{}.pattern-base",n.id)){return None;}
        }
    }
    // Exact validated outer render document or full validation on all
    // authoring/direct-call/temporary-clone paths. If uncertain, keep ordinary
    // evaluation, including its original diagnostics and source checks.
    if !crate::render::material_source_validated_here(doc)&&doc.validate().is_err(){return None;}
    let mut branch=image_branch_canvas(w,node);
    let mut output=new_node(&branch,"image_output");
    output.inputs=vec![Some(Link{node:node.into(),port:port.into()})];
    let output_id=output.id.clone();
    branch.nodes.push(output);
    branch.nodes.retain(|n|reachable.contains(&n.id)||n.id==output_id);
    let mut detached=editor::blank();
    detached.document_id=doc.document_id.clone();
    if crate::precision::explicit(doc){crate::precision::set(&mut detached,crate::precision::depth(doc)).ok()?;}
    Some((detached,branch,output_id))
}

/// Same GPU material evaluator, with a strict source-free compiler shortcut.
/// A compile refusal falls back to the existing whole-project path; actual
/// render errors/cancellation are never converted to a successful fallback.
pub(crate) fn evaluate_material_image_branch_gpu_cancelable(
    doc:&Document,w:&Workflow,node:&str,port:&str,time:Time,cancelled:&dyn Fn()->bool
)->WResult<crate::gpu_frame::GpuFrame>{
    if cancelled(){return Err("Workflow input render cancelled".into());}
    certified_grid_branch(w,node)?;
    if contains_grid_branch(w,node){
        let Some((plugin,true))=crate::plugin_api::external_effect_plugin(crate::effects::GRID_ID) else{return Err("Exact shipped Grid mask is not enabled".into());};
        let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).map_err(|e|e.to_string())?;
        if !crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader){return Err("Only byte-verified shipped Grid mask is admitted for native material maps".into());}
    }
    if let Some((detached,branch,output))=detached_static_material_branch(doc,w,node,port,time){
        if cancelled(){return Err("Workflow input render cancelled".into());}
        if let Ok((mut built,composition))=build_preview(&detached,&branch,&output){
            built.active_composition=Some(composition);
            crate::profile_capture::count("3D material detached source-free branch compiled",1);
            return crate::render::at_time_gpu_cancelable(&built,time,cancelled).map_err(|e|e.to_string());
        }
    }
    crate::profile_capture::count("3D material whole-project branch compile fallback",1);
    evaluate_image_branch_gpu_cancelable(doc,w,node,port,time,cancelled)
}

/// Build explicit render branches from one immutable source revision.
/// These share a time range; this is not a timed sequencer or Cartesian product.
pub fn render_batch(doc: &Document, workflow: &Workflow) -> WResult<Vec<(String, Document)>> {
    let outputs: Vec<_> = workflow
        .nodes
        .iter()
        .filter(|n| n.kind == "render_output")
        .collect();
    if outputs.is_empty() || outputs.len() > 32 {
        return Err("Choose between 1 and 32 Render outputs".into());
    }
    let safe = |name: &str| -> String {
        let s: String = name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if s.is_empty() {
            "Output".into()
        } else {
            s
        }
    };
    let mut result = vec![];
    for (index, output) in outputs.iter().enumerate() {
        let (mut document, _) = build(doc, workflow, &output.id)?;
        document.composition_mut().name = format!("{} · {}", workflow.name, output.name)
            .chars()
            .take(128)
            .collect();
        document.validate().map_err(|e| e.to_string())?;
        let name = format!(
            "{}-{:02}-{}",
            safe(&workflow.name),
            index + 1,
            safe(&output.name)
        );
        result.push((name, document));
    }
    Ok(result)
}

#[cfg(test)]
mod timeline_bridge_semantics_tests {
    use super::*;

    fn old_timeline_source_fingerprint(
        doc: &Document,
        workflow: &Workflow,
        source_node: &str,
    ) -> WResult<String> {
        let reachable = workflow_upstream_nodes(workflow, source_node);
        let nodes: Vec<_> = workflow
            .nodes
            .iter()
            .filter(|node| reachable.contains(&node.id))
            .map(|node| {
                let mut node = node.clone();
                node.position = [0.0, 0.0];
                node.timeline_inputs.clear();
                node
            })
            .collect();
        let bytes = serde_json::to_vec(&(
            &workflow.name,
            workflow.width,
            workflow.height,
            workflow.fps,
            workflow.frames,
            nodes,
            composition_dependency_fingerprint(doc, workflow, &reachable)?,
        ))
        .map_err(|error| error.to_string())?;
        let digest = crate::particle_bake::sha256(&bytes);
        Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn effect_bridge() -> (Document, Book, String, String, usize) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = new_workflow("bridge-semantics", "Bridge Semantics");
        let mut target = new_node(&workflow, "composition");
        bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = new_node(&workflow, "object");
        bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut effect = new_node(&workflow, "effect:invert");
        effect.inputs = vec![Some(Link {
            node: source_id,
            port: "Image".into(),
        })];
        let effect_id = effect.id.clone();
        workflow.nodes.push(effect);
        let book = Book {
            version: 1,
            workflows: vec![workflow],
        };
        store(&mut doc, &book).unwrap();
        let doc =
            connect_timeline_input(&doc, "bridge-semantics", &target_id, 0, &effect_id, "Image")
                .unwrap();
        let book = read(&doc).unwrap();
        (doc, book, target_id, effect_id, 0)
    }

    #[test]
    fn old_bridge_fingerprint_refreshes_graph_output_instance_on_store() {
        let (mut doc, mut book, _target, source_id, _) = effect_bridge();
        let workflow = &mut book.workflows[0];
        let source = workflow
            .nodes
            .iter_mut()
            .find(|node| node.id == source_id)
            .unwrap();
        source.instance.offset = [30.0, 0.0];
        let old_fingerprint = old_timeline_source_fingerprint(&doc, workflow, &source_id).unwrap();
        store_raw(&mut doc, &book).unwrap();
        let mut bridges = timeline_bridges(&doc).unwrap();
        bridges.bridges[0].source_fingerprint = old_fingerprint.clone();
        store_timeline_bridges(&mut doc, &bridges).unwrap();

        store(&mut doc, &book).unwrap();

        let migrated = timeline_bridges(&doc).unwrap();
        let bridge = &migrated.bridges[0];
        let wrapper_id = bridge.instance_composition.as_deref().unwrap();
        let wrapper = doc
            .compositions
            .iter()
            .find(|composition| composition.id == wrapper_id)
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| layer.id == bridge.instance_layer.as_deref().unwrap())
            .unwrap();
        assert_eq!(inner.position[0], 30.0);
        assert_ne!(bridge.source_fingerprint, old_fingerprint);
    }
}

#[cfg(test)]
mod composition_dependency_limit_tests {
    use super::*;

    fn document_with_composition_links(child_count: usize) -> (Document, String) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let asset_id = doc.assets[0].id.clone();
        let (_, Command::ReplaceDocument { document }) = editor::instance(&doc, &asset_id).unwrap()
        else {
            panic!("expected instance document edit");
        };
        doc = document;
        let root_id = doc.composition().id.clone();
        let root_template = doc.composition().clone();
        let link_template = doc.composition().layers[0].clone();
        let mut root = root_template.clone();
        root.layers.clear();
        root.layer_order.clear();
        doc.compositions
            .retain(|composition| composition.id != root_id);
        for index in 0..child_count {
            let child_id = format!("dependency-child-{index}");
            let mut child = root_template.clone();
            child.id = child_id.clone();
            child.name = child_id.clone();
            child.layers.clear();
            child.layer_order.clear();
            let mut link = link_template.clone();
            link.id = format!("dependency-link-{index}");
            link.source = Some(child_id);
            root.layer_order.push(link.id.clone());
            root.layers.push(link);
            doc.compositions.push(child);
        }
        doc.compositions.push(root);
        (doc, root_id)
    }

    #[test]
    fn composition_dependency_count_limit_accepts_32_and_refuses_33() {
        let (doc, root_id) = document_with_composition_links(31);
        let mut collected = BTreeSet::new();
        collect_composition_dependencies(&doc, &root_id, 1, &mut BTreeSet::new(), &mut collected)
            .unwrap();
        assert_eq!(collected.len(), 32);

        let (doc, root_id) = document_with_composition_links(32);
        let mut collected = BTreeSet::new();
        let error = collect_composition_dependencies(
            &doc,
            &root_id,
            1,
            &mut BTreeSet::new(),
            &mut collected,
        )
        .unwrap_err();
        assert!(error.contains("too many compositions"));
    }

    #[test]
    fn composition_dependency_depth_limit_accepts_8_and_refuses_9() {
        let (mut doc, root_id) = document_with_composition_links(1);
        let template = doc.compositions[0].clone();
        let link_template = doc.compositions.last().unwrap().layers[0].clone();
        let mut previous = root_id.clone();
        for index in 1..8 {
            let id = format!("depth-child-{index}");
            let mut child = template.clone();
            child.id = id.clone();
            child.name = id.clone();
            child.layers.clear();
            child.layer_order.clear();
            let mut link = link_template.clone();
            link.id = format!("depth-link-{index}");
            link.source = Some(id.clone());
            let parent = doc
                .compositions
                .iter_mut()
                .find(|composition| composition.id == previous)
                .unwrap();
            parent.layer_order = vec![link.id.clone()];
            parent.layers = vec![link];
            doc.compositions.push(child);
            previous = id;
        }
        let mut collected = BTreeSet::new();
        collect_composition_dependencies(&doc, &root_id, 1, &mut BTreeSet::new(), &mut collected)
            .unwrap();
        assert_eq!(collected.len(), 8);

        let id = "depth-child-8".to_string();
        let mut child = template;
        child.id = id.clone();
        child.name = id.clone();
        child.layers.clear();
        child.layer_order.clear();
        let mut link = link_template;
        link.id = "depth-link-8".into();
        link.source = Some(id.clone());
        let parent = doc
            .compositions
            .iter_mut()
            .find(|composition| composition.id == previous)
            .unwrap();
        parent.layer_order = vec![link.id.clone()];
        parent.layers = vec![link];
        doc.compositions.push(child);
        let error = collect_composition_dependencies(
            &doc,
            &root_id,
            1,
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
        )
        .unwrap_err();
        assert!(error.contains("nesting exceeds eight"));
    }
}

#[cfg(any(test,afs_material_prep_qualification))]
#[cfg_attr(test,test)]
pub fn scoped_material_witness_is_cpu_only_revision_time_role_media_and_clone_safe(){
    let mut doc=editor::blank();let dir=std::env::temp_dir().join(format!("af-prep-witness-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();let file=dir.join("source.png");
    image::RgbaImage::from_pixel(8,8,image::Rgba([10,30,40,255])).save(&file).unwrap();
    let item=crate::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(file.to_string_lossy().into_owned()),duration:None,id:"witness-source".into(),name:"Still".into(),kind:"image".into(),size:[8.,8.],color_linear:[1.;4]};
    doc.assets.push(item);editor::feature(&mut doc,"project-items.v1");editor::feature(&mut doc,"media-sources.v1");
    let mut w=new_workflow("prep-witness","Prep Witness");let mut source=new_node(&w,"project_source");bind(&doc,&mut source,"witness-source").unwrap();let id=source.id.clone();w.nodes.push(source);
    store(&mut doc,&Book{version:1,workflows:vec![w]}).unwrap();
    let t=Time::new(0,1).unwrap();let t1=Time::new(1,24).unwrap();let f=|d:&Document,w:&Workflow,t,role,mips|image_branch_cache_key(d,w,&id,"Image",role,t,mips,1).unwrap();
    let cold=f(&doc,&read(&doc).unwrap().workflows[0],t,"Image",false);
    let mut changed=doc.clone();changed.extensions.insert("org.test.witness".into(),serde_json::json!({"value":3}));
    {
      let _scope=begin_material_preparation_scope(&doc);let book=read_material_book(&doc).unwrap();let w=&book.workflows[0];
      assert_eq!(cold,f(&doc,w,t,"Image",false));
      let req=scoped_branch_request(&doc,w,&id,"Image","Image",t,false,1,false).unwrap();assert_eq!(scoped_branch_get(&doc,&req),Some(cold.clone()));
      assert_ne!(cold,f(&doc,w,t1,"Image",false));assert_ne!(cold,f(&doc,w,t,"Roughness",false));assert_ne!(cold,f(&doc,w,t,"Image",true));
      let detached=w.clone();assert!(scoped_branch_request(&doc,&detached,&id,"Image","Image",t,false,1,false).is_none());
      {
       let _nested=begin_material_preparation_scope(&changed);let b=read_material_book(&changed).unwrap();assert_ne!(cold,f(&changed,&b.workflows[0],t,"Image",false));assert!(scoped_branch_get(&doc,&req).is_none());
      }
      assert_eq!(scoped_branch_get(&doc,&req),Some(cold.clone()));
      image::RgbaImage::from_pixel(12,8,image::Rgba([200,40,0,255])).save(&file).unwrap();
      assert!(scoped_branch_get(&doc,&req).is_none());let next=f(&doc,w,t,"Image",false);assert_ne!(cold,next);assert_eq!(scoped_branch_get(&doc,&req),Some(next));
    }
    assert!(SCOPED_CONTEXT.with(|c|c.borrow().is_none()));std::fs::remove_dir_all(&dir).unwrap();
}
