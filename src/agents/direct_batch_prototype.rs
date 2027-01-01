//! Private opt-in pilot for a single structured model report and native scratch journal.
use crate::{capabilities::{dispatch::{Grant, Invocation}, live::{Client, Host, Reply}}, session::Session};
use serde_json::{json,Value};

#[derive(Clone)]
pub struct Origin { session: u64, revision: u64, comp: String }
impl Origin {
    pub fn capture(session: &Session) -> Self {
        Self {session:session.session_id(), revision:session.revision(), comp:session.document().composition().id.clone()}
    }
    fn current(&self, s: &Session) -> bool {
        self.session==s.session_id() && self.revision==s.revision() && self.comp==s.document().composition().id
    }
}
pub fn enabled() -> bool {
    cfg!(debug_assertions) && option_env!("AFS_PRIVATE_DIRECT_BATCH") == Some("1")
        && crate::app_profile::local_test_path("assistant-latency").is_some()
}
/// Separate opt-in so enabling the earlier Direct pilot alone never exposes this mode.
pub fn explicit_edit_enabled() -> bool {
    enabled() && option_env!("AFS_PRIVATE_EXPLICIT_EDIT") == Some("1")
}
pub(crate) fn explicit_edit_context(input: &super::reports::Input) -> bool {
    explicit_edit_enabled()
        && input.context["explicitEditActiveComp"] == true
        && input.context.get("directBatchContext").is_some_and(use_flat_solid_plan)
}
pub(crate) fn explicit_edit_schema() -> Value {
    let solid=flat_solid_schema()["properties"]["solids"]["items"].clone();
    json!({"oneOf":[{"type":"object","additionalProperties":false,
        "required":["kind","actionEvidence","motion","solid"],"properties":{
            "kind":{"const":"proposeNewSolid"},
            "actionEvidence":{"type":"string","minLength":3,"maxLength":192},
            "motion":{"type":"array","minItems":0,"maxItems":1,"items":{
                "type":"object","additionalProperties":false,"required":["property","evidence"],
                "properties":{"property":{"enum":["opacity","rotation"]},"evidence":{"type":"string","minLength":3,"maxLength":192}}}},
            "solid":solid}},
        {"type":"object","additionalProperties":false,"required":["kind","reason"],
            "properties":{"kind":{"const":"noEdit"},"reason":{"enum":["chatOnly","ambiguous","unsupported"]}}}]})
}
pub(crate) fn validate_explicit_edit(raw: Value, canvas: &Value, brief: &str, sources: &[String], approved: bool)
    -> Result<super::work_order::WorkOrder,(&'static str,&'static str)> {
    use super::work_order::MotionAffordance;
    const SHAPE: (&str,&str)=("Return one supported solid proposal or decline without any operations.","explicit_edit_shape");
    let o=raw.as_object().ok_or(SHAPE)?;
    if !use_flat_solid_plan(canvas) || raw.to_string().len()>4096 { return Err(SHAPE); }
    let cite=|v:&Value| v.as_str().is_some_and(|s|(3..=192).contains(&s.chars().count())&&s.trim()==s&&brief.contains(s));
    let parse=|value| super::work_order::parse_scoped(value,brief,sources,approved)
        .map_err(|_|("The bounded edit could not be prepared.","explicit_edit_normalize"));
    match raw["kind"].as_str() {
        Some("noEdit") if o.len()==2 && o.contains_key("reason")=>{
            let notice=match raw["reason"].as_str() {
                Some("chatOnly")=>"For a question or advice, switch to Chat. No project changes were made.",
                Some("ambiguous")=>"Say which solid and animation you want to create. No project changes were made.",
                Some("unsupported")=>"This test mode only creates one new solid in an empty composition, with optional opacity or rotation keys. No project changes were made.",
                _=>return Err(SHAPE),
            };
            parse(json!({"kind":"clarify","goal":"No edit prepared","question":notice}))
        }
        Some("proposeNewSolid") if o.len()==4 && o.contains_key("solid")=>{
            if !cite(&raw["actionEvidence"]) {
                return Err(("Cite the exact requested layer creation, not an invented instruction.","explicit_edit_action_evidence"));
            }
            let mut properties=std::collections::BTreeSet::new();
            for item in raw["motion"].as_array().filter(|entries|entries.len()<=1).ok_or(SHAPE)? {
                if item.as_object().is_none_or(|x|x.len()!=2) || !cite(&item["evidence"]) {
                    return Err(("Cite the exact requested animation.","explicit_edit_motion_evidence"));
                }
                let property=match item["property"].as_str() {
                    Some("opacity")=>MotionAffordance::Opacity,
                    Some("rotation")=>MotionAffordance::Rotation,
                    _=>return Err(SHAPE),
                };
                properties.insert(property);
            }
            let batch=compile_flat_solid_plan(json!({"solids":[raw["solid"].clone()]}),canvas,brief)
                .and_then(|batch|verify_requested_flat_motion(batch,&properties))?;
            let mut order=parse(json!({"kind":"projectEdit","goal":"Create a native solid in the active composition"}))?;
            order.direct_batch=Some(batch);
            order.scoped_motion=properties;
            Ok(order)
        }
        _=>Err(SHAPE),
    }
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuthoredSolid {
    kind: String,
    id: String,
    name: String,
    placement: SolidPlacement,
    size: [f64; 2],
    color: [f64; 4],
    #[serde(default)]
    opacity: Option<f64>,
    #[serde(default)]
    motion: Option<AuthoredMotion>,
}
#[derive(serde::Deserialize)]
#[serde(tag = "anchor", rename_all = "camelCase", deny_unknown_fields)]
enum SolidPlacement { Center, TopLeft { position: [f64; 2] } }
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuthoredMotion {
    property: String,
    from: f64,
    to: f64,
    timing: InitiallyAuthoredTime,
    interpolation: String,
}
#[derive(serde::Deserialize)]
#[serde(tag = "unit", rename_all = "camelCase", deny_unknown_fields)]
enum InitiallyAuthoredTime {
    Frames { first: i64, last: i64 },
    Seconds { first: crate::document::Time, last: crate::document::Time },
}
/// A model's compound authoring primitive is plain data. Before the regular
/// validators see it, compile it into the existing native scoped journal,
/// giving motion an exact identity and computing frame math on the host.
pub(super) fn compile_inline_solids(batch: &mut Value, canvas: &Value) -> Result<(), (&'static str, &'static str)> {
    use crate::document::Time;
    type Error = (&'static str, &'static str);
    const SHAPE: Error = ("Use exactly one typed createSolid object with valid layer fields.", "batch_inline_shape");
    const TIME: Error = ("Use ordered exact start/end times in the active composition.", "batch_inline_timing");
    const VALUES: Error = ("Use one supported native motion track or a static opacity, not competing opacity values.", "batch_inline_values");
    const COUNT: Error = ("Keep the compiled direct edit within eight native operations.", "batch_container_or_count");
    let Some(operations) = batch.get("operations").and_then(Value::as_array) else { return Ok(()); };
    if !operations.iter().any(|op| op["kind"]=="createSolid") { return Ok(()); }
    if batch.as_object().is_none_or(|fields| fields.len()!=1) || operations.is_empty() || operations.len()>8 { return Err(COUNT); }
    let size=[canvas["width"].as_f64().ok_or(SHAPE)?,canvas["height"].as_f64().ok_or(SHAPE)?];
    let fps=serde_json::from_value::<Time>(canvas["fps"].clone()).map_err(|_| TIME)?;
    let extent=serde_json::from_value::<Time>(canvas["duration"].clone()).map_err(|_| TIME)?;
    if fps.num<=0 || fps.den<=0 || extent.num<=0 || extent.den<=0 { return Err(TIME); }
    let frame_time = |frame: i64| Time::wide(i128::from(frame)*i128::from(fps.den),i128::from(fps.num)).map_err(|_| TIME);
    let inline_opacity_ids = operations.iter()
        .filter(|op| op["kind"]=="createSolid" && op["motion"]["property"]=="opacity")
        .filter_map(|op| op["id"].as_str()).collect::<std::collections::BTreeSet<_>>();
    let mut compiled=Vec::new();
    for operation in operations {
        if operation["kind"]!="createSolid" {
            if operation["kind"]=="property" && operation["property"]=="opacity"
                && operation["layer"].as_str().is_some_and(|id| inline_opacity_ids.contains(id)) {
                return Err(VALUES);
            }
            compiled.push(operation.clone());
            continue;
        }
        let solid=serde_json::from_value::<AuthoredSolid>(operation.clone()).map_err(|_|SHAPE)?;
        if solid.kind!="createSolid" || solid.size.iter().any(|v| !v.is_finite() || *v<=0.0)
            || solid.color.iter().any(|v| !(0.0..=1.0).contains(v)) { return Err(SHAPE); }
        let position=match solid.placement {
            SolidPlacement::Center => [(size[0]-solid.size[0])/2.0,(size[1]-solid.size[1])/2.0],
            SolidPlacement::TopLeft{position} => position,
        };
        compiled.push(json!({"kind":"shape","id":solid.id,"name":solid.name,"position":position,"size":solid.size,"color":solid.color}));
        if let Some(opacity)=solid.opacity {
            if !(0.0..=1.0).contains(&opacity) || solid.motion.as_ref().is_some_and(|m|m.property=="opacity") { return Err(VALUES); }
            compiled.push(json!({"kind":"property","layer":solid.id,"property":"opacity","value":opacity}));
        }
        if let Some(m)=solid.motion {
            if !matches!(m.property.as_str(),"opacity"|"rotation") || !matches!(m.interpolation.as_str(),"linear"|"hold")
                || (m.property=="opacity" && [m.from,m.to].iter().any(|v| !(0.0..=1.0).contains(v)))
                || !m.from.is_finite() || !m.to.is_finite() { return Err(VALUES); }
            let (start,end)=match m.timing {
                InitiallyAuthoredTime::Frames { first,last } => (frame_time(first)?,frame_time(last)?),
                InitiallyAuthoredTime::Seconds {first,last} => (
                    Time::new(first.num,first.den).map_err(|_| TIME)?, Time::new(last.num,last.den).map_err(|_| TIME)?),
            };
            let numerator=i128::from(end.num)*i128::from(start.den)-i128::from(start.num)*i128::from(end.den);
            if start.num<0 || numerator<=0
                || (i128::from(end.num)*i128::from(extent.den) >= i128::from(extent.num)*i128::from(end.den)) { return Err(TIME); }
            let duration=Time::wide(numerator,i128::from(end.den)*i128::from(start.den)).map_err(|_| TIME)?;
            compiled.push(json!({"kind":"stagger","layers":[solid.id],"property":m.property,"from":m.from,"to":m.to,"start":start,"duration":duration,
                "step":{"num":0,"den":1},"interpolation":m.interpolation}));
        }
    }
    if compiled.len()>8 { return Err(COUNT); }
    *batch=json!({"operations":compiled});
    Ok(())
}

pub fn schema() -> Value {
    let id=json!({"type":"string","minLength":1,"maxLength":64});
    let num=json!({"type":"number"});
    let pair=json!({"type":"array","minItems":2,"maxItems":2,"items":num});
    let time=json!({"type":"object","additionalProperties":false,"required":["num","den"],
        "properties":{"num":{"type":"integer","minimum":0},"den":{"type":"integer","minimum":1}}});
    let compound = json!({"type":"object","additionalProperties":false,"required":["kind","id","name","placement","size","color"],
         "properties":{"kind":{"const":"createSolid"},"id":id,"name":id,"size":pair,
          "placement":{"oneOf":[
              {"type":"object","additionalProperties":false,"required":["anchor"],"properties":{"anchor":{"const":"center"}}},
              {"type":"object","additionalProperties":false,"required":["anchor","position"],"properties":{"anchor":{"const":"topLeft"},"position":pair}}]},
          "color":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number","minimum":0,"maximum":1}},
          "opacity":{"type":"number","minimum":0,"maximum":1},
          "motion":{"type":"object","additionalProperties":false,"required":["property","from","to","timing","interpolation"],
             "properties":{"property":{"enum":["rotation","opacity"]},"from":num,"to":num,
               "interpolation":{"enum":["linear","hold"]},"timing":{"oneOf":[
                   {"type":"object","additionalProperties":false,"required":["unit","first","last"],"properties":{"unit":{"const":"frames"},"first":{"type":"integer","minimum":0},"last":{"type":"integer","minimum":1}}},
                   {"type":"object","additionalProperties":false,"required":["unit","first","last"],"properties":{"unit":{"const":"seconds"},"first":time,"last":time}}]}}}}});
    json!({"type":"object","additionalProperties":false,"required":["operations"],"properties":{
      "operations":{"type":"array","minItems":1,"maxItems":8,"items":{"oneOf":[
        compound,
        {"type":"object","additionalProperties":false,"required":["kind","id","name","position","size","color"],
         "properties":{"kind":{"const":"shape"},"id":id,"name":id,"position":pair,"size":pair,
                       "color":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number","minimum":0,"maximum":1}}}},
        {"type":"object","additionalProperties":false,"required":["kind","layer","property","value"],
         "properties":{"kind":{"const":"property"},"layer":id,"property":{"const":"opacity"},
                       "value":{"type":"number","minimum":0,"maximum":1}}},
        {"type":"object","additionalProperties":false,"required":["kind","layers","property","from","to","start","duration","step","interpolation"],
         "properties":{"kind":{"const":"stagger"},"layers":{"type":"array","minItems":1,"maxItems":4,"uniqueItems":true,"items":id},
          "property":{"enum":["rotation","opacity"]},"from":num,"to":num,"start":time,"duration":time,
          "step":time,"interpolation":{"enum":["linear","hold"]}}}
      ]}}}})
}
/// A single stable report grammar after semantic scope has been locked as Direct.
pub(super) fn flat_solid_schema() -> Value {
    let positive=json!({"type":"integer","minimum":1,"maximum":16384});
    let key=json!({"type":"integer","minimum":0,"maximum":100000});
    let track=json!({"type":"object","additionalProperties":false,
        "required":["property","firstFrame","lastFrame","firstValue","lastValue","interpolation"],
        "properties":{"property":{"enum":["opacity","rotation"]},"firstFrame":key,"lastFrame":key,
          "firstValue":{"type":"number"},"lastValue":{"type":"number"},"interpolation":{"enum":["linear","hold"]}}});
    let layer=json!({"type":"object","additionalProperties":false,
        "required":["name","width","height","centered","x","y","fillSrgb","opacity","track"],
        "properties":{"name":{"type":"string","minLength":1,"maxLength":64},"width":positive,"height":positive,
          "centered":{"type":"boolean"},"x":{"type":"number"},"y":{"type":"number"},
          "fillSrgb":{"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$","minLength":7,"maxLength":9},
          "opacity":{"type":["number","null"],"minimum":0,"maximum":1},
          "track":{"anyOf":[{"type":"null"},track]}}});
    json!({"type":"object","additionalProperties":false,"required":["solids"],"properties":{
          "solids":{"type":"array","minItems":1,"maxItems":4,"items":layer}}})
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatReport { solids: Vec<FlatSolid> }
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatSolid {
    name: String, width: u16, height: u16, centered: bool, x: f64, y: f64,
    #[serde(rename="fillSrgb")]
    fill_srgb: String, opacity: Option<f64>, track: Option<FlatTrack>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
struct FlatTrack { property: String, first_frame: i64, last_frame: i64, first_value: f64, last_value: f64, interpolation: String }

pub(super) fn use_flat_solid_plan(canvas:&Value) -> bool {
    canvas["layers"].as_array().is_some_and(Vec::is_empty)
}
/// CSS-style hex is an encoded sRGB fill. Linear channel conversion belongs to
/// the native host; fill alpha is independent of layer opacity and never guessed.
fn fill_linear_from_brief(fill: &str, brief: &str) -> Result<[f64; 4], (&'static str, &'static str)> {
    const INVALID: (&str,&str)=("Use an sRGB #RRGGBB color; a separate fill alpha is only supported via an exact brief #RRGGBBAA swatch.","direct_plan_color_fields");
    const MISMATCH: (&str,&str)=("Preserve the exact hexadecimal swatch given in the brief, including any explicit fill alpha.","direct_plan_color_evidence");
    let parse=|s:&str| s.starts_with('#') && matches!(s.len(),7|9)
        && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit);
    if !parse(fill) { return Err(INVALID); }
    let bytes=brief.as_bytes();
    let mut swatches=Vec::new();
    for (i,&b) in bytes.iter().enumerate() {
        if b!=b'#' { continue; }
        let end=bytes[i+1..].iter().position(|b|!b.is_ascii_hexdigit()).map_or(bytes.len(),|n|i+1+n);
        if !matches!(end-i,7|9) || bytes.get(end).is_some_and(|b|b.is_ascii_alphanumeric() || *b==b'_') { continue; }
        swatches.push(&brief[i..end]);
    }
    let matches_cited=swatches.iter().any(|swatch| swatch.eq_ignore_ascii_case(fill));
    if (!swatches.is_empty() || fill.len()==9) && !matches_cited { return Err(MISMATCH); }
    let byte=|i| u8::from_str_radix(&fill[i..i+2],16).map(|v|v as f64/255.0).map_err(|_|INVALID);
    let linear=|v:f64| if v<=0.04045 {v/12.92} else {((v+0.055)/1.055).powf(2.4)};
    Ok([linear(byte(1)?),linear(byte(3)?),linear(byte(5)?),if fill.len()==9 {byte(7)?} else {1.0}])
}
pub(super) fn compile_flat_solid_plan(raw: Value, canvas:&Value, brief:&str) -> Result<Value, (&'static str,&'static str)> {
    let solids=raw["solids"].as_array().filter(|rows| (1..=4).contains(&rows.len()))
        .ok_or(("Provide one to four new solids in the locked Direct plan.","direct_plan_layer_count"))?;
    for solid in solids {
        if !solid["name"].is_string() || solid["width"].as_u64().is_none() || solid["height"].as_u64().is_none()
            || !solid["centered"].is_boolean() || !solid["x"].is_number() || !solid["y"].is_number() {
            return Err(("Use the given name, native dimensions and placement fields.","direct_plan_geometry_fields"));
        }
        if !solid["fillSrgb"].is_string() {
            return Err(("Use a separate sRGB hex fill.","direct_plan_color_fields"));
        }
        if !solid["track"].is_null() && (!solid["track"]["firstFrame"].is_i64()
            || !solid["track"]["lastFrame"].is_i64() || !solid["track"]["firstValue"].is_number()
            || !solid["track"]["lastValue"].is_number() || !solid["track"]["property"].is_string()
            || !solid["track"]["interpolation"].is_string()) {
            return Err(("Use the two named keyframe fields and one supported track property.","direct_plan_track_fields"));
        }
    }
    let FlatReport{solids}=serde_json::from_value(raw).map_err(|_|
         ("Use only the fields in this native solid report.","direct_plan_fields"))?;
    let mut operations=Vec::new();
    for (index,solid) in solids.into_iter().enumerate() {
        if solid.name.trim().is_empty() || solid.name.len()>64 || solid.width==0 || solid.width>16384
            || solid.height==0 || solid.height>16384 || (solid.centered && (solid.x!=0.0 || solid.y!=0.0)) {
            return Err(("Use valid dimensions and zero x/y for centered placement.","direct_plan_geometry_bounds"));
        }
        let fill=fill_linear_from_brief(&solid.fill_srgb,brief)?;
        if solid.opacity.is_some() && solid.track.as_ref().is_some_and(|t|t.property=="opacity") {
            return Err(("An opacity track drives layer opacity; leave the static opacity field null.","direct_plan_opacity_conflict"));
        }
        let id=format!("direct-solid-{}",index+1);
        let placement=if solid.centered { json!({"anchor":"center"}) } else { json!({"anchor":"topLeft","position":[solid.x,solid.y]}) };
        let mut op=json!({"kind":"createSolid","id":id,"name":solid.name,"placement":placement,
            "size":[solid.width,solid.height],"color":fill,"opacity":solid.opacity});
        if let Some(t)=solid.track {
            op["motion"]=json!({"property":t.property,"from":t.first_value,"to":t.last_value,
                "timing":{"unit":"frames","first":t.first_frame,"last":t.last_frame},"interpolation":t.interpolation});
        }
        operations.push(op);
    }
    let mut batch=json!({"operations":operations});
    compile_inline_solids(&mut batch,canvas)?;
    validate_report(batch.clone()).map_err(|_| ("The compiled native edit exceeds the bounded solid capability.","direct_plan_native_bounds"))?;
    Ok(batch)
}

/// A clean geometric plan is not enough if it omits brief-cited native
/// motion or silently adds a different track.
pub(super) fn verify_requested_flat_motion(batch: Value, expected:&std::collections::BTreeSet<super::work_order::MotionAffordance>)
 -> Result<Value,(&'static str,&'static str)> {
    use super::work_order::MotionAffordance::*;
    let actual = batch["operations"].as_array().into_iter().flatten()
        .filter(|op|op["kind"]=="stagger")
        .filter_map(|op| match op["property"].as_str() {
            Some("opacity")=>Some(Opacity),Some("rotation")=>Some(Rotation),_=>None,
        }).collect::<std::collections::BTreeSet<_>>();
    if &actual!=expected {
       return Err(("Include the exact requested keyframe properties; do not omit motion or add another track.","direct_plan_motion_coverage"));
    }
    Ok(batch)
}

/// Model-facing affordances are narrower than an already prepared native journal.
/// A standalone property can address only an existing, host-enumerated layer.
pub(super) fn scoped_wire_schema(layers: &[Value]) -> Value {
    let mut wire = schema();
    let mut allowed: Vec<&str> = layers.iter().filter_map(|layer| layer["id"].as_str()).collect();
    allowed.sort_unstable();
    allowed.dedup();
    if let Some(ops) = wire["properties"]["operations"]["items"]["oneOf"].as_array_mut() {
        ops.retain_mut(|op| {
            if op["properties"]["kind"]["const"] != "property" { return true; }
            if allowed.is_empty() { return false; }
            op["properties"]["layer"] = json!({"type":"string","enum":allowed});
            true
        });
    }
    wire
}

pub(super) fn validate_model_existing_properties(batch:&Value, layers:&[Value]) -> Result<(),TargetFailure> {
    let Some(operations) = batch["operations"].as_array() else { return Ok(()); };
    for op in operations.iter().filter(|op| op["kind"] == "property") {
        if !op["layer"].as_str().is_some_and(|id| layers.iter().any(|layer| layer["id"].as_str()==Some(id))) {
            return Err(TargetFailure::UnboundLayer);
        }
    }
    Ok(())
}

pub fn validate_report(report: Value) -> Result<Value,String> {
    let ops = report.as_object().filter(|o| o.len()==1)
        .and_then(|o|o.get("operations")).and_then(Value::as_array)
        .filter(|v|(1..=8).contains(&v.len())).ok_or("Return 1–8 native operations")?;
    let mut created = std::collections::BTreeSet::new();
    let mut touched_motion = std::collections::BTreeSet::new();
    for raw in ops {
        use crate::creative::Operation::*;
        let op: crate::creative::Operation=serde_json::from_value(raw.clone())
            .map_err(|_|"Use only the typed operation schema")?;
        match op {
            Shape{id,name,shape:None,..} if !id.is_empty() && id.len()<=64 && (1..=64).contains(&name.len()) => {
                if !created.insert(id) { return Err("Duplicate new identifier".into()); }
            }
            Property{layer,property,value} if !layer.is_empty() && layer.len()<=64 && property=="opacity"
                && value.as_f64().is_some_and(|v|(0. ..=1.).contains(&v)) => {}
            Stagger{layers,property,from,to,start,duration,step,interpolation}
                if matches!(property.as_str(),"rotation"|"opacity")
                    && matches!(interpolation.as_str(),"linear"|"hold")
                    && (1..=4).contains(&layers.len()) => {
                if property == "opacity" && (
                    [from,to].iter().any(|v| !v.as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)))
                    || start.num < 0 || start.den <= 0 || duration.num <= 0 || duration.den <= 0
                    || step.num < 0 || step.den <= 0
                ) {
                    return Err("Use normalized opacity values and nonnegative exact times, with a positive duration".into());
                }
                if !layers.into_iter().all(|id|created.contains(&id) && touched_motion.insert((id,property.clone()))) {
                    return Err("Fast motion keys require newly created layers and one track per property".into());
                }
            }
            _ => return Err("Operation is outside the bounded direct-edit study".into()),
        }
    }
    Ok(json!({"kind":"batch","operations":ops}))
}
// Never retain the native diagnostic path or message: either may
// contain a layer identifier or parameter from the live project.
#[derive(Clone, Copy)]
pub enum PreparationFailure {
    Timing, Identity, MissingTarget, Stale, Permission, Operation, Transport, Other,
}
impl PreparationFailure {
    pub fn native(error: &crate::Error) -> Self {
        match error.code.as_str() {
            "INVALID_TIME" | "INVALID_TRACK" | "INVALID_TANGENT" => Self::Timing,
            "INVALID_ID" | "DUPLICATE_ID" => Self::Identity,
            "MISSING_OBJECT" | "MISSING_LAYER" => Self::MissingTarget,
            "REVISION_CONFLICT" | "SESSION_CONFLICT" | "REVISION_MISMATCH" | "STALE_REVISION" | "STALE_SESSION" | "STALE_PREVIEW" => Self::Stale,
            "PERMISSION_DENIED" | "SCOPE_VIOLATION" => Self::Permission,
            "INVALID_ARGUMENTS" | "INVALID_PROPERTY" | "INVALID_RANGE" | "LIMIT_EXCEEDED"
                | "UNSUPPORTED" | "UNSUPPORTED_OPERATION" => Self::Operation,
            "SESSION_CLOSED" | "BUSY" => Self::Transport,
            _ => Self::Other,
        }
    }
    fn reason(self) -> &'static str {
        match self {
            Self::Timing => "invalid_timing", Self::Identity => "invalid_identity",
            Self::MissingTarget => "missing_target", Self::Stale => "stale_target",
            Self::Permission => "permission_denied", Self::Operation => "invalid_operation",
            Self::Transport => "queue_unavailable", Self::Other => "other",
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Timing => "The proposed keyframe timing didn’t fit the composition. No changes made.",
            Self::Identity => "A proposed layer had an invalid or duplicate identifier. No changes made.",
            Self::MissingTarget => "A layer in the proposal could not be found. No changes made.",
            Self::Stale => "The composition changed before the preview was ready. No changes made.",
            Self::Permission => "This proposal could not be prepared within the active composition. No changes made.",
            Self::Operation => "The proposed edit contains an operation AetherFlow couldn’t prepare. No changes made.",
            Self::Transport => "The edit preview queue was unavailable. No changes made.",
            Self::Other => "AetherFlow couldn’t prepare this edit. No changes made.",
        }
    }
}
pub fn record_preparation_failure(failure: PreparationFailure) {
    if cfg!(debug_assertions) && option_env!("AFS_PRIVATE_ASSISTANT_LATENCY") == Some("1")
        && crate::app_profile::local_test_path("assistant-latency").is_some()
    {
        #[cfg(debug_assertions)]
        super::write_private_latency(&json!({"event":"prepare_failed","phase":"direct_edit","reason":failure.reason()}));
    }
    let _ = failure;
}

pub(super) const UNBOUND_LAYER: &str =
    "A batch layer target is not bound. Use an exact layer ID from the active composition or the ID of a preceding creation in this batch. A display name is not an ID. Preserve the requested keyframes; do not substitute static opacity for animation.";
const DUPLICATE_BOUND_LAYER: &str =
    "A new layer ID already exists in the active composition. Use a fresh ID for the creation and the same new ID in its later operations.";
#[derive(Debug)]
pub(super) enum TargetFailure { MissingBatch, MissingId, DuplicateId, UnboundLayer }
impl TargetFailure {
    pub(super) fn message(&self) -> &'static str {
        match self {
            Self::MissingBatch => "Missing bounded batch",
            Self::MissingId => "Missing new layer ID",
            Self::DuplicateId => DUPLICATE_BOUND_LAYER,
            Self::UnboundLayer => UNBOUND_LAYER,
        }
    }
    pub(super) fn reason(&self) -> &'static str {
        match self {
            Self::MissingBatch => "batch_container_or_count",
            Self::MissingId => "batch_operation_shape",
            Self::DuplicateId => "batch_layer_id_collision",
            Self::UnboundLayer => "batch_layer_unbound",
        }
    }
}
pub(super) fn validate_targets<'a>(report: &Value, existing: impl Iterator<Item=&'a str>) -> Result<(),TargetFailure> {
    // Structure and newly authored animation dependencies are checked by
    // validate_report. This pass binds direct targets to exact ordered IDs.
    let mut ids = existing.map(String::from).collect::<std::collections::BTreeSet<_>>();
    for value in report["operations"].as_array().ok_or(TargetFailure::MissingBatch)? {
        match value["kind"].as_str() {
            Some("shape") => {
                let id = value["id"].as_str().ok_or(TargetFailure::MissingId)?;
                if !ids.insert(id.into()) { return Err(TargetFailure::DuplicateId); }
            }
            Some("property") => {
                if !value["layer"].as_str().is_some_and(|id| ids.contains(id)) {
                    return Err(TargetFailure::UnboundLayer);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn prepare(host: &mut Host, s: &Session, origin: &Origin, report: Value) -> Result<(Client,Reply),String> {
    if !origin.current(s) { return Err("Stale target; send again".into()); }
    let batch = validate_report(report)?;
    validate_targets(&batch, s.document().composition().layers.iter().map(|layer| layer.id.as_str())).map_err(|failure| failure.message())?;
    let resources=crate::creative::Resources::new(&std::env::temp_dir().canonicalize().map_err(|e|e.to_string())?,Default::default()).map_err(|e|e.to_string())?;
    let scope=std::slice::from_ref(&origin.comp);
    let mut grant=Grant::read_only(s,scope).map_err(|e|e.to_string())?;
    grant.allow_creative(s,scope,resources,false).map_err(|e|e.to_string())?;
    let client=host.connect(s,grant).map_err(|e|e.to_string())?;
    let reply=client.invoke(Invocation {version:1,session_id:origin.session,expected_revision:origin.revision,
        capability:"creative.edit".into(),arguments:json!({"compositionId":origin.comp,"operation":batch})})
        .map_err(|e|e.to_string())?;
    Ok((client,reply))
}
#[test]
fn one_direct_batch_prototype_commits_exact_solids_and_stagger_or_opacity_with_one_undo() {
    let sr=schema();
    let supported: Vec<&str> = sr["properties"]["operations"]["items"]["oneOf"].as_array().unwrap().iter()
        .filter_map(|op| op["properties"]["kind"]["const"].as_str()).collect();
    assert_eq!(supported, ["createSolid", "shape", "property", "stagger"]);
    let mut s=Session::new(crate::editor::blank()).unwrap();
    let origin = Origin::capture(&s);
    let before=s.snapshot().document;
    let mut host=Host::default();
    let mut ops=(0..3).map(|i|json!({"kind":"shape","id":format!("solid-{i}"),"name":format!("Solid {i}"),
        "position":[100*i,75],"size":[80,40],"color":[1,0,0,1]})).collect::<Vec<_>>();
    ops.push(json!({"kind":"stagger","layers":["solid-0","solid-1","solid-2"],"property":"rotation","from":0,"to":120,
        "start":{"num":0,"den":1},"duration":{"num":1,"den":1},"step":{"num":1,"den":2},"interpolation":"linear"}));
    let (client,reply)=prepare(&mut host,&s,&origin,json!({"operations":ops})).unwrap();
    let id=client.id();
    host.poll_mut(&mut s);
    let crate::capabilities::live::Response::Prepared(v)=reply.try_recv().unwrap().unwrap() else {panic!("expected scratch")};
    let ticket=v["previewId"].as_u64().unwrap();
    assert!(host.pending_allows_simple_comp_auto_apply(&s,id,ticket,&origin.comp));
    assert_eq!(s.snapshot().document,before);
    assert!(s.history().actions.is_empty());
    host.approve(&mut s,id,ticket,"Bounded native batch").unwrap();
    for i in 0..3 {
        let layer=s.document().composition().layers.iter().find(|l|l.id==format!("solid-{i}")).unwrap();
        assert_eq!(layer.position,[100.*f64::from(i),75.]);
        assert_eq!(layer.tracks[0].keys[0].time.seconds(),f64::from(i)/2.);
        assert_eq!(layer.tracks[0].keys[1].time.seconds(),1.+f64::from(i)/2.);
    }
    assert_eq!(s.history().actions.len(),1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document,before);
    let layer=s.document().composition().layers[0].id.clone();
    let report=json!({"operations":[{"kind":"property","layer":layer,"property":"opacity","value":0.41}]});
    assert!(prepare(&mut host,&s,&origin,report.clone()).is_err());
    let origin=Origin::capture(&s);
    let (client,reply)=prepare(&mut host,&s,&origin,report.clone()).unwrap();
    let id=client.id();
    host.poll_mut(&mut s);
    let crate::capabilities::live::Response::Prepared(v)=reply.try_recv().unwrap().unwrap() else {panic!("expected scratch")};
    let ticket=v["previewId"].as_u64().unwrap();
    assert!(host.pending_allows_simple_comp_auto_apply(&s,id,ticket,&origin.comp));
    assert_eq!(s.snapshot().document,before);
    host.approve(&mut s,id,ticket,"Opacity").unwrap();
    assert!((s.document().composition().layers[0].opacity-0.41).abs()<1e-9);
    assert_eq!(s.history().current,1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document,before);
    let origin=Origin::capture(&s);
    let (revoked,late)=prepare(&mut host,&s,&origin,report.clone()).unwrap();
    host.disconnect(revoked.id());
    host.poll_mut(&mut s);
    assert!(!matches!(late.try_recv(),Ok(Ok(crate::capabilities::live::Response::Prepared(_)))));
    assert!(host.pending_summary(&s,revoked.id()).is_none());
    assert_eq!(s.snapshot().document,before);
    assert!(validate_report(json!({"operations":[{"kind":"remove","layer":layer}]})).is_err());
    assert!(validate_report(json!({"compositionId":"other","operations":report["operations"]})).is_err());
}

#[test]
fn pilot_gate_requires_marked_profile_when_opted_in() {
    let Some(expected) = std::env::var_os("AFS_TEST_EXPECT_PILOT") else { return; };
    assert_eq!(enabled(), expected == "1");
    let schema=crate::agents::work_order::schema(&[]);
    assert_eq!(schema["properties"].get("directBatch").is_some(),expected=="1");
}

#[cfg(test)]
#[test]
fn inline_motion_uses_exact_canvas_frames_and_rejects_conflicting_or_unbounded_values() {
    use crate::document::Time;
    let canvas=json!({"width":1920,"height":1080,"fps":{"num":24000,"den":1001},"duration":{"num":10,"den":1}});
    let solid=json!({"kind":"createSolid","id":"taper","name":"Taper","size":[100,80],"color":[0.1,0.4,0.5,1.0],
        "placement":{"anchor":"center"},"motion":{"property":"opacity","from":0.2,"to":0.7,"interpolation":"linear","timing":{"unit":"frames","first":3,"last":39}}});
    let mut batch=json!({"operations":[solid]});
    compile_inline_solids(&mut batch,&canvas).unwrap();
    assert_eq!(batch["operations"][0]["position"],json!([910.,500.]));
    assert_eq!(batch["operations"][1]["layers"],json!(["taper"]));
    assert_eq!(batch["operations"][1]["start"], serde_json::to_value(Time::new(3003,24000).unwrap()).unwrap());
    assert_eq!(batch["operations"][1]["duration"], serde_json::to_value(Time::new(36036,24000).unwrap()).unwrap());
    assert!(validate_report(batch).is_ok());

    for (key,invalid,expected) in [
        ("timing",json!({"unit":"frames","first":39,"last":3}),"batch_inline_timing"),
        ("timing",json!({"unit":"frames","first":3,"last":240}),"batch_inline_timing"),
        ("timing",json!({"unit":"frames","first":3,"last":i64::MAX}),"batch_inline_timing"),
        ("timing",json!({"unit":"seconds","first":{"num":1,"den":0},"last":{"num":1,"den":1}}),"batch_inline_timing"),
        ("timing",json!({"unit":"frames","first":3.5,"last":39}),"batch_inline_shape"),
        ("to",json!(2.0),"batch_inline_values"),
    ] {
        let mut bad=solid.clone();
        bad["motion"][key]=invalid;
        assert_eq!(compile_inline_solids(&mut json!({"operations":[bad]}),&canvas).unwrap_err().1,expected);
    }
    assert_eq!(compile_inline_solids(&mut json!({"operations":[solid,{"kind":"property","layer":"taper","property":"opacity","value":0.5}]}),&canvas).unwrap_err().1,"batch_inline_values");
    let mut bad=solid;
    bad["opacity"]=json!(0.5);
    assert_eq!(compile_inline_solids(&mut json!({"operations":[bad]}),&canvas).unwrap_err().1,"batch_inline_values");
}

#[cfg(test)]
#[test]
fn private_scope_only_offers_detached_properties_on_exact_existing_targets() {
    fn find_kind(wire: &Value, kind: &str) -> Option<Value> {
        wire["properties"]["operations"]["items"]["oneOf"].as_array().unwrap().iter()
            .find(|op| op["properties"]["kind"]["const"]==kind).cloned()
    }
    let empty=scoped_wire_schema(&[]);
    assert!(find_kind(&empty,"property").is_none());
    for kind in ["createSolid","shape","stagger"] {
        assert!(find_kind(&empty,kind).is_some(), "{kind}");
    }
    let in_scope=[json!({"id":"layer-a","name":"Shared Name"}),json!({"id":"layer-b","name":"Shared Name"})];
    let p=find_kind(&scoped_wire_schema(&in_scope),"property").unwrap();
    assert_eq!(p["properties"]["layer"]["enum"],json!(["layer-a","layer-b"]));
    for (id,accepted) in [("layer-a",true),("layer-b",true),("Shared Name",false),("foreign",false),("new-inline",false)] {
        let raw=json!({"operations":[{"kind":"property","layer":id,"property":"opacity","value":0.5}]});
        assert_eq!(validate_model_existing_properties(&raw,&in_scope).is_ok(),accepted,"{id}");
        assert_eq!(validate_model_existing_properties(&raw,&[]).unwrap_err().reason(),"batch_layer_unbound");
    }
    // An inline opacity can still be compiled into a native property; only raw
    // model actions, not host-generated native ops, are restricted to existing targets.
    let mut raw=json!({"operations":[{"kind":"createSolid","id":"new-inline","name":"Solid",
        "placement":{"anchor":"center"},"size":[32,24],"color":[1,0,0,1],"opacity":0.5}]});
    assert!(validate_model_existing_properties(&raw,&[]).is_ok());
    compile_inline_solids(&mut raw,&json!({"width":640,"height":480,"fps":{"num":24,"den":1},"duration":{"num":4,"den":1}})).unwrap();
    assert_eq!(raw["operations"][1]["layer"],"new-inline");
    assert!(validate_targets(&raw,std::iter::empty()).is_ok());
}

#[cfg(test)]
#[test]
fn grounded_requested_motion_must_survive_the_native_plan() {
    use super::work_order::MotionAffordance::{Opacity,Rotation};
    let correct=json!({"operations":[{"kind":"shape"},{"kind":"stagger","property":"opacity"}]});
    assert!(verify_requested_flat_motion(correct.clone(),&std::collections::BTreeSet::from([Opacity])).is_ok());
    assert_eq!(verify_requested_flat_motion(correct.clone(),&std::collections::BTreeSet::from([Rotation])).unwrap_err().1,
      "direct_plan_motion_coverage");
    assert!(verify_requested_flat_motion(correct,&std::collections::BTreeSet::new()).is_err());
    assert!(verify_requested_flat_motion(json!({"operations":[{"kind":"shape"}]}),&std::collections::BTreeSet::from([Opacity])).is_err());
}

#[cfg(test)]
#[test]
fn flat_fill_preserves_exact_srgb_and_requires_explicit_alpha() {
    use serde_json::json;
    let f=fill_linear_from_brief("#00a0ff","Make it bright blue.").unwrap();
    assert_eq!((f[0],f[2],f[3]),(0.0,1.0,1.0));
    assert!((f[1]-0.3515325995).abs()<1e-8);
    let f=fill_linear_from_brief("#00A0ff80","Use precisely #00a0FF80.").unwrap();
    assert_eq!(f[3],128.0/255.0);
    assert_eq!(fill_linear_from_brief("#00a0ff80","Fade it from 50% opacity.").unwrap_err().1,"direct_plan_color_evidence");
    assert_eq!(fill_linear_from_brief("#00a0ff","Use precisely #00A0ff80.").unwrap_err().1,"direct_plan_color_evidence");
    assert_eq!(fill_linear_from_brief("#ffffff","保持 #00a0ff。").unwrap_err().1,"direct_plan_color_evidence");
    assert!(fill_linear_from_brief("#🌵éblue","No swatch.").is_err());
    let mut row=json!({"name":"Solid", "width":64,"height":32,"centered":true,"x":0,"y":0,
        "fillSrgb":"#ff8000","opacity":0.1,
        "track":{"property":"opacity","firstFrame":6,"lastFrame":30,"firstValue":0.1,"lastValue":0.9,"interpolation":"linear"}});
    let canvas=json!({"width":640,"height":480,"fps":{"num":24,"den":1},"duration":{"num":4,"den":1}});
    assert_eq!(compile_flat_solid_plan(json!({"solids":[row.clone()]}),&canvas,"Use #FF8000.").unwrap_err().1,"direct_plan_opacity_conflict");
    row["opacity"]=json!(null);
    let compiled=compile_flat_solid_plan(json!({"solids":[row]}),&canvas,"Use #ff8000.").unwrap();
    assert_eq!(compiled["operations"][0]["color"][3],1.0);
    assert_eq!(compiled["operations"][1]["property"],"opacity");
}
