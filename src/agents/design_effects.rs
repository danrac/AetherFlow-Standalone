//! Compact host-owned vocabulary for ordinary built-in GPU design effects.
//! The model chooses an installed effect and numeric overrides; the host
//! constructs the native instance and fills its required fields from verified defaults.
use crate::plugin_api::{EffectPluginManifest,GPU_EFFECT_KIND};
use serde_json::{json,Value};

pub(super) const PROPERTIES:&[&str]=&["position","size","scale","rotation","color","opacity","visible","edgeFeather","name"];
const DESIGN_EFFECTS:&[&str]=&["gradient","four-color-gradient","noise","add-grain","fractal-noise","blur","glow","drop-shadow","surface-spotlight","light-sweep","color-grading","vignette","vr-chromatic-aberrations","vr-digital-glitch","grid","repeat-tile"];

pub(super) fn enabled_catalog(extra:&[String])->Vec<EffectPluginManifest> {
    let plugins=crate::plugin_api::external_effect_plugins();
    DESIGN_EFFECTS.iter().map(|s|format!("com.aetherflow.builtin.{s}")).chain(extra.iter().cloned())
        .filter_map(|id|plugins.iter().find(|(p,enabled)|*enabled && p.manifest.id==id && id.starts_with("com.aetherflow.builtin.") && p.manifest.implementation.kind==GPU_EFFECT_KIND).map(|(p,_)|p.manifest.clone()))
        .fold(Vec::<EffectPluginManifest>::new(),|mut result,p|{if result.len()<20 && !result.iter().any(|v|v.id==p.id){result.push(p);}result})
}
pub(super) fn facts(catalog:&[EffectPluginManifest])->Value {
    let mut choices=catalog.iter().map(|m|json!({"kind":m.id,"name":m.name,
        "overrides":m.parameters.iter().filter(|p|matches!(p.value_type.as_str(),"number"|"integer"))
            .map(|p|json!([p.id,p.value_type,p.minimum,p.maximum,p.default])).collect::<Vec<_>>() })).collect::<Vec<_>>();
    choices.push(json!({"kind":crate::rain_glass::KIND,"name":"Rain on Glass","description":"Refract an existing layer through moving droplets on a glass surface. Optional rainInputs are separate same-composition 2D layer IDs without matte or rain effects.","rainInputs":["background","reflection","mask"],"overrides":crate::rain_glass::CONTROLS.iter().map(|&(k,_,d,lo,hi)|json!([k,if crate::rain_glass::discrete(k){"integer"}else{"number"},lo,hi,d])).collect::<Vec<_>>() }));
    Value::Array(choices)
}
/// The native Effect model includes persistence, animation, asset and other
/// data not appropriate for static art direction. Replace its permissive
/// object hint with a bounded proposal schema, including nested batch items.
pub(super) fn project_schema(schema:&mut Value,catalog:&[EffectPluginManifest]) {
    let Some(branches)=schema["oneOf"].as_array_mut() else {return;};
    for branch in branches.iter_mut() {
        match branch["properties"]["kind"]["const"].as_str() {
            Some("batch")=>project_schema(&mut branch["properties"]["operations"]["items"],catalog),
            Some("property")=>{
                branch["properties"]["property"]["enum"]=json!(PROPERTIES);
                branch["description"]=json!("Static layer edit. Use property position (canvas anchor pixels), size, scale, rotation, color (linear RGBA or #hex), opacity, visibility, feather or name. Geometry observation names like positionPx and colorLinear are not tool names.");
            }
            Some("effects")=>{
                branch["properties"]["effects"]=json!({"type":"array","maxItems":6,"items":{
                    "type":"object","additionalProperties":false,"required":["kind"],"properties":{
                        "enabled":{"type":"boolean","description":"Set false to disable a named effect in a replacement stack; default true."},
                        "kind":{"type":"string","enum":catalog.iter().map(|m|m.id.as_str()).chain([crate::rain_glass::KIND]).collect::<Vec<_>>()},
                        "rainInputs":{"type":"object","additionalProperties":false,"description":"Only for rain_glass. Omit for the layer itself.","properties":{"background":{"type":"string"},"reflection":{"type":"string"},"mask":{"type":"string"}}},
                        "params":{"type":"object","additionalProperties":{"type":"number"},"description":"Only overrides listed for this exact kind in verifiedEffectChoices: [id,type,min,max,default]. Integer parameters require integers; never invent or fill all overrides. Include amount only if listed."}}}});
                branch["description"]=json!("Replace the entire existing static effect stack with verified built-in IDs. Use effects: [] to remove all effects (ideal when the only effect is the one obscuring a text layer). For a replacement effect use kind, optional enabled:false to disable, and optional params from exact typed overrides. Keep unrelated effects; never recreate the same offending effect when critique calls for removal. No universal amount; native defaults fill omitted parameters.");
            }
            _=>{}
        }
    }
}
fn numeric(value:&Value,param:&crate::plugin_api::ParameterSchema)->Result<f64,String>{
    let n=value.as_f64().filter(|n|n.is_finite()).ok_or_else(||format!("{} must be a finite number",param.id))?;
    if !matches!(param.value_type.as_str(),"number"|"integer") || (param.value_type=="integer" && n.fract()!=0.)
       || param.minimum.as_ref().and_then(Value::as_f64).is_some_and(|min|n<min)
       || param.maximum.as_ref().and_then(Value::as_f64).is_some_and(|max|n>max) {
        return Err(format!("{} expects {} in [{},{}]",param.id,param.value_type,param.minimum.as_ref().map(Value::to_string).unwrap_or("unbounded".into()),param.maximum.as_ref().map(Value::to_string).unwrap_or("unbounded".into())));
    }
    Ok(n)
}
fn compile_effect(value:&Value,catalog:&[EffectPluginManifest])->Result<Value,String> {
    let object=value.as_object().ok_or("effect must be an object")?;
    let kind=value["kind"].as_str().ok_or("effect kind is required")?;
    if kind==crate::rain_glass::KIND{
        if object.keys().any(|k|!matches!(k.as_str(),"kind"|"params"|"enabled"|"rainInputs")){return Err("Unknown surface field".into())}
        let mut e=crate::effects::new_effect(kind);
        if let Some(v)=value.get("enabled"){e.enabled=v.as_bool().ok_or("Expected enabled flag")?;}
        if let Some(v)=value.get("rainInputs"){
            for (k,v) in v.as_object().ok_or("Expected rainInputs object")?{
                if !crate::rain_glass::INPUTS.iter().any(|x|x.0==k){return Err(format!("Unknown rain input {k}"))}
                e.rain_inputs.insert(k.clone(),v.as_str().filter(|id|!id.trim().is_empty()).ok_or("Expected source layer ID")?.into());
            }
        }
        if let Some(v)=value.get("params"){
            for(k,v)in v.as_object().ok_or("Expected control object")?{
                let &(_,_,_,lo,hi)=crate::rain_glass::CONTROLS.iter().find(|r|r.0==k).ok_or_else(||format!("Unknown rain control {k}"))?;
                let n=v.as_f64().ok_or("Expected numeric parameter")?;
                if !(lo..=hi).contains(&n)||crate::rain_glass::discrete(k)&&n.fract()!=0.{return Err(format!("Invalid {k}"))}
                e.params.insert(k.clone(),n);
            }
        }
        if e.params["left"]>e.params["right"]||e.params["top"]>e.params["bottom"]||e.params["radius_min"]>e.params["radius_max"]{return Err("Invalid glass bounds or bead radius interval".into())}
        return serde_json::to_value(e).map_err(|e|e.to_string());
    }
    // Unambiguous native aliases only, and only if the canonical registered ID
    // was exposed to this exact design pass. Never infer unavailable effects.
    let canonical=if kind.starts_with("com.aetherflow.builtin."){kind.to_owned()}else{format!("com.aetherflow.builtin.{kind}")};
    let manifest=catalog.iter().find(|m|m.id==canonical).ok_or_else(||format!("{kind} is not an exposed enabled native effect. Choose a kind from verifiedEffectChoices or inspect an exact installed effect."))?;
    if let Some(k)=object.keys().find(|k|!matches!(k.as_str(),"kind"|"amount"|"params"|"enabled")) {
        return Err(format!("Unknown effect field {k}. Use kind and optional params with exact numeric parameter IDs."));
    }
    let mut effect=crate::effects::new_effect(&manifest.id);
    effect.id=None; effect.enabled=value.get("enabled").map(|v|v.as_bool().ok_or("enabled must be boolean")).transpose()?.unwrap_or(true);
    // Manifest defaults are authoritative even when this helper is unit-tested
    // against a shipped descriptor not present in the running registry.
    effect.params=manifest.parameters.iter().filter(|p|p.id!="amount").filter_map(|p|p.default.as_f64().map(|n|(p.id.clone(),n))).collect();
    let declared_amount=manifest.parameters.iter().find(|p|p.id=="amount");
    if let Some(p)=declared_amount {
        effect.amount=numeric(value.get("amount").unwrap_or(&p.default),p)?;
    }else if value.get("amount").is_some(){return Err(format!("{kind} has no amount parameter; use its declared params"));}
    if let Some(params)=value.get("params") {
        for (key,raw) in params.as_object().ok_or("params must be an object of numeric overrides")? {
            let p=manifest.parameters.iter().find(|p|p.id==*key).ok_or_else(||format!("Unknown {kind} parameter {key}; use only exact parameter IDs in verifiedEffectChoices"))?;
            if key=="amount" {
                if value.get("amount").is_some(){return Err("Specify amount once, inside params".into());}
                effect.amount=numeric(raw,p)?;
            } else {
                effect.params.insert(key.clone(),numeric(raw,p)?);
            }
        }
    }
    serde_json::to_value(effect).map_err(|e|e.to_string())
}
/// Translate only unit-explicit semantic aliases and verified effects; native
/// scope and operation validation still execute afterward.
pub(super) fn compile_revision(operation:&mut Value,catalog:&[EffectPluginManifest])->Result<(),String> {
    fn one(op:&mut Value,catalog:&[EffectPluginManifest])->Result<(),String>{
        if op["kind"]=="property" {
            match op["property"].as_str(){Some("positionPx")=>op["property"]=json!("position"),Some("colorLinear")=>op["property"]=json!("color"),_=>{}}
        }
        if op["kind"]=="effects" {
            let list=op["effects"].as_array().ok_or("effects must be an array")?;
            if list.len()>6{return Err("A design revision may use at most six effects per layer".into());}
            let effects=list.iter().enumerate().map(|(i,v)|compile_effect(v,catalog).map_err(|e|format!("effects[{i}]: {e}"))).collect::<Result<Vec<_>,_>>()?;
            op["effects"]=json!(effects);
        }
        Ok(())
    }
    let mut compiled=operation.clone();
    if compiled["kind"]=="batch" {
        for (i,op) in compiled["operations"].as_array_mut().ok_or("Missing revision batch operations")?.iter_mut().enumerate(){one(op,catalog).map_err(|e|format!("operations[{i}]: {e}"))?;}
    } else {one(&mut compiled,catalog)?;}
    *operation=compiled;Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effect_defaults_and_native_bounds_compile_without_guessing() {
        let noise=crate::plugin_api::shipped_gpu_effect_manifest("com.aetherflow.builtin.noise").unwrap().clone();
        let glow=crate::plugin_api::shipped_gpu_effect_manifest("com.aetherflow.builtin.glow").unwrap().clone();
        let catalog=vec![noise,glow];
        let mut value=json!({"kind":"batch","operations":[{"kind":"property","layer":"title","property":"positionPx","value":[640,360]},{"kind":"effects","layer":"bg","effects":[{"kind":"noise","amount":5},{"kind":"com.aetherflow.builtin.glow","amount":1,"params":{"radius":24}}]}]});
        compile_revision(&mut value,&catalog).unwrap();
        assert_eq!(value["operations"][0]["property"],"position");
        let effects:Vec<crate::document::Effect>=serde_json::from_value(value["operations"][1]["effects"].clone()).unwrap();
        assert_eq!(effects[0].kind,"com.aetherflow.builtin.noise");assert!(effects[0].enabled);assert_eq!(effects[0].amount,5.);
        assert_eq!(effects[1].params["radius"],24.);
        for bad in [json!({"kind":"scanlines"}),json!({"kind":"noise","amount":1000}),json!({"kind":"noise","params":{"intensity":0.3}}),json!({"kind":"glow","parameters":{"radius":20}})] {
            let mut op=json!({"kind":"effects","layer":"bg","effects":[bad]});let orig=op.clone();assert!(compile_revision(&mut op,&catalog).is_err());assert_eq!(op,orig);
        }
    }

    #[test]
    fn model_effect_schema_has_no_universal_amount() {
        let noise=crate::plugin_api::shipped_gpu_effect_manifest("com.aetherflow.builtin.noise").unwrap().clone();
        let glitch=crate::plugin_api::shipped_gpu_effect_manifest("com.aetherflow.builtin.vr-digital-glitch").unwrap().clone();
        let catalog=vec![noise,glitch];
        let mut schema=json!({"oneOf":[{"properties":{"kind":{"const":"effects"}}}]});
        project_schema(&mut schema,&catalog);
        assert!(schema["oneOf"][0]["properties"]["effects"]["items"]["properties"].get("amount").is_none());
        let mut op=json!({"kind":"effects","layer":"title","effects":[{"kind":"vr-digital-glitch"},{"kind":"noise","params":{"amount":5}}]});
        compile_revision(&mut op,&catalog).unwrap();
        assert_eq!(op["effects"][1]["amount"],5.0);
        let mut bad=json!({"kind":"effects","layer":"title","effects":[{"kind":"vr-digital-glitch","params":{"amount":100}}]});
        let initial=bad.clone();
        assert!(compile_revision(&mut bad,&catalog).is_err());assert_eq!(bad,initial);
        // Exact morning model proposal, minus the misleading universal amount:
        // its seed was independently invalid; do not silently clamp it.
        let mut replay=json!({"kind":"effects","layer":"title","effects":[{"kind":"vr-digital-glitch","params":{"amplitude":250,"bands":8,"evolution":0,"feather":60,"layout":2,"noise":60,"noise_size":40,"pitch":30,"radius":90,"rate":48,"scanlines":70,"seed":12345,"spacing":30,"split":20,"target_pan":-180,"target_tilt":-45,"yaw":45}}]});
        let initial=replay.clone();
        assert!(compile_revision(&mut replay,&catalog).unwrap_err().contains("seed"));
        assert_eq!(replay,initial);
        // Omitted seed uses the actual registered default, all other choices preserved.
        replay["effects"][0]["params"].as_object_mut().unwrap().remove("seed");
        compile_revision(&mut replay,&catalog).unwrap();
        assert_eq!(replay["effects"][0]["params"]["scanlines"],70.0);
        assert_eq!(replay["effects"][0]["params"]["seed"],0.0);
        let mut remove=json!({"kind":"effects","layer":"title","effects":[]});
        compile_revision(&mut remove,&catalog).unwrap();
        assert_eq!(remove["effects"],json!([]));
        let mut disable=json!({"kind":"effects","layer":"title","effects":[{"kind":"noise","enabled":false}]});
        compile_revision(&mut disable,&catalog).unwrap();
        assert_eq!(disable["effects"][0]["enabled"],false);
        let rows=facts(&catalog);
        assert!(rows[0]["overrides"].as_array().unwrap().iter().any(|p|p[0]=="amount" && p[1].is_string() && p.as_array().unwrap().len()==5));
        let mut duplicate=json!({"kind":"effects","layer":"title","effects":[{"kind":"noise","amount":5,"params":{"amount":6}}]});
        assert!(compile_revision(&mut duplicate,&catalog).is_err());
    }
}

#[test]
fn rain_glass_native_revision(){
    let mut op=json!({"kind":"effects","layer":"pane","effects":[{"kind":"rain_glass","rainInputs":{"reflection":"neon"},"params":{"speed":89,"density":0.8}}]});
    compile_revision(&mut op,&[]).unwrap();
    let e:crate::document::Effect=serde_json::from_value(op["effects"][0].clone()).unwrap();
    assert_eq!(e.rain_inputs["reflection"],"neon");
    assert_eq!(e.params["speed"],89.);
    for item in [json!({"kind":"rain_glass","params":{"speed":-1}}),json!({"kind":"rain_glass","params":{"seed":1.5}}),json!({"kind":"rain_glass","rainInputs":{"bogus":"bad"}}),json!({"kind":"rain_glass","params":{"left":70,"right":20}})]{
        assert!(compile_effect(&item,&[]).is_err())
    }
}
