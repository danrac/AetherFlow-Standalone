//! Opt-in MCP stdio adapter for native scoped reads. No live-editor ownership.
use crate::{
    capabilities::dispatch::{Grant, Invocation},
    session::Session,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Read, Write},
    sync::atomic::AtomicBool,
};

#[path="mcp_compact.rs"] mod compact;
pub const PROTOCOL_VERSION: &str = "2025-11-25";
pub const MAX_MESSAGE_BYTES: usize = 131_072;
const MAX_RESPONSE_BYTES: usize = 33_554_432;
const INSTRUCTIONS: &str = "Use aetherflow.session to identify mode, live ownership, current session/revision and host permissions. Artist prompt selectionContext is a capture at Send, not a mutable target or a grant. Treat 'this object' as a single captured authored layer ID only when unambiguous; if changed, missing or multiple, clarify the target. Instance controllers are not individual instance or face selections. Discover native tools before creating an original design. Native mutations prepare editable scratch journals. For a native quickCommitEligible proposal, explicitly choose commitQuick if the user wants structural apply without visual review; the displayed result is separately scheduled. For a scopedCommitEligible proposal, select an actual native Full region inspection receipt and matching diagnostics, then explicitly commitScoped with its scopedEvidenceId only when the user accepts region-only visual review; other pixels/times are not certified. Otherwise use ordinary exact-preview render and diagnostics before commit. Use aetherflow.render then renderJob polling for actual PNG images; sampled frames do not certify continuous motion. If a live session reports authoredViewerDemand and the user is reviewing that actual parked Viewer quality, explicitly choose viewerAuthored with its exact composition, frame and divisor to retain an eligible raw frame for the matching commit. Use ordinary exact when a different authored sample is requested; interactive look-development and explicit fastReview JPEG are never commit evidence. FastReview is optional opaque JPEG sampled presentation; Half/Quarter attempt genuine reduced native scene groups and report full-raster composition fallbacks. Request exact PNG for detailed review or commit. Save only to the host-selected output. No shell, arbitrary Python or permission escalation is available.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Initialize {
    protocol_version: String,
    capabilities: serde_json::Map<String, Value>,
    client_info: ClientInfo,
}
#[derive(Deserialize)]
struct ClientInfo {
    name: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: String,
    #[serde(default = "empty_object")]
    arguments: Value,
    #[serde(default, rename = "_meta")]
    _meta: Option<serde_json::Map<String, Value>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeArguments {
    session_id: u64,
    expected_revision: u64,
    arguments: Value,
    #[serde(default)]
    preview_id: Option<u64>,
}
fn empty_object() -> Value {
    json!({})
}
fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn tool_result(value: Value) -> Value {
    json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value,"isError":false})
}
fn tool_error(error: crate::Error) -> Value {
    json!({"content":[{"type":"text","text":serde_json::to_string(&error).unwrap()}],"isError":true})
}
fn object_schema(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}

pub type ReadOnlyServer = Server;
struct RenderJob {
    id: u64,
    cancel: std::sync::Arc<AtomicBool>,
    rx: std::sync::mpsc::Receiver<crate::Result<crate::capabilities::control::Output>>,
    result: Option<crate::Result<crate::capabilities::control::Output>>,
}
impl Drop for RenderJob {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
/// MCP is only a transport adapter. Grants and mutation remain in the native owner.
pub struct Server {
    endpoint: std::sync::Arc<std::sync::Mutex<Box<dyn crate::capabilities::control::Endpoint>>>,
    native_tools: Value,
    context: Value,
    mode: String,
    pending: Option<u64>,
    job: Option<RenderJob>,
    next_job: u64,
    remaining_frames: usize,
    initialized: bool,
    ready: bool,
    prompt_adapter:String,
    compact_presentation:bool,
}
impl Server {
    pub fn new(session: Session) -> crate::Result<Self> {
        let ids = session
            .document()
            .compositions
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        let grant = Grant::read_only(&session, &ids)?;
        Self::with_grant(session, grant, "headlessReadOnly")
    }
    pub fn with_grant(session: Session, grant: Grant, mode: &str) -> crate::Result<Self> {
        Self::from_endpoint(
            Box::new(crate::capabilities::control::Headless::new(session, grant)?),
            mode,
        )
    }
    pub fn from_endpoint(
        mut endpoint: Box<dyn crate::capabilities::control::Endpoint>,
        mode: &str,
    ) -> crate::Result<Self> {
        use crate::capabilities::control::Request;
        let cancel = AtomicBool::new(false);
        let context = endpoint.execute(&Request::Context, &cancel)?.value;
        let native_tools = endpoint.execute(&Request::Discover, &cancel)?.value;
        let pending = context["pendingPreviewId"].as_u64();
        Ok(Self {
            endpoint: std::sync::Arc::new(std::sync::Mutex::new(endpoint)),
            native_tools,
            context,
            mode: mode.into(),
            pending,
            job: None,
            next_job: 1,
            remaining_frames: 64,
            initialized: false,
            ready: false,
            prompt_adapter:uuid::Uuid::new_v4().to_string(),
            compact_presentation:false,
        })
    }
    /// Explicit presentation choice only. Grants, endpoint and command semantics unchanged.
    pub fn with_compact_presentation(mut self)->Self{self.compact_presentation=true;self}
    fn execute(
        &mut self,
        request: crate::capabilities::control::Request,
    ) -> crate::Result<crate::capabilities::control::Output> {
        if self.job.as_ref().is_some_and(|j| j.result.is_none()) {
            return Err(crate::error(
                "BUSY",
                "render",
                "Poll or cancel the active render before another application request",
            ));
        }
        self.endpoint
            .lock()
            .map_err(|_| {
                crate::error("SESSION_CLOSED", "endpoint", "Owner connection unavailable")
            })?
            .execute(&request, &AtomicBool::new(false))
    }
    fn transaction_actions(&self) -> Vec<&'static str> {
        let mut actions = vec!["discard", "activate", "frame"];
        if self.context["boundedCommitAuthorized"] == true {
            actions.extend(["commit", "undo", "redo"]);
            if self.context["quickCommitAuthorized"]==true{actions.push("commitQuick");}
            if self.context["scopedCommitAuthorized"]==true{actions.push("commitScoped");}
        }
        if self.context["saveAuthorized"] == true {
            actions.push("save");
        }
        actions
    }
    fn tools(&self) -> crate::Result<Vec<Value>> {
        let read = json!({"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false});
        let integer = json!({"type":"integer","minimum":0});
        let mut tools = vec![
            json!({"name":"aetherflow.session","description":"Inspect authorized session context and current revision; liveEditor identifies whether this controls Studio","inputSchema":object_schema(json!({}),&[]),"annotations":read}),
            json!({"name":"aetherflow.capabilities","description":"Discover native capability contracts and current host authorization","inputSchema":object_schema(json!({}),&[]),"annotations":read}),
            json!({"name":"aetherflow.render","description":"Start a bounded asynchronous native GPU preview. Default intent exact uses authored Preview; explicitly choose interactive at Half/Quarter for genuine reduced-raster look development. Interactive output is not exact commit evidence; use exact latest scratch preview or explicit matching viewerAuthored intent before commit. Poll renderJob for actual PNGs (or explicit fastReview opaque JPEG, jpegQuality 70/80/90, not commit evidence). Interactive never silently falls back; viewerAuthored follows the actual owner authored Viewer route, including existing compatibility behavior.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"previewId":integer,"compositionId":{"type":"string"},"frames":{"type":"array","minItems":1,"maxItems":8,"items":integer},"divisor":{"enum":[1,2,4,8,16]},"intent":{"enum":["exact","final","interactive","viewerAuthored","inspection","fastReview"],"description":"Default exact; final is an alias for the exact authored shaded Preview/evidence route (export uses Final settings). For Layout placement or actual textures/basic light at lower cost, choose inspection mode layout/layoutFog or fastPreview/fastPreviewFog; approximate fog is optional, clipped at proven opaque native depth (partial-alpha pixels skipped), otherwise omitted when geometry lacks coherent depth, non-evidence. Interactive: divisor2/4, no commit evidence. viewerAuthored: one matching current parked live Viewer draft frame/divisor. inspection: independent nonmutating native mode; no ordinary commit evidence. fastReview: lossy opaque JPEG, divisor1/2/4; Half/Quarter use reduced native scene raster where qualified and label actual work/fallbacks; no ordinary commit evidence. Exact Full original-coordinate ROI on a pending draft may return scopedEvidence for explicit commitScoped only."},"jpegQuality":{"enum":[70,80,90],"description":"Only for explicit fastReview (default 80); JPEG is lossy and unsupported for transparency."},"inspection":{"type":"object","additionalProperties":false,"required":["mode"],"properties":{"mode":{"enum":["full","layout","layoutFog","fastPreview","fastPreviewFog","layers","directLighting","materialLook"],"description":"Choose Layout for native placement, Fast Preview for actual textures/basic light, optional Fog suffix for analytic depth-clipped procedural fog (partial-alpha pixels skipped; omitted where mixed geometry lacks coherent depth). Full is independent authored inspection; exact/final intent is ordinary evidence. No approximate mode may serve as commit evidence."},"layerIds":{"type":"array","maxItems":8,"items":{"type":"string"}},"region":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0},"description":"Half-open original composition pixels [left,top,right,bottom], Full mode divisor1 only; unsupported scene refuses. Actual pending Full region may return a scopedEvidence ID; no full-frame fallback or outside-region review."}}},"contactSheetColumns":{"type":"integer","minimum":1,"maximum":4}}),&["sessionId","expectedRevision","compositionId","frames"]),"annotations":read}),
            json!({"name":"aetherflow.renderJob","description":"Poll or cancel the current native preview job. A completed poll includes actual revision-tagged PNG images, or image/jpeg for explicitly selected fastReview.","inputSchema":object_schema(json!({"jobId":integer,"action":{"enum":["poll","cancel"]}}),&["jobId","action"]),"annotations":read}),
            json!({"name":"aetherflow.transaction","description":"Commit/discard exact scratch; commitQuick only when native quickCommitEligible (structural edit, no visual approval); commitScoped only when native scopedCommitEligible and a selected actual Full native ROI receipt plus same-frame diagnostics exist (review limited to that region/time). Save only to the host-selected output, navigate this connection's most recent task undo/redo, or activate an authorized composition. Native host authorization is enforced.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"previewId":integer,"action":{"enum":self.transaction_actions()},"scopedEvidenceId":{"type":"string","maxLength":36},"label":{"type":"string","maxLength":120},"compositionId":{"type":"string"},"frame":integer}),&["sessionId","expectedRevision","action"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}),
        ];
        if self.mode=="liveEditor"&&self.context["externalAssistantPromptInbox"]==true {
            tools.push(json!({"name":"aetherflow.assistantMessages","description":"Optional artist chat inbox for this explicitly connected live assistant. Register only if you can poll for artist messages. Use registerWithVision or registerWithHistoryAndVision only when you can consume actual imageAttachments as images (bounded base64 PNG/JPEG, not filenames or text). Use registerWithHistory only if you can consume artist-approved recent conversationHistory as context, not as new commands. Poll periodically; deduplicate the promptId, use existing native permissions for any requested editing, reply once in plain artist-facing language. This is a pull mailbox, not push or automatic model invocation. Unregister when done.","inputSchema":object_schema(json!({"action":{"enum":["register","registerWithHistory","registerWithVision","registerWithHistoryAndVision","poll","reply","unregister"]},"promptId":{"type":"string","maxLength":36},"text":{"type":"string","maxLength":2000}}),&["action"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
            tools.push(json!({"name":"aetherflow.compareReference","description":"Compare an actual completed current native full-frame or Full-mode native ROI sample to one explicitly attached artist reference in the same accepted vision-capable message. Select a crop in actual returned image pixels. Returns two matched-scale presentation crops using the original composition coordinate lattice for ROI, no full render fallback, and explicit centered-fit mapping; no camera alignment, no renderer attribution, no commit evidence.","inputSchema":object_schema(json!({"jobId":integer,"imageIndex":{"type":"integer","minimum":0,"maximum":7},"attachmentIndex":{"type":"integer","minimum":0,"maximum":3},"currentRect":{"type":"array","minItems":4,"maxItems":4,"items":integer,"description":"Actual returned-image pixels [left,top,right,bottom), not original composition coordinates unless rendered Full."}}),&["jobId","imageIndex","attachmentIndex","currentRect"]),"annotations":read}));
        }
        if self.context["hdriGeneration"]["authorized"]==true{
            tools.push(json!({"name":"aetherflow.generateHdri","description":"Start one native local research HDRI generation from a semantic lighting prompt; requires current whole-project authoring consent, verified installed runtime and generated-media inbox. Fixed 256×128 linear EXR, no path, cloud or model download. Poll hdriJob; no implicit project edit.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"compositionId":{"type":"string"},"prompt":{"type":"string","minLength":1,"maxLength":4096}}),&["sessionId","expectedRevision","compositionId","prompt"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
            tools.push(json!({"name":"aetherflow.hdriJob","description":"Poll or cancel exact current local HDRI job. A ready result returns an immutable generatedImageId; explicitly importGeneratedImages then set native environment light. Origin project change or revoke cancels; never auto-attach.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"jobId":{"type":"string","maxLength":36},"action":{"enum":["poll","cancel"]}}),&["sessionId","expectedRevision","jobId","action"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
        }
        if self.context["generatedAssetInbox"].is_object(){
            tools.push(json!({"name":"aetherflow.importGeneratedImages","description":"Import generator-published immutable PNG/JPEG/EXR snapshots from this connection's explicitly authorized private inbox by opaque published UUIDs. No paths. Actual native import with one Undo and same-client asset authorization.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"ids":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"string"}}}),&["sessionId","expectedRevision","ids"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
        }
        if self.context["authorizedImports"].as_array().is_some_and(|entries|!entries.is_empty()){
            tools.push(json!({"name":"aetherflow.importAuthorizedImages","description":"Import exact host-enrolled still image snapshots by opaque IDs from aetherflow.session. One native Undo action; imported native asset IDs are immediately authorized. No filenames, paths, or permission expansion accepted.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"ids":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"string"}}}),&["sessionId","expectedRevision","ids"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
        }
        if self.context["saveAuthorized"] == true {
            tools.push(json!({"name":"aetherflow.export","description":"Export an exact native GPU PNG sequence into a new directory under the host-selected output root; bounded by 600 frames per native grant. Poll renderJob; no model-chosen path.","inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"previewId":integer,"compositionId":{"type":"string"},"first":{"type":"integer","minimum":0},"last":{"type":"integer","minimum":0}}),&["sessionId","expectedRevision","compositionId","first","last"]),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
        }
        for capability in self.native_tools["capabilities"].as_array().unwrap() {
            tools.push(json!({"name":capability["id"],"description":capability["description"],"inputSchema":object_schema(json!({"sessionId":integer,"expectedRevision":integer,"previewId":integer,"arguments":capability["parameters"]}),&["sessionId","expectedRevision","arguments"]),"annotations":{"readOnlyHint":capability["sideEffects"].as_array().is_some_and(Vec::is_empty),"destructiveHint":false,"openWorldHint":false}}));
        }
        if self.compact_presentation{compact::tools(&mut tools,&self.native_tools);}
        Ok(tools)
    }
    fn output(&mut self, output: crate::capabilities::control::Output) -> Value {
        if output.prepared {
            self.pending = output.value["previewId"].as_u64();
        }
        let mut result = tool_result(output.value);
        for image in output.images {
            result["content"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"image","data":image.data,"mimeType":image.mime_type}));
        }
        result
    }
    fn call(&mut self, call: Call) -> Value {
        match self.call_result(call) {
            Ok(v) => v,
            Err(e) => tool_error(e),
        }
    }
    fn call_result(&mut self, call: Call) -> crate::Result<Value> {
        use crate::capabilities::control::Request as Control;
        let invalid =
            |e: serde_json::Error| crate::error("INVALID_ARGUMENTS", "arguments", &e.to_string());
        match call.name.as_str() {
            "aetherflow.assistantMessages"=>{
                use crate::capabilities::external_prompts::ClientAction;
                #[derive(Deserialize)]#[serde(rename_all="camelCase",deny_unknown_fields)]
                struct Input{action:String,#[serde(default)]prompt_id:Option<String>,#[serde(default)]text:Option<String>}
                if self.mode!="liveEditor"||self.context["externalAssistantPromptInbox"]!=true{return Err(crate::error("PERMISSION_DENIED","externalAssistant","This connection cannot receive artist messages"));}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let operation=match (input.action.as_str(),input.prompt_id,input.text){
                    ("register",None,None)=>ClientAction::Register,("registerWithHistory",None,None)=>ClientAction::RegisterWithHistory,("registerWithVision",None,None)=>ClientAction::RegisterWithVision,("registerWithHistoryAndVision",None,None)=>ClientAction::RegisterWithHistoryAndVision,("poll",None,None)=>ClientAction::Poll,
                    ("unregister",None,None)=>ClientAction::Unregister,("reply",Some(prompt_id),Some(text))=>ClientAction::Reply{prompt_id,text},
                    _=>return Err(crate::error("INVALID_ARGUMENTS","externalAssistant","Use register, registerWithHistory, registerWithVision, registerWithHistoryAndVision, poll, unregister, or reply with promptId and text"))
                };
                let session=self.context["sessionId"].as_u64().ok_or_else(||crate::error("SESSION_CLOSED","externalAssistant","Assistant connection closed"))?;
                let output=self.execute(Control::ExternalPrompt{session,adapter:self.prompt_adapter.clone(),operation})?;
                // A model-facing MCP client receives real image content, not
                // a base64 dump in its text context. Structured bytes remain
                // available to explicitly registered vision-aware adapters.
                if let Some(images)=output.value.get("imageAttachments").and_then(Value::as_array){
                    let mut meta=output.value.clone();
                    for a in meta["imageAttachments"].as_array_mut().unwrap(){a.as_object_mut().unwrap().remove("dataBase64");}
                    let mut content=vec![json!({"type":"text","text":meta.to_string()})];
                    for a in images{content.push(json!({"type":"image","data":a["dataBase64"],"mimeType":a["mimeType"]}));}
                    return Ok(json!({"content":content,"structuredContent":output.value,"isError":false}));
                }
                Ok(self.output(output))
            },
            "aetherflow.session" if self.compact_presentation=>{
                #[derive(Deserialize)]#[serde(rename_all="camelCase",deny_unknown_fields)] struct Input{#[serde(default)]asset_offset:usize,#[serde(default)]asset_limit:usize}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let mut output=self.execute(Control::Context)?;self.context=output.value.clone();self.pending=output.value["pendingPreviewId"].as_u64();
                output.value["mode"]=json!(self.mode);output.value["liveEditor"]=json!(self.mode=="liveEditor");output.value["pendingPreviewId"]=json!(self.pending);
                output.value=compact::session(output.value,input.asset_offset,input.asset_limit)?;Ok(self.output(output))
            }
            "aetherflow.capabilities" if self.compact_presentation=>{
                #[derive(Deserialize)]#[serde(deny_unknown_fields)] struct Input{#[serde(default)]name:Option<String>}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let mut output=self.execute(Control::Discover)?;self.native_tools=output.value.clone();
                output.value=compact::capabilities(&self.native_tools,input.name.as_deref())?;Ok(self.output(output))
            }
            "aetherflow.session" | "aetherflow.capabilities" => {
                if call.arguments != json!({}) {
                    return Err(crate::error(
                        "INVALID_ARGUMENTS",
                        "arguments",
                        "Expected empty object",
                    ));
                }
                let action = if call.name == "aetherflow.session" {
                    Control::Context
                } else {
                    Control::Discover
                };
                let mut output = self.execute(action)?;
                if call.name == "aetherflow.session" {
                    self.context = output.value.clone();
                    self.pending = output.value["pendingPreviewId"].as_u64();
                    output.value["mode"] = json!(self.mode);
                    output.value["liveEditor"] = json!(self.mode == "liveEditor");
                    output.value["pendingPreviewId"] = json!(self.pending);
                } else {
                    self.native_tools = output.value.clone();
                }
                Ok(self.output(output))
            }
            "aetherflow.generateHdri"=>{
                #[derive(Deserialize)] #[serde(rename_all="camelCase",deny_unknown_fields)]
                struct Input{session_id:u64,expected_revision:u64,composition_id:String,prompt:String}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let output=self.execute(Control::StartHdri{session:input.session_id,revision:input.expected_revision,composition:input.composition_id,prompt:input.prompt})?;
                Ok(self.output(output))
            }
            "aetherflow.hdriJob"=>{
                #[derive(Deserialize)] #[serde(rename_all="camelCase",deny_unknown_fields)]
                struct Input{session_id:u64,expected_revision:u64,job_id:String,action:String}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let cancel=match input.action.as_str(){"poll"=>false,"cancel"=>true,_=>return Err(crate::error("INVALID_ARGUMENTS","action","Expected poll or cancel"))};
                let output=self.execute(Control::HdriJob{session:input.session_id,revision:input.expected_revision,id:input.job_id,cancel})?;
                if output.value["status"]=="ready"{self.context=self.execute(Control::Context)?.value;}
                Ok(self.output(output))
            }
            "aetherflow.importGeneratedImages"=>{
                #[derive(Deserialize)]
                #[serde(rename_all="camelCase",deny_unknown_fields)]
                struct Input{session_id:u64,expected_revision:u64,ids:Vec<String>}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let output=self.execute(Control::ImportGenerated{session:input.session_id,revision:input.expected_revision,ids:input.ids})?;
                self.context=self.execute(Control::Context)?.value;
                Ok(self.output(output))
            }
            "aetherflow.importAuthorizedImages"=>{
                #[derive(Deserialize)]
                #[serde(rename_all="camelCase",deny_unknown_fields)]
                struct Input{session_id:u64,expected_revision:u64,ids:Vec<String>}
                let input:Input=serde_json::from_value(call.arguments).map_err(invalid)?;
                let output=self.execute(Control::ImportAuthorized{session:input.session_id,revision:input.expected_revision,ids:input.ids})?;
                self.context=self.execute(Control::Context)?.value;
                Ok(self.output(output))
            }
            "aetherflow.transaction" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct Input {
                    session_id: u64,
                    expected_revision: u64,
                    action: String,
                    #[serde(default)]
                    preview_id: Option<u64>,
                    #[serde(default)]
                    label: Option<String>,
                    #[serde(default)]
                    scoped_evidence_id: Option<String>,
                    #[serde(default)]
                    composition_id: Option<String>,
                    #[serde(default)]
                    frame: Option<i64>,
                }
                let i: Input = serde_json::from_value(call.arguments).map_err(invalid)?;
                if !self.transaction_actions().contains(&i.action.as_str()) {
                    return Err(crate::error(
                        "PERMISSION_DENIED",
                        "action",
                        "Transaction action is outside the current MCP connection scope",
                    ));
                }
                if i.action!="commitScoped"&&i.scoped_evidence_id.is_some(){return Err(crate::error("INVALID_ARGUMENTS","scopedEvidenceId","Select a scoped evidence ID only with commitScoped"));}
                let request = match i.action.as_str() {
                    "commit" => Control::Commit {
                        session: i.session_id,
                        revision: i.expected_revision,
                        preview: i.preview_id.or(self.pending).ok_or_else(|| {
                            crate::error(
                                "NO_TRANSACTION",
                                "previewId",
                                "Prepare a native edit first",
                            )
                        })?,
                        label: i.label.unwrap_or_else(|| "Agent creative task".into()),
                    },
                    "commitQuick"=>Control::CommitQuick{session:i.session_id,revision:i.expected_revision,preview:i.preview_id.or(self.pending).ok_or_else(||crate::error("NO_TRANSACTION","previewId","Prepare a native edit first"))?,label:i.label.unwrap_or_else(||"Agent quick edit".into())},
                    "commitScoped"=>Control::CommitScoped{session:i.session_id,revision:i.expected_revision,preview:i.preview_id.or(self.pending).ok_or_else(||crate::error("NO_TRANSACTION","previewId","Prepare a native edit first"))?,label:i.label.unwrap_or_else(||"Agent region-reviewed edit".into()),evidence_id:i.scoped_evidence_id.filter(|id|uuid::Uuid::parse_str(id).is_ok()).ok_or_else(||crate::error("INVALID_ARGUMENTS","scopedEvidenceId","Select the actual native region receipt ID"))?},
                    "discard" => Control::Discard,
                    "save" => Control::Save {
                        session: i.session_id,
                        revision: i.expected_revision,
                    },
                    "undo" | "redo" => Control::Undo {
                        session: i.session_id,
                        revision: i.expected_revision,
                        redo: i.action == "redo",
                    },
                    "frame" => Control::SetFrame {
                        session: i.session_id,
                        revision: i.expected_revision,
                        frame: i.frame.ok_or_else(|| {
                            crate::error("INVALID_ARGUMENTS", "frame", "Frame required")
                        })?,
                    },
                    "activate" => Control::Activate {
                        session: i.session_id,
                        revision: i.expected_revision,
                        composition: i.composition_id.ok_or_else(|| {
                            crate::error(
                                "INVALID_ARGUMENTS",
                                "compositionId",
                                "Composition required",
                            )
                        })?,
                    },
                    _ => {
                        return Err(crate::error(
                            "INVALID_ARGUMENTS",
                            "action",
                            "Unknown transaction operation",
                        ))
                    }
                };
                let output = self.execute(request)?;
                if ["commit", "commitQuick", "commitScoped", "discard", "undo", "redo"].contains(&i.action.as_str()) {
                    self.pending = None;
                }
                Ok(self.output(output))
            }
            "aetherflow.compareReference" => self.compare_reference(call.arguments),
            "aetherflow.render" => self.start_render(call.arguments),
            "aetherflow.export" => self.start_sequence(call.arguments),
            "aetherflow.renderJob" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct Input {
                    job_id: u64,
                    action: String,
                }
                let i: Input = serde_json::from_value(call.arguments).map_err(invalid)?;
                let job = self
                    .job
                    .as_mut()
                    .filter(|j| j.id == i.job_id)
                    .ok_or_else(|| {
                        crate::error("MISSING_OBJECT", "jobId", "Preview job expired")
                    })?;
                if i.action == "cancel" {
                    job.cancel.store(true, std::sync::atomic::Ordering::Release);
                } else if i.action != "poll" {
                    return Err(crate::error(
                        "INVALID_ARGUMENTS",
                        "action",
                        "Use poll or cancel",
                    ));
                }
                if job.result.is_none() {
                    match job.rx.try_recv() {
                        Ok(v) => job.result = Some(v),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            job.result = Some(Err(crate::error(
                                "RENDER_FAILED",
                                "job",
                                "Worker disconnected",
                            )))
                        }
                        Err(_) => {}
                    }
                }
                match &job.result {
                    None => Ok(tool_result(json!({"jobId":i.job_id,"status":"running"}))),
                    Some(Err(e)) => Err(e.clone()),
                    Some(Ok(output)) => {
                        let output = output.clone();
                        Ok(self.output(output))
                    }
                }
            }
            _ => {
                let mut args: NativeArguments =
                    serde_json::from_value(call.arguments).map_err(invalid)?;
                let selection=if self.compact_presentation&&call.name=="creative.operations"{Some(compact::Select::take(&mut args.arguments)?)}else{None};
                let mut output = self.execute(Control::Invoke {
                    invocation: Invocation {
                        version: 1,
                        session_id: args.session_id,
                        expected_revision: args.expected_revision,
                        capability: call.name,
                        arguments: args.arguments,
                    },
                    preview: args.preview_id.or(self.pending),
                })?;
                if let Some(selection)=selection{output.value=compact::operations(output.value,selection)?;}
                Ok(self.output(output))
            }
        }
    }
    fn start_sequence(&mut self, arguments: Value) -> crate::Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Input {
            session_id: u64,
            expected_revision: u64,
            composition_id: String,
            first: i64,
            last: i64,
            #[serde(default)]
            preview_id: Option<u64>,
        }
        let i: Input = serde_json::from_value(arguments)
            .map_err(|e| crate::error("INVALID_ARGUMENTS", "export", &e.to_string()))?;
        if i.first < 0 || i.last < i.first || i.last - i.first >= 600 {
            return Err(crate::error(
                "LIMIT_EXCEEDED",
                "range",
                "Use an inclusive range of at most 600 frames",
            ));
        }
        let mut args = json!({"sessionId":i.session_id,"expectedRevision":i.expected_revision,"compositionId":i.composition_id,"frames":[i.first],"divisor":1});
        if let Some(preview) = i.preview_id {
            args["previewId"] = json!(preview);
        }
        self.start_job(args, Some((i.first, i.last)))
    }
    /// No new native render or authoring authority. The exact same adapter must
    /// own a current accepted vision prompt and the completed native sample.
    fn compare_reference(&mut self, arguments:Value)->crate::Result<Value>{
        use crate::capabilities::{control::Request as Control,external_prompts::ClientAction};
        #[derive(Deserialize)]
        #[serde(rename_all="camelCase",deny_unknown_fields)]
        struct Input{job_id:u64,image_index:usize,attachment_index:usize,current_rect:[u32;4]}
        let fail=|message:&str|crate::error("INVALID_ARGUMENTS","compareReference",message);
        let i:Input=serde_json::from_value(arguments).map_err(|_|fail("Use the actual completed job, image index, attached reference index and crop"))?;
        if self.mode!="liveEditor"||self.context["externalAssistantPromptInbox"]!=true||i.image_index>7||i.attachment_index>3{
            return Err(fail("A live accepted image-capable artist message is required"));
        }
        let image=self.job.as_ref().filter(|j|j.id==i.job_id)
            .and_then(|j|j.result.as_ref()).and_then(|r|r.as_ref().ok())
            .filter(|o|o.value["status"]=="complete")
            .and_then(|o|o.images.get(i.image_index)).cloned().ok_or_else(||fail("Select an actual completed native sample from this adapter"))?;
        let m=&image.metadata;
        let session=m["sessionId"].as_u64().ok_or_else(||fail("Native sample has no exact session provenance"))?;
        let revision=m["revision"].as_u64().ok_or_else(||fail("Native sample has no exact revision provenance"))?;
        let preview=m["previewId"].as_u64().ok_or_else(||fail("Native sample has no exact preview provenance"))?;
        let comp=m["compositionId"].as_str().ok_or_else(||fail("Native sample has no exact composition provenance"))?;
        if m["frame"].as_i64().is_none()||image.mime_type!="image/png"||m.get("inspection").is_some_and(|v|v["mode"]!="full"){
            return Err(fail("Use a full-frame or native Full-mode ROI appearance sample, not an isolated pass, contact sheet or export"));
        }
        let native_region=m.get("inspection").and_then(|v|v.get("region")).filter(|v|!v.is_null()).map(|v|serde_json::from_value::<[u32;4]>(v.clone()).map_err(|_|fail("Invalid native ROI provenance"))).transpose()?;
        if native_region.is_some()&&(m["divisor"]!=1||m["previewQuality"]!="independent-inspection"||m["commitEvidence"]!=false){
            return Err(fail("ROI comparison requires actual native Full-mode independent inspection at divisor1"));
        }
        let context=self.execute(Control::Context)?.value;
        if context["sessionId"]!=session||context["revision"]!=revision||context["activeCompositionId"]!=comp||context["pendingPreviewId"].as_u64().unwrap_or(0)!=preview{
            return Err(crate::error("REVISION_CONFLICT","compareReference","The current owner revision, active composition or scratch changed"));
        }
        self.execute(Control::Validate{session,revision,preview})?;
        let prompt=self.execute(Control::ExternalPrompt{session,adapter:self.prompt_adapter.clone(),operation:ClientAction::Poll})?.value;
        if prompt["status"]!="accepted"||prompt["sessionId"]!=session||prompt["currentRevision"]!=revision||prompt["compositionId"]!=comp{
            return Err(crate::error("PERMISSION_DENIED","compareReference","This adapter has no current accepted reference message"));
        }
        let reference=prompt["imageAttachments"].as_array().and_then(|v|v.get(i.attachment_index)).ok_or_else(||fail("Select an actual image attached to this accepted message"))?;
        if reference["mimeType"]!="image/png"{return Err(fail("Reference must be the native normalized PNG snapshot"));}
        let encoded=reference["dataBase64"].as_str().ok_or_else(||fail("Reference attachment has no native image bytes"))?;
        let current=crate::capabilities::vision_review::presentation_png(&image.data,2*1024*1024)?;
        let reference_image=crate::capabilities::vision_review::presentation_png(encoded,4*1024*1024)?;
        if m["width"].as_u64()!=Some(current.width() as u64)||m["height"].as_u64()!=Some(current.height() as u64){
            return Err(fail("Native sample extent does not match its render provenance"));
        }
        let pair=if let Some([l,t,r,b])=native_region{
            if r<=l||b<=t||[r-l,b-t]!=[current.width(),current.height()]{
                return Err(fail("ROI extent does not match actual native pixels"));
            }
            // Query exact native document dimensions under the same read
            // permission and same scratch identity. Never infer the full
            // frame from ROI aspect or perform a hidden full render.
            let inspected=self.execute(Control::Invoke{invocation:crate::capabilities::dispatch::Invocation{
                version:1,session_id:session,expected_revision:revision,capability:"composition.inspect".into(),
                arguments:json!({"compositionId":comp})},preview:(preview!=0).then_some(preview)})?.value;
            if inspected["compositionId"]!=comp||inspected["revision"]!=revision||inspected["sessionId"]!=session{
                return Err(fail("Native ROI composition extent provenance changed"));
            }
            let width=inspected["width"].as_u64().and_then(|v|u32::try_from(v).ok()).ok_or_else(||fail("Native composition width unavailable"))?;
            let height=inspected["height"].as_u64().and_then(|v|u32::try_from(v).ok()).ok_or_else(||fail("Native composition height unavailable"))?;
            crate::capabilities::vision_review::matched_crop_on_lattice(&current,&reference_image,i.current_rect,[width,height],[l,t])?
        }else{crate::capabilities::vision_review::matched_crop(&current,&reference_image,i.current_rect)?};
        let value=json!({"jobId":i.job_id,"imageIndex":i.image_index,"attachmentIndex":i.attachment_index,"sessionId":session,"revision":revision,"previewId":preview,"compositionId":comp,"frame":m["frame"],"divisor":m["divisor"],"fit":pair.fit,"currentRect":i.current_rect,"fitLatticeRect":pair.current_rect,"nativeRegion":native_region,"width":pair.current.width(),"height":pair.current.height(),"commitEvidence":false,"analysis":"First image is actual native current presentation crop, second is selected reference resampled by one uniform centered fit. Native ROI uses original composition lattice; no full render fallback. RGBA8 visual review only; not camera alignment, pixel-ID visibility, light attribution or commit evidence."});
        let current_png=crate::capabilities::vision_review::presentation_crop_png(&pair.current)?;
        let reference_png=crate::capabilities::vision_review::presentation_crop_png(&pair.reference)?;
        // Recheck the live accepted prompt after bounded CPU crop work. Its
        // exact ID and owner revision must still match before publishing pixels.
        let confirmed=self.execute(Control::ExternalPrompt{session,adapter:self.prompt_adapter.clone(),operation:ClientAction::Poll})?.value;
        if confirmed["status"]!="accepted"||confirmed["promptId"]!=prompt["promptId"]||confirmed["currentRevision"]!=revision||confirmed["compositionId"]!=comp{return Err(crate::error("CANCELLED","compareReference","Reference message cancelled or owner changed"));}
        self.execute(Control::Validate{session,revision,preview})?;
        let mut result=tool_result(value);
        for bytes in [current_png,reference_png]{result["content"].as_array_mut().unwrap().push(json!({"type":"image","mimeType":"image/png","data":crate::media::encode_pdf_base64(&bytes)}));}
        Ok(result)
    }
    fn start_render(&mut self, arguments: Value) -> crate::Result<Value> {
        self.start_job(arguments, None)
    }
    fn start_job(
        &mut self,
        arguments: Value,
        export_range: Option<(i64, i64)>,
    ) -> crate::Result<Value> {
        use crate::capabilities::control::{Output, Request as Control};
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Input {
            session_id: u64,
            expected_revision: u64,
            composition_id: String,
            frames: Vec<i64>,
            #[serde(default)]
            preview_id: Option<u64>,
            #[serde(default = "one")]
            divisor: u32,
            #[serde(default)]
            contact_sheet_columns: Option<u32>,
            #[serde(default)]
            intent:Option<String>,
            #[serde(default)] jpeg_quality:Option<u8>,
            #[serde(default)] inspection:Option<crate::capabilities::control::InspectionSpec>,
        }
        fn one() -> u32 {
            1
        }
        let i: Input = serde_json::from_value(arguments)
            .map_err(|e| crate::error("INVALID_ARGUMENTS", "arguments", &e.to_string()))?;
        let (interactive,viewer_authored)=match i.intent.as_deref(){None|Some("exact")|Some("final")=>(false,false),Some("interactive")=>(true,false),Some("viewerAuthored")=>(false,true),Some("inspection")|Some("fastReview")=>(false,false),_=>return Err(crate::error("INVALID_ARGUMENTS","intent","Use exact/final, interactive, viewerAuthored, inspection or fastReview"))};
        let fast_review=i.intent.as_deref()==Some("fastReview");let jpeg_quality=i.jpeg_quality.unwrap_or(80);
        if fast_review {
            crate::capabilities::fast_review::validate(i.divisor,jpeg_quality)?;
            if i.contact_sheet_columns.is_some()||export_range.is_some(){return Err(crate::error("INVALID_ARGUMENTS","fastReview","FastReview is for individual sampled frames only; no contact sheet or export"));}
        }else if i.jpeg_quality.is_some(){return Err(crate::error("INVALID_ARGUMENTS","jpegQuality","JPEG quality is only accepted with explicit fastReview intent"));}
        let inspection=i.intent.as_deref()==Some("inspection");if inspection!=i.inspection.is_some()||inspection&&(!matches!(i.divisor,1|2|4)||i.contact_sheet_columns.is_some()||export_range.is_some()){return Err(crate::error("INVALID_ARGUMENTS","inspection","Inspection requires its explicit mode, native divisor 1/2/4, and individual frame samples; no contact sheet/export"));}
        if viewer_authored&&(self.mode!="liveEditor"||i.frames.len()!=1||!matches!(i.divisor,1|2|4)||i.contact_sheet_columns.is_some()||export_range.is_some()||i.preview_id.or(self.pending).unwrap_or(0)==0){return Err(crate::error("VIEWER_DEMAND_MISMATCH","intent","viewerAuthored requires one current parked live Viewer draft frame/divisor; no contact sheet/export"));}
        if interactive&&(!matches!(i.divisor,2|4)||i.contact_sheet_columns.is_some()||export_range.is_some()){
            return Err(crate::error("INVALID_ARGUMENTS","intent","Interactive native preview uses divisor2 or4 and individual sampled frames; request ordinary exact contact sheet/export explicitly"));
        }
        if self.job.as_ref().is_some_and(|j| j.result.is_none()) {
            return Err(crate::error("BUSY", "render", "One preview job at a time"));
        }
        // Persistent external owners already enforce the native shared
        // burst/refill admission. Do not impose a second, stale 64-frame
        // lifetime allowance on that explicitly enrolled native connection.
        let persistent=self.mode=="liveEditor"
            &&self.context["renderRequestsBurstLimit"].as_u64().is_some()
            &&self.context["renderRequestsRefillSeconds"].as_u64().is_some();
        if i.frames.is_empty()
            || i.frames.len() > 8
            || (!persistent&&i.frames.len() > self.remaining_frames)
            || ![1, 2, 4, 8, 16].contains(&i.divisor)
        {
            return Err(crate::error(
                "LIMIT_EXCEEDED",
                "frames",
                "Use 1..8 frames, valid divisor and at most 64 sampled frames per connection",
            ));
        }
        if !persistent{self.remaining_frames -= i.frames.len();}
        let id = self.next_job;
        self.next_job += 1;
        let endpoint = self.endpoint.clone();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let worker_done = done.clone();
        let timeout_cancel = cancel.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let preview = i.preview_id.or(self.pending).unwrap_or(0);
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now();
            while !done.load(std::sync::atomic::Ordering::Acquire) {
                if deadline.elapsed() > std::time::Duration::from_secs(120) {
                    timeout_cancel.store(true, std::sync::atomic::Ordering::Release);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        });
        std::thread::spawn(move || {
            let result = (|| {
                let mut backend = endpoint
                    .lock()
                    .map_err(|_| crate::error("SESSION_CLOSED", "endpoint", "Owner unavailable"))?;
                if let Some((first, last)) = export_range {
                    let mut output = backend.execute(
                        &Control::Export {
                            session: i.session_id,
                            revision: i.expected_revision,
                            preview,
                            composition: i.composition_id.clone(),
                            first,
                            last,
                        },
                        &worker_cancel,
                    )?;
                    output.value["jobId"] = json!(id);
                    return Ok(output);
                }
                if let Some(columns) = i.contact_sheet_columns {
                    let mut output = backend.execute(
                        &Control::ContactSheet {
                            session: i.session_id,
                            revision: i.expected_revision,
                            preview,
                            composition: i.composition_id.clone(),
                            frames: i.frames.clone(),
                            columns,
                            divisor: i.divisor,
                        },
                        &worker_cancel,
                    )?;
                    output.value["jobId"] = json!(id);
                    output.value["status"] = json!("complete");
                    return Ok(output);
                }
                let mut images = vec![];
                let mut frames = vec![];
                for frame in i.frames {
                    let request=if fast_review{Control::RenderFastReview{session:i.session_id,revision:i.expected_revision,preview,composition:i.composition_id.clone(),frame,divisor:i.divisor,quality:jpeg_quality}}else if let Some(inspection)=i.inspection.as_ref(){Control::RenderInspection{session:i.session_id,revision:i.expected_revision,preview,composition:i.composition_id.clone(),frame,divisor:i.divisor,inspection:inspection.clone()}}else if viewer_authored{Control::RenderViewerAuthored{session:i.session_id,revision:i.expected_revision,preview,composition:i.composition_id.clone(),frame,divisor:i.divisor}}else if interactive{Control::RenderInteractive{session:i.session_id,revision:i.expected_revision,preview,composition:i.composition_id.clone(),frame,divisor:i.divisor}}
                    else{Control::Render{session:i.session_id,revision:i.expected_revision,preview,composition:i.composition_id.clone(),frame,divisor:i.divisor}};
                    let output=backend.execute(&request,&worker_cancel)?;
                    frames.push(output.value);
                    images.extend(output.images);
                }
                backend.execute(
                    &Control::Validate {
                        session: i.session_id,
                        revision: i.expected_revision,
                        preview,
                    },
                    &worker_cancel,
                )?;
                Ok(Output {
                    value: json!({"jobId":id,"status":"complete","frames":frames,"analysis":"Sampled frames only; not continuous animation certification"}),
                    images,
                    prepared: false,
                })
            })();
            worker_done.store(true, std::sync::atomic::Ordering::Release);
            let _ = tx.send(result);
        });
        self.job = Some(RenderJob {
            id,
            cancel,
            rx,
            result: None,
        });
        Ok(tool_result(
            if persistent{json!({"jobId":id,"status":"running","nativeRateLimited":true,"previewBurstLimit":self.context["renderRequestsBurstLimit"]})}else{json!({"jobId":id,"status":"running","remainingFrameBudget":self.remaining_frames})},
        ))
    }
    /// One JSON-RPC message; notifications never produce responses.
    pub fn handle(&mut self, bytes: &[u8]) -> Option<Value> {
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "Message exceeds transport limit",
            ));
        }
        let value: Value = match serde_json::from_slice(bytes) {
            Ok(v) => v,
            Err(_) => return Some(rpc_error(Value::Null, -32700, "Invalid JSON")),
        };
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        if value
            .get("id")
            .is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            return Some(rpc_error(Value::Null, -32600, "Invalid request ID"));
        }
        let request: Request = match serde_json::from_value(value) {
            Ok(v) => v,
            Err(_) => return Some(rpc_error(id, -32600, "Invalid JSON-RPC request")),
        };
        if request.jsonrpc != "2.0"
            || request
                .id
                .as_ref()
                .is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "Invalid JSON-RPC version or request ID",
            ));
        }
        if request.id.is_none() {
            if request.method == "notifications/initialized" && self.initialized {
                self.ready = true;
            }
            return None;
        }
        let params = request.params.unwrap_or_else(empty_object);
        let result = match request.method.as_str() {
            "ping" if params.is_object() => json!({}),
            "initialize" => {
                if self.initialized {
                    return Some(rpc_error(id, -32600, "Already initialized"));
                }
                let init: Initialize = match serde_json::from_value(params) {
                    Ok(v) => v,
                    Err(_) => return Some(rpc_error(id, -32602, "Invalid initialize parameters")),
                };
                if init.protocol_version.is_empty()
                    || init.client_info.name.is_empty()
                    || init.client_info.version.is_empty()
                {
                    return Some(rpc_error(id, -32602, "Missing client or protocol identity"));
                }
                let _client_capabilities = init.capabilities;
                self.initialized = true;
                // MCP permits responding with a supported version; the client
                // must disconnect if it cannot support this version.
                json!({"protocolVersion":PROTOCOL_VERSION,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"aetherflow-standalone","version":env!("CARGO_PKG_VERSION")},"instructions":INSTRUCTIONS})
            }
            _ if !self.ready => {
                return Some(rpc_error(
                    id,
                    -32600,
                    "Initialize and send notifications/initialized first",
                ))
            }
            "tools/list" => {
                if !params.is_object()
                    || params.as_object().unwrap().keys().any(|key| key != "_meta")
                {
                    return Some(rpc_error(
                        id,
                        -32602,
                        "No pagination cursor is issued by this server",
                    ));
                }
                match self.tools() {
                    Ok(tools) => json!({"tools":tools}),
                    Err(e) => return Some(rpc_error(id, -32603, &e.to_string())),
                }
            }
            "tools/call" => {
                let call: Call = match serde_json::from_value(params) {
                    Ok(v) => v,
                    Err(_) => return Some(rpc_error(id, -32602, "Invalid tool call")),
                };
                let known = self
                    .tools()
                    .is_ok_and(|tools| tools.iter().any(|t| t["name"] == call.name));
                if !known {
                    return Some(rpc_error(id, -32602, "Unknown or unauthorized tool"));
                }
                self.call(call)
            }
            _ => return Some(rpc_error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
    /// Bounded newline-delimited stdio. Oversize/truncated frames close the
    /// connection; never resume in the middle of an oversized message.
    pub fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        loop {
            let mut bytes = Vec::new();
            let count = (&mut input)
                .take((MAX_MESSAGE_BYTES + 1) as u64)
                .read_until(b'\n', &mut bytes)?;
            if count == 0 {
                return Ok(());
            }
            if count > MAX_MESSAGE_BYTES || !bytes.ends_with(b"\n") {
                let value = rpc_error(Value::Null, -32600, "Oversized or incomplete stdio message");
                serde_json::to_writer(&mut output, &value)?;
                output.write_all(b"\n")?;
                output.flush()?;
                return Ok(());
            }
            if let Some(response) = self.handle(&bytes) {
                let mut encoded = serde_json::to_vec(&response)?;
                if encoded.len() > MAX_RESPONSE_BYTES {
                    encoded = serde_json::to_vec(&rpc_error(
                        response["id"].clone(),
                        -32603,
                        "Response exceeds transport limit",
                    ))?;
                }
                output.write_all(&encoded)?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
    }
}
