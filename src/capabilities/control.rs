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
/// alter saved Preview/Final settings or count this sample as ordinary commit evidence.
/// Exact Full ROI may produce a separate explicitly selected receipt.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum InspectionMode{#[serde(alias="final")] Full,Layout,LayoutFog,Layers,DirectLighting,MaterialLook,#[serde(alias="hardwareShader")] FastPreview,FastPreviewFog}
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
    /// Explicit lossy presentation only. Native authored raster, no exact
    /// preview/commit receipt. The renderer does not alter saved passes.
    RenderFastReview {session:u64,revision:u64,preview:u64,composition:String,frame:i64,divisor:u32,quality:u8},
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
    CommitScoped {session:u64,revision:u64,preview:u64,label:String,evidence_id:String},
    ImportAuthorized {session:u64,revision:u64,ids:Vec<String>},
    ImportGenerated {session:u64,revision:u64,ids:Vec<String>},
    RegisterGenerated {session:u64,revision:u64,id:String,sha256:String},
    StartHdri{session:u64,revision:u64,composition:String,prompt:String},
    HdriJob{session:u64,revision:u64,id:String,cancel:bool},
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
            |Self::RenderFastReview{session,revision,preview,..}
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
        Request::RenderFastReview{preview,composition,frame,divisor,quality,..}=>{
            super::fast_review::validate(*divisor,*quality)?;
            client.preview(*preview,composition.clone(),*frame,*divisor)
        }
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
        Request::CommitScoped{session,revision,preview,label,evidence_id}=>client.commit_task_scoped(*session,*revision,*preview,label.clone(),evidence_id.clone()),
        Request::ImportAuthorized{session,revision,ids}=>client.import_authorized(*session,*revision,ids.clone()),
        Request::ImportGenerated{session,revision,ids}=>client.import_generated(*session,*revision,ids.clone()),
        Request::StartHdri{session,revision,composition,prompt}=>client.start_hdri(*session,*revision,composition.clone(),prompt.clone()),
        Request::HdriJob{session,revision,id,cancel}=>client.hdri_job(*session,*revision,id.clone(),*cancel),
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
                let started=Instant::now();let (rendered,fog)=crate::gpu_preview_depth::measure(||preview.render_inspection(inspection,cancel));let (gpu,hardware_work)=rendered?;let wall=started.elapsed().as_secs_f64()*1000.;
                let encoding=Instant::now();let (bytes,adaptive)=crate::export::bounded_inline_preview_png8(&gpu,preview.tone_mapping(),cancel)?;
                if bytes.len()>crate::export::INLINE_PREVIEW_PNG_MAX_BYTES{return Err(error("LIMIT_EXCEEDED","inspection","Inspection PNG exceeds 2 MiB; select Half/Quarter or a smaller native region"));}
                if cancel.load(Ordering::Acquire){return Err(error("CANCELLED","inspection","Inspection cancelled"));}
                let meaning=match inspection.mode{InspectionMode::Full=>if inspection.region.is_some(){"Native exact authored Preview region with original camera coordinates; not full-scene or commit evidence"}else{"Independent full composition authored Preview sample; not commit evidence"},InspectionMode::Layout=>"Layout: neutral placement/geometry, no material evidence. Volumes omitted; 2D and unsupported layout geometry retain native behavior",InspectionMode::LayoutFog=>"Layout: neutral placement/geometry, no material evidence. Procedural fog clips at proven opaque depth in one coherent native group; partial-alpha/coverage pixels are left unchanged, otherwise fog omitted when native geometry lacks coherent depth. Simulated volumes omitted",InspectionMode::FastPreview=>"Fast Preview: actual material color/textures, basic authored direct/environment diffuse; physical shadows, GI/AO/reflections/refraction/lens/motion blur omitted. Volumes omitted, 2D/rain retain native paths. Not render evidence",InspectionMode::FastPreviewFog=>"Fast Preview with analytic procedural fog clipped at proven opaque depth; partial-alpha/coverage pixels are left unchanged. Fog is omitted when native geometry lacks coherent depth. Simulated volumes omitted. Actual textures and basic light only; 2D/rain retain native routes. Not render evidence",InspectionMode::Layers=>"Selected independent existing 2D layers with native transforms, timing and masks; other artwork hidden and active composition motion blur disabled",InspectionMode::DirectLighting=>"Authored direct light and direct shadows, with environment lighting/reflections, diffuse GI, AO, scene reflections/refraction, background transmission and active-composition motion/lens blur disabled",InspectionMode::MaterialLook=>"Authored materials under authored direct/environment lighting; direct shadows, diffuse GI, AO, scene reflections/refraction, background transmission and active-composition motion/lens blur disabled; not an isolated material AOV"};
                let mut metadata=json!({"sessionId":session,"revision":revision,"previewId":expected,"compositionId":composition,"frame":frame,"divisor":divisor,"width":gpu.width(),"height":gpu.height(),"time":gpu.time(),"renderWallMs":wall,"encodeWallMs":encoding.elapsed().as_secs_f64()*1000.,"pngBytes":bytes.len(),"losslessAdaptivePng":adaptive,"inspection":inspection,"previewQuality":"independent-inspection","commitEvidence":false,"analysis":meaning,"alpha":"Actual native RGBA PNG; not continuous animation evidence"});
                metadata["sourceExtent"]=json!(preview.inspection_source_extent());
                if let Some(work)=hardware_work{
                    metadata["previewQuality"]=json!("fast-preview-shader");
                    metadata["rasterWork"]=json!(work);
                    metadata["rasterIntent"]=json!(if *divisor==1{"full-raster-fast-shader"}else{"reduced-native-groups-with-reported-full-raster-fallback"});
                    metadata["approximateFog"]=json!(inspection.mode==InspectionMode::FastPreviewFog);
                    metadata["sceneDepthClip"]=json!(fog.clipped>0);metadata["fogReview"]=json!(fog);metadata["fogDepthStatus"]=json!(if fog.omitted_no_coherent_depth>0{"Some procedural fog was omitted: no compatible native depth/group for those fields"}else if fog.clipped>0{"Procedural fog clips at proven opaque native depth; partial-alpha/coverage pixels are left unchanged"}else if fog.no_geometry>0{"Analytic fog: no active native geometry in its composition"}else{"No procedural fog rendered"});
                    metadata["retainedEffects"]=json!("2D/rain and other non-volume effects retain authored compositor; may still be costly");
                }
                if matches!(inspection.mode,InspectionMode::Layout|InspectionMode::LayoutFog){
                    metadata["previewQuality"]=json!("layout-placement");
                    metadata["approximateFog"]=json!(inspection.mode==InspectionMode::LayoutFog);
                    metadata["sceneDepthClip"]=json!(fog.clipped>0);metadata["fogReview"]=json!(fog);metadata["fogDepthStatus"]=json!(if fog.omitted_no_coherent_depth>0{"Some procedural fog was omitted: no compatible native depth/group for those fields"}else if fog.clipped>0{"Procedural fog clips at proven opaque native depth; partial-alpha/coverage pixels are left unchanged"}else if fog.no_geometry>0{"Analytic fog: no active native geometry in its composition"}else{"No procedural fog rendered"});
                    if *divisor==1{metadata["rasterIntent"]=json!("full-raster-layout");metadata["rasterWork"]=json!(crate::render::FastReviewRasterWork::default());}
                }
                if let Some(evidence)=preview.record_scoped_evidence(inspection,cancel){
                    metadata["scopedEvidence"]=json!(evidence);
                    metadata["analysis"]=json!("Actual native Full-authored Preview region, original composition coordinates; explicit scoped commit may use this receipt after matching diagnostics if the native journal qualifies. Pixels outside the region and other times are not reviewed. Not ordinary full-frame evidence.");
                }
                return Ok(Output{value:metadata.clone(),images:vec![Image{data:crate::media::encode_pdf_base64(&bytes),mime_type:"image/png".into(),metadata}],prepared:false});
            }
            if let Request::RenderFastReview{session,revision,preview:expected,composition,frame,divisor,quality}=request {
                super::fast_review::validate(*divisor,*quality)?;
                if preview.provenance()!=(*session,*revision,*expected){return Err(error("REVISION_CONFLICT","fastReview","Preview snapshot origin changed"));}
                // Even a successful JPEG review never advances ordinary
                // render evidence. Its explicitly reduced native groups are
                // approximate look development, not Full/Viewer truth.
                let started=Instant::now();let (gpu,work)=preview.render_fast_review(cancel)?;
                let render_ms=started.elapsed().as_secs_f64()*1000.;
                let encoding=Instant::now();
                let bytes=super::fast_review::encode(&gpu,preview.tone_mapping(),*quality,cancel)?;
                if cancel.load(Ordering::Acquire){return Err(error("CANCELLED","fastReview","Preview cancelled"));}
                let metadata=json!({"sessionId":session,"revision":revision,"previewId":expected,"compositionId":composition,"frame":frame,"divisor":divisor,"width":gpu.width(),"height":gpu.height(),"time":gpu.time(),"renderWallMs":render_ms,"encodeWallMs":encoding.elapsed().as_secs_f64()*1000.,"imageBytes":bytes.len(),"jpegQuality":quality,"mimeType":"image/jpeg","lossy":true,"previewQuality":"fast-review-jpeg","commitEvidence":false,"alpha":"Opaque 8-bit presentation only; JPEG has no alpha","rasterWork":work,"analysis":"Non-evidence native look development. Reduced native scene groups are reported separately from full-raster fallbacks; JPEG presentation is lossy. Request exact PNG before ordinary commit."});
                return Ok(Output{value:metadata.clone(),images:vec![Image{data:crate::media::encode_pdf_base64(&bytes),mime_type:"image/jpeg".into(),metadata}],prepared:false});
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
            let retrieval_started=Instant::now();
            let previously_delivered=if interactive{None}else{preview.reuse_exact_delivery(viewer_authored,cancel)};
            let reused=previously_delivered.is_some();
            let (witness,gpu,viewer_route,render_wall_ms,exact_retrieval_wall_ms)=if let Some((w,g,r))=previously_delivered{
                (Some(w),g,viewer_authored.then_some(r),0.,retrieval_started.elapsed().as_secs_f64()*1000.)
            }else{
                let w=if interactive{None}else{preview.begin_exact_delivery(viewer_authored,cancel)};
                let started=Instant::now();
                let (g,route)=if viewer_authored{let(g,r)=preview.render_viewer_authored(cancel)?;(g,Some(r))}
                    else if interactive{(preview.render_interactive(cancel)?,None)}else{(preview.render(cancel)?,None)};
                (w,g,route,started.elapsed().as_secs_f64()*1000.,0.)
            };
            let encode_started = Instant::now();
            let (bytes,adaptive) = if artifact {
                (crate::export::gpu_image_bytes_profile_tone(
                    &gpu,crate::export::ImageFormat::Png8,crate::color_finishing::OutputProfile::Legacy,preview.tone_mapping(),None,cancel,
                )?,false)
            } else {
                crate::export::bounded_inline_preview_png8(&gpu,preview.tone_mapping(),cancel)?
            };
            if !artifact && bytes.len() > crate::export::INLINE_PREVIEW_PNG_MAX_BYTES {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "png",
                    "Preview exceeds 2 MiB; request reduced resolution",
                ));
            }
            if cancel.load(Ordering::Acquire) {
                return Err(error("CANCELLED", "render", "Render cancelled"));
            }
            // A repeated delivery is not a new render and cannot extend the
            // original short raw-frame TTL. Refuse if dependencies changed
            // during PNG encoding, rather than delivering stale pixels.
            let recheck_reused=||->Result<()>{
                if reused&&!preview.reuse_exact_delivery(viewer_authored,cancel)
                    .is_some_and(|(current,_,_)|witness.as_ref().is_some_and(|before|before.same_capture(&current))){
                    return Err(error("REVISION_CONFLICT","preview","Exact retained frame changed during retrieval; request a new actual preview"));
                }
                Ok(())
            };
            let mut metadata = json!({"sessionId":session,"revision":revision,"previewId":expected,"compositionId":composition,"frame":frame,"divisor":divisor,"width":gpu.width(),"height":gpu.height(),"time":gpu.time(), "renderWallMs":render_wall_ms,"exactRetrievalWallMs":exact_retrieval_wall_ms,"exactNativeFrameReused":reused,"encodeWallMs":encode_started.elapsed().as_secs_f64()*1000.,"pngBytes":bytes.len(),"losslessAdaptivePng":adaptive,"alpha":"RGBA PNG; actual native GPU frame","analysis":"A sampled frame, not continuous temporal analysis"});
            if let Some(route)=viewer_route{metadata["previewQuality"]=json!("viewer-authored");metadata["viewerRoute"]=json!(route);metadata["commitEvidence"]=json!(true);metadata["guideOverlay"]=json!("editor-only; excluded from raw evidence");metadata["analysis"]=json!("Actual current parked Viewer selected extent with authored Preview passes; not an ordinary full-raster or interactive proxy frame");}
            if interactive{metadata["previewQuality"]=json!("interactive-native-reduced");metadata["commitEvidence"]=json!(false);metadata["analysis"]=json!("Reduced-raster look-development preview; request exact authored preview before commit");}
            if artifact {
                metadata["artifact"]=super::preview_artifact::encode(&bytes,cancel)?;
                recheck_reused()?;
                let retained=reused||preview.record_exact_delivery(witness,&gpu,cancel);
                if viewer_authored{metadata["rawFrameRetainedForOwnerViewer"]=json!(retained);}
                return Ok(Output::value(metadata));
            }
            let data=crate::media::encode_pdf_base64(&bytes);
            recheck_reused()?;
            let retained=reused||preview.record_exact_delivery(witness,&gpu,cancel);
            if viewer_authored{metadata["rawFrameRetainedForOwnerViewer"]=json!(retained);}
            Ok(Output {
                value: metadata.clone(),
                images: vec![Image {
                    data,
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
