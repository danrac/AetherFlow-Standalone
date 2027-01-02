//! Fresh scoped Material providers expose the same native shader graph used by Studio.
//! No arbitrary workflow/node ID, effect string, file path or pre-existing graph mutation.
use crate::{document::{Document,Time},lighting,mesh_texture,workflows as wf,text3d::materials,error,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum Role { Albedo, Normal, Roughness, Metallic, Occlusion, Height }
impl Role {
    fn material_port(self)->&'static str {match self{Self::Albedo=>"Image",Self::Normal=>"Normal",Self::Roughness=>"Roughness",Self::Metallic=>"Metallic",Self::Occlusion=>"Occlusion",Self::Height=>"Height"}}
    fn map_port(self)->Option<&'static str>{Some(match self{Self::Albedo=>return None,Self::Normal=>"Normal",Self::Roughness=>"Roughness",Self::Metallic=>"Metallic",Self::Occlusion=>"Occlusion",Self::Height=>"Height"})}
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Source {
    Asset{asset_id:String}, Composition{composition_id:String}, Pattern{pattern:super::procedural_height::Pattern},
    /// Native Texture Maps reads the color branch once per role and produces
    /// actual typed numeric output. A scalar procedural pattern is not a Normal.
    DeriveMap{input:Box<Source>,settings:MapSettings},
    Layered{steps:Vec<BranchStep>,output:String},
}
/// Local, earlier-only graph references; no existing project graph IDs.
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum BranchStep{
    Leaf{id:String,source:Box<Source>},
    Levels{id:String,input:String,input_black:f64,input_white:f64,gamma:f64,output_black:f64,output_white:f64},
    MaskMix{id:String,base:String,detail:String,mask:String,#[serde(default)]invert_mask:bool},
    Multiply{id:String,base:String,detail:String},
}
impl BranchStep{
    fn id(&self)->&str{match self{Self::Leaf{id,..}|Self::Levels{id,..}|Self::MaskMix{id,..}|Self::Multiply{id,..}=>id}}
    fn deps(&self)->Vec<&str>{match self{Self::Leaf{..}=>vec![],Self::Levels{input,..}=>vec![input],Self::MaskMix{base,detail,mask,..}=>vec![base,detail,mask],Self::Multiply{base,detail,..}=>vec![base,detail]}}
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct MapSettings{
    pub normal_strength:f64,pub roughness:f64,pub variation:f64,pub height:f64,
    pub metallic:f64,pub occlusion:f64,pub invert:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] pub relief:Option<crate::texture_maps::Relief>,
}
impl MapSettings{
    pub(crate) fn native(&self)->crate::texture_maps::Settings{crate::texture_maps::Settings{
        normal_strength:self.normal_strength,roughness:self.roughness,variation:self.variation,
        height:self.height,metallic:self.metallic,occlusion:self.occlusion,invert:self.invert,relief:self.relief.clone()}}
}
impl Source{
    fn input(&self)->&Self{match self{Self::DeriveMap{input,..}=>input,_=>self}}
    fn is_leaf(&self)->bool{matches!(self,Self::Asset{..}|Self::Composition{..}|Self::Pattern{..})}
    fn leaves(&self)->Vec<&Self>{match self.input(){Self::Layered{steps,..}=>steps.iter().filter_map(|s|if let BranchStep::Leaf{source,..}=s{Some(source.as_ref())}else{None}).collect(),leaf=>vec![leaf]}}
    fn validate_color(&self,resolution:[u32;2])->Result<usize>{
        match self{
            Self::Asset{..}|Self::Composition{..}=>Ok(1),
            Self::Pattern{pattern}=>{super::procedural_height::Settings{pattern:pattern.clone(),resolution,displacement:0.,direction:Default::default()}.validate()?;Ok(1)},
            Self::DeriveMap{..}=>Err(fail("Nested Texture Maps are unsupported")),
            Self::Layered{steps,output}=>{
                if !(1..=64).contains(&steps.len()){return Err(fail("Layered branch needs 1–64 ordered steps"));}
                let mut known=BTreeMap::new();let mut count=0;
                for step in steps{
                    let id=step.id();
                    if id.is_empty()||id.len()>64||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))||known.contains_key(id)||step.deps().iter().any(|d|!known.contains_key(d)){
                        return Err(fail("Layered steps need unique local IDs and earlier-only dependencies"));
                    }
                    match step{
                        BranchStep::Leaf{source,..}=>{if !source.is_leaf(){return Err(fail("Layered Leaf needs an approved image, composition or procedural pattern"));}count+=source.validate_color(resolution)?;}
                        BranchStep::Levels{input_black,input_white,gamma,output_black,output_white,..}=>{
                            if ![input_black,input_white,output_black,output_white].into_iter().all(|v|(0. ..=1.).contains(v))||input_black>=input_white||!(0.01..=10.).contains(gamma)||output_black>output_white{
                                return Err(fail("Levels needs inputBlack < inputWhite, gamma0.01–10, ordered output0–1"));
                            }count+=1;
                        }
                        BranchStep::MaskMix{..}=>count+=2,
                        BranchStep::Multiply{..}=>count+=1,
                    }
                    known.insert(id,step);
                }
                // Every authored step must participate in the requested output.
                let mut pending=vec![output.as_str()];let mut used=BTreeSet::new();
                while let Some(id)=pending.pop(){if used.insert(id){let step=known.get(id).ok_or_else(||fail("Layered output missing"))?;pending.extend(step.deps());}}
                if used.len()!=steps.len(){return Err(fail("Every layered step must feed the selected output"));}
                Ok(count)
            }
        }
    }
}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum ImageEffect { Invert }
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Channel{pub role:Role,pub source:Source,#[serde(default)]pub effect:Option<ImageEffect>}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{
    pub material_id:String,pub name:String,pub layers:Vec<String>,pub resolution:[u32;2],
    pub color:[f64;3],pub roughness:f64,pub metallic:f64,pub ior:f64,
    pub projection:mesh_texture::Projection,pub channels:Vec<Channel>,
    #[serde(default)]pub displacement:f64,
    #[serde(default)]pub holdout:bool,
}
fn fail(s:&str)->crate::Error{error("INVALID_VALUE","graphMaterial",s)}
impl Settings{
    pub fn validate(&self)->Result<()> {
        let valid_id=|id:&str|!id.is_empty()&&id.len()<=96&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b));
        if !valid_id(&self.material_id)||self.name.trim().is_empty()||self.name.len()>256||self.layers.is_empty()||self.layers.len()>16
            ||self.layers.iter().any(|id|!valid_id(id))||self.layers.iter().collect::<BTreeSet<_>>().len()!=self.layers.len()
            ||(!self.holdout&&self.channels.is_empty())||self.channels.len()>6||self.channels.iter().map(|c|c.role).collect::<BTreeSet<_>>().len()!=self.channels.len()
            ||self.resolution.iter().any(|v|!(16..=1024).contains(v))||self.color.iter().any(|v|!(0. ..=1.).contains(v))
            ||!(0. ..=1.).contains(&self.roughness)||!(0. ..=1.).contains(&self.metallic)||!(1. ..=3.).contains(&self.ior)
            ||!(-1. ..=1.).contains(&self.displacement){return Err(fail("Use fresh material ID, 1–16 distinct mesh layers, 1–6 distinct typed channels (zero for Holdout), resolution16–1024 and bounded finite values"));}
        if self.holdout && (!self.channels.is_empty()||self.displacement!=0.||self.projection!=mesh_texture::Projection::Uv){
            return Err(fail("Holdout needs no texture channels or displacement, and UV projection"));
        }
        let height=self.channels.iter().any(|c|c.role==Role::Height);
        if self.projection==mesh_texture::Projection::Triplanar&&!self.channels.iter().any(|c|c.role==Role::Albedo){return Err(fail("Triplanar requires an explicit opaque Albedo source"));}
        if self.displacement!=0.&&(!height||self.projection!=mesh_texture::Projection::Triplanar){return Err(fail("This scoped graph operation admits geometric Height only with certified closed triplanar projection"));}
        let mut total_nodes=1usize;
        for c in &self.channels{
            if matches!(&c.source,Source::Pattern{..}|Source::Layered{..})&&c.role==Role::Normal{return Err(fail("Scalar patterns cannot stand in for an encoded tangent Normal"));}
            if c.role==Role::Normal&&c.effect.is_some(){return Err(fail("Invert is not a tangent-normal transform"));}
            if let Source::DeriveMap{input,settings}=&c.source{
                if c.role.map_port().is_none()||c.effect.is_some()||!settings.native().valid()||matches!(input.as_ref(),Source::DeriveMap{..}){
                    return Err(fail("Texture Maps requires a single color source, valid bounded controls and matching numeric destination role; no nested derivation, Albedo or post-derivation Invert."));
                }
            }
            total_nodes+=c.source.input().validate_color(self.resolution)?+usize::from(c.effect.is_some())+usize::from(matches!(c.source,Source::DeriveMap{..}));
        }
        // Image branch evaluation appends a temporary image sink.
        if total_nodes>=wf::MAX_WORKFLOW_NODES{return Err(fail("Material exceeds native graph budget (127 authored nodes plus output)"));}
        Ok(())
    }
    /// Scope the complete supported dependency tree, not just its top-level comp ID.
    /// Reject custom graphs, material-bearing/eventful layers and arbitrary effects.
    pub fn dependency_sources(&self,doc:&Document,target:&str)->Result<BTreeSet<String>>{
        self.validate()?;
        let mut result=BTreeSet::new();
        for c in &self.channels{for leaf in c.source.leaves(){match leaf{
            Source::Asset{asset_id}=>{if !doc.assets.iter().any(|a|a.id==*asset_id&&a.kind=="image"){return Err(fail("Direct channel assets must be local image items; use a composition for animated video"));}collect_texture_source(doc,asset_id,target,&mut BTreeSet::new(),&mut result,&mut BTreeMap::new(),&mut 0,false)?;}
            Source::Composition{composition_id}=>{let deps=composition_texture_dependencies(doc,composition_id,target,false)?;
                // A procedural color composition is not a tangent-normal encoding.
                // Texture Maps Normal is the existing typed derivation path.
                if c.role==Role::Normal&&matches!(&c.source,Source::Composition{..})&&deps.iter().any(|id|doc.compositions.iter().find(|a|a.id==*id).is_some_and(|a|a.layers.iter().any(|l|l.effects.iter().any(|e|e.enabled)))){return Err(fail("Procedural composition is scalar/color; use Texture Maps Normal for tangent normals"));}
                result.extend(deps); }
            Source::Pattern{..}=>{},
            Source::DeriveMap{..}|Source::Layered{..}=>return Err(fail("Invalid layered source")),
        }}}Ok(result)
    }
}
/// Certify stock native timeline procedural effects, not arbitrary plug-ins.
/// Runtime stock packages must match the exact shipped manifest and shader.
fn certified_texture_effect(e:&crate::document::Effect)->bool{
    if !crate::workflows::stock_shader_numeric_effect(e)||!crate::effects::valid(e){return false;}
    // image_branch_cache_key already fingerprints these exact native kinds,
    // source rows, registry generation and sampled time. Keep that whitelist.
    if !(crate::effects::grid_opaque_mask(e)||matches!(e.kind.as_str(),"gradient"|"voronoi"|"turbulence_noise"|"invert"|"exposure"|"brightness_contrast"|"levels"|"studio.aetherflow.levels"|"com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.fractal-noise")){return false;}
    if let Some((plugin,enabled))=crate::plugin_api::external_effect_plugin(&e.kind){
        if !enabled{return false;}let Ok(shader)=crate::plugin_api::load_gpu_effect_shader(&plugin)else{return false;};return crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader);
    }
    matches!(e.kind.as_str(),"gradient"|"voronoi"|"turbulence_noise"|"invert"|"exposure"|"brightness_contrast"|"levels")
}
fn collect_texture_source(doc:&Document,id:&str,target:&str,path:&mut BTreeSet<String>,out:&mut BTreeSet<String>,deepest:&mut BTreeMap<(String,bool),usize>,visits:&mut usize,strict:bool)->Result<()>{
    if id==target||path.len()>=8||path.contains(id){return Err(fail("Cyclic or too-deep shader composition source"));}
    *visits+=1;if *visits>4096{return Err(fail("Live texture dependency traversal budget exceeded"));}
    if deepest.get(&(id.into(),strict)).is_some_and(|depth|*depth>=path.len()){return Ok(());}
    deepest.insert((id.into(),strict),path.len());
    if let Some(a)=doc.assets.iter().find(|a|a.id==id){if !matches!(a.kind.as_str(),"image"|"video"|"solid")&&crate::text_animation::material_source_identity(doc,a).is_none(){return Err(fail("Shader source must be image, video, solid or native editable text with a portable outline and installed font"));}out.insert(id.into());return Ok(());}
    let c=doc.compositions.iter().find(|c|c.id==id).ok_or_else(||fail("Shader source does not exist"))?;
    if crate::node_graph::get_for_composition(doc,id).is_some(){return Err(fail("Existing custom composition node graph requires a separate dependency authorization"));}
    let layered=c.layers.iter().any(|l|l.effects.iter().any(|e|e.enabled));
    if strict||layered{
        if c.width>2048||c.height>2048||u64::from(c.width)*u64::from(c.height)>4_194_304||c.layers.len()>64||c.motion_blur.enabled||c.working_space!="linear-srgb"{return Err(fail("Live texture composition requires bounded 2D linear-sRGB source up to 2048 per axis and 64 layers, no motion blur"));}
    }
    path.insert(id.into());
    for l in &c.layers{
        if l.scene_3d||l.extrusion.is_some()||l.material.is_some()||l.shape.is_some()||l.path_style.is_some()||l.light.is_some()||l.camera.is_some()
            ||!l.expressions.is_empty()||!l.animation_nodes.is_empty()||!l.modifiers.is_empty()||((strict||layered)&&(l.render_time.is_some()||l.guide_layer||l.effects.len()>16))
            ||l.effects.iter().any(|e|e.enabled&&!certified_texture_effect(e)){
            return Err(fail("Live texture composition accepts native simple 2D image/solid/video/editable text layers and certified stock procedural/Levels effects, no 3D, source graphs or expression modifiers"));}
        if let Some(source)=l.source.as_deref(){if doc.assets.iter().any(|a|a.id==source&&a.kind=="text")&&!crate::text_animation::eligible(doc,l){return Err(fail("Live texture text requires native editable 2D text"));}collect_texture_source(doc,source,target,path,out,deepest,visits,strict||layered)?;}else if l.kind!="solid"{return Err(fail("Unsupported source composition layer"));}
    }
    path.remove(id);out.insert(id.into());Ok(())
}
/// Native transitive scope witness for an existing live texture precomposition.
/// No asset import, source graph creation, modified timeline or permission grant.
pub(crate) fn composition_texture_dependencies(doc:&Document,id:&str,target:&str,strict:bool)->Result<BTreeSet<String>>{
    if !doc.compositions.iter().any(|c|c.id==id){return Err(fail("Choose an existing composition as live texture source"));}
    let mut out=BTreeSet::new();collect_texture_source(doc,id,target,&mut BTreeSet::new(),&mut out,&mut BTreeMap::new(),&mut 0,strict)?;
    let comps=doc.compositions.iter().filter(|c|out.contains(&c.id)).collect::<Vec<_>>();
    if strict||comps.iter().any(|c|c.layers.iter().any(|l|l.effects.iter().any(|e|e.enabled))){
        if comps.len()>32||comps.iter().map(|c|c.layers.len()).sum::<usize>()>256||out.len()>288||comps.iter().any(|c|c.width>2048||c.height>2048||u64::from(c.width)*u64::from(c.height)>4_194_304||c.layers.len()>64||c.motion_blur.enabled||c.working_space!="linear-srgb"||c.layers.iter().any(|l|l.render_time.is_some()||l.guide_layer||l.effects.len()>16)){return Err(fail("Live texture composition dependency budget exceeded or unsupported timing/guide domain"));}
    }
    Ok(out)
}
/// Workflow authors use integer FPS while compositions store rational FPS
/// and duration. Cover the entire consuming composition with the smallest
/// integer cadence not below its rate, then ceil the exact duration in that
/// cadence. Shader sampling still receives the original rational Time.
pub(crate) fn provider_domain(comp:&crate::document::Composition)->Result<(u32,u32)>{
    let fps=comp.fps.validated()?;let duration=comp.duration.validated()?;
    if fps.num<=0||duration.num<=0{return Err(fail("Positive composition rate and duration required"));}
    let rate=((fps.num as i128)+(fps.den as i128)-1)/(fps.den as i128);
    if !(1..=240).contains(&rate){
        return Err(fail("Target composition rate exceeds native Workflow limit of 240 fps"));
    }
    let n=duration.num as i128*rate;let d=duration.den as i128;
    let frames=(n+d-1)/d;
    if !(1..=216000).contains(&frames)||frames>3600*rate{
        return Err(fail("Target composition duration exceeds native Workflow limits (216000 frames, one hour); use a shorter material composition"));
    }
    Ok((rate as u32,frames as u32))
}
fn push_node(w:&mut wf::Workflow,mut node:wf::Node)->String{
    node.id=format!("{}-node-{}",w.id,w.nodes.len()+1);let id=node.id.clone();w.nodes.push(node);id
}
fn color_link(id:&str)->Option<wf::Link>{Some(wf::Link{node:id.into(),port:"Image".into()})}
fn author_color(doc:&Document,w:&mut wf::Workflow,source:&Source,resolution:[u32;2])->Result<String>{
    let node=match source{
        Source::Asset{asset_id}=>{let mut n=wf::new_node(w,"object");wf::bind(doc,&mut n,asset_id).map_err(|e|fail(&e))?;n}
        Source::Composition{composition_id}=>{let mut n=wf::new_node(w,"composition");wf::bind(doc,&mut n,composition_id).map_err(|e|fail(&e))?;n}
        Source::Pattern{pattern}=>super::procedural_height::Settings{pattern:pattern.clone(),resolution,displacement:0.,direction:Default::default()}.node(w),
        Source::DeriveMap{..}=>return Err(fail("Nested Texture Maps are unsupported")),
        Source::Layered{steps,output}=>{
            let mut ids=BTreeMap::<String,String>::new();
            for step in steps{
                let get=|id:&str|ids.get(id).cloned().ok_or_else(||fail("Unknown prior layered step"));
                let node_id=match step{
                    BranchStep::Leaf{source,..}=>author_color(doc,w,source,resolution)?,
                    BranchStep::Levels{input,input_black,input_white,gamma,output_black,output_white,..}=>{
                        let mut n=wf::new_node(w,"effect:studio.aetherflow.levels");n.inputs[0]=color_link(&get(input)?);
                        let p=&mut n.effect.as_mut().unwrap().params;
                        for (k,v) in [("rgbInputBlack",input_black),("rgbInputWhite",input_white),("rgbGamma",gamma),("rgbOutputBlack",output_black),("rgbOutputWhite",output_white)]{p.insert(k.into(),*v);}
                        push_node(w,n)
                    }
                    BranchStep::MaskMix{base,detail,mask,invert_mask,..}=>{
                        let mut matte=wf::new_node(w,"matte");matte.mode=if *invert_mask{"luma-inverted"}else{"luma"}.into();matte.inputs[0]=color_link(&get(detail)?);matte.inputs[1]=color_link(&get(mask)?);
                        let masked=push_node(w,matte);let mut n=wf::new_node(w,"composite");n.mode="normal".into();n.inputs[0]=color_link(&get(base)?);n.inputs[1]=color_link(&masked);push_node(w,n)
                    }
                    BranchStep::Multiply{base,detail,..}=>{
                        let mut n=wf::new_node(w,"composite");n.mode="multiply".into();n.inputs[0]=color_link(&get(base)?);n.inputs[1]=color_link(&get(detail)?);push_node(w,n)
                    }
                };
                // Preserve understandable authored recipe step labels on native nodes.
                let last=w.nodes.last_mut().unwrap();last.name=format!("{} · {}",step.id(),last.name);
                ids.insert(step.id().into(),node_id);
            }
            return ids.remove(output).ok_or_else(||fail("Layered output missing"));
        }
    };
    Ok(push_node(w,node))
}
pub fn apply(doc:&Document,target:&str,settings:&Settings,workflow_id:&str)->Result<Document>{
    settings.dependency_sources(doc,target)?;
    if materials::list(doc).contains_key(&settings.material_id)||!crate::primitives::object_id_fresh(doc,&settings.material_id){return Err(fail("Material ID already exists; create a fresh provider"));}
    let comp=doc.compositions.iter().find(|c|c.id==target).ok_or_else(||fail("Missing target composition"))?;
    for id in &settings.layers{let layer=comp.layers.iter().find(|l|&l.id==id).ok_or_else(||fail("Layer outside authorized target composition"))?;if !materials::assignable(doc,layer)||layer.extrusion.is_some()||(settings.holdout&&!lighting::holdout_layer_compatible(doc,layer)){return Err(fail("Choose compatible 3D native mesh instances or plain solids for Holdout"));}}
    let mut book=wf::read(doc).map_err(|e|fail(&e))?;
    if book.workflows.iter().any(|w|w.id==workflow_id){return Err(fail("Owned workflow ID already exists"));}
    let mut w=wf::new_workflow(workflow_id,&settings.name);w.width=settings.resolution[0];w.height=settings.resolution[1];
    // A Holdout has no image dependency to evaluate. Preserve its existing
    // empty material behavior; fresh image providers adopt authored time domain.
    if !settings.holdout{let (fps,frames)=provider_domain(comp)?;w.fps=fps;w.frames=frames;}
    // The actual native Material node is authoritative. New optional sockets
    // (e.g. mapped subsurface strength/tint) must remain present and unwired
    // when this six-role scoped operation does not author them.
    let material_ports=wf::inputs(&wf::new_node(&w,"material"));
    let mut links=vec![None;material_ports.len()];let unique=|w:&wf::Workflow|format!("{workflow_id}-node-{}",w.nodes.len()+1);
    for c in &settings.channels{
        let mut id=author_color(doc,&mut w,c.source.input(),settings.resolution)?;
        if let Some(ImageEffect::Invert)=c.effect{let mut effect=wf::new_node(&w,"effect:invert");effect.id=unique(&w);effect.inputs[0]=Some(wf::Link{node:id,port:"Image".into()});id=effect.id.clone();w.nodes.push(effect);}
        let port=if let Source::DeriveMap{settings:derived,..}=&c.source{
            let mut map=wf::new_node(&w,"texture_maps");map.id=unique(&w);
            map.name=format!("{} Texture Maps",c.role.map_port().unwrap());
            map.maps=Some(derived.native());map.inputs[0]=Some(wf::Link{node:id,port:"Image".into()});
            id=map.id.clone();w.nodes.push(map);
            c.role.map_port().unwrap()
        }else{"Image"};
        let index=material_ports.iter().position(|&role|role==c.role.material_port())
            .ok_or_else(||fail("Native Material node is missing the requested typed channel socket"))?;
        links[index]=Some(wf::Link{node:id,port:port.into()});
    }
    let mut n=wf::new_node(&w,"material");n.id=unique(&w);n.name=settings.name.clone();n.inputs=links;
    let s=n.material.as_mut().unwrap();if settings.holdout{s.model=lighting::Model::Holdout;}s.smooth=false;s.color=settings.color;s.roughness=settings.roughness;s.metallic=settings.metallic;s.ior=settings.ior;s.mapping.projection=settings.projection;s.maps.displacement=settings.displacement;
    if s.mapping.triplanar()&&settings.channels.iter().any(|c|c.role==Role::Height){s.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;}
    let node=n.id.clone();w.nodes.push(n);book.workflows.push(w);let mut next=doc.clone();wf::store(&mut next,&book).map_err(|e|fail(&e))?;
    next=materials::set(&next,&settings.material_id,Some(materials::Material{name:settings.name.clone(),surface:lighting::Surface{smooth:false,..Default::default()},graph:Some(materials::GraphSource{workflow:workflow_id.into(),node})}))?;
    next=materials::assign(&next,&settings.layers,None,&settings.material_id)?;
    let old=next.active_composition.clone();next.active_composition=Some(target.into());for id in &settings.layers{let layer=next.composition().layers.iter().find(|l|&l.id==id).unwrap();if !settings.holdout{crate::mesh_texture::validate_gpu_surface_sources(&next,layer,Time::new(0,1).unwrap())?;}}next.active_composition=old;next.validate()?;Ok(next)
}
/// Actual stable binding identity and sockets; no dependency content, file
/// paths or cross-composition asset metadata are disclosed to a model by this.
pub fn inspect(doc:&Document,layer:&crate::document::Layer)->Option<Value>{
    let id=layer.material.as_ref()?;let material=materials::get(doc,id)?;let source=material.graph.as_ref()?;
    let book=wf::read(doc).ok()?;let w=book.workflows.iter().find(|w|w.id==source.workflow)?;let n=w.nodes.iter().find(|n|n.id==source.node)?;
    let roles=wf::inputs(n);let channels=n.inputs.iter().zip(roles).filter_map(|(link,role)|link.as_ref().filter(|_|matches!(role,"Image"|"Normal"|"Roughness"|"Metallic"|"Occlusion"|"Height"|"Material")).map(|link|json!({"role":role,"nodeId":link.node,"port":link.port}))).collect::<Vec<_>>();
    Some(json!({"materialId":id,"name":material.name,"workflowId":w.id,"nodeId":n.id,"channels":channels,"editable":"Native Shader/Node Editor identity; graphMaterial creates a fresh owned provider only. No arbitrary reference grant."}))
}
pub fn schema()->Value{
    let n=|min:f64,max:f64|json!({"type":"number","minimum":min,"maximum":max});let id=json!({"type":"string","minLength":1,"maxLength":96});let obj=|props:Value,required:&[&str]|json!({"type":"object","additionalProperties":false,"properties":props,"required":required});
    let pattern=super::procedural_height::schema()["properties"]["pattern"].clone();
    let mut choices=vec![obj(json!({"kind":{"const":"asset"},"assetId":id}),&["kind","assetId"]),obj(json!({"kind":{"const":"composition"},"compositionId":id}),&["kind","compositionId"]),obj(json!({"kind":{"const":"pattern"},"pattern":pattern}),&["kind","pattern"])];
    let leaf=json!({"oneOf":choices.clone()});
    let local_id=json!({"type":"string","minLength":1,"maxLength":64});
    let step=json!({"oneOf":[
        obj(json!({"kind":{"const":"leaf"},"id":local_id,"source":leaf}),&["kind","id","source"]),
        obj(json!({"kind":{"const":"levels"},"id":local_id,"input":local_id,"inputBlack":n(0.,1.),"inputWhite":n(0.,1.),"gamma":n(0.01,10.),"outputBlack":n(0.,1.),"outputWhite":n(0.,1.)}),&["kind","id","input","inputBlack","inputWhite","gamma","outputBlack","outputWhite"]),
        obj(json!({"kind":{"const":"maskMix"},"id":local_id,"base":local_id,"detail":local_id,"mask":local_id,"invertMask":{"type":"boolean"}}),&["kind","id","base","detail","mask"]),
        obj(json!({"kind":{"const":"multiply"},"id":local_id,"base":local_id,"detail":local_id}),&["kind","id","base","detail"])
    ]});
    choices.push(obj(json!({"kind":{"const":"layered"},"steps":{"type":"array","minItems":1,"maxItems":16,"items":step},"output":local_id}),&["kind","steps","output"]));
    let input=json!({"oneOf":choices.clone()});
    let map_settings=obj(json!({"normalStrength":n(0.,8.),"roughness":n(0.,1.),"variation":n(0.,1.),"height":n(0.,1.),"metallic":n(0.,1.),"occlusion":n(0.,1.),"invert":{"type":"boolean"}}),&["normalStrength","roughness","variation","height","metallic","occlusion","invert"]);
    choices.push(obj(json!({"kind":{"const":"deriveMap"},"input":input,"settings":map_settings}),&["kind","input","settings"]));
    let source=json!({"oneOf":choices,"description":"deriveMap creates actual native Texture Maps from a separate color branch. Numeric matching role output only; Normal is a real tangent normal. No nested derivation or Albedo."});
    obj(json!({"materialId":id,"name":{"type":"string","minLength":1,"maxLength":256},"layers":{"type":"array","items":id,"minItems":1,"maxItems":16},"resolution":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":16,"maximum":1024}},"color":{"type":"array","minItems":3,"maxItems":3,"items":n(0.,1.)},"roughness":n(0.,1.),"metallic":n(0.,1.),"ior":n(1.,3.),"projection":{"enum":["uv","triplanar"]},"channels":{"type":"array","minItems":0,"maxItems":6,"items":obj(json!({"role":{"enum":["albedo","normal","roughness","metallic","occlusion","height"]},"source":source,"effect":{"enum":["invert"]}}),&["role","source"])},"displacement":n(-1.,1.),"holdout":{"type":"boolean","description":"True: standalone geometry depth matte with empty channels, UV projection, zero displacement; opaque native mesh or plain 3D solid. Cuts farther geometry in the same 3D group, not underlying 2D artwork."}}),&["materialId","name","layers","resolution","color","roughness","metallic","ior","projection","channels"])
}
