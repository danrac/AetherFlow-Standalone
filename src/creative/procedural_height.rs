//! Scoped native Height authoring: create a disjoint, editable workflow
//! using only a typed procedural effect. Never accept caller graph IDs,
//! file paths, references, arbitrary effect names or arbitrary parameters.
use crate::{document::Document,lighting,workflows as wf,error,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="camelCase",rename_all_fields="camelCase",deny_unknown_fields)]
pub enum Pattern{
    Gradient{start:[f64;2],end:[f64;2],low:f64,high:f64},
    Turbulence{scale:f64,evolution:f64,seed:u16,octaves:u8},
    Voronoi{scale:f64,evolution:f64,seed:u16,jitter:f64},
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{
    pub pattern:Pattern,
    pub resolution:[u32;2],
    pub displacement:f64,
    #[serde(default)] pub direction:lighting::DisplacementDirection,
}
fn fail(s:&str)->crate::Error{error("INVALID_VALUE","proceduralHeight",s)}
impl Settings{
    pub fn validate(&self)->Result<()> {
        if !self.resolution.iter().all(|v|(16..=1024).contains(v))
            || !(-100. ..=100.).contains(&self.displacement)
            || !matches!(self.direction,lighting::DisplacementDirection::WorldZ|lighting::DisplacementDirection::SurfaceNormal|lighting::DisplacementDirection::ClosedSurfaceNormal) {
            return Err(fail("Height graph extent 16–1024, displacement -100..100, WorldZ, certified planar SurfaceNormal or certified ClosedSurfaceNormal."));
        }
        let valid=match &self.pattern{
            Pattern::Gradient{start,end,low,high}=>start.iter().chain(end).all(|v|(0. ..=1.).contains(v))
                && start!=end && (0. ..=1.).contains(low)&&(0. ..=1.).contains(high),
            Pattern::Turbulence{scale,evolution,octaves,..}=>(2. ..=1000.).contains(scale)
                &&(-10. ..=10.).contains(evolution)&&(1..=8).contains(octaves),
            Pattern::Voronoi{scale,evolution,jitter,..}=>(2. ..=1000.).contains(scale)
                &&(-10. ..=10.).contains(evolution)&&(0. ..=1.).contains(jitter),
        };
        if !valid {return Err(fail("Invalid finite typed gradient/noise settings"))}
        Ok(())
    }
    pub(crate) fn node(&self,w:&wf::Workflow)->wf::Node {
        let kind=match &self.pattern{Pattern::Gradient{..}=>"gradient",Pattern::Turbulence{..}=>"turbulence_noise",Pattern::Voronoi{..}=>"voronoi"};
        let mut n=wf::new_node(w,&format!("effect:{kind}"));
        let p=&mut n.effect.as_mut().expect("native effect").params;
        let mut set=|key:&str,v:f64|{p.insert(key.into(),v);};
        match &self.pattern{
            Pattern::Gradient{start,end,low,high}=>{
                for (key,v) in [("ramp_shape",1.),("ramp_start_x",start[0]),("ramp_start_y",start[1]),
                    ("ramp_end_x",end[0]),("ramp_end_y",end[1]),("redA",*low),("greenA",*low),("blueA",*low),
                    ("redB",*high),("greenB",*high),("blueB",*high),("ramp_scatter",0.)]{set(key,v);}
            }
            Pattern::Turbulence{scale,evolution,seed,octaves}=>{
                for (key,v) in [("scale",*scale),("speed",*evolution),("seed",*seed as f64),("octaves",*octaves as f64)]{set(key,v);}
            }
            Pattern::Voronoi{scale,evolution,seed,jitter}=>{
                for (key,v) in [("scale",*scale),("speed",*evolution),("seed",*seed as f64),("jitter",*jitter)]{set(key,v);}
            }
        }
        n
    }
}
/// Existing unshared material is read only to preserve its settings. Raw
/// graph references are not accepted; other graph roles stay outside scope.
pub(crate) fn target_surface(doc:&Document,comp:&str,layer:&str)->Result<lighting::Surface>{
    let l=doc.compositions.iter().find(|c|c.id==comp).and_then(|c|c.layers.iter().find(|l|l.id==layer))
        .ok_or_else(||error("MISSING_OBJECT","layer","Layer not in authorized composition"))?;
    if !l.scene_3d||l.extrusion.is_some()||l.material.is_some()||!l.source.as_ref().is_some_and(|id|
        doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"&&(crate::geometry::recipe(a).is_none()||crate::closed_displacement::supported_item(doc,a)))){
        return Err(fail("Choose an unshared UV-mapped native or imported 3D mesh; only certified convex Bevel/Rounded Bevel Profile or surviving planar native Chip/Bevel profile cap; text and named materials excluded"));
    }
    let s=lighting::authored_surface(doc,layer).unwrap_or_else(||lighting::Surface{color:crate::evaluate::source_material(doc,l).1[..3].try_into().unwrap_or([1.;3]),..Default::default()});
    if !s.enabled||s.model!=lighting::Model::MetallicRoughness||s.maps.workflow.keys().any(|k|k!="Height"){
        return Err(fail("Choose enabled PBR mesh without other live graph bindings; existing non-Height settings are preserved"));
    }
    Ok(s)
}
/// IDs are minted in the preparation journal, then validated again on
/// execution. This makes preview/replay/commit deterministic.
pub(crate) fn apply(doc:&Document,comp:&str,layer:&str,settings:&Settings,workflow_id:&str)->Result<Document>{
    settings.validate()?;
    let mut surface=target_surface(doc,comp,layer)?;
    let tag=workflow_id.strip_prefix("creative-height-").ok_or_else(||fail("Invalid host graph ID"))?;
    uuid::Uuid::parse_str(tag).map_err(|_|fail("Invalid host graph ID"))?;
    let mut next=doc.clone();let prior_active=next.active_composition.clone();
    next.active_composition=Some(comp.into());
    let c=next.composition();
    let frames=(c.duration.seconds()*24.).ceil();
    if !frames.is_finite()||frames<1.||frames>86400.{return Err(fail("Height graph source duration exceeds one hour"))}
    let mut w=wf::new_workflow(workflow_id,"Editable Procedural Height");
    w.width=settings.resolution[0];w.height=settings.resolution[1];w.fps=24;w.frames=frames as u32;
    let mut node=settings.node(&w);node.id=format!("height-node-{tag}");let node_id=node.id.clone();
    w.nodes.push(node);
    let mut output=wf::new_node(&w,"image_output");output.id=format!("height-output-{tag}");
    output.inputs=vec![Some(wf::Link{node:node_id.clone(),port:"Image".into()})];w.nodes.push(output);
    // Append only, never rewrite/delete old or remote graph sources. A
    // subsequent typed edit rebinds this one layer to a new private graph;
    // an old graph may have become shared in the artist's workspace.
    wf::append_private_height_workflow(&mut next,w).map_err(|e|fail(&e))?;
    surface.maps.recipes.remove("Height");surface.maps.height=None;
    surface.maps.workflow.insert("Height".into(),format!("workflow:{node_id}:Image"));
    surface.maps.displacement=settings.displacement;surface.maps.displacement_direction=settings.direction;
    lighting::set_surface_preserving_light(&mut next,layer,surface)?;
    next.active_composition=prior_active;
    next.validate()?;Ok(next)
}
pub(crate) fn inspect(doc:&Document,layer:&str)->Option<Value>{
    let s=lighting::authored_surface(doc,layer)?;
    let id=s.maps.workflow.get("Height")?.strip_prefix("workflow:height-node-")?.strip_suffix(":Image")?;
    uuid::Uuid::parse_str(id).ok()?;
    let book=wf::read(doc).ok()?;
    let w=book.workflows.iter().find(|w|w.id==format!("creative-height-{id}"))?;
    let n=w.nodes.iter().find(|n|n.id==format!("height-node-{id}"))?;
    let e=n.effect.as_ref()?;
    if !matches!(e.kind.as_str(),"gradient"|"voronoi"|"turbulence_noise"|"com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"){return None}
    Some(json!({"workflowId":w.id,"nodeId":n.id,"effect":e.kind,"parameters":e.params,
        "resolution":[w.width,w.height],"displacement":s.maps.displacement,"direction":s.maps.displacement_direction,
        "editable":"Native workflow node. A new proceduralHeight operation rebinds only this layer; previous graph remains intact."}))
}
pub fn schema()->Value{
    let scalar=|lo:f64,hi:f64|json!({"type":"number","minimum":lo,"maximum":hi});
    let integer=|lo:u32,hi:u32|json!({"type":"integer","minimum":lo,"maximum":hi});
    let pair=json!({"type":"array","minItems":2,"maxItems":2,"items":scalar(0.,1.)});
    let obj=|props:Value,required:&[&str]|json!({"type":"object","additionalProperties":false,"properties":props,"required":required});
    obj(json!({
        "pattern":{"oneOf":[
            obj(json!({"kind":{"const":"gradient"},"start":pair,"end":pair,"low":scalar(0.,1.),"high":scalar(0.,1.)}),&["kind","start","end","low","high"]),
            obj(json!({"kind":{"const":"turbulence"},"scale":scalar(2.,1000.),"evolution":scalar(-10.,10.),"seed":integer(0,65535),"octaves":integer(1,8)}),&["kind","scale","evolution","seed","octaves"]),
            obj(json!({"kind":{"const":"voronoi"},"scale":scalar(2.,1000.),"evolution":scalar(-10.,10.),"seed":integer(0,65535),"jitter":scalar(0.,1.)}),&["kind","scale","evolution","seed","jitter"])
        ]},
        "resolution":{"type":"array","minItems":2,"maxItems":2,"items":integer(16,1024)},
        "displacement":scalar(-100.,100.),"direction":{"enum":["worldZ","surfaceNormal","closedSurfaceNormal"],"description":"World Z default; SurfaceNormal certified unshared imported planar only; ClosedSurfaceNormal certified opaque native primitive or static convex Bevel Profile only."}
    }),&["pattern","resolution","displacement"])
}
