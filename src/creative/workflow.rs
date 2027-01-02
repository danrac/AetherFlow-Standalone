//! Scoped native modeling authoring through the same persisted Workflow and
//! typed ports used by the Studio editor. No document JSON import or execution.
use crate::{document::Document, workflows as wf, error, Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};
const OWNERS:&str="org.aetherflow.creative-workflow-scope";
const KINDS:&[&str]=&["volume_field","volume_render","volume_to_mesh","primitive_source","project_source","composition","object_layer","instance_source","geometry_collection","material_collection","curve_guide","curve_profile_2d","water_surface","profile_collection","profile_extrude","fill_profile","sweep_profile","revolve_profile","bevel_profile","rounded_bevel_profile","rounded_cap_bevel_profile","rounded_edge_cap_bevel_profile","select_faces","select_profile_regions","inset_face","extrude_face","smooth_subdivision","edge_bevel","fracture_chip","surface_deform","fractal_deform","texture_displace","uv_placement","directional_facet","fracture_shoulder","fissure_groove","twist_geometry","bend_geometry","boolean_geometry","remesh","material","set_material","geometry_output","mograph_layer","layer_stack","image_output","animation_sine","animation_noise","animation_linear","motion_value","motion_vector","motion_math","texture_maps","composite","matte","effect:com.aetherflow.builtin.voronoi-noise","effect:com.aetherflow.builtin.turbulence-noise","effect:com.aetherflow.builtin.fractal-noise","effect:com.aetherflow.builtin.gradient","effect:studio.aetherflow.levels"];
const SHADER_EFFECTS:&[&str]=&["com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.fractal-noise","com.aetherflow.builtin.gradient","studio.aetherflow.levels","com.aetherflow.builtin.grid"];
/// One image-effect contract, shared by native layer and Workflow Effect rows.
/// Multi-pass compute is internal to the same native image renderer. Workers,
/// particle renderers, multi-image/stateful or nonnumeric schemas remain out.
pub(super) fn image_effect_manifest(id:&str)->Option<&'static crate::plugin_api::EffectPluginManifest>{
    let m=crate::plugin_api::shipped_gpu_effect_manifest(id)?;
    if m.id!=id||m.category=="Simulation"||m.implementation.kind!=crate::plugin_api::GPU_EFFECT_KIND||m.inputs.len()!=1||m.outputs.len()!=1||m.inputs[0].value_type!="image.rgba32f.premultiplied"||m.outputs[0].value_type!="image.rgba32f.premultiplied"||!m.side_effects.is_empty()||m.permissions.iter().any(|p|!matches!(p.as_str(),"render.image.read"|"render.image.write"))||m.parameters.len()>128||m.parameters.iter().any(|p|!matches!(p.value_type.as_str(),"number"|"integer")||p.default.as_f64().is_none()||p.minimum.as_ref().and_then(Value::as_f64).is_none()||p.maximum.as_ref().and_then(Value::as_f64).is_none()){return None;}
    Some(m)
}
fn supported_kind(kind:&str)->bool{KINDS.contains(&kind)||kind.strip_prefix("effect:").is_some_and(|id|image_effect_manifest(id).is_some())}
fn catalog_kinds()->Vec<String>{let mut out=KINDS.iter().map(|k|(*k).to_owned()).collect::<Vec<_>>();for id in crate::plugin_api::shipped_gpu_effect_ids(){let k=format!("effect:{id}");if image_effect_manifest(id).is_some()&&!out.contains(&k){out.push(k);}}out}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Edit {pub workflow_id:String,#[serde(default)]pub create_name:Option<String>,#[serde(default)]pub resolution:Option<[u32;2]>,#[serde(default)]pub texture_resolution:Option<[u32;2]>,pub actions:Vec<Action>}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="action",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Action {
    AddNode{node_id:String,node_kind:String,position:[f32;2],#[serde(default)]name:Option<String>},
    RemoveNode{node_id:String},
    SetMuted{node_id:String,muted:bool},
    Configure{node_id:String,#[serde(default)]primitive:Option<crate::primitive_workflow::Spec>,#[serde(default)]curve_profile:Option<crate::curve_profile_workflow::Spec>,#[serde(default)]modeling:Option<crate::modeling_nodes::Settings>,#[serde(default)]material:Option<ScalarMaterial>,#[serde(default)]texture_maps:Option<super::graph_material::MapSettings>,#[serde(default)]effect_parameters:Option<BTreeMap<String,f64>>,#[serde(default)]mode:Option<ShaderMode>,#[serde(default)]selected_faces:Option<bool>,#[serde(default)]face_range:Option<[usize;2]>,#[serde(default)]profile_region_range:Option<[usize;2]>,#[serde(default)]name:Option<String>,#[serde(default)]position:Option<[f32;2]>},
    ConfigureMotion{node_id:String,#[serde(default)]settings:Option<crate::motion_math::Settings>,#[serde(default)]mode:Option<crate::animation_nodes::Mode>,#[serde(default)]start:Option<f64>,#[serde(default)]end:Option<f64>,#[serde(default)]hold:Option<bool>,#[serde(default)]from:Option<f64>,#[serde(default)]to:Option<f64>,#[serde(default)]amplitude:Option<f64>,#[serde(default)]frequency:Option<f64>,#[serde(default)]phase_degrees:Option<f64>,#[serde(default)]center:Option<f64>,#[serde(default)]seed:Option<u32>},
    BindItem{node_id:String,asset_id:String},
    ConfigureMaterialProjectionScale{node_id:String,scale:[f64;2]},
    BindComposition{node_id:String,composition_id:String},
    BindLayer{node_id:String,layer_id:String},
    CreateMoGraph{node_id:String,layer_id:String},
    ConfigureCollection{node_id:String,socket_count:usize},
    ConfigureInstanceCollections{node_id:String,enabled:bool,#[serde(default)]seeds:Option<CollectionSeeds>},
    ConfigureInstances{node_id:String,distribution_id:String,distribution:InstanceDistribution,#[serde(default)]copies:Option<u32>},
    ConfigureDensitySocket{node_id:String,target:DensitySocketTarget},
    ConfigureInstanceOffset{node_id:String,modifier_id:String,#[serde(default)]space:Option<OffsetSpace>,#[serde(default)]translation:Option<[f64;3]>,#[serde(default)]rotation_degrees:Option<[f64;3]>,#[serde(default)]axis_scale:Option<[f64;3]>,#[serde(default)]random_scale:Option<[f64;3]>},
    ConfigureFieldStack{node_id:String,distribution_id:String,stack_id:String,field_ids:Vec<String>,blend:crate::mograph::FieldBlend,#[serde(default)]enabled:Option<bool>,#[serde(default)]field_layers:Option<BTreeMap<String,crate::mograph::FieldLayerSettings>>},
    Connect{from_node:String,from_port:String,to_node:String,to_input:String,#[serde(default)]to_input_index:Option<usize>},
    Disconnect{to_node:String,to_input:String,#[serde(default)]to_input_index:Option<usize>},
    CreateOutput{node_id:String},
    DetachOutput{node_id:String},
    ApplyToObjectLayer{node_id:String},
    DetachObjectLayer{node_id:String},
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct CollectionSeeds {
    geometry:u32,material:u32,
    #[serde(default)] geometry_selection:crate::mograph_collections::Selection,
    #[serde(default)] material_selection:crate::mograph_collections::Selection,
}
impl From<&crate::mograph_collections::Seeds> for CollectionSeeds{
    fn from(v:&crate::mograph_collections::Seeds)->Self{Self{geometry:v.geometry,material:v.material,geometry_selection:v.geometry_selection,material_selection:v.material_selection}}
}
impl From<&CollectionSeeds> for crate::mograph_collections::Seeds{
    fn from(v:&CollectionSeeds)->Self{Self{geometry:v.geometry,material:v.material,geometry_selection:v.geometry_selection,material_selection:v.material_selection}}
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum InstanceDistribution{Array,Matrix{rows:u32,#[serde(default,skip_serializing_if="Option::is_none")]depth_layers:Option<u32>,#[serde(default,skip_serializing_if="Option::is_none")]spacing:Option<[f64;3]>},Surface{target_layer_id:String,#[serde(default)]placement:Option<crate::mograph::SurfacePlacement>,#[serde(default)]density_map:Option<DensityMapChange>}}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="action",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum DensityMapChange{Set{asset_id:String},Clear}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="action",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum DensitySocketTarget{Set{distribution_id:String},Clear}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum OffsetSpace{World,Local}
fn native_offset(m:&crate::modifiers::Modifier)->bool{
    matches!((m.kind.as_str(),&m.node),("transform",None)|("randomize",Some(crate::mograph::Node::Randomize)))&&m.per_instance
}
fn offset_values(m:&crate::modifiers::Modifier,names:[&str;3])->[f64;3]{
    names.map(|name|m.values.get(name).copied().unwrap_or_else(||crate::modifiers::PARAMETERS.iter().find(|p|p.0==name).map_or(0.,|p|p.2)))
}
fn offset_context(m:&crate::modifiers::Modifier,l:&crate::document::Layer)->Option<Value>{
    (crate::mograph3d::generator(l)&&native_offset(m)).then(||json!({
        "space":if m.instance_transform_space.is_some(){"local"}else{"world"},
        "translation":offset_values(m,["x","y","z"]),
        "rotationDegrees":offset_values(m,["rotationX","rotationY","rotation"]),
        "axisScale":if m.kind=="transform"{Some(offset_values(m,["scaleX","scaleY","scaleZ"]))}else{None},
        "randomScale":if m.kind=="randomize"{Some(offset_values(m,["randomScaleX","randomScaleY","randomScaleZ"]))}else{None},
        "animatedChannels":m.tracks.iter().map(|t|&t.property).collect::<Vec<_>>(),
        "executing":crate::mograph::stage_executes(l,&m.id)
    }))
}
fn apply_offset_axes(m:&mut crate::modifiers::Modifier,names:[&str;3],values:[f64;3])->Result<()>{
    for(name,value)in names.into_iter().zip(values){
        let (_,_,neutral,min,max)=crate::modifiers::PARAMETERS.iter().find(|p|p.0==name).ok_or_else(||bad("modifierId","Native offset parameter missing"))?;
        if !crate::mograph::parameter(m,name)||!value.is_finite()||!(*min..=*max).contains(&value){return Err(bad("offset","Parameter outside certified native range"));}
        if m.tracks.iter().any(|t|t.property==name){return Err(bad("offset","Animated offset channels retain their authored keys; edit their curves in Studio"));}
        if value==*neutral&&crate::modifiers::spatial_parameter(name){m.values.remove(name);}else{m.values.insert(name.into(),value);}
    }Ok(())
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ScalarMaterial{pub color:[f64;3],pub metallic:f64,pub roughness:f64,#[serde(default)]pub emission:f64,#[serde(default)]pub projection:crate::mesh_texture::Projection,#[serde(default,skip_serializing_if="Option::is_none")]pub projection_scale:Option<[f64;2]>,#[serde(default)]pub displacement:f64,#[serde(default="default_ior")]pub ior:f64}
fn default_ior()->f64{1.5}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum ShaderMode{Normal,Multiply,Luma,LumaInverted}
impl ScalarMaterial{fn surface(&self)->Result<crate::lighting::Surface>{
    if self.color.iter().chain([&self.metallic,&self.roughness]).any(|v|!v.is_finite()||!(0. ..=1.).contains(v))||!self.emission.is_finite()||!(0. ..=16.).contains(&self.emission){return Err(bad("material","Linear color, metallic, roughness must be 0–1; emission 0–16"));}
    if !(1. ..=3.).contains(&self.ior)||!(-1. ..=1.).contains(&self.displacement)||self.displacement!=0.&&self.projection!=crate::mesh_texture::Projection::Triplanar{return Err(bad("material","Ior 1–3 and Height displacement -1..1; nonzero Height only certified closed triplanar Geometry"));}
    let mut out=crate::lighting::Surface{model:crate::lighting::Model::MetallicRoughness,enabled:true,color:self.color,metallic:self.metallic,roughness:self.roughness,emission:self.emission,ior:self.ior,..Default::default()};out.mapping.projection=self.projection;if let Some(scale)=self.projection_scale{out.mapping.scale=scale;}out.mapping.validate()?;out.maps.displacement=self.displacement;if self.displacement!=0.{out.maps.displacement_direction=crate::lighting::DisplacementDirection::ClosedSurfaceNormal;}Ok(out)
}}
fn bad(path:&str,m:&str)->crate::Error{error("INVALID_WORKFLOW",path,m)}
fn denied(m:&str)->crate::Error{error("PERMISSION_DENIED","workflowId",m)}
fn checked<T>(value:std::result::Result<T,String>)->Result<T>{value.map_err(|m|bad("workflow",&m))}
fn owners(doc:&Document)->Result<BTreeMap<String,String>>{doc.extensions.get(OWNERS).map(|v|serde_json::from_value(v.clone()).map_err(|_|bad("workflowId","Invalid workflow scope metadata"))).unwrap_or(Ok(BTreeMap::new()))}
fn valid_id(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_.".contains(&c))}
fn name(s:&str)->Result<()> {if s.trim().is_empty()||s.len()>180||s.chars().any(char::is_control){return Err(bad("name","Choose a nonempty name up to 180 bytes"))}Ok(())}
fn position(p:[f32;2])->Result<()> {if p.iter().any(|v|!v.is_finite()||v.abs()>100000.){return Err(bad("position","Use bounded finite editor coordinates"))}Ok(())}
fn is_supported(n:&wf::Node)->bool{if n.kind=="composition"{return n.inputs.iter().all(Option::is_none)&&n.timeline_inputs.iter().all(Option::is_none)&&n.instance==wf::Instance::default()}if n.kind=="effect"{return n.effect.as_ref().is_some_and(|e|image_effect_manifest(&e.kind).is_some());}if n.kind=="object"{return matches!(n.mode.as_str(),"primitiveSource"|"projectSource"|"objectLayer")||crate::mograph_instance_source::is_node(n)} if n.kind=="face_selection"{return true} KINDS.contains(&n.kind.as_str())}
pub(super) fn stock_effect(id:&str)->Result<&'static crate::plugin_api::EffectPluginManifest>{
    if image_effect_manifest(id).is_none(){return Err(bad("effect","Use an enrolled stateless single Image input/output stock GPU effect"));}
    let (plugin,enabled)=crate::plugin_api::external_effect_plugin(id).ok_or_else(||bad("effect","Stock image effect is not installed in the native runtime"))?;
    if !enabled{return Err(bad("effect","Stock shader effect is not enabled by the host"));}
    let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).map_err(|e|bad("effect",&e.to_string()))?;
    if !crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader){return Err(denied("Only exact shipped stock shader manifest and shader bytes are admitted"));}
    crate::plugin_api::shipped_gpu_effect_manifest(id).ok_or_else(||bad("effect","Missing shipped parameter contract"))
}
/// Native volumetric parameter admission, shared by scoped layer and graph
/// authoring. The stateful native kernel is not an ordinary Image plugin.
pub(super) fn volume_parameters(effect:&mut crate::document::Effect,params:&BTreeMap<String,f64>)->Result<()> {
    if effect.kind!=crate::volume::KIND||params.len()>64{return Err(bad("effectParameters","Expected bounded native Density 3D controls"));}
    let controls=crate::effects::parameters(crate::volume::KIND);
    for (id,v) in params{
        if id=="amount"{if !v.is_finite()||!(0. ..=1.).contains(v){return Err(bad("effectParameters","Volume amount is 0–1"));}effect.amount=*v;continue;}
        let (_,_,_,lo,hi)=controls.iter().find(|p|p.0==id).ok_or_else(||bad("effectParameters","Unknown native Density 3D parameter ID"))?;
        if !v.is_finite()||v<lo||v>hi||crate::effects::parameter_is_integer(crate::volume::KIND,id)&&v.fract()!=0.{return Err(bad("effectParameters",&format!("Invalid native volume value for {id}, use {lo}..{hi}")));}
        if matches!(id.as_str(),"freeze_state"|"freeze_frame")&&*v!=0.{return Err(bad("effectParameters","Baked simulation requires native Studio cache ownership; no bake is created by changing a scalar"));}
        effect.params.insert(id.clone(),*v);
    }
    if !crate::effects::valid(effect){return Err(bad("effectParameters","Native volume parameter validation failed"));}
    Ok(())
}
fn parameters(effect:&mut crate::document::Effect,params:&BTreeMap<String,f64>)->Result<()>{
    if effect.kind==crate::volume::KIND{return volume_parameters(effect,params);}
    let manifest=stock_effect(&effect.kind)?;
    if params.len()>128{return Err(bad("effectParameters","At most128 stored native numeric parameters"));}
    for (id,v) in params{let p=manifest.parameters.iter().find(|p|&p.id==id).ok_or_else(||bad("effectParameters","Unknown native stock parameter ID"))?;
        let lo=p.minimum.as_ref().and_then(Value::as_f64).ok_or_else(||bad("effectParameters","Require bounded stock parameter"))?;let hi=p.maximum.as_ref().and_then(Value::as_f64).ok_or_else(||bad("effectParameters","Require bounded stock parameter"))?;
        if !v.is_finite()||*v<lo||*v>hi||!matches!(p.value_type.as_str(),"number"|"integer")||p.value_type=="integer"&&v.fract()!=0.{return Err(bad("effectParameters",&format!("Invalid typed value for {id}: use {} within {lo}..{hi}",p.value_type)));}
        if id=="amount"{effect.amount=*v;}else{effect.params.insert(id.clone(),*v);}
    }
    // RGB Levels requires ordered black/white; all native stock alpha and
    // per-channel settings remain checked independently by the renderer.
    if effect.kind=="studio.aetherflow.levels"{for prefix in ["rgb","red","green","blue","alpha"]{let get=|suffix:&str|effect.params.get(&format!("{prefix}{suffix}")).copied();if get("InputBlack").zip(get("InputWhite")).is_some_and(|(a,b)|a>=b){return Err(bad("effectParameters","Levels input black must be below white"));}}}
    Ok(())
}
fn admitted_surface(s:&crate::lighting::Surface)->bool{
    s.enabled&&s.model==crate::lighting::Model::MetallicRoughness&&s.texture.is_none()&&s.object_field.is_none()&&s.transmission==0.&&s.subsurface==0.&&s.transmission_roughness==0.
        &&s.maps==crate::lighting::Maps{displacement:s.maps.displacement,displacement_direction:s.maps.displacement_direction,chip_cap_subdivisions:s.maps.chip_cap_subdivisions,..Default::default()}
        &&(-1. ..=1.).contains(&s.maps.displacement)&&(!s.mapping.triplanar()||s.maps.displacement==0.||s.maps.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal)
        &&(s.maps.displacement==0.||s.mapping.triplanar())
}
fn canonical_material_input<'a>(n:&wf::Node, label:&'a str)->&'a str{
    if n.kind=="material"&&label=="Displacement Map"{"Height"}else{label}
}
fn input_index(n:&wf::Node,label:&str,index:Option<usize>)->Result<usize>{
    let label=canonical_material_input(n,label);let ports=wf::inputs(n);if let Some(i)=index{if ports.get(i).copied()==Some(label){return Ok(i)}return Err(bad("toInputIndex","Input index and native label disagree"));}
    let mut found=ports.iter().enumerate().filter(|(_,p)|**p==label);let i=found.next().map(|(i,_)|i).ok_or_else(||bad("toInput","Input socket missing"))?;if found.next().is_some(){return Err(bad("toInputIndex","Duplicate input label; use its exact zero-based input index"));}Ok(i)
}
fn material_wire(w:&wf::Workflow,from:&str,port:&str,to:&str,label:&str)->Result<()>{
    let Some(target)=w.nodes.iter().find(|n|n.id==to)else{return Err(bad("toNode","Missing target"));};if target.kind!="material"{return Ok(())}
    let label=canonical_material_input(target,label);let source=w.nodes.iter().find(|n|n.id==from).ok_or_else(||bad("fromNode","Missing source"))?;
    if label=="Normal" && !(source.kind=="texture_maps"&&port=="Normal"||source.kind=="object"&&source.item_kind=="image"&&port=="Layer"){
      return Err(bad("toInput","Normal requires the actual Texture Maps Normal output or an approved encoded Normal image; scalar noise is not a Normal"));}
    if crate::texture_maps::PORTS.contains(&port)&&port!=label{return Err(bad("toInput","Use matching native numeric map role"));}Ok(())
}
fn check_shader_graph(w:&wf::Workflow)->Result<()>{
    // Expanded Image effects may be composed for the native Viewer, but do not
    // broaden the pre-existing five-effect material/numeric map certificate.
    fn numeric_ancestors(w:&wf::Workflow,id:&str,seen:&mut BTreeSet<String>)->Result<()>{
        if !seen.insert(id.to_owned()){return Ok(());}
        let n=w.nodes.iter().find(|n|n.id==id).ok_or_else(||bad("workflow","Missing upstream node"))?;
        if n.effect.as_ref().is_some_and(|e|!SHADER_EFFECTS.contains(&e.kind.as_str())||e.kind==crate::effects::GRID_ID&&!crate::effects::grid_opaque_mask(e)){return Err(denied("This Image effect is not certified for native Material or numeric map inputs; use it in an Image Viewer branch"));}
        for link in n.inputs.iter().flatten(){numeric_ancestors(w,&link.node,seen)?;}Ok(())
    }
    for n in &w.nodes{if matches!(n.kind.as_str(),"material"|"texture_maps"|"texture_displace")||n.density_target.is_some(){numeric_ancestors(w,&n.id,&mut BTreeSet::new())?;}}

    let shader=w.nodes.iter().any(|n|matches!(n.kind.as_str(),"effect"|"texture_maps"|"composite"|"matte")||n.kind=="material"&&n.inputs.iter().any(Option::is_some));
    if shader&&wf::material_image_extent(w).iter().any(|v|!(16..=1024).contains(v)){return Err(bad("resolution","Use explicit textureResolution 16–1024 pixels for mixed Instance workflow, or resolution for ordinary shader workflow"));}
    for n in &w.nodes{if let Some(e)=&n.effect{let mut e=e.clone();let mut params=e.params.clone();if crate::plugin_api::shipped_gpu_effect_manifest(&e.kind).is_some_and(|m|m.parameters.iter().any(|p|p.id=="amount")){params.insert("amount".into(),e.amount);}parameters(&mut e,&params)?;if !e.animation.is_empty()||!e.expressions.is_empty()||e.simulation_bake.is_some()||e.sprite_source.is_some()||e.emitter_source.is_some()||e.curve_emitter.is_some()||e.particle_appearance.is_some()||e.particle_over_life.is_some()||!e.rain_inputs.is_empty(){return Err(denied("Only native static stock Image effect parameters are admitted"));}}
       if n.kind=="material"{let s=n.material.as_ref().ok_or_else(||bad("material","Missing native settings"))?;if !admitted_surface(s){return Err(denied("Material must use owned typed sockets and bounded PBR controls"));}
        if s.mapping.triplanar()&&n.inputs.first().and_then(Option::as_ref).is_none(){
            // Match the already certified native scalar Base + Height-only
            // tier. Native material resolution still admits exact geometry,
            // projection, opacity and bumps/optics restrictions.
            let height_only=n.inputs.get(5).is_some_and(Option::is_some)&&n.inputs.iter().enumerate().all(|(i,l)|i==5||l.is_none());
            if !height_only{return Err(bad("material","Triplanar requires opaque Albedo/Image or an exclusive numeric Height input with scalar Base"));}
        }if s.maps.displacement!=0.&&n.inputs.get(5).and_then(Option::as_ref).is_none(){return Err(bad("material","Nonzero displacement requires an actual Height input"));}
        for(i,l)in n.inputs.iter().enumerate(){if let Some(l)=l{material_wire(w,&l.node,&l.port,&n.id,wf::inputs(n)[i])?;}}
       }
    }Ok(())
}
fn composition_texture_readable(doc:&Document,comp:&str,id:&str,readable:&dyn Fn(&str)->bool)->Result<()> {
    let deps=super::graph_material::composition_texture_dependencies(doc,id,comp,true)?;
    if deps.iter().any(|source|!readable(source)){return Err(denied("Live texture composition and every transitive source must be inside the host-approved read scope"));}Ok(())
}
fn target<'a>(w:&'a mut wf::Workflow,id:&str)->Result<&'a mut wf::Node>{w.nodes.iter_mut().find(|n|n.id==id).ok_or_else(||bad("nodeId","Node not in selected workflow"))}
/// A workflow ID is a typed identity, never a substring of unrelated names,
/// prompts, node IDs or adjacent graph IDs. Parse the same versioned image
/// tuples used by the native renderer. Legacy references resolve by their
/// actual unique node; malformed/ambiguous references fail closed.
fn external_image_owner(book:&wf::Book,reference:&str)->Result<String>{
    let fail=||denied("Cannot establish exact ownership of an existing shader image reference; relink the native source");
    let (id,node)=if let Some([owner,node,_port,_instance])=crate::material_instance_variation::reference_parts(reference){
        (owner,node)
    }else if let Some(rest)=reference.strip_prefix("workflow:v2:"){
        let [owner,node,_port]:[String;3]=serde_json::from_str(rest).map_err(|_|fail())?;
        (owner,node)
    }else{
        if crate::material_instance_variation::is_reference(reference){return Err(fail());}
        let mut parts=reference.splitn(3,':');
        if parts.next()!=Some("workflow"){return Err(fail());}
        let node=parts.next().filter(|id|!id.is_empty()).ok_or_else(fail)?;
        let mut owners=book.workflows.iter().filter(|w|w.nodes.iter().any(|n|n.id==node));
        let owner=owners.next().ok_or_else(fail)?;
        if owners.next().is_some(){return Err(fail());}
        return Ok(owner.id.clone());
    };
    if !book.workflows.iter().any(|w|w.id==id&&w.nodes.iter().any(|n|n.id==node)){return Err(fail());}
    Ok(id)
}
fn external_image_depends_on(book:&wf::Book,surface:&crate::lighting::Surface,workflow:&str)->Result<bool>{
    for reference in surface.maps.workflow.values(){if external_image_owner(book,reference)?==workflow{return Ok(true);}}
    Ok(false)
}
fn check_external_consumers(doc:&Document,comp:&str,w:&wf::Workflow)->Result<()> {
    let mut assets:BTreeSet<String>=w.nodes.iter().filter(|n|n.primitive_source.is_some()||n.curve_profile.is_some()).filter_map(|n|n.item.clone()).collect();
    let book=checked(wf::read(doc))?;
    assets.extend(crate::mograph_collection_geometry::scoped_private_assets(doc,&book,&w.id,comp).map_err(|m|denied(&m))?);
    let mut materials=BTreeSet::new();
    for n in &w.nodes{if let Some(id)=&n.object_layer{if let Some(asset)=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|&l.id==id)).and_then(|l|l.source.clone()){assets.insert(asset);}}}
    for n in &w.nodes{if let Some(owner)=crate::live_geometry_output::owner(doc,&w.id,&n.id){if owner.composition!=comp{return Err(denied("Workflow output belongs to another composition"));}assets.insert(owner.asset);}
        if let Some(owner)=crate::volume_graph::owner(doc,&w.id,&n.id){if owner.composition!=comp{return Err(denied("Volume output belongs to another composition"));}assets.insert(owner.asset);}
        if n.object_mesh_instances{if let Some(owner)=n.object_layer.as_deref(){if let Some(asset)=crate::mograph_geometry::owned_asset(doc,&w.id,&n.id,comp,owner).map_err(|m|denied(&m))?{assets.insert(asset);}}}
        materials.extend(crate::text3d::materials::graph_bindings(doc,&w.id,&n.id));}
    for c in &doc.compositions{if c.id==comp{continue}for l in &c.layers{
        if l.source.as_ref().is_some_and(|id|assets.contains(id))||l.material.as_ref().is_some_and(|id|materials.contains(id))||crate::face_materials::slots(doc,&l.id).iter().any(|s|materials.contains(&s.material))||crate::face_materials::profile_slots(doc,&l.id).iter().any(|s|materials.contains(&s.material))||crate::geometry_material::instance_material_ids(doc,&l.id).is_some_and(|(whole,faces)|whole.as_ref().is_some_and(|id|materials.contains(id))||faces.iter().any(|s|materials.contains(&s.material))){
            return Err(denied("Graph assets or materials are used by another composition; edit in Studio with explicit shared scope"));}
        if l.extrusion.as_ref().is_some_and(|e|e.materials.iter().flatten().any(|id|materials.contains(id))){return Err(denied("A shared material is used by another composition"));}
        if let Some(surface)=crate::lighting::surface(doc,&l.id){if external_image_depends_on(&book,&surface,&w.id)?{return Err(denied("A shared material is used by another composition"));}}
        for modifier in &l.modifiers{if let Some(reference)=&modifier.surface_density_workflow{if external_image_owner(&book,reference)?==w.id{return Err(denied("A shared density image is used by another composition"));}}}
    }}
    // A derived native recipe can indirectly depend on an owned source.
    // Refuse external references rather than trying to infer safe shared edits.
    if doc.assets.iter().filter(|a|!assets.contains(&a.id)).any(|a|serde_json::to_string(&a.primitive).is_ok_and(|s|assets.iter().any(|id|s.contains(&format!("\"{id}\""))))){return Err(denied("An independently owned native mesh references this graph source"));}
    for other in book.workflows.iter().filter(|o|o.id!=w.id){
        for n in &other.nodes{
            let direct=n.item.as_ref().is_some_and(|id|assets.contains(id))
                ||n.object_layer.as_ref().is_some_and(|id|doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id).and_then(|l|l.source.as_ref()).is_some_and(|asset|assets.contains(asset)))
                ||n.motion.as_ref().and_then(|motion|motion.owner.as_ref()).is_some_and(|owner|owner.workflow==w.id);
            let mapped=if let Some(surface)=&n.material{external_image_depends_on(&book,surface,&w.id)?}else{false};
            if direct||mapped{return Err(denied("Another workflow references this graph; edit shared graphs in Studio"));}
        }
    }
    Ok(())
}
// A real Surface target may be an authored native recipe rather than a raw
// cube. Target and every actual recipe source are independent read grants.
// Repeated shared sources are allowed; cycles, missing assets and excessive
// recursion fail closed. Do not inspect unrelated assets or media bytes.
fn native_geometry_asset_readable(doc:&Document,id:&str,readable:&dyn Fn(&str)->bool)->bool{
    fn recipe(doc:&Document,g:&crate::geometry::Geometry,readable:&dyn Fn(&str)->bool,visiting:&mut BTreeSet<String>,done:&mut BTreeSet<String>,depth:usize)->bool{
        use crate::geometry::Geometry;
        if depth>=32{return false;}
        let mut asset=|id:&str|visit(doc,id,readable,visiting,done,depth+1);
        match g{
            Geometry::WaterSurface(_)|Geometry::VolumeToMesh(_)=>true, // no external recipe dependencies
            Geometry::ProfileCollection(r)=>r.members.iter().all(|m|asset(&m.source)),
            Geometry::Solid(r)=>asset(&r.shape)&&r.guide.as_ref().is_none_or(|id|asset(id)),
            Geometry::Shape(r)=>asset(&r.shape),
            Geometry::StoneModifiers(r)=>(match &r.source{crate::stone_modifiers::Source::Cube{source}=>asset(source),crate::stone_modifiers::Source::Profile{shape,..}=>asset(shape)})&&r.steps.iter().filter_map(crate::stone_modifiers::Step::bevel_profile).all(&mut asset),
            Geometry::CellTerraces(r)=>asset(&r.shape),
            Geometry::Cube{source,steps}=>asset(source)&&steps.iter().filter_map(crate::quad_model::bevel_profile).all(&mut asset),
            Geometry::Deform(r)=>match &r.source{crate::deformation::Source::Native{source}=>asset(source),crate::deformation::Source::Recipe{geometry}=>recipe(doc,geometry,readable,visiting,done,depth+1)},
            Geometry::Remesh(r)=>recipe(doc,&r.source,readable,visiting,done,depth+1),
            Geometry::MeshModifiers(r)=>r.steps.iter().filter_map(|op|match op{crate::mesh_modifiers::Operation::Bevel{step}=>step.bevel_profile(),crate::mesh_modifiers::Operation::TextureDisplace{settings}=>Some(settings.asset.as_str()),_=>None}).all(&mut asset)&&recipe(doc,&r.source,readable,visiting,done,depth+1),
            Geometry::Boolean(r)=>{
                let mut operand=|o:&crate::boolean_geometry::Operand|match o{crate::boolean_geometry::Operand::Asset(id)=>visit(doc,id,readable,visiting,done,depth+1),crate::boolean_geometry::Operand::Recipe(g)=>recipe(doc,g,readable,visiting,done,depth+1)};
                operand(&r.a)&&operand(&r.b)&&r.extras.iter().all(operand)
            }
        }
    }
    fn visit(doc:&Document,id:&str,readable:&dyn Fn(&str)->bool,visiting:&mut BTreeSet<String>,done:&mut BTreeSet<String>,depth:usize)->bool{
        if done.contains(id){return true;}
        if depth>=32||visiting.len()+done.len()>=128||!readable(id)||!visiting.insert(id.into()){return false;}
        let ok=doc.assets.iter().find(|a|a.id==id).is_some_and(|a|crate::geometry::recipe(a).is_none_or(|g|recipe(doc,g,readable,visiting,done,depth+1)));
        visiting.remove(id);if ok{done.insert(id.into());}ok
    }
    visit(doc,id,readable,&mut BTreeSet::new(),&mut BTreeSet::new(),0)
}
fn surface_target_readable(doc:&Document,c:&crate::document::Composition,id:&str,readable:&dyn Fn(&str)->bool)->bool{
    crate::mograph3d::surface_target(doc,c,id).and_then(|l|l.source.as_deref()).is_some_and(|a|native_geometry_asset_readable(doc,a,readable))
}
fn density_readable(doc:&Document,id:&str,readable:&dyn Fn(&str)->bool)->bool{
    readable(id)&&doc.assets.iter().any(|a|a.id==id&&crate::mograph_density::is_image(a))
}
// Native Object Layer binding can reference the controller's original source
// even when the controller itself has no asset. Check every actual source and
// guide before granting an edit or inspect, not just the controller ID.
fn bound_layer_readable(doc:&Document,c:&crate::document::Composition,id:&str,readable:&dyn Fn(&str)->bool)->bool{
    fn visit(doc:&Document,c:&crate::document::Composition,id:&str,readable:&dyn Fn(&str)->bool,seen:&mut BTreeSet<String>)->bool{
        if seen.len()>=32||!seen.insert(id.to_owned()){return false;}
        let Some(l)=c.layers.iter().find(|l|l.id==id)else{return false;};
        if l.source.as_ref().is_some_and(|a|!readable(a)||doc.compositions.iter().any(|x|&x.id==a)){return false;}
        if let Some(src)=crate::mograph::source(l){match src{
          crate::mograph::Source::Layer(source)|crate::mograph::Source::Mesh(source)=>if !visit(doc,c,source,readable,seen){return false;},
          crate::mograph::Source::Item(asset)=>if !readable(asset){return false;},
        }}
        for m in &l.modifiers{
          match &m.node{
            Some(crate::mograph::Node::Path{layer,..})=>if !visit(doc,c,layer,readable,seen){return false;},
            Some(crate::mograph::Node::Surface{layer})=>if !surface_target_readable(doc,c,layer,readable){return false;},
            _=>{}
          }
          if m.surface_density_map.as_ref().is_some_and(|id|!density_readable(doc,id,readable)){return false;}
        }
        true
    }
    visit(doc,c,id,readable,&mut BTreeSet::new())
}
fn binding_supported(doc:&Document,c:&crate::document::Composition,n:&wf::Node,id:&str)->bool{
    if n.object_geometry||n.object_instances{return true;}
    // Simple authored 2D layer sources, with no unadmitted external graph/
    // matte/parent/affected-layer dependency. Native compositor owns pixels.
    c.layers.iter().find(|l|l.id==id).is_some_and(|l|!l.scene_3d&&l.light.is_none()&&l.camera.is_none()&&l.matte.is_none()
        &&l.modifiers.is_empty()&&l.effects.is_empty()&&l.expressions.is_empty()&&l.animation_nodes.is_empty()
        &&crate::parenting::link(doc,&l.id).is_none()
        &&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|a.id==*id&&matches!(a.kind.as_str(),"shape"|"solid"|"image"|"text"))))
}
/// Resolve one existing project graph provider by exact persisted material ID.
/// Only the reachable native shader branch is authorized, never the unrelated
/// geometry graph or same-name providers. No graph mutation or new grant.
pub(crate) fn check_material_assignment_scope(doc:&Document,comp:&str,material_id:&str,layers:&[String],readable:&dyn Fn(&str)->bool)->Result<()>{
    check_material_assignment_targets(doc,comp,material_id,layers)?;
    let provider=crate::text3d::materials::get(doc,material_id).ok_or_else(||bad("materialId","Existing material ID missing"))?;
    let link=provider.graph.ok_or_else(||denied("Choose an existing scoped graph material provider"))?;
    check_existing_provider_owner(doc,comp,material_id,&link.workflow)?;
    let book=checked(wf::read(doc))?;
    let w=book.workflows.iter().find(|w|w.id==link.workflow).ok_or_else(||bad("materialId","Provider workflow missing"))?;
    let mut pending=vec![link.node.clone()];let mut visited=BTreeSet::new();
    while let Some(id)=pending.pop(){
        if !visited.insert(id.clone()){continue;}
        if visited.len()>128{return Err(denied("Material dependency bounds exceeded"));}
        let n=w.nodes.iter().find(|n|n.id==id).ok_or_else(||bad("materialId","Provider input missing"))?;
        if n.muted||n.agent.is_some()||n.generation.is_some()||n.motion.is_some()||n.object_layer.is_some()||
            n.primitive_source.is_some()||n.curve_profile.is_some()||!n.timeline_inputs.is_empty(){
            return Err(denied("Provider has nonqualified or muted source dependencies"));
        }
        match n.kind.as_str(){
            "material" if id==link.node && n.material.as_ref().is_some_and(admitted_surface) && n.item.is_none()=>{},
            "effect"|"texture_maps"|"composite"|"matte" if n.item.is_none()=>{},
            "object" if matches!(n.mode.as_str(),"normal"|"projectSource")&&n.instance==wf::Instance::default()&&!n.object_geometry&&!n.object_instances&&!n.object_mesh_instances&&n.item.as_ref().is_some_and(|a|readable(a)&&doc.assets.iter().any(|v|v.id==*a&&v.kind=="image"))=>{},
            "composition" if n.instance==wf::Instance::default()&&n.inputs.iter().all(Option::is_none)=>{let id=n.item.as_deref().ok_or_else(||denied("Bind actual live texture composition first"))?;composition_texture_readable(doc,comp,id,readable)?;},
            _=>return Err(denied("Material provider must use native scoped stock image/map branches or authorized existing still images")),
        }
        pending.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));
    }
    let mut branch=w.clone();branch.nodes.retain(|n|visited.contains(&n.id));check_shader_graph(&branch)?;
    let c=doc.compositions.iter().find(|c|c.id==comp).unwrap();
    for id in layers{
        let l=c.layers.iter().find(|l|l.id==*id).unwrap();
        if !l.source.as_ref().is_some_and(|a|native_geometry_asset_readable(doc,a,readable)){
            return Err(denied("Target mesh and its native recipe dependencies require authorized read scope"));
        }
    }
    Ok(())
}
fn check_existing_provider_owner(doc:&Document,comp:&str,material_id:&str,wid:&str)->Result<()>{
    let ledger=owners(doc)?;
    let scoped=if let Some(owner)=ledger.get(wid){owner==comp}else{
        // Legacy graphMaterial providers predate the explicit workflow owner
        // ledger; only an already assigned exact provider in this composition
        // can be reused, not a guessed unrelated project ID.
        doc.compositions.iter().find(|c|c.id==comp).is_some_and(|c|c.layers.iter().any(|l|l.material.as_deref()==Some(material_id)))
    };
    if !scoped{return Err(denied("Material provider is outside composition scope"));}
    Ok(())
}
fn check_material_assignment_targets(doc:&Document,comp:&str,material_id:&str,layers:&[String])->Result<()>{
    if !valid_id(material_id)||!(1..=64).contains(&layers.len())||layers.iter().collect::<BTreeSet<_>>().len()!=layers.len(){
        return Err(bad("materialId","Choose an exact existing provider ID and 1–64 unique native mesh layer IDs"));
    }
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
    let provider=crate::text3d::materials::get(doc,material_id).ok_or_else(||bad("materialId","Existing material ID missing"))?;
    let link=provider.graph.ok_or_else(||denied("Choose an existing graph material provider"))?;
    check_existing_provider_owner(doc,comp,material_id,&link.workflow)?;
    for id in layers{
        let l=c.layers.iter().find(|l|l.id==*id).ok_or_else(||bad("layer","Exact layer ID is not in the selected composition"))?;
        if !l.scene_3d||l.extrusion.is_some()||!l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))||
            !crate::face_materials::slots(doc,id).is_empty()||!crate::face_materials::profile_slots(doc,id).is_empty()||
            crate::geometry_material::instance_material_ids(doc,id).is_some()||crate::mograph3d::generator(l){
            return Err(bad("layer","Choose direct native mesh layers without independent face/profile/Instance material bindings"));
        }
    }
    Ok(())
}
pub(crate) fn assign_existing_material(doc:&Document,comp:&str,material_id:&str,layers:&[String])->Result<Document>{
    check_material_assignment_targets(doc,comp,material_id,layers)?;
    let mut next=crate::text3d::materials::assign(doc,layers,None,material_id)?;
    let original=next.active_composition.clone();next.active_composition=Some(comp.into());
    for id in layers{
        let layer=next.composition().layers.iter().find(|l|l.id==*id).unwrap();
        crate::mesh_texture::validate_gpu_surface_sources(&next,layer,crate::document::Time::new(0,1)?)?;
    }
    next.active_composition=original;next.validate()?;Ok(next)
}
/// Native owner candidates for the explicit whole-project connection.
    // Still require the same structural certificate in authorize_existing;
    // ambiguous cross-composition consumers are deliberately not auto-enrolled.
pub(crate) fn project_workflow_owner(doc:&Document,w:&wf::Workflow)->Result<Option<String>>{
    if let Some(owner)=owners(doc)?.get(&w.id){return Ok(Some(owner.clone()));}
    let mut candidates=std::collections::BTreeSet::new();
    for c in &doc.compositions{
        let attached=w.nodes.iter().any(|n|crate::live_geometry_output::owner(doc,&w.id,&n.id).is_some_and(|o|o.composition==c.id)
            ||n.object_layer.as_ref().is_some_and(|id|c.layers.iter().any(|l|&l.id==id))
            ||crate::text3d::materials::graph_bindings(doc,&w.id,&n.id).iter().any(|id|c.layers.iter().any(|l|l.material.as_ref()==Some(id))));
        if attached{candidates.insert(c.id.clone());}
    }
    Ok(if candidates.len()==1{candidates.into_iter().next()}else{None})
}
/// Explicit owner-selected existing graph, never a grant from model arguments.
/// It must actually belong to this composition by a native live output, bound
/// Object Layer or graph provider consumed here; cross-comp/shared consumers
/// and unsupported node types remain refused. The temporary ledger is not saved.
pub fn authorize_existing(doc:&Document,comp:&str,wid:&str,readable:&dyn Fn(&str)->bool)->Result<Document>{
    let b=checked(wf::read(doc))?;let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
    let w=b.workflows.iter().find(|w|w.id==wid).ok_or_else(||denied("Selected workflow does not exist"))?;
    let mut ledger=owners(doc)?;
    if let Some(owner)=ledger.get(wid){if owner!=comp{return Err(denied("Workflow belongs to another composition"));}return Ok(doc.clone());}
    let attached=w.nodes.iter().any(|n|crate::volume_graph::owner(doc,wid,&n.id).is_some_and(|o|o.composition==comp)||crate::live_geometry_output::owner(doc,wid,&n.id).is_some_and(|o|o.composition==comp)
        ||n.object_layer.as_ref().is_some_and(|id|c.layers.iter().any(|l|&l.id==id))
        ||crate::text3d::materials::graph_bindings(doc,wid,&n.id).iter().any(|id|c.layers.iter().any(|l|l.material.as_ref()==Some(id))));
    if !attached{return Err(denied("Select an existing graph with an actual native layer or material in the authorized composition"));}
    check_external_consumers(doc,comp,w)?;
    if w.nodes.iter().any(|n|!is_supported(n)||n.timeline_inputs.iter().any(Option::is_some)){return Err(denied("Selected graph contains unsupported native node types"));}
    for n in &w.nodes{if n.kind=="composition"{if let Some(id)=&n.item{composition_texture_readable(doc,comp,id,readable)?;}}
        if let Some(id)=&n.object_layer{if !bound_layer_readable(doc,c,id,readable){return Err(denied("Existing Object Layer dependency outside authorized read scope"));}}
        if let Some(id)=&n.item{if id!=comp&&!readable(id){return Err(denied("Existing workflow source outside authorized read scope"));}}
        if let Some(m)=&n.material{if !admitted_surface(m){return Err(denied("Selected graph contains unsupported authored material controls"));}}}
    check_shader_graph(w)?;
    let mut next=doc.clone();ledger.insert(wid.into(),comp.into());next.extensions.insert(OWNERS.into(),serde_json::to_value(ledger).unwrap());Ok(next)
}
/// Internal native replay: temporary owner certificate for an explicitly
/// granted existing graph. Restore exact original authoring ledger afterward.
pub(crate) fn apply_authorized_existing(doc:&Document,comp:&str,edit:&Edit)->Result<Document>{
    if edit.create_name.is_some(){return Err(denied("Existing-workflow grant cannot create a graph"));}
    let before=doc.extensions.get(OWNERS).cloned();
    // Scope was checked at invocation and commit replay is exact same revision;
    // recheck structural consumer ownership here, without new resource access.
    let temporary=authorize_existing(doc,comp,&edit.workflow_id,&|_|true)?;
    let mut next=apply(&temporary,comp,edit)?;
    match before{Some(v)=>{next.extensions.insert(OWNERS.into(),v);},None=>{next.extensions.remove(OWNERS);}};
    next.validate()?;Ok(next)
}
pub fn check_scope(doc:&Document,comp:&str,edit:&Edit,readable:&dyn Fn(&str)->bool)->Result<()> {
    let b=checked(wf::read(doc))?;
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
    if let Some(w)=b.workflows.iter().find(|w|w.id==edit.workflow_id){
        if edit.create_name.is_some()||owners(doc)?.get(&w.id).map(String::as_str)!=Some(comp){return Err(denied("Only a named workflow created by this scoped operation for this composition may be edited"));}
        check_external_consumers(doc,comp,w)?;
        for n in &w.nodes{if n.kind=="composition"{if let Some(id)=&n.item{composition_texture_readable(doc,comp,id,readable)?;}}if let Some(id)=&n.object_layer{if !bound_layer_readable(doc,c,id,readable){return Err(denied("Existing Object Layer dependency outside authorized read scope"));}}if n.primitive_source.is_none()&&n.curve_profile.is_none(){if let Some(id)=&n.item{if id!=comp&&!readable(id){return Err(denied("Existing workflow input outside host-approved read scope"))}}}if let Some(m)=&n.material{if !admitted_surface(m){return Err(denied("Material contains unsupported direct external bindings or advanced authored controls"));}}}
    }else if edit.create_name.is_none(){return Err(bad("workflowId","Choose createName for a fresh workflow"));}
    for action in &edit.actions{match action{
        Action::BindItem{asset_id,..}=>if !readable(asset_id){return Err(denied("Project Item outside authorized read scope"));},
        Action::BindComposition{composition_id,..}=>composition_texture_readable(doc,comp,composition_id,readable)?,
        Action::BindLayer{layer_id,..}|Action::CreateMoGraph{layer_id,..}=>if !bound_layer_readable(doc,c,layer_id,readable){return Err(denied("Object Layer and its native source/guide dependencies must be inside the authorized composition/read scope"));},
        Action::ConfigureInstances{distribution:InstanceDistribution::Surface{target_layer_id,density_map,..},..}=>{
            if !surface_target_readable(doc,c,target_layer_id,readable){return Err(denied("Instance Surface target and all native mesh recipe sources must be inside authorized composition/read scope"));}
            if let Some(DensityMapChange::Set{asset_id})=density_map{if !density_readable(doc,asset_id,readable){return Err(denied("Surface density requires an independently authorized existing PNG still-image asset"));}}
        },
        _=>{}
    }}Ok(())
}
fn owned_controller_id(doc:&Document,w:&wf::Workflow,comp:&str,node:&str)->Result<String>{
    let n=w.nodes.iter().find(|n|n.id==node&&n.kind=="object"&&n.object_instances&&n.item.as_deref()==Some(comp)).ok_or_else(||bad("nodeId","Bind the actual native MoGraph Object Layer first"))?;
    let owner=n.object_layer.clone().ok_or_else(||bad("nodeId","Native controller missing"))?;
    // Do not alter a controller also owned by another workflow, even in
    // the same composition. Existing user source/linked graph remains intact.
    if checked(wf::read(doc))?.workflows.iter().filter(|q|q.id!=w.id).any(|q|q.nodes.iter().any(|n|n.object_layer.as_deref()==Some(owner.as_str()))){
        return Err(denied("This controller is referenced by another workflow; edit the shared controller in Studio"));
    }
    Ok(owner)
}
pub fn apply(doc:&Document,comp:&str,edit:&Edit)->Result<Document>{
    if !valid_id(&edit.workflow_id)||(edit.actions.is_empty()&&edit.create_name.is_none())||edit.actions.len()>32{return Err(bad("workflowId","Use stable ASCII workflow and node IDs; 1–32 actions (empty only for fresh workflow)"));}
    let mut next=doc.clone();let mut book=checked(wf::read(&next))?;let mut scoped=owners(&next)?;
    let index=if let Some(i)=book.workflows.iter().position(|w|w.id==edit.workflow_id){
        if edit.create_name.is_some()||scoped.get(&edit.workflow_id).map(String::as_str)!=Some(comp){return Err(denied("Workflow does not belong to this scoped composition"));}
        check_external_consumers(doc,comp,&book.workflows[i])?;i
    }else{
        let n=edit.create_name.as_deref().ok_or_else(||bad("createName","Fresh workflow requires name"))?;name(n)?;
        if scoped.contains_key(&edit.workflow_id){return Err(bad("workflowId","Choose a fresh workflow ID"));}
        let c=next.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
        let mut w=wf::new_workflow(&edit.workflow_id,n);w.width=c.width;w.height=c.height; // normal native workflow canvas
        book.workflows.push(w);scoped.insert(edit.workflow_id.clone(),comp.into());book.workflows.len()-1
    };
    // Detach existing live outputs before changes; all edits remain one command.
    for a in &edit.actions{match a {Action::DetachOutput{node_id}=>{next=if crate::volume_graph::owner(&next,&edit.workflow_id,node_id).is_some(){checked(crate::volume_graph::detach(&next,&edit.workflow_id,node_id))?}else{checked(crate::live_geometry_output::detach(&next,&edit.workflow_id,node_id))?};},Action::DetachObjectLayer{node_id}=>{next=if crate::geometry_material::direct_applied(&next,&edit.workflow_id,node_id){checked(crate::geometry_material::detach_direct(&next,&edit.workflow_id,node_id))?}else{checked(crate::modeling_nodes::detach_object_layer_geometry(&next,&edit.workflow_id,node_id))?};},_=>{}}}
    let w=&mut book.workflows[index];
    if let Some(extent)=edit.texture_resolution{
        if extent.iter().any(|v|!(16..=1024).contains(v)){return Err(bad("textureResolution","Material texture extent 16–1024 per axis"));}
        w.texture_resolution=Some(extent);
    }
    if let Some([width,height])=edit.resolution{if !(16..=1024).contains(&width)||!(16..=1024).contains(&height){return Err(bad("resolution","Shader workflow extent 16–1024"));}w.width=width;w.height=height;}
    if w.nodes.iter().any(|n|!is_supported(n)||n.timeline_inputs.iter().any(Option::is_some)){return Err(denied("Workflow now contains unsupported native/editor-only nodes"));}
    let mut outputs=vec![];
    for a in &edit.actions{match a{
        Action::AddNode{node_id,node_kind,position:p,name:n}=>{
            if !valid_id(node_id)||!supported_kind(node_kind)||w.nodes.iter().any(|n|n.id==*node_id)||w.nodes.len()>=wf::MAX_WORKFLOW_NODES{return Err(bad("nodeId","Fresh unique node ID and supported native catalog kind required (max128)"));}position(*p)?;
            if let Some(id)=node_kind.strip_prefix("effect:"){stock_effect(id)?;}let mut row=wf::new_node(w,node_kind);row.id=node_id.clone();row.position=*p;if let Some(n)=n{name(n)?;row.name=n.clone();}
            // Stable graph-owned source ID across scratch replay. No caller asset overwrite.
            if row.primitive_source.is_some(){row.item=Some(format!("primitive-source-{}-{}",edit.workflow_id,node_id));if row.item.as_ref().unwrap().len()>128{return Err(bad("nodeId","Primitive workflow and node IDs must fit native source ID"));}}
            if row.curve_profile.is_some(){row.item=Some(format!("curve-profile-source-{}-{}",edit.workflow_id,node_id));if row.item.as_ref().unwrap().len()>128{return Err(bad("nodeId","Curve Profile workflow and node IDs must fit native source ID"));}}
            w.nodes.push(row);
        }
        Action::RemoveNode{node_id}=>{
            if !w.nodes.iter().any(|n|n.id==*node_id){return Err(bad("nodeId","Missing node"));}
            if w.nodes.iter().any(|n|n.id==*node_id&&crate::mograph_instance_source::is_node(n)&&n.object_layer.is_some()){return Err(bad("nodeId","Bound native Instance has a live controller; edit or remove it in Studio"));}
            if crate::volume_graph::owner(&next,&w.id,node_id).is_some()||crate::live_geometry_output::owner(&next,&w.id,node_id).is_some()||!crate::text3d::materials::graph_bindings(&next,&w.id,node_id).is_empty(){return Err(bad("nodeId","Detach live output/material bindings before removing this node"));}
            w.nodes.retain(|n|n.id!=*node_id);for n in &mut w.nodes{for input in &mut n.inputs{if input.as_ref().is_some_and(|l|l.node==*node_id){*input=None;}}}
        }
        Action::SetMuted{node_id,muted}=>{target(w,node_id)?.muted=*muted;}
        Action::Configure{node_id,primitive,curve_profile,modeling,material,texture_maps,effect_parameters,mode,selected_faces,face_range,profile_region_range,name:n,position:p}=>{
            let row=target(w,node_id)?;
            if let Some(s)=primitive{if row.primitive_source.is_none(){return Err(bad("primitive","Node is not a 3D Primitive"));}checked(s.check())?;row.primitive_source=Some(s.clone());}
            if let Some(s)=curve_profile{if row.curve_profile.is_none(){return Err(bad("curveProfile","Node is not 2D Curve Profile"));}checked(s.check())?;row.curve_profile=Some(s.clone());}
            if let Some(s)=modeling{if row.modeling.is_none()||matches!(s,crate::modeling_nodes::Settings::FaceSelection{..}|crate::modeling_nodes::Settings::ProfileRegions{..}){return Err(bad("modeling","Use a typed editable modeling setting, faceRange for Select Faces, or profileRegionRange for Select Profile Regions"));}row.modeling=Some(s.clone());checked(crate::modeling_nodes::validate(row))?;
                // Rectilinear Boolean changes its native A–H socket count with
                // its authored transforms. Keep all still-addressable wires;
                // never silently remove a connected cutter (including when
                // switching back to the legacy two-operand mode).
                if row.kind=="boolean_geometry"{
                    let wanted=wf::inputs(row).len();
                    if row.inputs.iter().skip(wanted).any(Option::is_some){
                        return Err(bad("modeling","Disconnect removed Boolean cutter inputs before reducing operand count"));
                    }
                    row.inputs.resize(wanted,None);
                }
            }
            if let Some(s)=material{if row.kind!="material"{return Err(bad("material","Node is not Material"));}let mut new=s.surface()?;if let Some(old)=&row.material{new.mapping=old.mapping.clone();new.mapping.projection=s.projection;if let Some(scale)=s.projection_scale{new.mapping.scale=scale;}new.mapping.validate()?;}row.material=Some(new);}
            if let Some(m)=texture_maps{if row.kind!="texture_maps"{return Err(bad("textureMaps","Node is not Texture Maps"));}let native=m.native();if !native.valid(){return Err(bad("textureMaps","Invalid bounded native map settings"));}row.maps=Some(native);}
            if let Some(p)=effect_parameters{if p.len()>64{return Err(bad("effectParameters","At most64 typed numeric parameter edits per operation"));}let e=row.effect.as_mut().ok_or_else(||bad("effectParameters","Node is not a stock Effect"))?;parameters(e,p)?;}
            if let Some(mode)=mode{row.mode=match (row.kind.as_str(),mode){("composite",ShaderMode::Normal)=>"normal",("composite",ShaderMode::Multiply)=>"multiply",("matte",ShaderMode::Luma)=>"luma",("matte",ShaderMode::LumaInverted)=>"luma-inverted",_=>return Err(bad("mode","Use Normal/Multiply on Composite or Luma/LumaInverted on Matte"))}.into();}
            if let Some(v)=selected_faces{if row.kind!="set_material"{return Err(bad("selectedFaces","Node is not Set Material"));}if !v&&row.inputs.get(2).is_some_and(Option::is_some){return Err(bad("selectedFaces","Disconnect Face Selection before switching to All Faces"));}row.material_face_selection=*v;row.inputs.resize(wf::inputs(row).len(),None);}
            if let Some([start,end])=face_range{if row.kind!="face_selection"||row.mode=="profileRegionRange"||start>end||*end>=6{return Err(bad("faceRange","Select Faces requires inclusive native Cube root indices 0–5, start <= end"));}row.modeling=Some(crate::modeling_nodes::Settings::FaceSelection{faces:crate::quad_model::FACES[*start..=*end].to_vec()});row.mode="rootFaceRange".into();}
            if let Some([start,end])=profile_region_range{
                if row.kind!="face_selection"||row.mode!="profileRegionRange"{return Err(bad("profileRegionRange","Use the explicit native Select Profile Regions catalog node; Cube faceRange remains separate"));}
                let regions=checked(crate::geometry_material::range_profile_regions(*start,*end))?;
                row.modeling=Some(crate::modeling_nodes::Settings::ProfileRegions{regions});
            }
            if let Some(n)=n{name(n)?;row.name=n.clone();}if let Some(p)=p{position(*p)?;row.position=*p;}
        }
        Action::ConfigureMotion{node_id,settings,mode,start,end,hold,from,to,amplitude,frequency,phase_degrees,center,seed}=>{
            let row=target(w,node_id)?;let m=row.motion.as_mut().ok_or_else(||bad("motion","Choose a native Motion node"))?;
            if m.kind.math(){
                if start.is_some()||end.is_some()||hold.is_some()||from.is_some()||to.is_some()||amplitude.is_some()||frequency.is_some()||phase_degrees.is_some()||center.is_some()||seed.is_some(){return Err(bad("motion","Motion Math/Value/Vector uses typed settings and mode, not generator timing controls"));}
                if let Some(v)=settings{if v.kind()!=m.kind||!v.valid(){return Err(bad("settings","Use matching native Motion Math/Vector/Value settings"));}m.math_settings=Some(v.clone());}
            }else{
                if settings.is_some(){return Err(bad("settings","Use generator timing/value controls for Sine, Noise or Linear Motion"));}
                if let Some(v)=start{m.start=*v;}if let Some(v)=end{m.end=*v;}if let Some(v)=hold{m.hold=*v;}if let Some(v)=from{m.from=*v;}if let Some(v)=to{m.to=*v;}if let Some(v)=amplitude{m.amplitude=*v;}if let Some(v)=frequency{m.frequency=*v;}if let Some(v)=phase_degrees{m.phase_degrees=*v;}if let Some(v)=center{m.center=*v;}if let Some(v)=seed{m.seed=*v;}
            }
            if let Some(v)=mode{m.mode=*v;}if !m.valid(){return Err(bad("motion","Invalid bounded native Motion settings"));}
        }
        Action::ConfigureMaterialProjectionScale{node_id,scale}=>{
            let row=w.nodes.iter_mut().find(|n|n.id==*node_id&&n.kind=="material").ok_or_else(||bad("nodeId","Choose native Material provider"))?;
            let surface=row.material.as_mut().ok_or_else(||bad("material","Missing native Material settings"))?;
            surface.mapping.scale=*scale;surface.mapping.validate()?;
        }
        Action::BindComposition{node_id,composition_id}=>{
            let row=target(w,node_id)?;if row.kind!="composition"||!is_supported(row){return Err(bad("nodeId","Bind existing texture composition to a native Composition Input with no connected timeline inputs or instance modifiers"));}
            super::graph_material::composition_texture_dependencies(&next,composition_id,comp,true)?;
            checked(wf::bind(&next,row,composition_id))?;
        },
        Action::BindItem{node_id,asset_id}=>{let row=target(w,node_id)?;if !(row.kind=="curve_guide"||row.kind=="object"&&row.mode=="projectSource"){return Err(bad("assetId","Bind an existing Project Item or Curve3D Guide only"));}if !next.assets.iter().any(|a|a.id==*asset_id&&matches!(a.kind.as_str(),"shape"|"mesh"|"null"|"image")){return Err(bad("assetId","Expected approved native shape, mesh, Curve3D or still image asset"));}checked(wf::bind(&next,row,asset_id))?;}
        Action::BindLayer{node_id,layer_id}=>{let row=target(w,node_id)?;if row.kind!="object"||row.mode!="objectLayer"{return Err(bad("layerId","Bind Object Layer only"));}checked(wf::bind(&next,row,comp))?;checked(wf::bind_object_layer(&next,row,Some(layer_id)))?;let c=next.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;if !binding_supported(&next,c,row,layer_id){return Err(bad("layerId","Selected layer is not a certified native Geometry, native MoGraph controller, or simple 2D Layer source"));}}
        Action::CreateMoGraph{node_id,layer_id}=>{
            let row=target(w,node_id)?;if row.kind!="object"||row.mode!="objectLayer"||row.object_layer.is_some(){return Err(bad("nodeId","Create MoGraph on a new unbound Object Layer node; bind existing controller separately"));}
            let previous=next.active_composition.clone();next.active_composition=Some(comp.into());
            let src=next.composition().layers.iter().find(|l|l.id==*layer_id).ok_or_else(||bad("layerId","Choose original native source layer"))?;
            if crate::mograph::source(src).is_some()||src.camera.is_some()||src.light.is_some(){return Err(bad("layerId","Choose the original drawable layer, not an existing controller/light/camera"));}
            let spatial=src.scene_3d;
            let controller=if spatial{let (created,id)=crate::mograph3d::create(&next,layer_id)?;next=created;id}else{
                // Let native creation and the existing normal graph bridge
                // validate the actual 2D source and all supported dependencies.
                crate::mograph::create(&mut next,crate::mograph::Source::Layer(layer_id.clone()))?
            };
            checked(wf::bind(&next,row,comp))?;checked(wf::bind_object_layer(&next,row,Some(&controller)))?;
            if !row.object_instances{return Err(bad("layerId","Native MoGraph graph bridge does not support this source/dependency configuration"));}
            next.active_composition=previous;
        }
        Action::ConfigureCollection{node_id,socket_count}=>{
            let row=target(w,node_id)?;
            if !matches!(row.kind.as_str(),"geometry_collection"|"material_collection"){return Err(bad("nodeId","Choose a native Geometry or Material Collection"));}
            checked(crate::mograph_collections::resize(row,*socket_count))?;
        }
        Action::ConfigureInstanceCollections{node_id,enabled,seeds}=>{
            let row=target(w,node_id)?;
            if !crate::mograph_instance_source::is_node(row){return Err(bad("nodeId","Choose native 3D Instance"));}
            if !*enabled&&seeds.is_some(){return Err(bad("seeds","Enable Collection sockets before assigning selection controls"));}
            checked(crate::mograph_collections::expose(row,*enabled))?;
            if let Some(seeds)=seeds{row.collection_seeds=Some(seeds.into());}
        }
        Action::ConfigureInstances{node_id,distribution_id,distribution,copies}=>{
            let owner=owned_controller_id(&next,w,comp,node_id)?;
            let c=next.compositions.iter_mut().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
            let l=c.layers.iter_mut().find(|l|l.id==owner).ok_or_else(||bad("nodeId","Controller no longer exists"))?;
            let m=l.modifiers.iter_mut().find(|m|m.id==*distribution_id&&matches!(m.kind.as_str(),"array"|"grid"|"surface")).ok_or_else(||bad("distributionId","Choose an existing native Array, Matrix, or Surface distribution ID; Path is separate"))?;
            if let Some(count)=copies{if !(1..=64).contains(count){return Err(bad("copies","Native distribution copies 1–64"));}m.copies=*count;}
            match distribution{
              InstanceDistribution::Array=>{m.kind="array".into();m.node=None;m.grid_depth_layers=None;m.surface_placement=None;m.surface_density_map=None;},
              InstanceDistribution::Matrix{rows,depth_layers,spacing}=>{
                let depth=depth_layers.unwrap_or_else(||crate::mograph::grid_depth(m));
                if !crate::mograph::matrix_count_valid(m.copies,*rows,depth){return Err(bad("rows","Matrix columns × rows × depth layers must be 1–64"));}
                if depth>1&&!l.scene_3d{return Err(bad("depthLayers","Depth layers require a native 3D Matrix controller"));}
                m.kind="grid".into();m.node=Some(crate::mograph::Node::Grid{rows:*rows});m.surface_placement=None;m.surface_density_map=None;
                if !crate::mograph::set_grid_depth(m,depth){return Err(bad("depthLayers","Invalid bounded depth count"));}
                if let Some(spacing)=spacing{
                    if !l.scene_3d&&spacing[2]!=0.{return Err(bad("spacing","2D Matrix has XY spacing only"));}
                    for(name,value)in ["x","y","z"].into_iter().zip(*spacing){
                        if name=="z"&&!l.scene_3d{continue;}
                        if !value.is_finite()||!(-100000. ..=100000.).contains(&value){return Err(bad("spacing","Matrix XYZ spacing is -100000..100000 scene pixels"));}
                        if m.tracks.iter().any(|t|t.property==name){return Err(bad("spacing","Animated Matrix spacing retains authored keys; edit its curves in Studio"));}
                        m.values.insert(name.into(),value);
                    }
                }
              },
              InstanceDistribution::Surface{target_layer_id,placement,density_map}=>{
                if !l.scene_3d{return Err(bad("distribution","Native Surface requires a 3D controller"));}
                m.kind="surface".into();m.node=Some(crate::mograph::Node::Surface{layer:target_layer_id.clone()});m.grid_depth_layers=None;
                if let Some(p)=placement{m.surface_placement=(p!=&crate::mograph::SurfacePlacement::default()).then(||p.clone());}
                if let Some(change)=density_map{m.surface_density_map=match change{DensityMapChange::Set{asset_id}=>Some(asset_id.clone()),DensityMapChange::Clear=>None};}
              }
            }
            // Exact same node identity, settings, source, tracks and explicit
            // instance wires; native validation refuses unsupported target.
            let placement=m.surface_placement.is_some();let density=m.surface_density_map.is_some();let matrix=crate::mograph::uses_matrix3d(m);
            crate::editor::feature(&mut next,crate::mograph::UNIFIED_INSTANCE_FEATURE);
            if matrix{crate::editor::feature(&mut next,crate::mograph::MATRIX_3D_FEATURE);}
            if placement{crate::editor::feature(&mut next,crate::mograph::SURFACE_PLACEMENT_FEATURE);}
            if density{crate::editor::feature(&mut next,crate::mograph_density::FEATURE);}
            let c=next.compositions.iter().find(|c|c.id==comp).unwrap();let l=c.layers.iter().find(|l|l.id==owner).unwrap();crate::mograph::validate(&next,c,l)?;
            let m=l.modifiers.iter().find(|m|m.id==*distribution_id).unwrap();crate::mograph_density::validate(&next,m)?;
        }
        Action::ConfigureDensitySocket{node_id,target:change}=>{
            let _owner=owned_controller_id(&next,w,comp,node_id)?;
            let row=target(w,node_id)?;
            let stage=match change{DensitySocketTarget::Set{distribution_id}=>Some(distribution_id.as_str()),DensitySocketTarget::Clear=>None};
            checked(crate::mograph_graph_density::set_target(&next,row,stage))?;
        }
        Action::ConfigureInstanceOffset{node_id,modifier_id,space,translation,rotation_degrees,axis_scale,random_scale}=>{
            let owner=owned_controller_id(&next,w,comp,node_id)?;
            if space.is_none()&&translation.is_none()&&rotation_degrees.is_none()&&axis_scale.is_none()&&random_scale.is_none(){return Err(bad("offset","Choose one or more explicit native offset controls"));}
            let c=next.compositions.iter_mut().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
            let l=c.layers.iter_mut().find(|l|l.id==owner).ok_or_else(||bad("nodeId","Controller no longer exists"))?;
            if !crate::mograph3d::generator(l)||!crate::mograph::stage_executes(l,modifier_id){return Err(bad("modifierId","Choose an enabled connected native 3D per-instance Transform or Randomize stage"));}
            let m=l.modifiers.iter_mut().find(|m|m.id==*modifier_id&&native_offset(m)).ok_or_else(||bad("modifierId","Choose an existing per-instance Transform or Randomize; whole-group and unrelated stages are not edited"))?;
            if let Some(space)=space{m.instance_transform_space=match space{OffsetSpace::Local=>Some(crate::modifiers::InstanceTransformSpace::Local),OffsetSpace::World=>None};}
            if let Some(values)=translation{apply_offset_axes(m,["x","y","z"],*values)?;}
            if let Some(values)=rotation_degrees{apply_offset_axes(m,["rotationX","rotationY","rotation"],*values)?;}
            if let Some(values)=axis_scale{if m.kind!="transform"{return Err(bad("axisScale","XYZ scale belongs to Transform, not Randomize"));}apply_offset_axes(m,["scaleX","scaleY","scaleZ"],*values)?;}
            if let Some(values)=random_scale{if m.kind!="randomize"{return Err(bad("randomScale","XYZ fractional scale variation belongs to Randomize, not Transform"));}apply_offset_axes(m,["randomScaleX","randomScaleY","randomScaleZ"],*values)?;}
            if crate::modifiers::uses_instance_transform(m){crate::editor::feature(&mut next,crate::modifiers::INSTANCE_TRANSFORM_FEATURE);}
            let c=next.compositions.iter().find(|c|c.id==comp).unwrap();let l=c.layers.iter().find(|l|l.id==owner).unwrap();crate::mograph::validate(&next,c,l)?;
        }
        Action::ConfigureFieldStack{node_id,distribution_id,stack_id,field_ids,blend,enabled,field_layers}=>{
            let owner=owned_controller_id(&next,w,comp,node_id)?;
            if !valid_id(stack_id)||field_ids.is_empty()||field_ids.len()>8||field_ids.iter().collect::<BTreeSet<_>>().len()!=field_ids.len(){return Err(bad("fieldIds","Use 1–8 distinct existing native leaf Field IDs and a stable Field Stack ID"));}
            let c=next.compositions.iter_mut().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
            let l=c.layers.iter_mut().find(|l|l.id==owner).ok_or_else(||bad("nodeId","Controller no longer exists"))?;
            if !field_ids.iter().all(|id|l.modifiers.iter().any(|m|m.id==*id&&matches!(m.node,Some(crate::mograph::Node::Field(_))))){return Err(bad("fieldIds","Fields must be actual leaf Field nodes on the same native controller"));}
            let i=l.modifiers.iter().position(|m|m.id==*distribution_id&&matches!(m.kind.as_str(),"array"|"grid"|"surface")).ok_or_else(||bad("distributionId","Select an existing native Array, Matrix, or Surface distribution receiving density"))?;
            if l.modifiers[i].field_id.as_ref().is_some_and(|id|id!=stack_id){return Err(bad("distributionId","Existing different Field connection must be preserved; edit or disconnect in Studio first"));}
            if let Some(m)=l.modifiers.iter_mut().find(|m|m.id==*stack_id){
                if !matches!(m.node,Some(crate::mograph::Node::FieldStack{..})){return Err(bad("stackId","Choose existing Field Stack or a fresh stable ID; cannot replace other native modifiers"));}
                m.node=Some(crate::mograph::Node::FieldStack{sources:field_ids.clone(),blend:*blend});m.field_layers.retain(|id,_|field_ids.contains(id));if let Some(v)=enabled{m.enabled=*v;}
            }else{
                let mut m=crate::modifiers::Modifier::new("field-stack",stack_id.clone());m.node=Some(crate::mograph::Node::FieldStack{sources:field_ids.clone(),blend:*blend});if let Some(v)=enabled{m.enabled=*v;}l.modifiers.push(m);
            }
            let stack=l.modifiers.iter_mut().find(|m|m.id==*stack_id).unwrap();
            if let Some(settings)=field_layers{
                if settings.len()>8||settings.keys().any(|id|!field_ids.contains(id)){return Err(bad("fieldLayers","Only connected native leaf IDs may have weight/inversion controls"));}
                for(id,settings)in settings{stack.set_field_layer(id.clone(),*settings)?;}
            }
            let weighted=!stack.field_layers.is_empty();
            l.modifiers[i].field_id=Some(stack_id.clone());crate::editor::feature(&mut next,crate::mograph::UNIFIED_INSTANCE_FEATURE);
            if weighted{crate::editor::feature(&mut next,crate::mograph::FIELD_LAYER_FEATURE);}
            let c=next.compositions.iter().find(|c|c.id==comp).unwrap();let l=c.layers.iter().find(|l|l.id==owner).unwrap();crate::mograph::validate(&next,c,l)?;
        }
        Action::Connect{from_node,from_port,to_node,to_input,to_input_index}=>{material_wire(w,from_node,from_port,to_node,to_input)?;let row=target(w,to_node)?;let i=input_index(row,to_input,*to_input_index)?;checked(wf::connect_in_document(&next,w,to_node,i,Some(wf::Link{node:from_node.clone(),port:from_port.clone()})))?;}
        Action::Disconnect{to_node,to_input,to_input_index}=>{let row=target(w,to_node)?;let i=input_index(row,to_input,*to_input_index)?;checked(wf::connect_in_document(&next,w,to_node,i,None))?;}
        Action::CreateOutput{node_id}=>outputs.push((node_id.clone(),false)),
        Action::ApplyToObjectLayer{node_id}=>outputs.push((node_id.clone(),true)),
        Action::DetachOutput{..}|Action::DetachObjectLayer{..}=>{}
    }}
    for n in &mut w.nodes{if let Some(s)=n.material.as_mut(){if s.mapping.triplanar()&&n.inputs.get(5).and_then(Option::as_ref).is_some(){s.maps.displacement_direction=crate::lighting::DisplacementDirection::ClosedSurfaceNormal;}}}
    // A native MoGraph viewer uses the real composition extent and clock.
    // 3D uses its original authored composition; 2D uses the certified
    // native disposable preview bridge, never a published duplicate.
    if w.nodes.iter().any(|n|n.object_instances||n.kind=="mograph_layer"){
        let c=next.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
        let (fps,frames)=super::graph_material::provider_domain(c)?;
        if c.fps.den!=1||crate::document::Time::new(frames as i64,fps as i64)?!=c.duration||w.width!=c.width||w.height!=c.height{return Err(bad("resolution","Native MoGraph workflow uses its actual composition dimensions and integer frame clock"));}
        w.fps=fps;w.frames=frames;
    }
    for n in &w.nodes{if n.kind=="composition"{if !is_supported(n){return Err(denied("Live texture Composition Input must remain a read-only image source"));}if let Some(id)=&n.item{super::graph_material::composition_texture_dependencies(&next,id,comp,true)?;}}}
    check_shader_graph(w)?;
    if w.nodes.iter().any(|n|crate::volume_graph::is_node(n)||matches!(n.kind.as_str(),"effect"|"texture_maps"|"composite"|"matte")||n.kind=="material"&&n.inputs.iter().any(Option::is_some)){let c=next.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;let (fps,frames)=super::graph_material::provider_domain(c)?;w.fps=fps;w.frames=frames;}
    let previous_active=next.active_composition.clone();
    // A new native 3D Instance creates a Timeline controller in the owning
    // composition during native store. Existing workflows retain their exact
    // prior store domain; always restore the caller's active composition.
    if book.workflows[index].nodes.iter().any(|n|crate::mograph_instance_source::is_node(n)&&n.object_layer.is_none()){
        next.active_composition=Some(comp.into());
    }
    checked(wf::store(&mut next,&book))?;
    next.extensions.insert(OWNERS.into(),serde_json::to_value(scoped).unwrap());
    next.active_composition=Some(comp.into());
    for (id,direct) in outputs{if direct{let b=checked(wf::read(&next))?;let w=b.workflows.iter().find(|w|w.id==edit.workflow_id).unwrap();next=if crate::geometry_material::direct_readiness(&next,w,&id).is_ok(){checked(crate::geometry_material::apply_direct(&next,&edit.workflow_id,&id))?}else{checked(crate::modeling_nodes::apply_object_layer_geometry(&next,&edit.workflow_id,&id))?};}else{let b=checked(wf::read(&next))?;let w=b.workflows.iter().find(|w|w.id==edit.workflow_id).unwrap();let volume=w.nodes.iter().any(|n|n.id==id&&n.kind==crate::volume_graph::RENDER);next=if volume{checked(crate::volume_graph::create(&next,&edit.workflow_id,&id))?.0}else{checked(crate::live_geometry_output::create(&next,&edit.workflow_id,&id))?.0};}}
    next.active_composition=previous_active;next.validate()?;
    // Native workflows sync all connected caches; never silently alter another
    // composition or its existing source assets via a scoped authoring operation.
    for c in doc.compositions.iter().filter(|c|c.id!=comp){if next.compositions.iter().find(|n|n.id==c.id)!=Some(c){return Err(denied("Scoped graph edit would change another composition"));}for l in &c.layers{if let Some(id)=&l.source{if doc.assets.iter().find(|a|&a.id==id)!=next.assets.iter().find(|a|&a.id==id){return Err(denied("Scoped graph edit would change a shared source"));}}if crate::lighting::surface(doc,&l.id)!=crate::lighting::surface(&next,&l.id){return Err(denied("Scoped graph edit would change shared material"));}}}
    Ok(next)
}
pub fn catalog()->Value{let w=wf::new_workflow("catalog","Catalog");json!(catalog_kinds().iter().map(|k|{let k=k.as_str();let n=wf::new_node(&w,k);let mut modeling_defaults=json!(&n.modeling);if k=="edge_bevel"{modeling_defaults["step"]["segments"]=json!(1);}let mut entry=json!({"kind":k,"name":n.name,"inputs":wf::inputs(&n),"outputs":wf::outputs(&n),"primitiveDefaults":n.primitive_source,"curveProfileDefaults":n.curve_profile,"modelingDefaults":modeling_defaults,"motionDefaults":n.motion,"profileRegionLabels":if k=="select_profile_regions"{Some(crate::face_materials::PROFILE_REGIONS.map(|r|r.label()))}else{None},"effectParameters":n.effect.as_ref().map(|e|if e.kind==crate::volume::KIND{json!(crate::effects::parameters(&e.kind).into_iter().map(|(id,name,default,minimum,maximum)|json!({"id":id,"name":name,"default":default,"minimum":minimum,"maximum":maximum,"integer":crate::effects::parameter_is_integer(&e.kind,id),"valueType":if crate::effects::parameter_is_integer(&e.kind,id){"integer"}else{"number"},"requiresHold":crate::effects::parameter_requires_hold(&e.kind,id)})).collect::<Vec<_>>())}else{json!(crate::plugin_api::shipped_gpu_effect_manifest(&e.kind).map(|m|&m.parameters))}),"stockEnabled":n.effect.as_ref().map(|e|e.kind==crate::volume::KIND||stock_effect(&e.kind).is_ok()),"effectScope":n.effect.as_ref().map(|e|if e.kind==crate::volume::KIND{"native-volume-field"}else if e.kind==crate::effects::GRID_ID{"image-and-certified-opaque-mask-material"}else if SHADER_EFFECTS.contains(&e.kind.as_str()){"image-and-certified-material"}else{"image-viewer-only"}),"textureMapsDefaults":n.maps.as_ref().map(|m|json!({"normalStrength":m.normal_strength,"roughness":m.roughness,"variation":m.variation,"height":m.height,"metallic":m.metallic,"occlusion":m.occlusion,"invert":m.invert,"relief":m.relief})),"inputSockets":wf::inputs(&n).iter().enumerate().map(|(index,label)|json!({"index":index,"label":label,"displayLabel":if n.kind=="material"&&index==5{"Displacement Map"}else{*label}})).collect::<Vec<_>>(),"materialDefaults":if n.kind=="material"{Some(ScalarMaterial{color:[0.5;3],metallic:0.,roughness:0.5,emission:0.,projection:Default::default(),projection_scale:Some([1.;2]),displacement:0.,ior:1.5})}else{None},"binding":if k=="object_layer"{"bindLayer: same authorized comp, source/guide read scope; actual Geometry, Instances or Layer ports depend on native layer. createMoGraph: new unbound Object Layer plus original authorized source creates one native controller. inspect instanceControls for actual distribution and leaf Field IDs; configureInstances changes same Array/Matrix/Surface; Matrix rows, copies (columns), optional native 3D depthLayers and static XYZ spacing, total ≤64; native Surface area/vertices/faceCenters and independently authorized PNG density; configureFieldStack combines existing native leaf fields with optional per-leaf weight/invert; configureInstanceOffset updates existing connected per-instance mesh Transform or Randomize (local/world, XYZ translation/rotation and absolute/fractional XYZ scale); animated channel writes refuse. configureDensitySocket exposes actual Density on an eligible existing Surface; connect only enabled source-free stock Voronoi/Turbulence Image; disconnect before clear or retarget. No PNG coexistence, vertex UV, custom/animated shader."}else if k=="composition"{"bindComposition: exact existing authorized 2D texture composition ID, transitive sources readable, actual Layer output (rendered Image), procedural stock layers stay editable; use Texture Maps for typed Normal"}else if k=="project_source"||k=="curve_guide"{"bindItem: authorized native asset; actual ports depend on source"}else if k==crate::volume_graph::FIELD{"configure effectParameters: native Density 3D scalar controls, source_shape 3 procedural fog, depth_clip 1 native opaque depth; no file bake"}else if k==crate::volume_to_mesh::KIND{"Connect active Density 3D Field (source_shape=3 analytic fog) Volume output; configure typed modeling.settings threshold/resolution/smoothing; connect Geometry through Set Material to 3D Output and createOutput. Matching workflow/comp dimensions. No advection/frozen state, empty surfaces refuse publication; native field parity pending qualification."}else if k==crate::volume_graph::RENDER{"Connect Density 3D Field Volume output to Volume input, then createOutput publishes the native live volume layer in this composition; detachOutput preserves the last authored layer as native effects"}else{"none"}});if matches!(k,"geometry_collection"|"material_collection"){entry["collectionControls"]=json!({"socketCount":{"default":4,"minimum":4,"maximum":8},"description":"configureCollection expands sockets A–H; connected truncation refuses. Connect existing authorized Geometry or actual Material provider outputs in authored order."});}if k=="instance_source"{entry["collectionControls"]=json!({"enabled":false,"seeds":CollectionSeeds::from(&crate::mograph_collections::Seeds::default()),"description":"configureInstanceCollections enables typed Geometry Collection and Material Collection sockets. A connected valid Geometry Collection or authorized Object Layer Geometry creates one native controller at commit; inspect instanceControls and use configureInstances in a subsequent edit. Selection is sequential authored socket order or stable seeded random."});}if k=="uv_placement"{entry["modelingControls"]=json!({"selection":"All, exact triangle IDs/topologySha, current UV island seedFace/topologySha/chartSha, or Cube root faces","projection":["existing","planarXy","planarXz","planarYz"],"description":"Configure typed modeling.settings; inspect uvPlacementInput for exact current mesh; terminal before Material/3D Output. No arbitrary unwrap or packing."});}if k=="edge_bevel"{entry["modelingControls"]=json!({"width":{"minimum":0.1,"maximum":100},"segments":{"minimum":1,"maximum":12,"default":1,"description":"Built-in Edge Bevel Resolution; use native step.segments. Connected custom profile has separately certified resolution 2–5."}});}if k=="boolean"{entry["modelingControls"]=json!({"manifold":{"description":"Native closed mesh Boolean, mutually exclusive with rectilinear; no general post-CSG cut lip.","default":false},"extraTransforms":{"maximum":6,"description":"Configure extraTransforms to expose C–H; connected truncation refuses."}});}entry}).collect::<Vec<_>>())}
/// Lightweight workflow identity view for revision deltas. Use the same native
/// ownership and readable dependency predicate as the full scoped inspection.
pub(crate) fn revision_workflow_ids(doc:&Document,compositions:&BTreeSet<String>,enrolled:&BTreeMap<String,String>,readable:&dyn Fn(&str)->bool)->Result<BTreeMap<String,String>>{
    let b=checked(wf::read(doc))?;let scoped=owners(doc)?;
    let mut result=BTreeMap::new();
    for w in &b.workflows{
        let Some(comp)=scoped.get(&w.id).or_else(||enrolled.get(&w.id))else{continue;};
        if !compositions.contains(comp){continue;}
        let Some(c)=doc.compositions.iter().find(|c|&c.id==comp)else{continue;};
        if !w.nodes.iter().all(|n|(n.primitive_source.is_some()||n.curve_profile.is_some()||n.item.as_ref().is_none_or(|id|id==comp||readable(id)))&&n.object_layer.as_ref().is_none_or(|id|bound_layer_readable(doc,c,id,readable))&&(n.kind!="composition"||n.item.as_ref().is_none_or(|id|composition_texture_readable(doc,comp,id,readable).is_ok()))){continue;}
        result.insert(w.id.clone(),comp.clone());
    }
    Ok(result)
}
pub fn inspect(doc:&Document,comp:&str,readable:&dyn Fn(&str)->bool)->Result<Value>{Ok(inspect_page(doc,comp,readable,0,32)?.0)}
pub fn inspect_page(doc:&Document,comp:&str,readable:&dyn Fn(&str)->bool,offset:usize,limit:usize)->Result<(Value,Value)>{
    let b=checked(wf::read(doc))?;let scoped=owners(doc)?;
    let c=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||bad("compositionId","Composition missing"))?;
    let visible=b.workflows.iter().filter(|w|scoped.get(&w.id).map(String::as_str)==Some(comp)&&w.nodes.iter().all(|n|(n.primitive_source.is_some()||n.curve_profile.is_some()||n.item.as_ref().is_none_or(|id|id==comp||readable(id)))&&n.object_layer.as_ref().is_none_or(|id|bound_layer_readable(doc,c,id,readable))&&(n.kind!="composition"||n.item.as_ref().is_none_or(|id|composition_texture_readable(doc,comp,id,readable).is_ok())))).collect::<Vec<_>>();
    if offset>visible.len()||!(1..=32).contains(&limit){return Err(bad("workflowContextOffset","Offset must be within the scope-filtered workflow inventory and limit 1..32"));}
    let total=visible.len();
    let nodes=visible.into_iter().skip(offset).take(limit).map(|w|json!({"id":w.id,"name":w.name,"resolution":[w.width,w.height],"textureResolution":w.texture_resolution,"nodes":w.nodes.iter().map(|n|{let mut entry=json!({"id":n.id,"name":n.name,"kind":n.kind,"muted":n.muted,"manualAvailability":match wf::manual_availability(n){wf::ManualAvailability::Active=>"active",wf::ManualAvailability::Bypass=>"bypass",wf::ManualAvailability::Unavailable=>"unavailable"},"position":n.position,"item":n.item,"objectLayer":n.object_layer,"densityTarget":n.density_target,"collectionSeeds":n.collection_seeds.as_ref().map(CollectionSeeds::from),"collectionSocketCount":crate::mograph_collections::collection(n).then_some(n.inputs.len()),"instanceControls":if n.object_instances{n.object_layer.as_ref().and_then(|id|c.layers.iter().find(|l|&l.id==id)).map(|l|l.modifiers.iter().filter(|m|crate::mograph::is_distribution(m)||crate::mograph::is_field(m)||(crate::mograph3d::generator(l)&&native_offset(m))).map(|m|json!({"id":m.id,"kind":m.kind,"enabled":m.enabled,"copies":m.copies,"fieldId":m.field_id,"node":m.node,"matrix":if let Some(crate::mograph::Node::Grid{rows})=m.node{Some(json!({"columns":m.copies,"rows":rows,"depthLayers":crate::mograph::grid_depth(m),"spacing":offset_values(m,["x","y","z"]),"animatedChannels":m.tracks.iter().filter(|t|matches!(t.property.as_str(),"x"|"y"|"z")).map(|t|&t.property).collect::<Vec<_>>(),"count":crate::mograph::copies(m)}))}else{None},"instanceOffset":offset_context(m,l),"surfacePlacement":if matches!(m.node,Some(crate::mograph::Node::Surface{..})){Some(m.surface_placement.clone().unwrap_or_default())}else{None},"surfaceDensityMap":m.surface_density_map,"surfaceDensityWorkflow":m.surface_density_workflow.as_ref().filter(|reference|wf::resolve_image_reference(&b,reference).is_ok_and(|(source_w,_,_)|source_w.id==w.id)),"fieldLayers":if let Some(crate::mograph::Node::FieldStack{sources,..})=&m.node{Some(sources.iter().map(|id|(id.clone(),m.field_layers.get(id).copied().unwrap_or_default())).collect::<BTreeMap<_,_>>())}else{None}})).collect::<Vec<_>>())}else{None},"inputs":wf::inputs(n),"outputs":wf::outputs(n),"links":n.inputs,"motion":n.motion,"modeling":n.modeling,"primitive":n.primitive_source,"curveProfile":n.curve_profile,"effectKind":n.effect.as_ref().map(|e|&e.kind),"effectParameters":n.effect.as_ref().map(|e|{let mut p=e.params.clone();if crate::plugin_api::shipped_gpu_effect_manifest(&e.kind).is_some_and(|m|m.parameters.iter().any(|p|p.id=="amount")){p.insert("amount".into(),e.amount);}p}),"textureMaps":n.maps.as_ref().map(|m|json!({"normalStrength":m.normal_strength,"roughness":m.roughness,"variation":m.variation,"height":m.height,"metallic":m.metallic,"occlusion":m.occlusion,"invert":m.invert,"relief":m.relief})),"mode":n.mode,"profileRegionRange":if let Some(crate::modeling_nodes::Settings::ProfileRegions{regions})=&n.modeling{crate::geometry_material::profile_range(regions).map(|(a,b)|[a,b])}else{None},"faceCount":if n.kind=="face_selection"{crate::geometry_material::face_selection_count(doc,w,&n.id).ok()}else{None},"materialTarget":if n.kind=="set_material"{Some(if n.material_face_selection{"selectedFaces"}else{"allFaces"})}else{None},"material":n.material.as_ref().map(|m|json!({"color":m.color,"roughness":m.roughness,"metallic":m.metallic,"emission":m.emission,"projection":m.mapping.projection,"displacement":m.maps.displacement,"ior":m.ior})),"nativeOutput":crate::live_geometry_output::owner(doc,&w.id,&n.id),"nativeVolumeOutput":crate::volume_graph::owner(doc,&w.id,&n.id)});entry["uvPlacementInput"]=json!(if n.kind=="uv_placement"{crate::modeling_nodes::inspect_uv_input(doc,w,&n.id,crate::document::Time{num:0,den:1}).ok().and_then(|g|crate::geometry_uv::inspection(&g).ok())}else{None});entry}).collect::<Vec<_>>() })).collect::<Vec<_>>();
    let next=offset+nodes.len();let page=json!({"offset":offset,"returnedCount":nodes.len(),"totalWorkflowCount":total,"nextOffset":(next<total).then_some(next),"scope":"API-owned workflows in this authorized composition; unreadable dependencies and unrelated workflows excluded before paging"});
    Ok((json!(nodes),page))
}
pub fn operation_schema()->Value{
 let id=json!({"type":"string","minLength":1,"maxLength":128});let name=json!({"type":"string","minLength":1,"maxLength":180});let pos=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-100000,"maximum":100000}});let color=json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}});
 let o=|p:Value,r:&[&str]|json!({"type":"object","additionalProperties":false,"properties":p,"required":r});
 let primitive=o(json!({"kind":{"enum":["cube","sphere","cylinder"]},"dimensions":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":1,"maximum":10000}},"segments":{"type":"integer","minimum":8,"maximum":64},"color":color}),&["kind","dimensions","segments","color"]);
 let xy=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-4000,"maximum":4000}});let knot=o(json!({"anchor":xy,"incoming":xy,"outgoing":xy}),&["anchor","incoming","outgoing"]);let curve_profile=o(json!({"closed":{"type":"boolean"},"knots":{"type":"array","minItems":2,"maxItems":64,"items":knot}}),&["closed","knots"]);
 let projection_scale=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-64,"maximum":64}});
 let material=o(json!({"color":color,"metallic":{"type":"number","minimum":0,"maximum":1},"roughness":{"type":"number","minimum":0,"maximum":1},"emission":{"type":"number","minimum":0,"maximum":16},"projection":{"enum":["uv","triplanar"]},"projectionScale":projection_scale,"displacement":{"type":"number","minimum":-1,"maximum":1},"ior":{"type":"number","minimum":1,"maximum":3}}),&["color","metallic","roughness"]);
 let mut actions=vec![o(json!({"action":{"const":"addNode"},"nodeId":id,"nodeKind":{"enum":catalog_kinds()},"position":pos,"name":name}),&["action","nodeId","nodeKind","position"]),o(json!({"action":{"const":"configure"},"nodeId":id,"primitive":primitive,"curveProfile":curve_profile,"modeling":{"type":"object","description":"Exact typed native modeling settings object (see modelingDefaults for node kind in workflowNodeCatalog). Strict Rust tagged enum and native validator; no arbitrary extra fields."},"material":material,"textureMaps":{"type":"object","additionalProperties":false,"properties":{"normalStrength":{"type":"number","minimum":0,"maximum":8},"roughness":{"type":"number","minimum":0,"maximum":1},"variation":{"type":"number","minimum":0,"maximum":1},"height":{"type":"number","minimum":0,"maximum":1},"metallic":{"type":"number","minimum":0,"maximum":1},"occlusion":{"type":"number","minimum":0,"maximum":1},"invert":{"type":"boolean"}},"required":["normalStrength","roughness","variation","height","metallic","occlusion","invert"]},"effectParameters":{"type":"object","maxProperties":64,"additionalProperties":{"type":"number"},"description":"Exact stock parameter IDs from workflowNodeCatalog; native manifest type/ranges and signed stock package enforced, or native Density 3D scalar controls on volume_field."},"mode":{"enum":["normal","multiply","luma","lumaInverted"]},"selectedFaces":{"type":"boolean"},"faceRange":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":5},"description":"Inclusive start/end, six native Cube root faces; not arbitrary triangles."},"profileRegionRange":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":2},"description":"Inclusive contiguous native Profile regions, 0 Front cap, 1 Back cap, 2 Sides/bevel/chips. Select Profile Regions only; never Cube root faces or arbitrary triangles."},"name":name,"position":pos}),&["action","nodeId"]),o(json!({"action":{"const":"bindItem"},"nodeId":id,"assetId":id}),&["action","nodeId","assetId"]),o(json!({"action":{"const":"bindComposition"},"nodeId":id,"compositionId":id}),&["action","nodeId","compositionId"]),o(json!({"action":{"const":"bindLayer"},"nodeId":id,"layerId":id}),&["action","nodeId","layerId"]),o(json!({"action":{"const":"createMoGraph"},"nodeId":id,"layerId":id}),&["action","nodeId","layerId"]),o(json!({"action":{"const":"connect"},"fromNode":id,"fromPort":id,"toNode":id,"toInput":id,"toInputIndex":{"type":"integer","minimum":0,"maximum":63}}),&["action","fromNode","fromPort","toNode","toInput"]),o(json!({"action":{"const":"disconnect"},"toNode":id,"toInput":id,"toInputIndex":{"type":"integer","minimum":0,"maximum":63}}),&["action","toNode","toInput"])];
 actions.push(o(json!({"action":{"const":"configureMaterialProjectionScale"},"nodeId":id,"scale":projection_scale}),&["action","nodeId","scale"]));
 let scalar=json!({"type":"number","minimum":-1000000,"maximum":1000000});
 let vector=json!({"type":"array","minItems":3,"maxItems":3,"items":scalar});
 let value=json!({"oneOf":[scalar,vector]});
 let math_settings=json!({"oneOf":[o(json!({"kind":{"const":"value"},"value":scalar}),&["kind","value"]),o(json!({"kind":{"const":"vector"},"values":vector}),&["kind","values"]),o(json!({"kind":{"const":"math"},"operator":{"enum":["add","subtract","multiply","divide"]},"output":{"enum":["scalar","vector"]},"a":value,"b":value}),&["kind","operator","output","a","b"])]});
 actions.push(o(json!({"action":{"const":"configureMotion"},"nodeId":id,"settings":math_settings,"mode":{"enum":["absolute","relative"]},"start":{"type":"number","minimum":0,"maximum":3600},"end":{"type":"number","minimum":0,"maximum":3600},"hold":{"type":"boolean"},"from":scalar,"to":scalar,"amplitude":scalar,"frequency":{"type":"number","minimum":0,"maximum":240},"phaseDegrees":scalar,"center":scalar,"seed":{"type":"integer","minimum":0,"maximum":4294967295u64}}),&["action","nodeId"]));
 let placement=o(json!({"mode":{"enum":["area","vertices","faceCenters"]},"alignNormal":{"type":"boolean"},"faces":{"type":"array","maxItems":6,"uniqueItems":true,"items":{"type":"integer","minimum":0,"maximum":5},"description":"Ascending distinct raw native Cube root face IDs, Face Centers only. Empty masks all."}}),&["mode"]);
 let density_map=json!({"oneOf":[o(json!({"action":{"const":"set"},"assetId":id}),&["action","assetId"]),o(json!({"action":{"const":"clear"}}),&["action"])]});
 let distribution=json!({"oneOf":[o(json!({"kind":{"const":"array"}}),&["kind"]),o(json!({"kind":{"const":"matrix"},"rows":{"type":"integer","minimum":1,"maximum":64},"depthLayers":{"type":"integer","minimum":1,"maximum":64},"spacing":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-100000,"maximum":100000}}}),&["kind","rows"]),o(json!({"kind":{"const":"surface"},"targetLayerId":id,"placement":placement,"densityMap":density_map}),&["kind","targetLayerId"])]});
 actions.push(o(json!({"action":{"const":"configureCollection"},"nodeId":id,"socketCount":{"type":"integer","minimum":4,"maximum":8}}),&["action","nodeId","socketCount"]));
 let seed=json!({"type":"integer","minimum":0,"maximum":4294967295u64});
 let seeds=o(json!({"geometry":seed,"material":seed,"geometrySelection":{"enum":["sequential","random"]},"materialSelection":{"enum":["sequential","random"]}}),&["geometry","material"]);
 actions.push(o(json!({"action":{"const":"configureInstanceCollections"},"nodeId":id,"enabled":{"type":"boolean"},"seeds":seeds}),&["action","nodeId","enabled"]));
 actions.push(o(json!({"action":{"const":"configureInstances"},"nodeId":id,"distributionId":id,"distribution":distribution,"copies":{"type":"integer","minimum":1,"maximum":64}}),&["action","nodeId","distributionId","distribution"]));
 let density_socket=json!({"oneOf":[o(json!({"action":{"const":"set"},"distributionId":id}),&["action","distributionId"]),o(json!({"action":{"const":"clear"}}),&["action"])]});
 actions.push(o(json!({"action":{"const":"configureDensitySocket"},"nodeId":id,"target":density_socket}),&["action","nodeId","target"]));
 let xyz=|min:f64,max:f64|json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":min,"maximum":max}});
 actions.push(o(json!({"action":{"const":"configureInstanceOffset"},"nodeId":id,"modifierId":id,"space":{"enum":["world","local"]},"translation":xyz(-100000.,100000.),"rotationDegrees":xyz(-36000.,36000.),"axisScale":xyz(0.001,100.),"randomScale":xyz(0.,0.99)}),&["action","nodeId","modifierId"]));
 actions.push(o(json!({"action":{"const":"configureFieldStack"},"nodeId":id,"distributionId":id,"stackId":id,"fieldIds":{"type":"array","minItems":1,"maxItems":8,"uniqueItems":true,"items":id},"blend":{"enum":["add","multiply","min","max","subtract"]},"enabled":{"type":"boolean"},"fieldLayers":{"type":"object","maxProperties":8,"additionalProperties":o(json!({"weight":{"type":"number","minimum":0,"maximum":1},"inverted":{"type":"boolean"}}),&[]),"description":"Optional per-existing-connected-leaf settings; absent retains controls, explicit default removes override."}}),&["action","nodeId","distributionId","stackId","fieldIds","blend"]));
 actions.push(o(json!({"action":{"const":"setMuted"},"nodeId":id,"muted":{"type":"boolean"}}),&["action","nodeId","muted"]));
 for a in ["removeNode","createOutput","detachOutput","applyToObjectLayer","detachObjectLayer"]{actions.push(o(json!({"action":{"const":a},"nodeId":id}),&["action","nodeId"]));}
 o(json!({"kind":{"const":"workflowEdit"},"edit":o(json!({"workflowId":id,"createName":name,"resolution":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":16,"maximum":1024}},"textureResolution":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":16,"maximum":1024},"description":"Independent Material image branch dimensions; keep native Instance composition resolution unchanged."},"actions":{"type":"array","minItems":0,"maxItems":32,"items":{"oneOf":actions}}}),&["workflowId","actions"])}),&["kind","edit"])
}

#[cfg(test)]
mod exact_external_graph_reference_tests{
    use super::*;
    #[test]
    fn exact_v2_v3_and_legacy_reference_never_match_graph_prefix(){
        let mut a=wf::new_workflow("a:face","Named A");
        let mut b=wf::new_workflow("a:face-service","Named B");
        let mut n=wf::new_node(&a,"composition");n.id="unique-a".into();a.nodes.push(n);
        let mut n=wf::new_node(&b,"composition");n.id="unique-b".into();b.nodes.push(n);
        let mut book=wf::Book{version:1,workflows:vec![a,b]};
        assert_eq!(external_image_owner(&book,&wf::image_reference("a:face-service","unique-b","Image")).unwrap(),"a:face-service");
        let v3=format!("workflow:v3:{}",serde_json::json!(["a:face","unique-a","Image","native-owner"]));
        assert_eq!(external_image_owner(&book,&v3).unwrap(),"a:face");
        assert_eq!(external_image_owner(&book,"workflow:unique-b:Image").unwrap(),"a:face-service");
        assert!(external_image_owner(&book,"workflow:v2:malformed").is_err());
        let mut collision=wf::new_node(&book.workflows[0],"composition");collision.id="unique-b".into();book.workflows[0].nodes.push(collision);
        assert!(external_image_owner(&book,"workflow:unique-b:Image").is_err());
    }
}
