//! Shared implemented session capabilities. Coverage is intentionally explicit.
use crate::{session::Session, Result};
use serde_json::{json, Value};
pub mod control;
pub mod dispatch;
pub mod ipc;
pub mod operator_launch;
pub mod paired_operator;
pub mod preview_artifact;
pub mod live;
pub mod external_prompts;
pub mod vision_review;
pub mod spatial_blueprint;
mod accepted_preview_witness;
pub(crate) mod fast_review;
pub fn registry() -> Value {
    let convention = "History indices identify retained in-memory states, not frame numbers. Expected revision is mandatory for navigation.";
    let mut registry = json!({"version":1,"coverage":"history metadata slice; validated document transactions and explicit desktop Python are integrated, but their full capability schemas, jobs and exports are not yet covered","capabilities":[
        {"id":"history.inspect","version":1,"description":"Inspect retained actions and current state","parameters":{"type":"object","additionalProperties":false},"result":{"type":"object","required":["revision","current","limit","actions"]},"units":convention,"preconditions":[],"sideEffects":[],"permissions":"inspect","undo":"none","errors":[]},
        {"id":"history.goto","version":1,"description":"Restore a retained state without destroying redo","parameters":{"type":"object","required":["expectedRevision","index"],"properties":{"expectedRevision":{"type":"integer","minimum":0},"index":{"type":"integer","minimum":0}},"additionalProperties":false},"result":{"type":"object","required":["revision"]},"units":convention,"preconditions":["current revision","retained state"],"sideEffects":["document restoration","revision invalidates prior job inputs"],"permissions":"reversible-document-edit","undo":"navigate to prior retained index","errors":["REVISION_CONFLICT","HISTORY_RANGE","REVISION_OVERFLOW"]}
    ]});
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"layer.expression", "version":1, "description":"Set, bypass or remove a scalar expression on an active-composition layer",
        "parameters":{"type":"object","required":["expectedRevision","layer","property","value"],"additionalProperties":false,"properties":{
            "expectedRevision":{"type":"integer","minimum":0}, "layer":{"type":"string","minLength":1,"maxLength":128},
            "property":{"enum":crate::expressions::PROPERTIES},
            "value":{"oneOf":[{"type":"null"},{"type":"object","required":["version","enabled","source"],"additionalProperties":false,"properties":{"version":{"const":1},"enabled":{"type":"boolean"},"source":{"type":"string","minLength":1,"maxLength":1024}}}]}
        }},
        "result":{"type":"object","required":["revision"]},
        "units":"Composition seconds; position pixels; scale ratios; rotation degrees; opacity 0..1. sin/cos arguments radians. Same-layer references only.",
        "preconditions":["current revision","existing layer in active composition","valid bounded expression without cycles"],
        "sideEffects":["document expression edit","render cache revision invalidation"],"permissions":"reversible-document-edit","undo":"one atomic batch",
        "errors":["REVISION_CONFLICT","MISSING_OBJECT","UNSUPPORTED_PROPERTY","EXPRESSION_ERROR"],
        "command":{"op":"expression","handler":"capabilities::apply / session::Command::Expression"}
    }));
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"scene.primitive.create", "version":1,
        "description":"Create a native geometry project source and a selected-composition 3D instance",
        "parameters":{"type":"object","required":["expectedRevision","kind"],"additionalProperties":false,"properties":{"expectedRevision":{"type":"integer","minimum":0},"kind":{"enum":["cube","sphere","cylinder","plane"]}}},
        "result":{"type":"object","required":["revision"]},
        "units":"Geometry normalized to +/-1; existing mesh layer size/scale determines world size; positioned at composition center, Z=0",
        "preconditions":["current revision","project item/layer capacity"], "sideEffects":["creates project source and layer","enables 3D transforms and default authored material"],
        "permissions":"reversible-document-edit","undo":"one atomic command", "errors":["REVISION_CONFLICT","INVALID_GEOMETRY","LIMIT_EXCEEDED"],
        "command":{"op":"addPrimitive","handler":"capabilities::apply / session::Command::AddPrimitive"}
    }));
    for (id, description, parameters, op) in [
        (
            "scene.camera.fromView",
            "Create and activate a new camera from an editor perspective; preserve existing camera animation",
            json!({"type":"object","required":["view"],"additionalProperties":false,"properties":{"view":{"type":"object","required":["target","yaw","pitch","distance"],"additionalProperties":false,"properties":{"target":{"type":"array","items":{"type":"number","minimum":-1000000,"maximum":1000000},"minItems":3,"maxItems":3},"yaw":{"type":"number","minimum":-360,"maximum":360},"pitch":{"type":"number","minimum":-89,"maximum":89},"distance":{"type":"number","minimum":2,"maximum":100000},"roll":{"type":"number","minimum":-36000,"maximum":36000},"focal":{"type":["number","null"],"minimum":1,"maximum":100000}}}}}),
            "cameraFromView",
        ),
        (
            "scene.camera.activate",
            "Select one render camera or the default camera using camera-layer visibility",
            json!({"type":"object","required":["layer"],"additionalProperties":false,"properties":{"layer":{"type":["string","null"]}}}),
            "activateCamera",
        ),
    ] {
        registry["capabilities"].as_array_mut().unwrap().push(json!({
            "id":id,"version":1,"description":description,"parameters":parameters,
            "result":{"type":"object","required":["revision"]},"units":"World composition pixels; XYZ Euler degrees; rational composition time. New camera focal distance is 1.5 times maximum composition dimension.",
            "preconditions":["Active composition; expected revision; referenced camera in this composition"],
            "sideEffects":["Authoritative camera layer/visibility edit; preview invalidation"],"permissions":"document-edit","undo":"One atomic action; existing keys preserved",
            "errors":["REVISION_CONFLICT","MISSING_CAMERA","INVALID_VALUE","LIMIT_EXCEEDED"],
            "command":{"op":op,"handler":"capabilities::apply / Session"}
        }));
    }
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"layer.textExtrusion","version":1,"description":"Enable, update or remove live text extrusion; preserve text editing and animation",
        "parameters":{"type":"object","required":["layer","value"],"additionalProperties":false,"properties":{"layer":{"type":"string"},"value":{"oneOf":[{"type":"null"},{"type":"object","required":["version","depth","side_color"],"additionalProperties":false,"properties":{"version":{"const":1},"depth":{"type":"number","minimum":0.1,"maximum":1000},"side_color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}}}}]}}},
        "result":{"type":"object","required":["revision"]},"units":"Depth in source-image pixels into negative local Z; side color is linear RGB; text XY uses the existing source pixel/anchor convention",
        "preconditions":["Active composition text layer; readable portable outlines; zero stroke; no masks/spatial effects; expected revision"],
        "sideEffects":["Enables spatial 3D on creation; derived geometry and preview invalidation"],"permissions":"document-edit","undo":"One atomic transaction; no mesh asset replaces text",
        "errors":["REVISION_CONFLICT","TEXT_GEOMETRY_ERROR","INVALID_VALUE"],"command":{"op":"textExtrusion","handler":"capabilities::apply / Session"}
    }));
    let props = &mut registry["capabilities"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()["parameters"]["properties"]["value"]["oneOf"][1]["properties"];
    props["bevel"] = json!({"type":["object","null"],"additionalProperties":false,"required":["width","depth","segments","controls"],"properties":{"width":{"type":"number","minimum":0.01,"maximum":100},"depth":{"type":"number","minimum":0.01,"description":"At most half extrusion depth"},"segments":{"type":"integer","minimum":1,"maximum":16},"smooth":{"type":"boolean"},"adaptive":{"type":"boolean","description":"Use certified variable width; newly enabled adaptive bevel defaults to regularized transitions."},"adaptiveTransition":{"enum":["regularized","legacy"],"description":"Optional native adaptive profile transition. New adaptive authoring defaults regularized; existing saved omission retains exact legacy geometry. Explicit legacy opt-out supported."},"controls":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1}},"description":"Monotone cubic handles [axial fraction,outward fraction]"}}});
    props["materials"] = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":["string","null"]},"description":"Shared text material IDs for front, back, sides and bevel; null inherits"});
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"text.material","version":1,"description":"Create or edit a shared native text-region surface material; remove only when unreferenced",
        "parameters":{"type":"object","required":["id","value"],"additionalProperties":false,"properties":{"id":{"type":"string"},"value":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["name","surface"],"properties":{"name":{"type":"string","minLength":1,"maxLength":256},"surface":{"type":"object","additionalProperties":false,"required":["enabled","color","roughness","specular","emission"],"properties":{"enabled":{"const":true},"color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},"roughness":{"type":"number","minimum":0,"maximum":1},"specular":{"type":"number","minimum":0,"maximum":1},"emission":{"type":"number","minimum":0,"maximum":100}}}}}]}}},
        "result":{"type":"object","required":["revision"]},"units":"Linear RGB; native Surface shading; material IDs are scoped to the text material library",
        "preconditions":["Expected revision; at most 64 named materials; deletion requires no remaining references"],"sideEffects":["All referencing text regions update; preview invalidation"],"permissions":"document-edit","undo":"One atomic transaction",
        "errors":["REVISION_CONFLICT","TEXT_GEOMETRY_ERROR"],"command":{"op":"textMaterial","handler":"capabilities::apply / Session"}
    }));
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"composition.sceneSamples","version":1,"description":"Set native 3D antialiasing for the active composition",
        "parameters":{"type":"object","required":["samples"],"additionalProperties":false,"properties":{"samples":{"enum":[1,4,16,64]}}},
        "result":{"type":"object","required":["revision"]},"units":"1 center sample, 2×2, 4×4 or 8×8 subpixel grid; per-sample depth; linear premultiplied resolve",
        "preconditions":["Active composition; expected revision"],"sideEffects":["Preview/render invalidation; CPU depth/fragment storage scales with sample count up to 64×"],
        "permissions":"document-edit","undo":"Atomic action","errors":["INVALID_VALUE","REVISION_CONFLICT"],"command":{"op":"sceneSamples","handler":"capabilities::apply / Session"}
    }));
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"layer.material","version":1,"description":"Edit conventional surface shading and shared composition directional lighting",
        "parameters":{"type":"object","required":["layer","surface","light"],"additionalProperties":false,"properties":{
            "layer":{"type":"string"},
            "surface":{"type":"object","additionalProperties":false,"required":["enabled","color","roughness","specular","emission"],"properties":{
                "mapping":{"type":"object","additionalProperties":false,"required":["address","scale","offset"],"properties":{"address":{"enum":["clamp","repeat","mirror"]},"scale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-64,"maximum":64}},"offset":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1024,"maximum":1024}}}},
                "filter":{"enum":["bilinear","trilinear"],"default":"bilinear"},"enabled":{"type":"boolean"},"smooth":{"type":"boolean","default":false},"imported_normals":{"type":"boolean","default":false},"texture":{"type":["string","null"],"description":"Image project item ID; native cube/sphere/cylinder or imported UV mesh, bilinear address mapping, bounded GPU evaluation with CPU fallback"},
                "color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},
                "roughness":{"type":"number","minimum":0,"maximum":1},"specular":{"type":"number","minimum":0,"maximum":1},"emission":{"type":"number","minimum":0,"maximum":100},"transmission":{"type":"number","minimum":0,"maximum":1,"default":0,"description":"Environment-based transmission tint; does not trace scene refraction or transparent shadows"}}},
            "light":{"type":"object","additionalProperties":false,"required":["ambient","intensity","color","direction"],"properties":{
                "environment":{"type":["object","null"],"additionalProperties":false,"required":["source","intensity","rotation"],"properties":{"source":{"type":"string","description":"Still image item with latitude/longitude radiance"},"intensity":{"type":"number","minimum":0,"maximum":100},"rotation":{"type":"number","minimum":-36000,"maximum":36000},"reflections":{"type":"number","minimum":0,"maximum":100,"default":0,"description":"Environment-image specular strength; roughness uses spatial mip blur"}}},
                "controller":{"type":["string","null"],"description":"Unparented 3D null layer in this composition; key-light rotation driver"},
                "fill":{"type":["object","null"],"additionalProperties":false,"required":["intensity","color","direction"],"properties":{
                    "intensity":{"type":"number","minimum":0,"maximum":100},
                    "color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},
                    "direction":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-1000000,"maximum":1000000}}}},
                "ambient":{"type":"number","minimum":0,"maximum":10},"intensity":{"type":"number","minimum":0,"maximum":100},
                "color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},
                "direction":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-1000000,"maximum":1000000}}}}}},
        "result":{"type":"object","required":["revision"]},"units":"Linear RGB; dimensionless shading controls; nonzero world-space surface-to-light direction. Smooth affects native primitive normals, not tessellation.",
        "preconditions":["Active composition layer; expected revision; smooth requires native primitive source; imported_normals requires imported mesh source"],
        "sideEffects":["Layer material and shared composition light change; preview invalidation"],"permissions":"document-edit","undo":"One atomic transaction",
        "errors":["INVALID_VALUE","MISSING_OBJECT","REVISION_CONFLICT"],"command":{"op":"material","handler":"capabilities::apply / Session"}
    }));
    registry["capabilities"].as_array_mut().unwrap().push(json!({
        "id":"composition.lightController","version":1,"description":"Create or select an unparented 3D null controlling key-light rotation",
        "parameters":{"type":"object","additionalProperties":false},"result":{"type":"object","required":["revision"]},
        "units":"Euler XYZ degrees using existing objectRotation keys; composition time; translation and scale do not affect directional light",
        "preconditions":["Active composition; expected revision"],"sideEffects":["Create null item/layer and bind key light unless already bound"],"permissions":"document-edit","undo":"One atomic transaction",
        "errors":["REVISION_CONFLICT","INVALID_VALUE","LIMIT_EXCEEDED"],"command":{"op":"addLightController","handler":"capabilities::apply / Session"}
    }));
    for (id, op, description, parameters) in [
        (
            "layer.light.create",
            "addSceneLight",
            "Create a non-rendering directional, point, spot, area or ambient light layer",
            json!({"type":"object","required":["kind"],"additionalProperties":false,"properties":{"kind":{"enum":["directional","point","spot","area","ambient"]}}}),
        ),
        (
            "layer.light.settings",
            "lightSettings",
            "Replace complete native light settings in active composition; use property/track for animation. For patch edits without resetting omitted values use scoped creative.edit lightSettings; light kind-specific controls are native-validated. Ambient cannot cast shadows; Area uses physical emitter size.",
            json!({"type":"object","required":["layer","value"],"additionalProperties":false,"properties":{"layer":{"type":"string"},"value":{"type":"object","required":["kind","intensity","color","distance","shadows","bias"],"additionalProperties":false,"properties":{"kind":{"enum":["directional","point","spot","area","ambient"]},"intensity":{"type":"number","minimum":0,"maximum":100},"color":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}},"distance":{"type":"number","minimum":1,"maximum":100000},"shadows":{"type":"boolean"},"bias":{"type":"number","minimum":0.0001,"maximum":10},"area_shape":{"enum":["rectangle","square","disk"]},"area_width":{"type":"number","minimum":1,"maximum":10000},"area_height":{"type":"number","minimum":1,"maximum":10000},"cone_angle":{"type":"number","minimum":1,"maximum":179},"cone_feather":{"type":"number","minimum":0,"maximum":100},"softness":{"type":"number","minimum":0,"maximum":10000},"shadow_samples":{"enum":[1,4,8,16]}}}}}),
        ),
    ] {
        registry["capabilities"].as_array_mut().unwrap().push(json!({"id":id,"version":1,"description":description,"parameters":parameters,"result":{"type":"object","required":["revision"]},"units":"Linear RGB; intensity multiplier; falloff distance and shadow bias in world units; XYZ degrees; rational composition time","preconditions":["Expected revision; active composition; up to eight unparented light layers"],"sideEffects":["Document light settings and preview change; native lights replace legacy direct key/fill contribution"],"permissions":"document-edit","undo":"Atomic transaction","errors":["INVALID_VALUE","MISSING_OBJECT","LIMIT_EXCEEDED","REVISION_CONFLICT"],"command":{"op":op,"handler":"capabilities::apply / Session"}}));
    }
    for capability in registry["capabilities"].as_array_mut().unwrap() {
        let id = capability["id"].as_str().unwrap_or("").to_string();
        if id == "text.material" {
            capability["parameters"]["properties"]["value"]["oneOf"][1]["properties"]["graph"] = json!({"type":["object","null"],"additionalProperties":false,"required":["workflow","node"],"properties":{"workflow":{"type":"string"},"node":{"type":"string"}},"description":"Optional live Material or Mesh Material node used as this text-region shader"});
        }
        if id == "layer.material" || id == "text.material" {
            let props = if id == "layer.material" {
                &mut capability["parameters"]["properties"]["surface"]["properties"]
            } else {
                &mut capability["parameters"]["properties"]["value"]["oneOf"][1]["properties"]
                    ["surface"]["properties"]
            };
            props["model"] =
                json!({"enum":["conventional","metallicRoughness"],"default":"conventional"});
            props["metallic"] = json!({"type":"number","minimum":0,"maximum":1,"default":0});
            props["ior"] = json!({"type":"number","minimum":1,"maximum":3,"default":1.5});
            props["emissionColor"] = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":100},"default":[1,1,1]});
            if id == "text.material" {
                props["texture"] = json!({"type":["string","null"],"description":"Albedo image asset ID for this editable text region; requires metallicRoughness"});
                props["maps"] = json!({"type":"object","additionalProperties":false,"properties":{"normal":{"type":["string","null"]},"roughness":{"type":["string","null"]},"metallic":{"type":["string","null"]},"occlusion":{"type":["string","null"]},"workflow":{"type":"object","description":"Live map output references workflow:<unique-node-id>:<matching-role>","additionalProperties":false,"properties":{"Image":{"type":"string"},"Normal":{"type":"string"},"Roughness":{"type":"string"},"Metallic":{"type":"string"},"Occlusion":{"type":"string"}}}}});
                props["mapping"] = json!({"type":"object","additionalProperties":false,"required":["address","scale","offset"],"properties":{"address":{"enum":["clamp","repeat","mirror"]},"scale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-64,"maximum":64}},"offset":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-1024,"maximum":1024}}}});
                props["filter"] = json!({"enum":["bilinear","trilinear"]});
                props["emission_color"] = props["emissionColor"].clone();
                props.as_object_mut().unwrap().remove("emissionColor");
            }

        }
        if capability["command"]["op"] == "lightSettings" {
            let props = &mut capability["parameters"]["properties"]["value"]["properties"];
            props["softness"] = json!({"type":"number","minimum":0,"maximum":10000,"default":0,"description":"Projected shadow spread: world-pixel radius for point; angular radius 0–15 degrees for directional"});
            props["shadow_samples"] = json!({"enum":[1,4,8,16],"default":1});
        }
    }
    registry["nativeDispatch"] = dispatch::contract();
    registry
}
pub fn history(session: &Session) -> crate::session::History {
    session.history()
}
pub fn history_goto(session: &mut Session, revision: u64, index: usize) -> Result<u64> {
    session.history_goto(revision, index)
}

/// A validated edit is tied to both session identity and revision, not just a frame.
/// Its commands are private; callers cannot replace them between preview and commit.
pub struct PreparedEdit {
    session: u64,
    revision: u64,
    commands: Vec<crate::session::Command>,
    summary: Value,
    scratch: std::sync::Arc<crate::document::Document>,
}
impl PreparedEdit {
    /// Validated immutable scratch state. The live document is never exposed mutably.
    pub fn scratch_document(&self) -> &crate::document::Document {
        &self.scratch
    }
    pub fn shared_scratch_document(&self) -> std::sync::Arc<crate::document::Document> {
        self.scratch.clone()
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.session == session.session_id() && self.revision == session.revision()
    }

    pub fn summary(&self) -> Value {
        self.summary.clone()
    }
}
pub fn prepare(
    session: &Session,
    revision: u64,
    commands: &[crate::session::Command],
) -> Result<PreparedEdit> {
    let before = session.snapshot();
    if before.revision != revision {
        return Err(crate::error(
            "REVISION_CONFLICT",
            "expectedRevision",
            "Inspect the current revision",
        ));
    }
    let mut scratch = Session::new(before.document.clone())?;
    scratch.apply(0, commands)?;
    let after = scratch.snapshot().document;
    let old: std::collections::BTreeMap<_, _> = before
        .document
        .compositions
        .iter()
        .flat_map(|c| c.layers.iter().map(|l| (&l.id, l)))
        .collect();
    let new: std::collections::BTreeMap<_, _> = after
        .compositions
        .iter()
        .flat_map(|c| c.layers.iter().map(|l| (&l.id, l)))
        .collect();
    let changed: Vec<_> = new
        .iter()
        .filter(|(id, l)| old.get(*id) != Some(*l))
        .map(|(id, _)| (*id).clone())
        .collect();
    let removed: Vec<_> = old
        .keys()
        .filter(|id| !new.contains_key(*id))
        .map(|id| (*id).clone())
        .collect();
    Ok(PreparedEdit {
        session: before.session_id,
        revision,
        commands: commands.to_vec(),
        scratch: std::sync::Arc::new(after.clone()),
        summary: json!({"prepared":true,"revision":revision,"commands":commands.len(),"changedLayers":changed,"removedLayers":removed,"projectItemsChanged":before.document.assets!=after.assets,"extensionsChanged":before.document.extensions!=after.extensions,"noChange":before.document==after}),
    })
}
pub fn commit(session: &mut Session, edit: PreparedEdit) -> Result<u64> {
    if session.snapshot().session_id != edit.session {
        return Err(crate::error(
            "SESSION_CONFLICT",
            "transaction",
            "The project session changed; prepare again",
        ));
    }
    session.apply(edit.revision, &edit.commands)
}
/// The desktop uses this same validated command handler; no independent mutation path.
pub fn apply(
    session: &mut Session,
    revision: u64,
    commands: &[crate::session::Command],
    gesture: Option<u64>,
) -> Result<u64> {
    session.apply_grouped(revision, commands, gesture)
}

/// Same prepared guard as commit, with a meaningful user-action history label.
pub fn commit_named(session: &mut Session, edit: PreparedEdit, label: &str) -> Result<u64> {
    if session.snapshot().session_id != edit.session {
        return Err(crate::error(
            "SESSION_CONFLICT",
            "transaction",
            "The project session changed; prepare again",
        ));
    }
    session.apply_named(edit.revision, &edit.commands, label)
}
