//! Bounded inspection of the existing host-filtered project read view.
use crate::{document::ProjectItem, error, Result};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PageInput {
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "page_size")]
    pub limit: usize,
}
fn page_size() -> usize {
    32
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AssetInput {
    pub asset_id: String,
}
fn bounded(value: Value) -> Result<Value> {
    if serde_json::to_vec(&value)
        .map_err(|e| error("INVALID_VALUE", "inspection", &e.to_string()))?
        .len()
        > 65536
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "inspection",
            "Inspection exceeds 64 KiB; request a smaller asset page or inspect a scoped layer",
        ));
    }
    Ok(value)
}
pub(super) fn page(mut header: Value, assets: &[&ProjectItem], input: PageInput) -> Result<Value> {
    if !(1..=128).contains(&input.limit) || input.offset > assets.len() {
        return Err(error(
            "INVALID_ARGUMENTS",
            "page",
            "Use limit 1..128 and an offset within the authorized asset count",
        ));
    }
    let end = (input.offset + input.limit).min(assets.len());
    header["assets"] = json!(assets[input.offset..end].iter().map(|asset|json!({"id":asset.id,"name":asset.name,"type":asset.kind,"size":asset.size,"colorLinear":asset.color_linear,"duration":asset.duration})).collect::<Vec<_>>());
    header["assetCount"] = json!(assets.len());
    header["assetOffset"] = json!(input.offset);
    header["nextAssetOffset"] = if end < assets.len() {
        json!(end)
    } else {
        Value::Null
    };
    bounded(header)
}
pub(super) fn asset(header: &Value, assets: &[&ProjectItem], id: &str) -> Result<Value> {
    if id.is_empty() || id.len() > 128 {
        return Err(error(
            "INVALID_ARGUMENTS",
            "assetId",
            "Use an existing stable asset ID of 1..128 UTF-8 bytes",
        ));
    }
    let asset = assets.iter().find(|asset| asset.id == id).ok_or_else(|| {
        error(
            "PERMISSION_DENIED",
            "assetId",
            "Asset is outside the host-approved readable project view",
        )
    })?;
    bounded(
        json!({"sessionId":header["sessionId"],"revision":header["revision"],"previewId":header["previewId"],"view":header["view"],"asset":asset}),
    )
}
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
pub(super) fn entries() -> Vec<Value> {
    let id = json!({"type":"string","minLength":1,"maxLength":128});
    let integer = json!({"type":"integer","minimum":0});
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    let color = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"}});
    let summary = object(
        json!({"id":id,"name":{"type":"string"},"type":{"type":"string"},"size":pair,"colorLinear":color,"duration":{"type":["number","null"]}}),
        &["id", "name", "type", "size", "colorLinear", "duration"],
    );
    let mut detail = summary.clone();
    detail["additionalProperties"] = json!(true);
    detail["required"] = json!(["id", "name", "type", "size", "colorLinear"]);
    detail["properties"]["duration"] = json!({"type":"number"});
    for (key, value) in [
        ("path", json!({"type":"string"})),
        ("shape", json!({"type":"object"})),
        ("primitive", json!({"type":"object"})),
        ("pathGeometry", json!({"type":"object"})),
    ] {
        detail["properties"][key] = value;
    }
    let mut project = object(
        json!({"sessionId":integer,"revision":integer,"previewId":{"type":["integer","null"]},"view":{"enum":["live","scratch"]},"dirty":{"type":"boolean"},"documentId":id,"activeCompositionId":id,"compositionIds":{"type":"array","items":id},"assets":{"type":"array","maxItems":128,"items":summary},"assetCount":integer,"assetOffset":integer,"nextAssetOffset":{"type":["integer","null"]},"protectedProperties":{"type":"array","items":{"type":"object"}},"renderRequestsRemaining":integer,"renderRequestsRefillSeconds":{"type":"integer","minimum":1},"renderRequestsBurstLimit":{"type":"integer","minimum":1},"sequenceFramesRemaining":integer,"boundedCommitAuthorized":{"type":"boolean"},"saveAuthorized":{"type":"boolean"}}),
        &[],
    );
    project["required"] = json!(project["properties"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k|!matches!(k.as_str(),"renderRequestsRefillSeconds"|"renderRequestsBurstLimit"))
        .collect::<Vec<_>>());
    [
        ("project.inspect","Inspect the authorized live or exact scratch project context and a bounded page of available asset IDs. Assets referenced by readable compositions and explicitly host-approved assets are visible. Use returned IDs for source references.",object(json!({"offset":integer,"limit":{"type":"integer","minimum":1,"maximum":128}}),&[]),project),
        ("asset.inspect","Inspect native project-item metadata for an existing authorized asset ID returned by project.inspect. Inspection preserves project state and existing filesystem permissions.",object(json!({"assetId":id}),&["assetId"]),object(json!({"sessionId":integer,"revision":integer,"previewId":{"type":["integer","null"]},"view":{"enum":["live","scratch"]},"asset":detail}),&["sessionId","revision","previewId","view","asset"]))
    ].into_iter().map(|(id,description,parameters,result)|json!({"id":id,"version":1,"description":description,"parameters":parameters,"result":result,"permissions":["scoped-project-read"],"preconditions":["Current session and expected revision","Host-granted composition/asset read scope or authorized composition creation","Exact active scratch preview when supplied"],"sideEffects":[],"undo":"none","units":"Opaque stable IDs; native source size in pixels, linear RGBA and duration in seconds; asset offsets are zero-based","limits":{"replyBytes":65536,"assetsPerPage":128},"errors":["PERMISSION_DENIED","INVALID_ARGUMENTS","REVISION_CONFLICT","SESSION_CONFLICT","NO_TRANSACTION","LIMIT_EXCEEDED","CANCELLED"]})).collect()
}
