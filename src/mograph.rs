//! MoGraph is a typed projection of the native modifier list.
//! The list alone owns instance order and keyframes. Field wires use stable IDs.
use crate::{
    document::{Composition, Document, Layer, Time},
    editor, error,
    modifiers::Modifier,
    Result,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap,BTreeSet};

pub const FEATURE: &str = "mograph.v1";
pub const MATRIX_3D_FEATURE:&str="mograph-matrix-depth.v1";
pub const UNIFIED_INSTANCE_FEATURE:&str="mograph-unified-instance.v1";
pub const SURFACE_PLACEMENT_FEATURE:&str="mograph-surface-placement.v1";
pub const RADIAL_INSTANCE_FEATURE:&str="mograph-radial-instance.v1";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum RadialAxis{X,Y,#[default] Z}
impl RadialAxis{pub(crate) fn index(self)->usize{match self{Self::X=>0,Self::Y=>1,Self::Z=>2}}}
pub fn radial_parameter(p:&str)->bool{matches!(p,"radialRadius"|"radialArc"|"radialOffset")}
pub fn uses_radial(m:&Modifier)->bool{matches!(m.node,Some(Node::Radial{..}))}
pub fn radial_pose(axis:RadialAxis,orient:bool,radius:f64,arc:f64,offset:f64,copy:u32,copies:u32)->([f64;3],[f64;3]){
    // Full circle is half-open: no duplicate first/last; partial arc includes both ends.
    let divisor=if arc==360.{copies.max(1)}else{copies.saturating_sub(1).max(1)};
    let angle=offset+arc*f64::from(copy)/f64::from(divisor);
    let (s,c)=angle.to_radians().sin_cos();let a=axis.index();let i=(a+1)%3;let j=(a+2)%3;
    let mut translation=[0.;3];translation[i]=radius*c;translation[j]=radius*s;
    let mut rotation=[0.;3];if orient{rotation[a]=angle;}
    (translation,rotation)
}
/// Additional native surface behavior; omitted retains exact Review62 area sampling.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum SurfaceMode{#[default] Area,Vertices,FaceCenters}
#[derive(Clone,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct SurfacePlacement{
    pub mode:SurfaceMode,
    #[serde(default,skip_serializing_if="surface_false")]
    pub align_normal:bool,
    /// Optional native unmodified Cube root-face indices in quad_model::FACES order.
    /// Empty means no visible Face Centers; retained candidates preserve stable IDs.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub faces:Option<Vec<u8>>,
}

fn surface_false(v:&bool)->bool{!*v}
pub const FIELD_LAYER_FEATURE:&str="mograph-field-layers.v1";
pub const SOURCE_ANIMATION_FEATURE:&str="mograph-source-animation.v1";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Source {
    Layer(String),
    Item(String),
    Mesh(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Spherical,
    Linear,
    Noise,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub enum FieldBlend { Add, Multiply, Min, Max, Subtract }
/// Individual contribution controls on the owning Field Stack. Absence is
/// exactly the legacy full-strength, uninverted sample. The keys are the
/// actual ordered leaf Field IDs, not new field objects or copied gizmos.
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct FieldLayerSettings {
    #[serde(default="full_field_weight")]
    pub weight:f64,
    #[serde(default)]
    pub inverted:bool,
}
fn full_field_weight()->f64{1.}
impl Default for FieldLayerSettings{fn default()->Self{Self{weight:1.,inverted:false}}}
impl FieldLayerSettings{
    pub fn valid(self)->bool{self.weight.is_finite()&&(0.0..=1.0).contains(&self.weight)}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Node {
    Input(Source),
    Grid {
        rows: u32,
    },
    Path {
        layer: String,
        orient: bool,
        wrap: bool,
    },
    Randomize,
    Field(Field),
    FieldStack { sources:Vec<String>, blend:FieldBlend },
    Surface { layer:String },
    Radial { axis:RadialAxis, orient:bool },
}
#[derive(Debug, PartialEq)]
pub enum Wire<'a> {
    Content(&'a Source, &'a str),
    Instances(&'a str, &'a str),
    Curve(&'a str, &'a str),
    Surface(&'a str, &'a str),
    Weight(&'a str, &'a str),
    Output(&'a str),
}
/// Opt-in first-class single-stream instance wiring on the required Input.
/// Absence retains the historical implicit ordered stack byte-for-byte.
pub const INSTANCE_CHAIN_FEATURE:&str="mograph-instance-chain.v1";
#[derive(Clone,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct InstanceChain {
    /// Target stage ID -> upstream stage ID. Missing input is disconnected.
    pub links:BTreeMap<String,String>,
    /// Missing Output connection is disconnected; no generated instances.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub output:Option<String>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum InstanceTarget{Stage(String),Output}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct InstanceEdge{pub from:String,pub target:InstanceTarget}
pub fn is_field(m:&Modifier)->bool{matches!(m.node,Some(Node::Field(_)|Node::FieldStack{..}))}
fn instance_stage(m:&Modifier)->bool{!is_field(m)}
pub fn is_distribution(m:&Modifier)->bool{matches!(m.kind.as_str(),"array"|"grid"|"path"|"surface"|"radial")}
pub fn uses_unified(m:&Modifier)->bool{matches!(m.node,Some(Node::FieldStack{..}|Node::Surface{..}|Node::Radial{..}))||(is_distribution(m)&&m.field_id.is_some())}
pub fn field_affects(l:&Layer,consumer:&Modifier,id:&str)->bool{
    let Some(source)=consumer.field_id.as_deref()else{return false;};
    source==id||l.modifiers.iter().any(|m|m.id==source&&m.enabled&&matches!(&m.node,Some(Node::FieldStack{sources,..})if sources.iter().any(|s|s==id)))
}
fn chain_error(message:&str)->crate::Error{error("INVALID_MOGRAPH_CONNECTION","instanceChain",message)}
impl InstanceChain{
    pub fn legacy(stack:&[Modifier])->Result<Self>{
        let input=stack.first().filter(|m|matches!(m.node,Some(Node::Input(_)))).ok_or_else(||chain_error("Required native Input missing"))?;
        let mut chain=Self::default();let mut last=input.id.clone();
        for m in stack.iter().skip(1).filter(|m|instance_stage(m)){chain.links.insert(m.id.clone(),last);last=m.id.clone();}
        chain.output=Some(last);Ok(chain)
    }
    pub fn get(&self,target:&InstanceTarget)->Option<&str>{match target{InstanceTarget::Stage(id)=>self.links.get(id).map(String::as_str),InstanceTarget::Output=>self.output.as_deref()}}
    fn set(&mut self,target:&InstanceTarget,from:Option<String>){match target{InstanceTarget::Stage(id)=>{if let Some(src)=from{self.links.insert(id.clone(),src);}else{self.links.remove(id);}},InstanceTarget::Output=>self.output=from}}
    pub fn edge_from(&self,from:&str)->Option<InstanceTarget>{
        self.links.iter().find(|(_,src)|src.as_str()==from).map(|(to,_)|InstanceTarget::Stage(to.clone()))
            .or_else(||(self.output.as_deref()==Some(from)).then_some(InstanceTarget::Output))
    }
    pub fn validate(&self,stack:&[Modifier])->Result<()>{
        let Some(input)=stack.first().filter(|m|matches!(m.node,Some(Node::Input(_))))else{return Err(chain_error("Required native Input missing"));};
        let stages=stack.iter().filter(|m|instance_stage(m)).map(|m|m.id.as_str()).collect::<BTreeSet<_>>();
        if self.links.len()>=stack.len(){return Err(chain_error("Too many native instance connections"));}
        let mut outgoing=BTreeSet::new();
        for (to,from) in &self.links{
            if to==&input.id||to==from||!stages.contains(to.as_str())||!stages.contains(from.as_str())||!outgoing.insert(from.as_str()){
                return Err(chain_error("Invalid or branching typed instance connection"));
            }
        }
        if let Some(src)=&self.output{if !stages.contains(src.as_str())||!outgoing.insert(src.as_str()){return Err(chain_error("Invalid or branching Output connection"));}}
        // Reject cycles even in disconnected groups, not just the output chain.
        for start in self.links.keys(){let mut seen=BTreeSet::new();let mut current=start.as_str();
            while let Some(previous)=self.links.get(current){if !seen.insert(current){return Err(chain_error("Instance connection would make a cycle"));}current=previous;}
        }
        Ok(())
    }
    /// Resolve the one complete Input→Output path. A detached partial chain
    /// is retained as authored connectivity but never produces instances.
    pub fn stages<'a>(&self,stack:&'a[Modifier])->Result<Option<Vec<&'a Modifier>>>{
        self.validate(stack)?;
        let input=&stack[0].id;let Some(mut current)=self.output.as_deref()else{return Ok(None);};
        let mut ordered=Vec::new();
        while current!=input{let Some(m)=stack.iter().find(|m|m.id==current&&instance_stage(m))else{return Err(chain_error("Unknown instance stage"));};
            ordered.push(m);let Some(previous)=self.links.get(current)else{return Ok(None);};current=previous;
        }
        ordered.reverse();Ok(Some(ordered))
    }
    pub fn connect(&mut self,stack:&[Modifier],from:&str,target:InstanceTarget)->Result<()>{
        let mut next=self.clone();
        if let Some(previous)=next.edge_from(from){next.set(&previous,None);}
        next.set(&target,Some(from.into()));next.validate(stack)?;*self=next;Ok(())
    }
    pub fn disconnect(&mut self,edge:&InstanceEdge)->Result<()>{
        if self.get(&edge.target)!=Some(edge.from.as_str()){return Err(chain_error("Connection changed; select current wire"));}
        self.set(&edge.target,None);Ok(())
    }
    /// Insert an existing/detached stage into a specific typed wire. If it
    /// was in a connected chain, bridge its own old predecessor/successor
    /// first; no node/track is deleted and no unrelated edge is changed.
    pub fn insert(&mut self,stack:&[Modifier],stage:&str,edge:&InstanceEdge)->Result<()>{
        if stack.first().is_none_or(|m|m.id==stage)||!stack.iter().any(|m|m.id==stage&&instance_stage(m))||edge.from==stage||edge.target==InstanceTarget::Stage(stage.into())||self.get(&edge.target)!=Some(edge.from.as_str()){
            return Err(chain_error("Insert requires an editable stage and a different current Instances wire"));
        }
        let mut next=self.clone();let target=InstanceTarget::Stage(stage.into());
        let predecessor=next.get(&target).map(str::to_owned);let successor=next.edge_from(stage);
        next.set(&target,None);if let Some(successor)=successor{next.set(&successor,predecessor);}
        if next.get(&edge.target)!=Some(edge.from.as_str()){return Err(chain_error("Insertion wire changed while removing old stage"));} 
        next.set(&target,Some(edge.from.clone()));next.set(&edge.target,Some(stage.into()));next.validate(stack)?;*self=next;Ok(())
    }
    pub fn prune_removed(&mut self,stack:&[Modifier]){
        let ids=stack.iter().filter(|m|instance_stage(m)).map(|m|m.id.as_str()).collect::<BTreeSet<_>>();
        self.links.retain(|to,from|ids.contains(to.as_str())&&ids.contains(from.as_str()));
        if self.output.as_deref().is_some_and(|id|!ids.contains(id)){self.output=None;}
    }
    /// Normal new-node convenience: append to a complete chain; if Output
    /// is disconnected, the added node remains detached for explicit wiring.
    pub fn append_new(&mut self,stack:&[Modifier],id:&str)->Result<()>{
        if !stack.iter().any(|m|m.id==id&&instance_stage(m)) {return Ok(());}
        if self.stages(stack)?.is_none(){return Ok(());}
        let previous=self.output.clone().ok_or_else(||chain_error("Missing Output"))?;
        self.links.insert(id.into(),previous);self.output=Some(id.into());self.validate(stack)
    }
}
/// Preserve the explicit graph through ordinary stack add/remove operations.
/// Storage reordering is not an implicit connection edit. Newly added stages
/// append to complete Output by default; inserted explicitly wired stages
/// are not appended a second time.
pub fn reconcile_instance_stack(previous:&[Modifier],next:&mut[Modifier])->Result<()>{
    let Some(mut chain)=next.first().and_then(|m|m.instance_chain.clone())else{return Ok(());};
    chain.prune_removed(next);
    let old=previous.iter().map(|m|m.id.as_str()).collect::<BTreeSet<_>>();
    let added=next.iter().filter(|m|!old.contains(m.id.as_str())&&instance_stage(m)&&!matches!(m.node,Some(Node::Input(_)))).map(|m|m.id.clone()).collect::<Vec<_>>();
    for id in added{
        if chain.links.contains_key(&id)||chain.edge_from(&id).is_some(){continue;}
        chain.append_new(next,&id)?;
    }
    chain.validate(next)?;
    next[0].instance_chain=Some(chain);Ok(())
}
pub fn explicit_chain(layer:&Layer)->Option<&InstanceChain>{
    layer.modifiers.first().filter(|m|matches!(m.node,Some(Node::Input(_))))?.instance_chain.as_ref()
}
/// The ordinary legacy layer modifier order is unchanged. Explicit instance
/// graphs execute only their complete typed path; detached stages are never
/// interpreted as hidden sequential modifiers, even in layer-only CPU APIs.
pub fn execution_stages(layer:&Layer)->Result<Option<Vec<&Modifier>>>{
    if let Some(chain)=explicit_chain(layer){chain.stages(&layer.modifiers)}
    else{Ok(Some(layer.modifiers.iter().filter(|m|!is_field(m)&&!matches!(m.node,Some(Node::Input(_)))).collect()))}
}
pub fn stage_executes(layer:&Layer,id:&str)->bool{
    execution_stages(layer).ok().flatten().is_some_and(|stages|stages.iter().any(|m|m.id==id&&m.enabled))
}
pub fn source(layer: &Layer) -> Option<&Source> {
    match layer.modifiers.first()?.node.as_ref()? {
        Node::Input(s) => Some(s),
        _ => None,
    }
}
pub fn wires(layer: &Layer) -> Vec<Wire<'_>> {
    let Some(s) = source(layer) else {
        return vec![];
    };
    let mut last = layer.modifiers[0].id.as_str();
    let mut out = vec![Wire::Content(s, last)];
    if let Some(chain)=explicit_chain(layer){
        for (to,from) in &chain.links{out.push(Wire::Instances(from,to));}
        for m in layer.modifiers.iter().skip(1){
            if let Some(Node::Path{layer,..})=&m.node{out.push(Wire::Curve(layer,&m.id));}
            if let Some(Node::Surface{layer})=&m.node{out.push(Wire::Surface(layer,&m.id));}
            if let Some(Node::FieldStack{sources,..})=&m.node{for id in sources{out.push(Wire::Weight(id,&m.id));}}
            if let Some(id)=&m.field_id{out.push(Wire::Weight(id,&m.id));}
        }
        if let Some(src)=&chain.output{out.push(Wire::Output(src));}
        return out;
    }
    for m in layer.modifiers.iter().skip(1) {
        if is_field(m) {
            if let Some(Node::FieldStack{sources,..})=&m.node{for id in sources{out.push(Wire::Weight(id,&m.id));}}
            continue;
        }
        out.push(Wire::Instances(last, &m.id));
        if let Some(Node::Path { layer, .. }) = &m.node {
            out.push(Wire::Curve(layer, &m.id))
        }
        if let Some(Node::Surface{layer})=&m.node{out.push(Wire::Surface(layer,&m.id));}
        if let Some(id) = &m.field_id {
            out.push(Wire::Weight(id, &m.id));
        }
        last = &m.id;
    }
    out.push(Wire::Output(last));
    out
}
fn invalid(id: &str) -> crate::Error {
    error("INVALID_MOGRAPH",id,"Use a supported layer or item, a single input and compatible fields. Mesh planning requires a 3D mesh source.")
}
/// Source effects must be self-contained, stateless native 2D operations.
/// No other-layer, graph, simulation or tracking dependencies may be rebound
/// to a disposable instance ID. Match the built-in package as well as its
/// legacy identifier; trust and feature checks remain in the normal renderer.
pub fn source_effect_supported(e: &crate::document::Effect) -> bool {
    use crate::{effects as fx, plugin_api as p};
    let k = p::external_replacement_for_legacy_effect(&e.kind).unwrap_or(&e.kind);
    let safe = matches!(k,
        p::BUILTIN_COLOR_GAIN_ID | p::BUILTIN_INVERT_ID |
        p::BUILTIN_EXPOSURE_ID | p::BUILTIN_GRAYSCALE_ID |
        p::BUILTIN_CONTRAST_ID | p::BUILTIN_SATURATION_ID |
        p::BUILTIN_HUE_ID | p::BUILTIN_LEVELS_ID |
        p::BUILTIN_HUE_SATURATION_ID | p::BUILTIN_TINT_ID | p::BUILTIN_CURVES_ID |
        fx::FILL_ID | fx::CHANNEL_MIXER_ID | fx::POSTERIZE_ID |
        fx::THRESHOLD_ID | fx::BRIGHTNESS_CONTRAST_ID | fx::VIBRANCE_ID |
        fx::BLACK_WHITE_ID | fx::TRITONE_ID | fx::COLOR_BALANCE_ID |
        fx::COLOR_BALANCE_HLS_ID | fx::UNMULT_ID |
        "com.aetherflow.builtin.chroma-key" | "com.aetherflow.builtin.luma-key" |
        "com.aetherflow.builtin.blur" | "com.aetherflow.builtin.glow" |
        fx::GAUSSIAN_BLUR_ID | fx::FAST_BOX_BLUR_ID | fx::SHARPEN_ID |
        p::BUILTIN_DIRECTIONAL_BLUR_ID | p::BUILTIN_DROP_SHADOW_ID |
        fx::GRADIENT_PACKAGE_ID);
    safe && e.simulation_bake.is_none() && e.sprite_source.is_none()
        && e.emitter_source.is_none() && e.curve_emitter.is_none()
        && e.particle_appearance.is_none() && e.particle_over_life.is_none()
        && e.rain_inputs.is_empty()
}
pub fn linked_2d_source(c: &Composition, id: &str) -> bool {
    c.layers.iter().any(|owner| matches!(source(owner), Some(Source::Layer(src)) if src==id))
}
pub fn content(doc: &Document, c: &Composition, s: &Source) -> Result<([f64; 2], [f64; 4])> {
    match s {
        Source::Mesh(id) => return Err(invalid(id)),
        Source::Layer(id) => {
            let l = c
                .layers
                .iter()
                .find(|l| &l.id == id)
                .ok_or_else(|| invalid(id))?;
            if l.kind != "solid"
                || l.scene_3d
                || l.light.is_some()
                || l.camera.is_some()
                || l.matte.is_some()
                || !l.masks.is_empty()
                || l.extrusion.is_some()
                || l.blend != "normal"
                || !l.modifiers.is_empty()
                || crate::footage_time::enabled(l)
                || crate::footage_time::frame_mix(doc, l)
                || crate::text_animation::expression_enabled(l)
                || l.motion_blur
                || c.layers
                    .iter()
                    .any(|v| v.matte.as_ref().is_some_and(|a| a.layer == l.id))
            {
                return Err(invalid(id));
            }
            if let Some(effect) = l.effects.iter().find(|e| !source_effect_supported(e)) {
                return Err(error("UNSUPPORTED_MOGRAPH_SOURCE_EFFECT", id,
                    &format!("{} cannot be inherited by a MoGraph 2D source; precompose the effected artwork first.", crate::effects::display_name(&effect.kind))));
            }
            if let Some(asset) = &l.source {
                if let Some(comp) = doc.compositions.iter().find(|v| &v.id == asset) {
                    // Only an existing, validated leaf instance can introduce a composition edge.
                    if comp.id == c.id
                        || comp.layers.iter().any(|child| {
                            child.scene_3d
                                || source(child).is_some()
                                || doc
                                    .compositions
                                    .iter()
                                    .any(|v| Some(&v.id) == child.source.as_ref())
                        })
                    {
                        return Err(invalid(id));
                    }
                    return Ok(([comp.width as f64, comp.height as f64], [1.; 4]));
                }
                let a = doc
                    .assets
                    .iter()
                    .find(|a| &a.id == asset)
                    .ok_or_else(|| invalid(id))?;
                if a.kind == "shape" && a.path_geometry.is_some() && l.path_style.is_some() {
                    return Ok((a.size, a.color_linear));
                }
                if a.kind == "solid"
                    && a.primitive.is_none()
                    && a.path_geometry.is_none()
                    && a.path.is_none()
                {
                    return Ok((a.size, a.color_linear));
                }
                return content(doc, c, &Source::Item(asset.clone()));
            }
            Ok((l.size, l.color_linear))
        }
        Source::Item(id) => {
            let a = doc
                .assets
                .iter()
                .find(|a| {
                    &a.id == id
                        && a.primitive.is_none()
                        && a.path_geometry.is_none()
                        && a.shape.is_none()
                })
                .ok_or_else(|| invalid(id))?;
            let ext = a
                .path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).extension())
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let supported = match a.kind.as_str() {
                "solid" => a.path.is_none(),
                "image" => matches!(
                    ext.as_str(),
                    "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "tif"
                        | "tiff"
                        | "bmp"
                        | "webp"
                        | "exr"
                        | "psd"
                ),
                "text" | "vector" => ext == "svg",
                "video" => matches!(ext.as_str(), "mov" | "mp4" | "m4v" | "avi" | "mkv" | "webm"),
                _ => false,
            };
            if !supported {
                return Err(invalid(id));
            }
            Ok((a.size, a.color_linear))
        }
    }
}
/// Source-authored reference translation; capture once when the live binding
/// is enabled or explicitly relinked. New source position edits then remain
/// live rather than being cancelled by recomputing this reference each frame.
pub fn source_animation_origin(doc:&Document,s:&Source)->Result<Option<[f64;2]>>{
    let Source::Layer(id)=s else{return Ok(None)};
    let src=doc.composition().layers.iter().find(|l|&l.id==id).ok_or_else(||invalid(id))?;
    content(doc,doc.composition(),s)?;
    Ok(Some([src.position[0]-src.transform.anchor[0],src.position[1]-src.transform.anchor[1]]))
}
pub fn inherits_source_animation(layer:&Layer)->bool{
    layer.modifiers.first().is_some_and(|m|m.source_animation_origin.is_some())
}
/// Live 2D layer-local motion. Intentionally excludes the source's parent
/// chain; source transforms must not override the independent controller.
pub(crate) fn source_animation_delta(doc:&Document,owner:&Layer,time:Time)->Result<Option<crate::parenting::Matrix>>{
    source_animation_delta_at_delay(doc,owner,time,0.)
}
/// Evaluate source-local animation at its own clock, not the controller's.
/// A renderer-pinned source time (motion blur) receives the delay once; it
/// must not override the delayed sample again inside the native evaluator.
pub(crate) fn source_sample_at_delay(src:&Layer,time:Time,delay:f64)->Result<(std::borrow::Cow<'_,Layer>,Time)>{
    if delay==0.{return Ok((std::borrow::Cow::Borrowed(src),time))}
    let seconds=(src.render_time.unwrap_or(time).seconds()-delay).max(0.);
    let sample=Time::new((seconds*1_000_000.).round() as i64,1_000_000)?;
    if src.render_time.is_some(){
        let mut sampled=src.clone();sampled.render_time=Some(sample);
        return Ok((std::borrow::Cow::Owned(sampled),sample))
    }
    Ok((std::borrow::Cow::Borrowed(src),sample))
}
pub(crate) fn source_animation_delta_at_delay(doc:&Document,owner:&Layer,time:Time,delay:f64)->Result<Option<crate::parenting::Matrix>>{
    let Some(origin)=owner.modifiers.first().and_then(|m|m.source_animation_origin) else{return Ok(None)};
    let Some(Source::Layer(id))=source(owner) else{return Err(invalid(&owner.id))};
    let src=doc.composition().layers.iter().find(|l|&l.id==id).ok_or_else(||invalid(id))?;
    let (src,sample)=source_sample_at_delay(src,time,delay)?;
    let local=crate::parenting::local(&src,sample)?;
    let inverse_origin=[1.,0.,0.,1.,-origin[0],-origin[1]];
    Ok(Some(crate::parenting::multiply(inverse_origin,local)))
}
/// Toggle live source animation as one document edit; no key tracks are
/// cloned. A previously authored unflagged generator remains unchanged.
pub fn set_source_animation(doc:&Document,owner:&str,enabled:bool)->Result<Document>{
    let l=doc.composition().layers.iter().find(|l|l.id==owner).ok_or_else(||invalid(owner))?;
    let Some(s@Source::Layer(_))=source(l) else{return Err(invalid(owner))};
    if inherits_source_animation(l)==enabled{doc.validate()?;return Ok(doc.clone())}
    let origin=if enabled {source_animation_origin(doc,s)?}else{None};
    let mut next=doc.clone();
    next.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[0].source_animation_origin=origin;
    if enabled{editor::feature(&mut next,SOURCE_ANIMATION_FEATURE);}
    next.validate()?;Ok(next)
}
/// Apply live content by reference once per generator. Legacy transforms remain generator-owned;
/// optional source-local animation is composed separately by the instance expansion.

pub(crate) fn bind(d: &Document, l: &mut Layer, time: Time) -> Result<(f64, bool)> {
    bind_at_source_delay(d,l,time,0.)
}
pub(crate) fn bind_at_source_delay(d:&Document,l:&mut Layer,time:Time,delay:f64)->Result<(f64,bool)>{
    let Some(s) = source(l).cloned() else {
        return Ok((1., true));
    };
    (l.size, l.color_linear) = content(d, d.composition(), &s)?;
    let mut alpha = 1.;
    match s {
        Source::Layer(id) => {
            let src = d
                .composition()
                .layers
                .iter()
                .find(|src| src.id == id)
                .ok_or_else(|| invalid(&id))?;
            let (src,sample)=source_sample_at_delay(src,time,delay)?;
            l.source = src.source.clone();
            l.shape = src.shape.clone();
            l.edge_feather = src.edge_feather;
            l.path_style = crate::evaluate::path_style(&src,sample)?;
            // Per-copy content passes use the source sample clock, then the
            // independent controller's own effect stack. Work with disposable
            // resolved parameters, not duplicated source keyframes or IDs.
            // Native render applies this chain exactly once to each copy, in
            // the same order as an ordinary independently placed 2D layer.
            if !src.effects.is_empty() {
                let effective_time = src.render_time.unwrap_or(sample);
                let mut effects: Vec<_> = src.effects.iter().map(|effect| {
                    let mut resolved = crate::effects::animated(effect, effective_time);
                    resolved.id = None;
                    resolved
                }).collect();
                effects.append(&mut l.effects);
                l.effects = effects;
            }

            for track in src.tracks.iter().filter(|t|t.property==crate::text_animation::PROPERTY){
                let mut track=track.clone();
                if delay>0. {
                    // A disposable Hold value at this render sample. Do not
                    // shift or duplicate authored keyframes on the controller.
                    let value=crate::evaluate::sample(&track,sample)?;
                    track.keys=vec![crate::document::Key{time:Time::new(0,1)?,value,tangents:None}];
                }
                l.tracks.push(track);
            }
            if let Some(timing)=src.timing.as_ref(){
                l.visible &= crate::evaluate::layer_enabled(l,time);
                l.timing=Some(timing.clone());
                if delay>0.{
                    // Source eye is intentionally ignored, but its trimmed
                    // interval is sampled at the delayed source clock.
                    let source_now=src.render_time.unwrap_or(sample);
                    let source_active=!source_now.compare(timing.in_point).is_lt()
                        &&source_now.compare(timing.out_point).is_lt()
                        &&!source_now.compare(timing.start).is_lt();
                    l.visible &= source_active;
                    if source_active{
                        let instance_now=l.render_time.unwrap_or(time);
                        let shift=crate::evaluate::subtract_time(instance_now,source_now)?;
                        let shifted=|t|crate::evaluate::add_time(t,shift);
                        let zero=Time::new(0,1)?;
                        let start=shifted(timing.start)?;
                        let begin=shifted(timing.in_point)?;
                        let end=shifted(timing.out_point)?;
                        let begin=if begin.compare(zero).is_lt(){zero}else{begin};
                        let duration=d.composition().duration;
                        let end=if end.compare(duration).is_gt(){duration}else{end};
                        if begin.compare(end).is_lt(){
                            l.timing=Some(crate::document::LayerTiming{start,in_point:begin,out_point:end});
                        }else{l.visible=false;}
                    }
                }
            }
            alpha = crate::evaluate::layer_values(&src,sample)?.1;
        }
        Source::Item(id) => l.source = Some(id),
        Source::Mesh(id) => return Err(invalid(&id)),
    }
    let rect = l.source.as_ref().is_none_or(|id| {
        d.assets
            .iter()
            .any(|a| &a.id == id && a.kind == "solid" && a.path_geometry.is_none())
    });
    Ok((alpha, rect))
}
fn plain(l: &Layer) -> bool {
    l.kind == "solid"
        && !l.scene_3d
        && l.camera.is_none()
        && l.light.is_none()
        && l.matte.is_none()
        && l.shape.is_none()
        && l.masks.is_empty()
        && l.path_style.is_none()
        && l.extrusion.is_none()
}
pub fn create(doc: &mut Document, s: Source) -> Result<String> {
    let (size, color) = content(doc, doc.composition(), &s)?;
    let c = doc.composition();
    let pos = match &s {
        Source::Mesh(id) => return Err(invalid(id)),
        Source::Layer(id) => {
            let l = c
                .layers
                .iter()
                .find(|l| &l.id == id)
                .ok_or_else(|| invalid(id))?;
            [
                l.position[0] - l.transform.anchor[0],
                l.position[1] - l.transform.anchor[1],
            ]
        }
        Source::Item(_) => [
            (c.width as f64 - size[0]) / 2.,
            (c.height as f64 - size[1]) / 2.,
        ],
    };
    let id = editor::unique_layer_id(doc);
    let mut layer = crate::creative::solid(id.clone(), "MoGraph".into(), size, pos, color, None);
    let mut input = Modifier::new("input", "input".into());
    input.source_animation_origin=source_animation_origin(doc,&s)?;
    if input.source_animation_origin.is_some(){editor::feature(doc,SOURCE_ANIMATION_FEATURE);}
    input.node = Some(Node::Input(s));
    let mut array = Modifier::new("array", "array-1".into());
    array
        .values
        .insert("x".into(), (size[0] + 10.).min(100000.));
    layer.modifiers = vec![input, array];
    editor::feature(doc, FEATURE);
    editor::feature(doc, "transform-2d.v1");
    editor::feature(doc, "layer-modifiers.v1");
    let c = doc.composition_mut();
    c.layer_order.push(id.clone());
    c.layers.push(layer);
    Ok(id)
}
pub fn validate(doc: &Document, c: &Composition, l: &Layer) -> Result<()> {
    if !l
        .modifiers
        .iter()
        .any(|m| m.node.is_some() || m.field_id.is_some() || !m.field_layers.is_empty())
    {
        return Ok(());
    }
    let fail = || invalid(&l.id);
    let s = source(l).ok_or_else(fail)?;
    if !doc.required_features.iter().any(|f| f == FEATURE) || l.blend != "normal" {
        return Err(fail());
    }
    if let Some(chain)=explicit_chain(l){
        if !doc.required_features.iter().any(|f|f==INSTANCE_CHAIN_FEATURE){return Err(chain_error("Explicit instance chain requires its document feature"));}
        chain.validate(&l.modifiers)?;
    }
    let spatial = crate::mograph3d::generator(l);
    if let Some(origin)=l.modifiers.first().and_then(|m|m.source_animation_origin){
        if !matches!(s,Source::Layer(_))||!doc.required_features.iter().any(|f|f==SOURCE_ANIMATION_FEATURE)||origin.iter().any(|v|!v.is_finite()||v.abs()>1e12){return Err(fail());}
    }
    if let Source::Mesh(id) = s {
        if !l.scene_3d
            || l.kind != "null"
            || crate::curve3d::get(doc, l).is_some()
            || !doc
                .required_features
                .iter()
                .any(|f| f == crate::mograph3d::FEATURE)
            || crate::mograph3d::mesh(doc, c, id).is_none()
        {
            return Err(fail());
        }
        if l.blend!="normal" || l.matte.is_some() || !l.effects.is_empty() || !l.masks.is_empty(){
            return Err(fail());
        }
    } else {
        if !plain(l) || l.source.is_some() {
            return Err(fail());
        }
        content(doc, c, s)?;
        if let Source::Layer(id)=s {
            let inherited=c.layers.iter().find(|src| &src.id==id).ok_or_else(fail)?;
            if inherited.effects.len()+l.effects.iter().filter(|e|e.kind!="roto_brush").count()>16 {
                return Err(error("LIMIT_EXCEEDED",&l.id,
                    "MoGraph inherited and controller effect stacks together may contain at most 16 effects."));
            }
        }
    }
    for (i, m) in l.modifiers.iter().enumerate() {
        if uses_matrix3d(m)&&(!spatial||!doc.required_features.iter().any(|f|f==MATRIX_3D_FEATURE)){return Err(fail());}
        if m.grid_depth_layers.is_some_and(|depth|depth<=1)||m.grid_depth_layers.is_some()&&!matches!(m.node,Some(Node::Grid{..})){return Err(fail());}
        if uses_unified(m)&&!doc.required_features.iter().any(|f|f==UNIFIED_INSTANCE_FEATURE){return Err(fail());}
        if let Some(options)=&m.surface_placement{
            let Some(Node::Surface{layer})=&m.node else{return Err(error("INVALID_MOGRAPH_SURFACE",&m.id,"Surface placement settings require a native Surface stage"));};
            if !doc.required_features.iter().any(|f|f==SURFACE_PLACEMENT_FEATURE)||options.faces.as_ref().is_some_and(|faces|
                options.mode!=SurfaceMode::FaceCenters||faces.len()>6||faces.iter().any(|&face|face>5)||faces.windows(2).any(|x|x[0]>=x[1])){
                return Err(error("INVALID_MOGRAPH_SURFACE",&m.id,"Surface placement requires its feature and ascending distinct native Cube face IDs 0–5"));
            }
            if options.mode!=SurfaceMode::Area&&crate::mograph3d::cube_surface_target(doc,c,layer).is_none(){
                return Err(error("INVALID_MOGRAPH_SURFACE",&m.id,"Vertices and Face Centers require an unmodified native Cube with certified root topology; use Area for other rigid native geometry"));
            }
        }
        if !m.field_layers.is_empty(){
            if !doc.required_features.iter().any(|f|f==FIELD_LAYER_FEATURE)
                || !matches!(&m.node,Some(Node::FieldStack{sources,..})if m.field_layers.iter().all(|(id,settings)|sources.contains(id)&&settings.valid()&&*settings!=FieldLayerSettings::default())){
                return Err(fail());
            }
        }
        match (&m.node, m.kind.as_str()) {
            (Some(Node::Input(_)), "input") if i == 0 && m.enabled && m.tracks.is_empty() => {}
            (Some(Node::Path { layer, .. }), "path")
                if (spatial && crate::mograph3d::guide(doc, c, layer).is_some())
                    || (!spatial && path_source(doc, c, layer).is_some()) => {}
            (Some(Node::Grid { rows }), "grid")
                if matrix_count_valid(m.copies,*rows,grid_depth(m)) => {}
            (Some(Node::Field(_)), "field") | (Some(Node::Randomize), "randomize") => {}
            (Some(Node::FieldStack{sources,..}), "field-stack") if sources.len()<=8
                && sources.iter().collect::<BTreeSet<_>>().len()==sources.len()
                && sources.iter().all(|id|l.modifiers.iter().any(|f|&f.id==id&&matches!(f.node,Some(Node::Field(_)))))=>{}
            (Some(Node::Radial{axis,..}),"radial") if (spatial||*axis==RadialAxis::Z)&&doc.required_features.iter().any(|f|f==RADIAL_INSTANCE_FEATURE)=>{}
            (Some(Node::Surface{layer}),"surface") if spatial
                && matches!(s,Source::Mesh(source) if source!=layer)
                && crate::mograph3d::surface_target(doc,c,layer).is_some()=>{}
            (None, "array" | "transform" | "drift" | "wiggle") => {}
            _ => return Err(fail()),
        }
        if let Some(id) = &m.field_id {
            if !(matches!(m.kind.as_str(), "transform" | "randomize")||is_distribution(m))
                || !l
                    .modifiers
                    .iter()
                    .any(|f| &f.id == id && is_field(f))
            {
                return Err(fail());
            }
        }
        if m.id.contains('/') || m.tracks.iter().any(|t| !parameter(m, &t.property)) {
            return Err(fail());
        }
    }
    Ok(())
}
pub fn parameter(m: &Modifier, p: &str) -> bool {
    if radial_parameter(p){return uses_radial(m);}
    if crate::modifiers::instance_axis_parameter(p){return match m.kind.as_str(){
        "transform"=>matches!(p,"scaleX"|"scaleY"|"scaleZ"),"randomize"=>matches!(p,"randomScaleX"|"randomScaleY"|"randomScaleZ"),_=>false
    };}
    match m.node {
        Some(Node::Input(_)) => false,
        Some(Node::FieldStack{..})=>false,
        Some(Node::Surface{..}|Node::Radial{..})=>matches!(p,"delay"),
        Some(Node::Field(f)) => {
            matches!(p, "x" | "y" | "extent")
                || (p == "z" && f == Field::Spherical)
                || (p == "rotation" && f == Field::Linear)
        }
        Some(Node::Path { .. }) => matches!(p, "offset" | "rotation"),
        Some(Node::Grid { .. }) => matches!(p, "x" | "y" | "z" | "delay"),
        Some(Node::Randomize) => matches!(
            p,
            "x" | "y" | "z" | "rotationX" | "rotationY" | "rotation" | "delay"
        ),
        None => !matches!(p, "extent" | "offset"),
    }
}
/// The archived Grid is always depth 1. One spatial modifier admits at
/// most 64 candidates; composition stack guards retain their existing 256 cap.
pub fn grid_depth(m:&Modifier)->u32{m.grid_depth_layers.unwrap_or(1)}
pub fn matrix_count_valid(columns:u32,rows:u32,depth:u32)->bool{
    [columns,rows,depth].into_iter().all(|n|(1..=64).contains(&n))&&columns.saturating_mul(rows).saturating_mul(depth)<=64
}
/// No geometry/source duplication. First expansion has useful spacing if
/// the historical XY grid never authored Z; explicit previous Z is retained.
pub fn set_grid_depth(m:&mut Modifier,depth:u32)->bool{
    let Some(Node::Grid{rows})=m.node else{return false};
    if !matrix_count_valid(m.copies,rows,depth){return false;}
    m.grid_depth_layers=(depth>1).then_some(depth);
    if depth>1&&!m.values.contains_key("z")&&!m.tracks.iter().any(|t|t.property=="z"){m.values.insert("z".into(),100.);}
    true
}
pub fn uses_matrix3d(m:&Modifier)->bool{
    matches!(m.node,Some(Node::Grid{..}))&&(m.grid_depth_layers.is_some()||m.tracks.iter().any(|t|t.property=="z"))
}
pub fn copies(m: &Modifier) -> u32 {
    match m.node {
        Some(Node::Surface{..})=>match m.surface_placement.as_ref().map(|p|p.mode).unwrap_or_default(){
            SurfaceMode::Area=>m.copies,SurfaceMode::Vertices=>8,SurfaceMode::FaceCenters=>6,
        },
        Some(Node::Path { .. }|Node::Radial{..}) => m.copies,
        Some(Node::Grid { rows }) => rows.saturating_mul(m.copies).saturating_mul(grid_depth(m)),
        _ if m.kind == "array" => m.copies,
        _ => 1,
    }
}
pub fn weight(l: &Layer, m: &Modifier, t: Time, p: [f64; 2]) -> Result<f64> {
    weight_at(l, m, t, [p[0], p[1], 0.])
}
pub fn weight_at(l: &Layer, m: &Modifier, t: Time, p: [f64; 3]) -> Result<f64> {
    let Some(id) = &m.field_id else { return Ok(1.) };
    let f = l
        .modifiers
        .iter()
        .find(|f| &f.id == id)
        .ok_or_else(|| invalid(id))?;
    if !f.enabled{return Ok(1.);}
    if let Some(Node::FieldStack{sources,blend})=&f.node{
        let mut result:Option<f64>=None;
        for id in sources{
            let field=l.modifiers.iter().find(|m|&m.id==id&&matches!(m.node,Some(Node::Field(_)))).ok_or_else(||invalid(id))?;
            let settings=f.field_layers.get(id).copied().unwrap_or_default();
            if !settings.valid(){return Err(invalid(id));}
            // Zero influence and muted leaves bypass, including Multiply.
            if !field.enabled||settings.weight==0.{continue;}
            let mut sample=field_value(field,t,p)?;
            if settings.inverted{sample=1.-sample;}
            let next=match result{
                None=>{
                    // The first contributing layer establishes the mask;
                    // partial influence starts at this blend's neutral.
                    if settings.weight==1.{sample}else{
                        let neutral=match blend{FieldBlend::Multiply|FieldBlend::Min=>1.,_=>0.};
                        neutral+(sample-neutral)*settings.weight
                    }
                }
                Some(a)=>{
                    let blended=match blend{
                        FieldBlend::Add=>a+sample,FieldBlend::Multiply=>a*sample,FieldBlend::Min=>a.min(sample),FieldBlend::Max=>a.max(sample),FieldBlend::Subtract=>a-sample,
                    };
                    // Keep the exact original arithmetic at full influence.
                    if settings.weight==1.{blended}else{a+(blended-a)*settings.weight}
                }
            };
            result=Some(next);
        }
        return Ok(result.unwrap_or(1.).clamp(0.,1.));
    }
    field_value(f,t,p)
}
fn field_value(f:&Modifier,t:Time,p:[f64;3])->Result<f64>{
    let Some(Node::Field(kind))=f.node else{return Err(invalid(&f.id));};
    let r = f.value("extent", t)?;
    if !r.is_finite() || r <= 0. {
        return Err(invalid(&f.id));
    }
    let x = (p[0] - f.value("x", t)?) / r;
    let y = (p[1] - f.value("y", t)?) / r;
    let w = match kind {
        Field::Spherical => 1. - x.hypot(y).hypot((p[2] - f.value("z", t)?) / r),
        Field::Linear => {
            let (s, c) = f.value("rotation", t)?.to_radians().sin_cos();
            x * c + y * s
        }
        Field::Noise => {
            let smooth = |v: f64| v * v * (3. - 2. * v);
            let u = smooth(x - x.floor());
            let v = smooth(y - y.floor());
            let a = x.floor() as i64;
            let b = y.floor() as i64;
            let row = |j: i64| {
                let seed = f.seed.wrapping_add((j as u32).wrapping_mul(0x6c8e9cf5));
                crate::modifiers::random(seed, a as u32) * (1. - u)
                    + crate::modifiers::random(seed, (a as u32).wrapping_add(1)) * u
            };
            row(b) * (1. - v) + row(b.saturating_add(1)) * v
        }
    };
    Ok(w.clamp(0., 1.))
}

pub fn path_source<'a>(
    doc: &'a Document,
    c: &'a Composition,
    id: &str,
) -> Option<(&'a Layer, &'a crate::document::PathGeometryV1)> {
    let l = c
        .layers
        .iter()
        .find(|l| l.id == id && !l.scene_3d && l.modifiers.is_empty())?;
    let item = doc
        .assets
        .iter()
        .find(|a| Some(&a.id) == l.source.as_ref() && a.kind == "shape")?;
    Some((l, item.path_geometry.as_ref()?))
}
pub fn path_samples(
    doc: Option<&Document>,
    m: &Modifier,
    time: Time,
) -> Result<Vec<([f64; 2], f64)>> {
    let Some(Node::Path {
        layer,
        orient,
        wrap,
    }) = &m.node
    else {
        return Ok(vec![]);
    };
    let fail = || {
        error(
            "INVALID_MOGRAPH_PATH",
            layer,
            "Path Distribution requires a nonempty 2D Shape curve with measurable length",
        )
    };
    let doc = doc.ok_or_else(fail)?;
    let (l, g) = path_source(doc, doc.composition(), layer).ok_or_else(fail)?;
    let local = crate::shape_contents::instance_path_at(g, l, time)?.ok_or_else(fail)?;
    let world =
        crate::particle_curve::transform_path(&local, crate::parenting::world(doc, l, time)?)
            .map_err(|_| fail())?;
    let table = crate::path_geometry::ArcLengthTable::measure(&world, 0.05).map_err(|_| fail())?;
    let offset = m.value("offset", time)?;
    let n = m.copies;
    if !(1..=64).contains(&n) {
        return Err(fail());
    }
    let intervals = if world.closed || *wrap {
        n
    } else {
        (n - 1).max(1)
    };
    (0..n)
        .map(|i| {
            let f = i as f64 / intervals as f64 + offset;
            let fraction = if world.closed || *wrap {
                f.rem_euclid(1.)
            } else {
                f.clamp(0., 1.)
            };
            let sample = table.sample_fraction(fraction).map_err(|_| fail())?;
            let angle = if *orient {
                sample.tangent[1].atan2(sample.tangent[0]).to_degrees()
            } else {
                0.
            };
            Ok((sample.position, angle))
        })
        .collect()
}

/// Mixed-radix decomposition uses distribution cells, not a flat draw number.
/// The first instance keeps the original layer ID for existing timeline provenance.
pub(crate) fn instance_name(l: &Layer, mut ordinal: usize) -> String {
    let mut hash = 14695981039346656037u64;
    let mut add = |s: &str| {
        for b in s.bytes().chain(std::iter::once(0)) {
            hash = (hash ^ b as u64).wrapping_mul(1099511628211);
        }
    };
    add(&l.id);
    let mut cells = String::new();
    for m in execution_stages(l).ok().flatten().unwrap_or_default()
        .into_iter().rev()
        .filter(|m| m.enabled && is_distribution(m))
    {
        add(&m.id);
        let n = copies(m) as usize;
        let cell = ordinal % n;
        ordinal /= n;
        let cols = if matches!(m.node,Some(Node::Surface{..}))&&m.surface_placement.as_ref().is_some_and(|p|p.mode!=SurfaceMode::Area){n}else{m.copies as usize};
        if let Some(Node::Grid{rows})=m.node{
            let row=(cell/cols)%rows as usize;
            let depth=cell/(cols*rows as usize);
            cells.push_str(&format!("-{:02}{:02}",cell%cols,row));
            // New depth cells have a stable explicit coordinate; layer 0
            // retains the exact historical IDs and density/random keys.
            if depth>0{cells.push_str(&format!("z{depth:02}"));}
        }else{cells.push_str(&format!("-{:02}{:02}",cell%cols,cell/cols));}
    }
    format!("mg-{hash:016x}{cells}")
}
