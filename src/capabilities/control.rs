//! Transport-neutral requests over the existing live owner queue.
use super::{
    dispatch::{Grant, Invocation},
    live::{Client, Host, Reply, Response},
};
use crate::{error, session::Session, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
/// Disposable, independently selected assistant inspection. No request can
/// alter saved Preview/Final settings or count this sample as commit evidence.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum InspectionMode{Full,Layout,Layers,DirectLighting,MaterialLook}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct InspectionSpec{pub mode:InspectionMode,#[serde(default)]pub layer_ids:Vec<String>,#[serde(default)]pub region:Option<[u32;4]>}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Discover,
    Context,
    ExternalPrompt {session:u64,adapter:String,operation:super::external_prompts::ClientAction},
    Invoke {
        invocation: Invocation,
        #[serde(default)]
        preview: Option<u64>,
    },
    Render {
        session: u64,
        revision: u64,
        preview: u64,
        composition: String,
        frame: i64,
        divisor: u32,
    },
    /// Explicit high-byte-count preview delivery for an authenticated local
    /// operator. Uses identical native image encoding and preview allowance.
    RenderArtifact {
        session:u64,
        revision:u64,
        preview:u64,
        composition:String,
        frame:i64,
        divisor:u32,
    },
    /// Explicit reduced-raster look-development image, not commit evidence.
    RenderInteractiveArtifact {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32},
    RenderInteractive {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32},
    /// Explicit current owner parked authored Viewer demand (not Proxy).
    RenderViewerAuthored {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32},
    RenderViewerAuthoredArtifact {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32},
    RenderInspection {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32,inspection:InspectionSpec},
    ContactSheet {
        session: u64,
        revision: u64,
        preview: u64,
        composition: String,
        frames: Vec<i64>,
        columns: u32,
        divisor: u32,
    },
    Export {
        session: u64,
        revision: u64,
        preview: u64,
        composition: String,
        first: i64,
        last: i64,
    },
    SetFrame {
        session: u64,
        revision: u64,
        frame: i64,
    },
    Validate {
        session: u64,
        revision: u64,
        preview: u64,
    },
    Commit {
        session: u64,
        revision: u64,
        preview: u64,
        label: String,
    },
    CommitQuick {session:u64,revision:u64,preview:u64,label:String},
    ImportAuthorized {session:u64,revision:u64,ids:Vec<String>},
    ImportGenerated {session:u64,revision:u64,ids:Vec<String>},
    RegisterGenerated {session:u64,revision:u64,id:String,sha256:String},
    Save {
        session: u64,
        revision: u64,
    },
    Undo {
        session: u64,
        revision: u64,
        redo: bool,
    },
    Activate {
        session: u64,
        revision: u64,
        composition: String,
    },
    Discard,
}
/// Operator command input fits within the existing IPC envelope limit,
/// with room for its private token and request wrapper. No untyped command
/// or extra file-system action is exposed by this parser.
pub const MAX_LIVE_COMMAND_BYTES:usize=127*1024;
pub fn read_live_command(input:impl std::io::Read)->Result<Request>{
    use std::io::Read;
    let mut bytes=Vec::new();
    input.take(MAX_LIVE_COMMAND_BYTES as u64+1).read_to_end(&mut bytes).map_err(|e|error("CONNECTION_ERROR","command",&e.to_string()))?;
    if bytes.is_empty()||bytes.len()>MAX_LIVE_COMMAND_BYTES{return Err(error("LIMIT_EXCEEDED","command","Expected a bounded single native request JSON object"));}
    // Serde's internally tagged unit variants accept extra object fields
    // even under deny_unknown_fields. Enforce the exact unit contract before
    // deserializing the original bytes (which also catches duplicate fields).
    let shape:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|error("INVALID_REQUEST","command",&e.to_string()))?;
    let object=shape.as_object().ok_or_else(||error("INVALID_REQUEST","command","Expected one native request object"))?;
    if matches!(object.get("action").and_then(|v|v.as_str()),Some("context"|"discover"|"discard"))&&object.len()!=1{
        return Err(error("INVALID_REQUEST","command","Unexpected fields on native unit request"));
    }
    serde_json::from_slice(&bytes).map_err(|e|error("INVALID_REQUEST","command",&e.to_string()))
}
impl Request {
    pub(crate) fn render_origin(&self) -> Option<(u64, u64, u64)> {
        match self {
            Self::ContactSheet {
                session,
                revision,
                preview,
                ..
            } => Some((*session, *revision, *preview)),
            Self::Render {
                session,
                revision,
                preview,
                ..
            }
            | Self::RenderArtifact{session,revision,preview,..}| Self::RenderInteractiveArtifact{session,revision,preview,..}|Self::RenderInteractive{session,revision,preview,..}|Self::RenderViewerAuthored{session,revision,preview,..}|Self::RenderViewerAuthoredArtifact{session,revision,preview,..}|Self::RenderInspection{session,revision,preview,..}
            | Self::Export {
                session,
                revision,
                preview,
                ..
            } => Some((*session, *revision, *preview)),
            Self::Invoke {
                invocation,
                preview: Some(preview),
            } if matches!(
                invocation.capability.as_str(),
                "design.review" | "design.reviewRepresentative"
            ) =>
            {
                Some((
                    invocation.session_id,
                    invocation.expected_revision,
                    *preview,
                ))
            }
            _ => None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Image {
    pub data: String,
    pub mime_type: String,
    pub metadata: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Output {
    pub value: Value,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub prepared: bool,
}
impl Output {
    pub fn value(value: Value) -> Self {
        Self {
            value,
            images: vec![],
            prepared: false,
        }
    }
}
pub fn submit(client: &Client, request: &Request) -> Result<Reply> {
    match request {
        Request::Discover => client.discover(),
        Request::Context => client.context(),
        Request::ExternalPrompt{session,adapter,operation}=>client.external_prompt(*session,adapter.clone(),operation.clone()),
        Request::Invoke {
            invocation,
            preview,
        } => match preview {
            Some(p) => client.extend(*p, invocation.clone()),
            None => client.invoke(invocation.clone()),
        },
        Request::Render {
            preview,
            composition,
            frame,
            divisor,
            ..
        } | Request::RenderArtifact{preview,composition,frame,divisor,..}| Request::RenderInteractiveArtifact{preview,composition,frame,divisor,..}|Request::RenderInteractive{preview,composition,frame,divisor,..}|Request::RenderViewerAuthored{preview,composition,frame,divisor,..}|Request::RenderViewerAuthoredArtifact{preview,composition,frame,divisor,..}|Request::RenderInspection{preview,composition,frame,divisor,..} => client.preview(*preview, composition.clone(), *frame, *divisor),
        Request::ContactSheet {
            preview,
            composition,
            frames,
            divisor,
            ..
        } => client.preview(
            *preview,
            composition.clone(),
            *frames.first().ok_or_else(|| {
                error(
                    "INVALID_ARGUMENTS",
                    "frames",
                    "At least one sample required",
                )
            })?,
            *divisor,
        ),
        Request::Export {
            preview,
            composition,
            first,
            ..
        } => client.preview(*preview, composition.clone(), *first, 1),
        Request::SetFrame {
            session,
            revision,
            frame,
        } => client.set_frame(*session, *revision, *frame),
        Request::Validate {
            session,
            revision,
            preview,
        } => client.validate(*session, *revision, *preview),
        Request::Commit {
            session,
            revision,
            preview,
            label,
        } => client.commit_task(*session, *revision, *preview, label.clone()),
        Request::CommitQuick{session,revision,preview,label}=>client.commit_task_quick(*session,*revision,*preview,label.clone()),
        Request::ImportAuthorized{session,revision,ids}=>client.import_authorized(*session,*revision,ids.clone()),
        Request::ImportGenerated{session,revision,ids}=>client.import_generated(*session,*revision,ids.clone()),
        Request::RegisterGenerated{session,revision,id,sha256}=>client.register_generated(*session,*revision,id.clone(),sha256.clone()),
        Request::Save { session, revision } => client.save(*session, *revision),
        Request::Undo {
            session,
            revision,
            redo,
        } => client.undo_task(*session, *revision, *redo),
        Request::Activate {
            session,
            revision,
            composition,
        } => client.activate(*session, *revision, composition.clone()),
        Request::Discard => client.discard(),
    }
}
pub fn await_reply(reply: Reply, cancel: &AtomicBool, timeout: Duration) -> Result<Response> {
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(error("CANCELLED", "request", "Request cancelled"));
        }
        if start.elapsed() > timeout {
            cancel.store(true, Ordering::Release);
            return Err(error(
                "TIMEOUT",
                "request",
                "Owner response deadline exceeded",
            ));
        }
        match reply.recv_timeout(Duration::from_millis(25)) {
            Ok(v) => return v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err(error("SESSION_CLOSED", "request", "Owner disconnected")),
        }
    }
}
pub fn encode_response(
    response: Response,
    request: &Request,
    cancel: &AtomicBool,
) -> Result<Output> {
    match response {
        Response::Inspected(mut value) => {
            let mut images = vec![];
            if let Some(image) = value.as_object_mut().and_then(|v| v.remove("image")) {
                if let (Some(data), Some(mime)) =
                    (image["data"].as_str(), image["mimeType"].as_str())
                {
                    images.push(Image {
                        data: data.into(),
                        mime_type: mime.into(),
                        metadata: value.clone(),
                    });
                }
            }
            Ok(Output {
                value,
                images,
                prepared: false,
            })
        }
        Response::Prepared(value) => Ok(Output {
            value,
            images: vec![],
            prepared: true,
        }),
        Response::Review(review) => {
            if review.general.is_none() {
                return Err(error(
                    "UNSUPPORTED_PROPERTY",
                    "review",
                    "Specialized local production review belongs to the native agent runtime",
                ));
            }
            let (payload, evidence) = review
                .render_payload(cancel)
                .map_err(|e| error("RENDER_FAILED", "review", &e))?;
            let images = payload["cases"][0]["images"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(index, data)| Image {
                    data: data.as_str().unwrap().into(),
                    mime_type: "image/png".into(),
                    metadata: json!({"index":index,"frameEvidence":evidence}),
                })
                .collect();
            Ok(Output {
                value: json!({"previewId":review.preview,"frameEvidence":evidence,"analysis":"Actual sampled native GPU images; external agent supplies visual reasoning; no local-model review inferred"}),
                images,
                prepared: false,
            })
        }
        Response::Preview(preview) => {
            if let Request::RenderInspection{session,revision,preview:expected,composition,frame,divisor,inspection}=request{
                if preview.provenance()!=(*session,*revision,*expected){return Err(error("REVISION_CONFLICT","inspection","Inspection snapshot origin changed"));}
                let started=Instant::now();let gpu=preview.render_inspection(inspection,cancel)?;let wall=started.elapsed().as_secs_f64()*1000.;
                let encoding=Instant::now();let bytes=crate::export::gpu_image_bytes_profile_tone(&gpu,crate::export::ImageFormat::Png8,crate::color_finishing::OutputProfile::Legacy,preview.tone_mapping(),None,cancel)?;
                if bytes.len()>2*1024*1024{return Err(error("LIMIT_EXCEEDED","inspection","Inspection PNG exceeds 2 MiB; select Half/Quarter or a smaller native region"));}
                if cancel.load(Ordering::Acquire){return Err(error("CANCELLED","inspection","Inspection cancelled"));}
                let meaning=match inspection.mode{InspectionMode::Full=>if inspection.region.is_some(){"Native exact authored Preview region with original camera coordinates; not full-scene or commit evidence"}else{"Independent full composition authored Preview sample; not commit evidence"},InspectionMode::Layout=>"Native Layout geometry projection with active composition motion blur disabled; 2D and unsupported layout geometry retain native behavior",InspectionMode::Layers=>"Selected independent existing 2D layers with native transforms, timing and masks; other artwork hidden and active composition motion blur disabled",InspectionMode::DirectLighting=>"Authored direct light and direct shadows, with environment lighting/reflections, diffuse GI, AO, scene reflections/refraction, background transmission and active-composition motion/lens blur disabled",InspectionMode::MaterialLook=>"Authored materials under authored direct/environment lighting; direct shadows, diffuse GI, AO, scene reflections/refraction, background transmission and active-composition motion/lens blur disabled; not an isolated material AOV"};
                let metadata=json!({"sessionId":session,"revision":revision,"previewId":expected,"compositionId":composition,"frame":frame,"divisor":divisor,"width":gpu.width(),"height":gpu.height(),"time":gpu.time(),"renderWallMs":wall,"encodeWallMs":encoding.elapsed().as_secs_f64()*1000.,"inspection":inspection,"previewQuality":"independent-inspection","commitEvidence":false,"analysis":meaning,"alpha":"Actual native RGBA PNG; not continuous animation evidence"});
                return Ok(Output{value:metadata.clone(),images:vec![Image{data:crate::media::encode_pdf_base64(&bytes),mime_type:"image/png".into(),metadata}],prepared:false});
            }
            if let Request::ContactSheet {
                session,
                revision,
                preview: expected,
                frames,
                columns,
                ..
            } = request
            {
                if preview.provenance() != (*session, *revision, *expected) {
                    return Err(error(
                        "REVISION_CONFLICT",
                        "contactSheet",
                        "Snapshot origin changed",
                    ));
                }
                let (gpu, mut metadata) = preview.contact_sheet(frames, *columns, cancel)?;
                let bytes = crate::export::gpu_image_bytes(
                    &gpu,
                    crate::export::ImageFormat::Png8,
                    None,
                    cancel,
                )?;
                if bytes.len() > 2097152 {
                    return Err(error(
                        "LIMIT_EXCEEDED",
                        "contactSheet",
                        "Contact sheet PNG exceeds 2 MiB",
                    ));
                }
                metadata["width"] = json!(gpu.width());
                metadata["height"] = json!(gpu.height());
                return Ok(Output {
                    value: metadata.clone(),
                    images: vec![Image {
                        data: crate::media::encode_pdf_base64(&bytes),
                        mime_type: "image/png".into(),
                        metadata,
                    }],
                    prepared: false,
                });
            }
            if let Request::Export {
                session,
                revision,
                preview: expected,
                first,
                last,
                ..
            } = request
            {
                if preview.provenance() != (*session, *revision, *expected) {
                    return Err(error(
                        "REVISION_CONFLICT",
                        "export",
                        "Snapshot origin changed",
                    ));
                }
                return Ok(Output::value(
                    preview.export_sequence(*first, *last, cancel)?,
                ));
            }
            let (session,revision,expected,composition,frame,divisor,artifact,interactive,viewer_authored)=match request {
                Request::Render{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,false,false,false),
                Request::RenderArtifact{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,true,false,false),
                Request::RenderInteractiveArtifact{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,true,true,false),
                Request::RenderInteractive{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,false,true,false),
                Request::RenderViewerAuthored{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,false,false,true),
                Request::RenderViewerAuthoredArtifact{session,revision,preview,composition,frame,divisor}=>(session,revision,preview,composition,frame,divisor,true,false,true),
                _=>{
                return Err(error(
                    "INVALID_REQUEST",
                    "render",
                    "Render request required",
                ));
                }
            };
            if artifact{preview.check_artifact_extent()?;}
            if preview.provenance() != (*session, *revision, *expected) {
                return Err(error(
                    "REVISION_CONFLICT",
                    "preview",
                    "Rendered snapshot origin changed",
                ));
            }
            let witness=if interactive{None}else{preview.begin_exact_delivery(viewer_authored,cancel)};
            let started = Instant::now();
            let (gpu,viewer_route)=if viewer_authored{let(g,r)=preview.render_viewer_authored(cancel)?;(g,Some(r))}else if interactive{(preview.render_interactive(cancel)?,None)}else{(preview.render(cancel)?,None)};
            let render_wall_ms = started.elapsed().as_secs_f64() * 1000.;
            let encode_started = Instant::now();
            let bytes = crate::export::gpu_image_bytes_profile_tone(
                &gpu,crate::export::ImageFormat::Png8,crate::color_finishing::OutputProfile::Legacy,preview.tone_mapping(),None,cancel,
            )?;
            if !artifact && bytes.len() > 2 * 1024 * 1024 {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "png",
                    "Preview exceeds 2 MiB; request reduced resolution",
                ));
            }
            if cancel.load(Ordering::Acquire) {
                return Err(error("CANCELLED", "render", "Render cancelled"));
            }
            let mut metadata = json!({"sessionId":session,"revision":revision,"previewId":expected,"compositionId":composition,"frame":frame,"divisor":divisor,"width":gpu.width(),"height":gpu.height(),"time":gpu.time(),"renderWallMs":render_wall_ms,"encodeWallMs":encode_started.elapsed().as_secs_f64()*1000.,"alpha":"RGBA PNG; actual native GPU frame","analysis":"A sampled frame, not continuous temporal analysis"});
            if let Some(route)=viewer_route{metadata["previewQuality"]=json!("viewer-authored");metadata["viewerRoute"]=json!(route);metadata["commitEvidence"]=json!(true);metadata["guideOverlay"]=json!("editor-only; excluded from raw evidence");metadata["analysis"]=json!("Actual current parked Viewer selected extent with authored Preview passes; not an ordinary full-raster or interactive proxy frame");}
            if interactive{metadata["previewQuality"]=json!("interactive-native-reduced");metadata["commitEvidence"]=json!(false);metadata["analysis"]=json!("Reduced-raster look-development preview; request exact authored preview before commit");}
            if artifact {
                metadata["artifact"]=super::preview_artifact::encode(&bytes,cancel)?;
                let retained=preview.record_exact_delivery(witness,&gpu,cancel);
                if viewer_authored{metadata["rawFrameRetainedForOwnerViewer"]=json!(retained);}
                return Ok(Output::value(metadata));
            }
            let retained=preview.record_exact_delivery(witness,&gpu,cancel);
            if viewer_authored{metadata["rawFrameRetainedForOwnerViewer"]=json!(retained);}
            Ok(Output {
                value: metadata.clone(),
                images: vec![Image {
                    data: crate::media::encode_pdf_base64(&bytes),
                    mime_type: "image/png".into(),
                    metadata,
                }],
                prepared: false,
            })
        }
    }
}
pub struct Headless {
    session: Session,
    host: Host,
    client: Client,
}
impl Headless {
    pub fn new(session: Session, grant: Grant) -> Result<Self> {
        let mut host = Host::default();
        let client = host.connect(&session, grant)?;
        Ok(Self {
            session,
            host,
            client,
        })
    }
    fn response(&mut self, request: &Request, cancel: &AtomicBool) -> Result<Response> {
        let reply = submit(&self.client, request)?;
        self.host.poll_mut(&mut self.session);
        if matches!(request,Request::ImportGenerated{..}){
            let start=Instant::now();
            loop{
                if cancel.load(Ordering::Acquire)||start.elapsed()>Duration::from_secs(30){
                    self.host.disconnect(self.client.id());return Err(error("CANCELLED","generatedImages","Generated-image import stopped"));
                }
                match reply.recv_timeout(Duration::from_millis(5)){
                    Ok(result)=>return result,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{self.host.poll_mut(&mut self.session);},
                    Err(_)=>return Err(error("SESSION_CLOSED","generatedImages","Owner disconnected"))
                }
            }
        }
        await_reply(reply, cancel, Duration::from_secs(10))
    }
    pub fn call(&mut self, request: &Request, cancel: &AtomicBool) -> Result<Output> {
        if let Some((session, revision, preview)) = request.render_origin() {
            self.response(
                &Request::Validate {
                    session,
                    revision,
                    preview,
                },
                cancel,
            )?;
        }
        let response = self.response(request, cancel)?;
        let output = encode_response(response, request, cancel)?;
        if let Some((session, revision, preview)) = request.render_origin() {
            self.response(
                &Request::Validate {
                    session,
                    revision,
                    preview,
                },
                cancel,
            )?;
        }
        Ok(output)
    }
}

pub trait Endpoint: Send {
    fn execute(&mut self, request: &Request, cancel: &AtomicBool) -> Result<Output>;
}
impl Endpoint for Headless {
    fn execute(&mut self, request: &Request, cancel: &AtomicBool) -> Result<Output> {
        self.call(request, cancel)
    }
}
