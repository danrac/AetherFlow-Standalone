//! Independent revision-bound option journals on the existing live Host.
use super::{design_plan::{Design, OptionPlan}, vector_render_feedback as render_feedback};
use crate::{
    capabilities::{
        dispatch::{Grant, Invocation},
        live::{Client, Host, Reply, Response},
    },
    creative,
    gpu_display::GpuDisplayTexture,
    gpu_frame::GpuFrame,
    session::Session,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};
#[derive(Clone)]
pub struct Rendered {
    pub frame: GpuFrame,
    pub display: Arc<GpuDisplayTexture>,
}
pub struct RenderJob {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Rendered, String>>,
}
impl RenderJob {
    pub fn spawn(request: crate::capabilities::dispatch::PreviewRequest) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let result = (|| {
                let frame = request.render(&worker).map_err(|e| e.to_string())?;
                let divisor = frame.width().max(frame.height()).div_ceil(640).max(1);
                let display = crate::gpu_display::prepare_canvas_sized(
                    &frame,
                    frame.width().div_ceil(divisor),
                    frame.height().div_ceil(divisor),
                    &|| worker.load(Ordering::Acquire),
                )
                .map_err(|e| e.to_string())?;
                Ok(Rendered {
                    frame,
                    display: Arc::new(display),
                })
            })();
            let _ = tx.send(result);
        });
        Self { cancel, rx }
    }
    pub fn poll(&self) -> Result<Option<Rendered>, String> {
        match self.rx.try_recv() {
            Ok(result) => result.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(_) => Err("Native preview worker disconnected".into()),
        }
    }
}
impl Drop for RenderJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct FeedbackJob {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<(crate::capabilities::dispatch::PreviewRequest, render_feedback::Review)>,
}
impl FeedbackJob {
    fn spawn(request:crate::capabilities::dispatch::PreviewRequest,plan:OptionPlan,keep_strip:bool)->Self {
        let (tx,rx)=mpsc::sync_channel(1);
        let cancel=Arc::new(AtomicBool::new(false));
        let local=cancel.clone();
        std::thread::spawn(move|| {
            let review=render_feedback::verify_with_strip(&request,&plan,&local,keep_strip);
            let _=tx.send((request,review));
        });
        Self{cancel,rx}
    }
}
impl Drop for FeedbackJob {
    fn drop(&mut self){self.cancel.store(true,Ordering::Release);}
}
/// Closed diagnostic domain; never serialize the rejection message or model data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativePreparationStage {
    Origin, ActiveCanvas, BriefOrRevision, ScratchRoot, Validation,
    Compiler, OperationBudget, Grant, Create, Batch, TextInspection, TextLayout,
    PreviewRequest, Rendering, Distinctness, VectorVisibility, RenderFeedback, RenderFeedbackUnresolved,
}
impl NativePreparationStage {
    pub fn receipt_code(self) -> &'static str {
        match self {
            Self::Origin => "origin", Self::ActiveCanvas => "active_canvas",
            Self::BriefOrRevision => "brief_or_revision", Self::ScratchRoot => "scratch_root",
            Self::Validation => "validation", Self::Compiler => "compiler",
            Self::OperationBudget => "operation_budget", Self::Grant => "grant",
            Self::Create => "composition_create", Self::Batch => "creative_batch",
            Self::TextInspection => "text_inspection", Self::TextLayout => "text_layout",
            Self::PreviewRequest => "preview_request", Self::Rendering => "rendering",
            Self::Distinctness => "distinctness", Self::VectorVisibility => "vector_visibility",
            Self::RenderFeedback => "render_feedback", Self::RenderFeedbackUnresolved => "render_feedback_unresolved",
        }
    }
}
/// Structural host reply classes only; unknown codes never leave memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativePreparationReason {
    Arguments, Validation, Limit, Permission, Stale, Cancelled, Other,
    FlowMeasurements, FlowBounds, FlowCompilation, FlowOperationBudget, FlowQueue,
}
impl NativePreparationReason {
    fn from_host(error: &crate::Error) -> Self {
        match error.code.as_str() {
            "INVALID_ARGUMENTS" => Self::Arguments,
            "INVALID_DOCUMENT" | "VALIDATION_FAILED" => Self::Validation,
            "LIMIT_EXCEEDED" => Self::Limit,
            "SCOPE_DENIED" | "NOT_ALLOWED" | "PERMISSION_DENIED" => Self::Permission,
            "STALE_REVISION" | "STALE_SESSION" => Self::Stale,
            "CANCELLED" => Self::Cancelled,
            _ => Self::Other,
        }
    }
    pub fn receipt_code(self) -> &'static str {
        match self {
            Self::Arguments => "arguments", Self::Validation => "validation",
            Self::Limit => "limit", Self::Permission => "permission",
            Self::Stale => "stale", Self::Cancelled => "cancelled", Self::Other => "other",
            Self::FlowMeasurements => "flow_measurements", Self::FlowBounds => "flow_bounds",
            Self::FlowCompilation => "flow_compilation",
            Self::FlowOperationBudget => "flow_operation_budget", Self::FlowQueue => "flow_queue",
        }
    }
}
enum Stage {
    Create(Reply),
    Batch(Reply),
    Layout(Reply),
    Preview(Reply),
    InspectText(Reply, usize),
    Rendering(RenderJob),
    Feedback(FeedbackJob),
    Ready,
    Failed,
}
pub struct Choice {
    pub plan: OptionPlan,
    pub composition: String,
    pub client: Client,
    pub preview: u64,
    pub rendered: Option<Rendered>,
    pub motion_review_strip: Option<render_feedback::MotionReviewStrip>,
    stage: Stage,
    operations: Value,
    namespace: String,
    fonts: BTreeMap<String, std::path::PathBuf>,
    measurements: BTreeMap<String, [f64; 2]>,
    layout_applied: bool,
    pub resolved_plan: Option<OptionPlan>,
    pub quality: super::design_quality::Review,
    stacked_lines: bool,
    previous_line_bottom: Option<f64>,
    feedback_preview_started: Option<std::time::Instant>,
}
#[derive(Default)]
pub struct Proposals {
    pub choices: Vec<Choice>,
    origin: Option<(u64, u64)>,
    pub message: String,
    require_distinct: bool,
    vector_visibility_trial: bool,
    vector_render_feedback_trial: bool,
    comparison_motion_strip: bool,
    feedback_issue: Option<render_feedback::Feedback>,
    feedback_receipts: Vec<(render_feedback::ReviewCode,render_feedback::Timing)>,
    failure_stage: Option<NativePreparationStage>,
    failure_reason: Option<NativePreparationReason>,
}
impl Proposals {
    #[cfg(test)]
    pub(super) fn take_native_preview_request_for_test(
        &self,
    ) -> Option<crate::capabilities::dispatch::PreviewRequest> {
        let [choice] = self.choices.as_slice() else { return None; };
        let Stage::Preview(reply) = &choice.stage else { return None; };
        match reply.try_recv() {
            Ok(Ok(Response::Preview(request))) => Some(request),
            Err(mpsc::TryRecvError::Empty) => None,
            _ => panic!("Scratch preview capability rejected its input"),
        }
    }
    pub fn failure_stage(&self) -> Option<NativePreparationStage> {
        self.failure_stage
    }
    pub fn failure_reason(&self) -> Option<NativePreparationReason> {
        self.failure_reason
    }
    pub fn enable_vector_visibility_trial(&mut self) {
        self.vector_visibility_trial=true;
    }
    pub fn enable_vector_render_feedback_trial(&mut self) {
        self.vector_render_feedback_trial=true;
    }
    pub fn enable_comparison_motion_strip(&mut self) {self.comparison_motion_strip=true;}
    pub fn feedback_issue(&self)->Option<render_feedback::Feedback>{self.feedback_issue}
    pub fn take_feedback_receipts(&mut self)->Vec<(render_feedback::ReviewCode,render_feedback::Timing)>{
        std::mem::take(&mut self.feedback_receipts)
    }
    pub fn busy(&self) -> bool {
        self.choices
            .iter()
            .any(|c| !matches!(c.stage, Stage::Ready | Stage::Failed))
    }
    pub fn pending(&self) -> bool {
        !self.choices.is_empty()
    }
    pub fn ready(&self) -> bool {
        !self.choices.is_empty() && self.choices.iter().all(|c| matches!(c.stage, Stage::Ready))
    }
    pub fn cancel(&mut self, host: &mut Host) {
        for choice in &self.choices {
            host.disconnect(choice.client.id());
        }
        self.choices.clear();
        self.origin = None;
        self.vector_visibility_trial=false;
        self.vector_render_feedback_trial=false;
        self.comparison_motion_strip=false;
        self.feedback_issue=None;
        self.feedback_receipts.clear();
        self.failure_stage = None;
        self.failure_reason = None;
    }
    pub fn begin(
        &mut self,
        host: &mut Host,
        session: &Session,
        design: &Design,
        namespace: &str,
        root: &Path,
        fonts: &BTreeMap<String, std::path::PathBuf>,
    ) -> Result<(), String> {
        self.begin_scoped(host, session, design, namespace, root, fonts, None)
    }

    pub fn begin_revision(
        &mut self,
        host: &mut Host,
        session: &Session,
        design: &Design,
        namespace: &str,
        resources: (&Path, &BTreeMap<String, std::path::PathBuf>),
        target: &str,
    ) -> Result<(), String> {
        self.begin_scoped(
            host,
            session,
            design,
            namespace,
            resources.0,
            resources.1,
            Some(target),
        )
    }

    fn begin_scoped(
        &mut self,
        host: &mut Host,
        session: &Session,
        design: &Design,
        namespace: &str,
        root: &Path,
        fonts: &BTreeMap<String, std::path::PathBuf>,
        target: Option<&str>,
    ) -> Result<(), String> {
        use NativePreparationStage as Class;
        self.failure_stage = Some(Class::Validation);
        self.failure_reason = None;
        design.validate()?;
        if let Some(target) = target {
            if design.changed_options != [target]
                || !design.options.iter().any(|option| option.id == target)
            {
                return Err("The native revision must declare one existing option.".into());
            }
        }
        if design.options.is_empty() {
            return Err(design.message.clone());
        }
        let mut compiled = vec![];
        for plan in design
            .options
            .iter()
            .filter(|plan| target.is_none_or(|target| plan.id == target))
        {
            self.failure_stage = Some(Class::Compiler);
            let operations = plan.initial_operations(namespace, fonts)?;
            if operations.len() > 32 {
                self.failure_stage = Some(Class::OperationBudget);
                return Err("Compact option exceeds32 native operations".into());
            }
            compiled.push((
                plan.clone(),
                json!({"kind":"batch","operations":operations}),
            ));
        }
        self.cancel(host);
        self.origin = Some((session.session_id(), session.revision()));
        self.require_distinct = design
            .requirements
            .as_ref()
            .is_some_and(|r| r.distinct_options);
        let result = (|| {
            for (plan, operations) in compiled {
                let used = plan
                    .layers
                    .iter()
                    .filter_map(|l| {
                        if let super::design_plan::Layer::Text { font_id, .. } = l {
                            Some(font_id)
                        } else {
                            None
                        }
                    })
                    .collect::<std::collections::BTreeSet<_>>();
                let scoped_fonts = fonts
                    .iter()
                    .filter(|(id, _)| used.contains(id))
                    .map(|(id, p)| (id.clone(), p.clone()))
                    .collect();
                // Only the trusted compiler sees this creation/font grant. The model
                // report client remains read-only; existing compositions are not writable.
                self.failure_stage = Some(Class::Grant);
                let mut grant = Grant::read_only(session, &[]).map_err(|e| e.to_string())?;
                grant
                    .allow_creative(
                        session,
                        &[],
                        creative::Resources::new(root, scoped_fonts).map_err(|e| e.to_string())?,
                        true,
                    )
                    .map_err(|e| e.to_string())?;
                let client = host.connect(session, grant).map_err(|e| e.to_string())?;
                let composition = plan.composition_id(namespace);
                self.failure_stage = Some(Class::Create);
                let reply=client.invoke(Invocation{version:1,session_id:session.session_id(),expected_revision:session.revision(),capability:"composition.create".into(),arguments:json!({"id":composition,"name":plan.label,"width":plan.size[0],"height":plan.size[1],"fps":{"num":30,"den":1},"duration":{"num":plan.seconds,"den":1}})}).map_err(|e|e.to_string())?;
                self.choices.push(Choice {
                    plan,
                    composition,
                    client,
                    preview: 0,
                    rendered: None,
                    stage: Stage::Create(reply),
                    operations,
                    namespace: namespace.to_owned(),
                    fonts: fonts.clone(),
                    measurements: BTreeMap::new(),
                    layout_applied: false,
                    resolved_plan: None,
                    quality: Default::default(),
                    stacked_lines: design
                        .requirements
                        .as_ref()
                        .is_some_and(|r| r.stacked_lines),
                    previous_line_bottom: None,
                    feedback_preview_started: None,
                    motion_review_strip: None,
                });
            }
            Ok(())
        })();
        if result.is_err() {
            let stage = self.failure_stage;
            self.cancel(host);
            self.failure_stage = stage;
        } else {
            self.failure_stage = None;
        }
        self.message =
            "Preparing independent native option journals; live project unchanged".into();
        result
    }
    pub fn poll(&mut self, host: &mut Host, session: &Session) {
        if self
            .origin
            .is_some_and(|origin| origin != (session.session_id(), session.revision()))
        {
            self.cancel(host);
            self.message =
                "Options expired after a project/revision change. Request fresh proposals.".into();
            return;
        }
        use NativePreparationStage as Class;
        for c in &mut self.choices {
            let mut failure_stage = match c.stage {
                Stage::Create(_) => Class::Create,
                Stage::Batch(_) => Class::Batch,
                Stage::Layout(_) => Class::TextLayout,
                Stage::InspectText(..) => Class::TextInspection,
                Stage::Preview(_) => Class::PreviewRequest,
                Stage::Rendering(_) => Class::Rendering,
                Stage::Feedback(_) => Class::RenderFeedbackUnresolved,
                Stage::Ready | Stage::Failed => continue,
            };
            let mut failure_reason = None;
            let result = (|| -> Result<(), String> {
                let incoming = match &c.stage {
                    Stage::Create(r)
                    | Stage::Batch(r)
                    | Stage::Layout(r)
                    | Stage::Preview(r)
                    | Stage::InspectText(r, _) => match r.try_recv() {
                        Ok(v) => Some(v.map_err(|e| {
                            failure_reason = Some(NativePreparationReason::from_host(&e));
                            e.to_string()
                        })?),
                        Err(mpsc::TryRecvError::Empty) => None,
                        Err(_) => return Err("Native option queue disconnected".into()),
                    },
                    _ => None,
                };
                if let Some(response) = incoming {
                    match (&c.stage, response) {
                        (Stage::Create(_), Response::Prepared(v)) => {
                            c.preview = v["previewId"].as_u64().ok_or("Missing native preview")?;
                            failure_stage = Class::Batch;
                            let reply=c.client.extend(c.preview,Invocation{version:1,session_id:session.session_id(),expected_revision:session.revision(),capability:"creative.edit".into(),arguments:json!({"compositionId":c.composition,"operation":c.operations})}).map_err(|e|e.to_string())?;
                            c.stage = Stage::Batch(reply);
                        }
                        (Stage::Batch(_), Response::Prepared(v))
                        | (Stage::Layout(_), Response::Prepared(v)) => {
                            if matches!(c.stage, Stage::Layout(_)) {
                                c.layout_applied = true;
                                c.previous_line_bottom = None;
                            }
                            c.preview = v["previewId"].as_u64().ok_or("Missing native preview")?;
                            if let Some(layer) =
                                c.plan.layers.iter().find(|l| l.content().is_some())
                            {
                                failure_stage = Class::TextInspection;
                                c.stage = Stage::InspectText(
                                    c.client
                                        .inspect(
                                            c.preview,
                                            c.composition.clone(),
                                            Some(format!("{}-{}", c.composition, layer.id())),
                                        )
                                        .map_err(|e| e.to_string())?,
                                    0,
                                );
                            } else {
                                failure_stage = Class::PreviewRequest;
                                c.stage = Stage::Preview(
                                    c.client
                                        .preview(
                                            c.preview,
                                            c.composition.clone(),
                                            c.plan.preview_frame(),
                                            1,
                                        )
                                        .map_err(|e| e.to_string())?,
                                );
                            }
                        }
                        (Stage::InspectText(_, index), Response::Inspected(v)) => {
                            let texts = c
                                .plan
                                .layers
                                .iter()
                                .filter(|l| l.content().is_some())
                                .collect::<Vec<_>>();
                            let layer = texts[*index];
                            let p: [f64; 2] = serde_json::from_value(v["position"].clone())
                                .map_err(|e| e.to_string())?;
                            let size: [f64; 2] = serde_json::from_value(v["sourceSize"].clone())
                                .map_err(|e| e.to_string())?;
                            if size[0] <= 1. && size[1] <= 1. {
                                return Err(format!("Native text {} in option {} produced no visible outline; choose a supplied font that supports the exact content, not a different script font",layer.id(),c.plan.id));
                            }
                            let measuring = c.plan.flow.is_some() && !c.layout_applied;
                            if c.layout_applied {
                                let expected = c
                                    .resolved_plan
                                    .as_ref()
                                    .and_then(|o| o.layers.iter().find(|l| l.id() == layer.id()))
                                    .and_then(|l| {
                                        if let super::design_plan::Layer::Text {
                                            position, ..
                                        } = l
                                        {
                                            Some(*position)
                                        } else {
                                            None
                                        }
                                    })
                                    .ok_or("Missing resolved native text placement")?;
                                if (0..2).any(|i| (expected[i] - p[i]).abs() > 0.000001) {
                                    return Err(
                                        "Native flow placement differs from the measured layout"
                                            .into(),
                                    );
                                }
                            }
                            c.measurements.insert(layer.id().to_owned(), size);
                            if !measuring
                                && c.stacked_lines
                                && c.previous_line_bottom.is_some_and(|bottom| p[1] < bottom)
                            {
                                return Err(format!("Stacked line {} at y={} overlaps the preceding native text ending at y={}; preserve size/copy and separate actual line bounds",layer.id(),p[1],c.previous_line_bottom.unwrap()));
                            }
                            c.previous_line_bottom = Some(p[1] + size[1]);
                            if !measuring
                                && (p[0] + size[0] > f64::from(c.plan.size[0]) + 0.01
                                    || p[1] + size[1] > f64::from(c.plan.size[1]) + 0.01)
                            {
                                return Err(format!("DESIGN_GEOMETRY: option {} text {} position {:?} overflows. Measured text size {:?}; valid final x range is 0..={}, y range is 0..={}. Change this layer's actual position into those ranges; preserve exact text/font/size and do not return the rejected position unchanged.",c.plan.id,layer.id(),p,size,f64::from(c.plan.size[0])-size[0],f64::from(c.plan.size[1])-size[1]));
                            }
                            if v["text"]["content"].as_str() != layer.content() {
                                return Err("Native text differs from validated design copy".into());
                            }
                            let next = *index + 1;
                            if let Some(layer) = texts.get(next) {
                                c.stage = Stage::InspectText(
                                    c.client
                                        .inspect(
                                            c.preview,
                                            c.composition.clone(),
                                            Some(format!("{}-{}", c.composition, layer.id())),
                                        )
                                        .map_err(|e| e.to_string())?,
                                    next,
                                );
                            } else if measuring {
                                failure_stage = Class::TextLayout;
                                let resolved = c.plan.resolve_flow_classified(&c.measurements)
                                    .map_err(|(reason, error)| { failure_reason = Some(reason); error })?;
                                failure_reason = Some(NativePreparationReason::FlowCompilation);
                                let compiled = resolved.operations(&c.namespace, &c.fonts)?;
                                let mut operations = vec![];
                                for layer in &resolved.layers {
                                    let id = format!("{}-{}", c.composition, layer.id());
                                    match layer {
                                        super::design_plan::Layer::Text { position, .. } => {
                                            operations.push(creative::Operation::Property {
                                                layer: id,
                                                property: "position".into(),
                                                value: json!(position),
                                            })
                                        }
                                        super::design_plan::Layer::Rect {
                                            id: local,
                                            position,
                                            size,
                                            ..
                                        } if matches!(
                                            local.as_str(),
                                            "__flow_panel" | "__flow_accent"
                                        ) =>
                                        {
                                            if let Some(op)=compiled.iter().cloned().find(|op|matches!(op,creative::Operation::Shape{id:target,..} if target==&id)) {operations.push(op);} else {return Err(format!("Missing native fitted panel at {:?} {:?}",position,size));}
                                        }
                                        _ => (),
                                    }
                                }
                                operations.extend(
                                    compiled.into_iter()
                                        .filter(|op| {
                                            matches!(op, creative::Operation::Track { .. })
                                        }),
                                );
                                operations.push(creative::Operation::Order {
                                    layers: resolved
                                        .layers
                                        .iter()
                                        .map(|l| format!("{}-{}", c.composition, l.id()))
                                        .collect(),
                                });
                                if operations.len() > 32 {
                                    failure_reason = Some(NativePreparationReason::FlowOperationBudget);
                                    return Err(
                                        "Measured flow exceeds the bounded native batch budget"
                                            .into(),
                                    );
                                }
                                failure_reason = Some(NativePreparationReason::FlowQueue);
                                let reply=c.client.extend(c.preview,Invocation{version:1,session_id:session.session_id(),expected_revision:session.revision(),capability:"creative.edit".into(),arguments:json!({"compositionId":c.composition,"operation":{"kind":"batch","operations":operations}})}).map_err(|e|e.to_string())?;
                                c.resolved_plan = Some(resolved);
                                c.stage = Stage::Layout(reply);
                            } else {
                                c.quality = super::design_quality::inspect(
                                    c.resolved_plan.as_ref().unwrap_or(&c.plan),
                                    &c.measurements,
                                )?;
                                // Padding is a stylistic warning on the source flow; native geometry is already resolved.
                                if let Some(warning) =
                                    super::design_quality::panel_spacing_warning(&c.plan)
                                {
                                    c.quality.warnings.push(warning);
                                }
                                if !c.quality.blocking.is_empty() {
                                    return Err(c.quality.blocking.join(" "));
                                }
                                failure_stage = Class::PreviewRequest;
                                c.stage = Stage::Preview(
                                    c.client
                                        .preview(
                                            c.preview,
                                            c.composition.clone(),
                                            c.plan.preview_frame(),
                                            1,
                                        )
                                        .map_err(|e| e.to_string())?,
                                );
                            }
                        }
                        (Stage::Preview(_), Response::Preview(request)) => {
                            if self.vector_render_feedback_trial {
                                c.stage=Stage::Feedback(FeedbackJob::spawn(request,
                                    c.resolved_plan.as_ref().unwrap_or(&c.plan).clone(),self.comparison_motion_strip));
                                return Ok(());
                            }
                            if self.vector_visibility_trial {
                                use super::vector_solid_review::{evaluate,Verdict};
                                match request.scratch_composition_for_review().map(evaluate) {
                                    Ok(Verdict::NoMovingContribution)=>{
                                        failure_stage=Class::VectorVisibility;
                                        return Err("A required moving shape has no distinguishable contribution at any sampled frame. Review its fill against the background and check stationary foreground coverage; preserve the requested shapes, text and tracks.".into());
                                    }
                                    Ok(Verdict::Witnessed)=>(),
                                    _=>c.quality.warnings.push("Automatic moving-shape visibility could not be verified for this design. Review the preview and motion before applying.".into()),
                                }
                            }
                            c.stage = Stage::Rendering(RenderJob::spawn(request));
                        }
                        _ => return Err("Unexpected native design response".into()),
                    }
                }
                if let Stage::Feedback(job)=&c.stage {
                    match job.rx.try_recv() {
                        Ok((request,review))=>{
                            self.feedback_receipts.push((review.code,review.timing));
                            match review.code {
                                render_feedback::ReviewCode::Visible=>{
                                    c.motion_review_strip=review.strip;
                                    c.feedback_preview_started=Some(std::time::Instant::now());
                                    c.stage=Stage::Rendering(RenderJob::spawn(request));
                                }
                                render_feedback::ReviewCode::NoContribution=>{
                                    failure_stage=Class::RenderFeedback;
                                    self.feedback_issue=review.feedback;
                                    return Err("A required moving part was not distinguishable in the rendered samples.".into());
                                }
                                render_feedback::ReviewCode::PivotMismatch=>
                                    return Err("The native scratch transform disagreed with the proposed pivot or rotation keys.".into()),
                                render_feedback::ReviewCode::Inconclusive=>
                                    return Err("Could not verify required motion visibility in the bounded render review.".into()),
                            }
                        }
                        Err(mpsc::TryRecvError::Empty)=>(),
                        Err(_)=>return Err("Rendered visibility audit disconnected".into()),
                    }
                }
                if let Stage::Rendering(job) = &c.stage {
                    failure_stage = Class::Rendering;
                    if let Some(rendered) = job.poll()? {
                        if let Some(started)=c.feedback_preview_started.take() {
                            let mut timing=render_feedback::Timing{structure_ms:0,comparison_ms:0,native_preview_ms:0,renders:0,sample_failure:None};
                            timing.native_preview_ms=started.elapsed().as_millis().min(60_000) as u64;
                            self.feedback_receipts.push((render_feedback::ReviewCode::Visible,timing));
                        }
                        c.rendered = Some(rendered);
                        c.stage = Stage::Ready;
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                c.stage = Stage::Failed;
                self.message = error;
                self.failure_stage = Some(failure_stage);
                self.failure_reason = failure_reason;
            }
        }
        if self.ready() && self.require_distinct {
            let near_identical = self.choices.iter().enumerate().any(|(i, a)| {
                self.choices.iter().skip(i + 1).any(|b| {
                    !a.resolved_plan
                        .as_ref()
                        .unwrap_or(&a.plan)
                        .materially_distinct(b.resolved_plan.as_ref().unwrap_or(&b.plan))
                })
            });
            if near_identical {
                self.failure_stage = Some(Class::Distinctness);
                self.failure_reason = None;
                for c in &mut self.choices {
                    c.stage = Stage::Failed;
                }
                self.message="Native measured options are too similar; change actual layout, palette or graphic structure, preserving the exact content.".into();
            }
        }
        if self.ready() {
            self.message =
                "Native previews ready. Choose one option; only that journal will be applied."
                    .into();
        }
    }
    /// Replace just one prepared journal after its independent scratch render succeeds.
    pub fn replace_ready_revision(
        &mut self,
        host: &mut Host,
        session: &Session,
        revision: &mut Self,
        index: usize,
    ) -> Result<(), String> {
        let origin = Some((session.session_id(), session.revision()));
        if self.origin != origin
            || revision.origin != origin
            || !self.ready()
            || !revision.ready()
            || revision.choices.len() != 1
        {
            return Err("The pending option revision is no longer current.".into());
        }
        let old = self
            .choices
            .get(index)
            .ok_or("The selected preview is unavailable.")?;
        let new = &revision.choices[0];
        if old.plan.id != new.plan.id
            || old.composition != new.composition
            || !host.pending_is_current(session, old.client.id(), old.preview)
            || !host.pending_is_current(session, new.client.id(), new.preview)
        {
            return Err("The revised journal does not match the selected preview.".into());
        }
        if self.require_distinct
            && self.choices.iter().enumerate().any(|(i, sibling)| {
                i != index
                    && !new
                        .resolved_plan
                        .as_ref()
                        .unwrap_or(&new.plan)
                        .materially_distinct(
                            sibling.resolved_plan.as_ref().unwrap_or(&sibling.plan),
                        )
            })
        {
            return Err("The revised option is too similar to another native preview.".into());
        }
        host.disconnect(old.client.id());
        self.choices[index] = revision.choices.pop().unwrap();
        revision.origin = None;
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub fn isolated_review_copy_ticket(&self,host:&Host,owner:&Session)->Option<(u64,u64)> {
        if option_env!("AFS_PRIVATE_COMPARISON_EDITABLE_COPY")!=Some("1")
            || !self.comparison_motion_strip || self.origin!=Some((owner.session_id(),owner.revision())) {
            return None;
        }
        let [choice]=self.choices.as_slice() else{return None;};
        if !matches!(choice.stage,Stage::Ready) || choice.rendered.is_none()
            || !host.pending_is_current(owner,choice.client.id(),choice.preview) {return None;}
        Some((choice.client.id(),choice.preview))
    }

    #[cfg(debug_assertions)]
    pub fn save_isolated_review_copy(&self,host:&Host,owner:&Session,ticket:(u64,u64),
        destination:&Path)->Result<(),String> {
        use super::isolated_review_save::{ReviewOrigin,save_editable_detached_copy};
        if self.isolated_review_copy_ticket(host,owner)!=Some(ticket) {
            return Err("The rendered review is no longer current.".into());
        }
        let [choice]=self.choices.as_slice() else{return Err("No exact reviewed choice.".into());};
        let parent=destination.parent().ok_or("Choose a destination folder.")?;
        save_editable_detached_copy(owner,&ReviewOrigin::capture(owner),
            choice.resolved_plan.as_ref().unwrap_or(&choice.plan),&choice.namespace,parent,destination)
    }

    pub fn apply(
        &mut self,
        host: &mut Host,
        session: &mut Session,
        index: usize,
    ) -> Result<String, String> {
        if self.origin != Some((session.session_id(), session.revision())) {
            return Err("Design options are stale".into());
        }
        let c = self.choices.get(index).ok_or("Choose an option")?;
        if !matches!(c.stage, Stage::Ready)
            || c.rendered.is_none()
            || !host.pending_is_current(session, c.client.id(), c.preview)
        {
            return Err("Render and inspect the exact current option first".into());
        }
        let id = c.composition.clone();
        host.approve(
            session,
            c.client.id(),
            c.preview,
            "Creative Assistant: chosen design",
        )
        .map_err(|e| e.to_string())?;
        self.cancel(host);
        self.message =
            "Selected option applied as one undoable operation. Other proposals discarded.".into();
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{editor, session::Command};
    fn plan() -> Design {
        Design::parse(json!({"version":1,"message":"draft","options":[{"id":"one","label":"First","size":[640,360],"seconds":4,"layers":[{"kind":"rect","id":"panel","position":[20,200],"size":[400,100],"color":"#008080"}]}]})).unwrap()
    }
    fn feedback_fixture() -> (Design, Session, Host, Proposals, std::path::PathBuf) {
        let mut plan=render_feedback::tests::shape("#BB4210");
        plan.options[0].size=[1920,1080];
        if let super::super::design_plan::Layer::Primitive {size,..}=&mut plan.options[0].layers[0] {
            *size=[1920.,1080.];
        }
        let mut doc=editor::blank();
        let mut second=doc.composition().clone();
        second.id="second-synthetic-comp".into();
        second.layers.clear();
        second.layer_order.clear();
        doc.compositions.push(second);
        editor::feature(&mut doc, "composition-instances.v1");
        let session=Session::new(doc).unwrap();
        let host=Host::default();
        let root=std::env::temp_dir().canonicalize().unwrap();
        let p=Proposals::default();
        (plan,session,host,p,root)
    }
    fn admitted_feedback_request(p:&mut Proposals,host:&mut Host,session:&mut Session,plan:&Design,root:&Path) -> crate::capabilities::dispatch::PreviewRequest {
            p.begin(host,session,plan,"feedback-lifecycle",root,&Default::default()).unwrap();
            (0..100).find_map(|frame|{
                host.set_view(session,frame,vec![],Some("synthetic-view".into()));
                host.poll_mut(session);
                let request=p.take_native_preview_request_for_test();
                if request.is_none(){p.poll(host,session);}
                request
            }).expect("production native scratch request")
    }
    #[test]
    fn production_poll_retains_feedback_lease_until_true_comp_change() {
        use crate::capabilities::dispatch::FeedbackSampleFailure as Failure;
        assert!(super::super::design_plan::compound_enabled(),"marked preview profile required");
        let (plan,mut session,mut host,mut p,root)=feedback_fixture();
        let before=session.snapshot().document;
        let request=admitted_feedback_request(&mut p,&mut host,&mut session,&plan,&root);
        let provenance=request.provenance();
        assert_eq!(provenance.1,session.revision());
        assert_ne!(provenance.2,0);
        let public_renderable=request.clone();
        for frame in 0..3 {
            host.set_view(&session,frame,vec![],None);
            host.poll_mut(&mut session);
            assert!(!request.is_cancelled(&AtomicBool::new(false)));
            assert!(!public_renderable.is_cancelled(&AtomicBool::new(false)));
        }
        // Exhaust, rather than top up, the actual grant to stop before GPU.
        while request.reserve_additional_samples(1).is_ok() {}
        p.choices[0].stage=Stage::Feedback(FeedbackJob::spawn(request,plan.options[0].clone(),false));
        let mut receipt=vec![];
        for _ in 0..100 {
            host.poll_mut(&mut session);
            p.poll(&mut host,&session);
            receipt=p.take_feedback_receipts();
            if !receipt.is_empty(){break;}
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(receipt.len(),1);
        assert_eq!(receipt[0].0,render_feedback::ReviewCode::Inconclusive);
        assert_eq!(receipt[0].1.renders,1);
        assert_eq!(receipt[0].1.sample_failure,Some(Failure::SampleBudget));
        assert!(!p.ready());
        assert_eq!(session.snapshot().document,before);
        assert_ne!(provenance.2,0);

        let live=admitted_feedback_request(&mut p,&mut host,&mut session,&plan,&root);
        assert!(!live.is_cancelled(&AtomicBool::new(false)));
        session.activate("second-synthetic-comp").unwrap();
        host.poll_mut(&mut session);
        assert!(live.is_cancelled(&AtomicBool::new(false)));
        p.poll(&mut host,&session);
        assert!(p.take_feedback_receipts().is_empty(),"stale feedback must not be exposed");
        assert!(!p.ready());
    }

    #[test]
    #[ignore = "Requires explicit idle native GPU coordination; no model, window or project access"]
    fn production_owner_pairs_resident_and_reduced_renderer_on_same_scratch() {
        assert!(super::super::design_plan::compound_enabled(),"marked preview profile required");
        let (plan,mut session,mut host,mut p,root)=feedback_fixture();
        let before=session.snapshot().document;
        let request=admitted_feedback_request(&mut p,&mut host,&mut session,&plan,&root);
        let provenance=request.provenance();
        assert_ne!(provenance.2,0);
        let (tx,rx)=mpsc::sync_channel(1);
        let normal=request.clone();
        std::thread::spawn(move||{
            // Same time as the audit's first sample. Equivalent to RenderJob's
            // resident render and display prep, without its ordinary settled frame.
            let started=std::time::Instant::now();
            let stop=AtomicBool::new(false);
            let outcome=normal.render_frame(0,&stop).map_err(|_|"resident_render").and_then(|g|{
                let d=g.width().max(g.height()).div_ceil(640).max(1);
                crate::gpu_display::prepare_canvas_sized(&g,g.width().div_ceil(d),g.height().div_ceil(d),&||false)
                    .map(|_|g.width()).map_err(|_|"resident_display")
            });
            let _=tx.send((outcome,started.elapsed().as_millis()));
        });
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        let (resident,resident_ms)=loop {
            host.poll_mut(&mut session);
            match rx.try_recv() {
                Ok(x)=>break x,
                Err(mpsc::TryRecvError::Empty) if std::time::Instant::now()<deadline=>
                    std::thread::sleep(std::time::Duration::from_millis(1)),
                _=>panic!("resident worker timed out or disconnected"),
            }
        };
        assert_eq!(request.provenance(),provenance);
        p.choices[0].stage=Stage::Feedback(FeedbackJob::spawn(request,plan.options[0].clone(),true));
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        let receipt=loop {
            host.poll_mut(&mut session);
            p.poll(&mut host,&session);
            let receipts=p.take_feedback_receipts();
            if let Some(r)=receipts.first(){break *r;}
            assert!(std::time::Instant::now()<deadline,"feedback worker timed out");
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        eprintln!("same_scratch resident={resident:?} resident_ms={resident_ms} audit={:?} timing={:?}",receipt.0,receipt.1);
        let strip=p.choices[0].motion_review_strip.as_ref().expect("bounded retained GPU motion samples");
        assert_eq!((strip.image.width,strip.image.height),(1440,270));
        assert!(strip.frames[0]<strip.frames[1] && strip.frames[1]<strip.frames[2]);
        assert_eq!(strip.image.pixels.len(),1440*270);
        p.cancel(&mut host);
        assert!(p.choices.is_empty());
        assert_eq!(session.snapshot().document,before);
        assert_eq!(session.revision(),provenance.1);
        assert!(resident.is_ok(),"normal production render/display failed: {resident:?}");
        assert_eq!(receipt.0,render_feedback::ReviewCode::Visible, "reduced GPU/readback failure: {:?}",receipt.1);
        assert_eq!(receipt.1.renders,6);

        // Confirm the real 4K GPU resampler emits the predicted capped image;
        // this single sample is independent of the 1080p audit timing above.
        let mut plan_4k=plan.clone();
        plan_4k.options[0].size=[3840,2160];
        if let super::super::design_plan::Layer::Primitive {size,..}=&mut plan_4k.options[0].layers[0] {
            *size=[3840.,2160.];
        }
        let req=admitted_feedback_request(&mut p,&mut host,&mut session,&plan_4k,&root);
        let began=std::time::Instant::now();
        let image=std::thread::spawn(move||req.render_feedback_sample(
            0,None,&AtomicBool::new(false),&||began.elapsed()>=render_feedback::REVIEW_DEADLINE)).join().unwrap()
            .expect("valid 4K scratch must downsample before readback");
        eprintln!("uhd_feedback_extent={}x{} worker_ms={}",image.width,image.height,began.elapsed().as_millis());
        assert_eq!((image.width,image.height),(480,270));
        p.cancel(&mut host);
        assert_eq!(session.snapshot().document,before);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn detached_save_requires_native_ready_ticket_and_current_owner(){
        let (plan,mut session,mut host,mut p,root)=feedback_fixture();
        let _request=admitted_feedback_request(&mut p,&mut host,&mut session,&plan,&root);
        p.enable_comparison_motion_strip();
        let choice=&p.choices[0];
        let ticket=(choice.client.id(),choice.preview);
        assert!(host.pending_is_current(&session,ticket.0,ticket.1));
        assert!(p.isolated_review_copy_ticket(&host,&session).is_none(),"prepared scratch is not a rendered review");
        let path=root.join(format!("never-written-review-{}.afp",uuid::Uuid::new_v4()));
        assert!(p.save_isolated_review_copy(&host,&session,ticket,&path).is_err());
        session.activate("second-synthetic-comp").unwrap();
        host.poll_mut(&mut session);
        assert!(p.isolated_review_copy_ticket(&host,&session).is_none());
        assert!(p.save_isolated_review_copy(&host,&session,ticket,&path).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn native_preparation_stages_report_without_messages() {
        let mut session = Session::new(editor::blank()).unwrap();
        let original = session.snapshot().document;
        let mut p = Proposals::default();
        let mut host = Host::default();
        let root = std::env::temp_dir().canonicalize().unwrap();
        let fonts = BTreeMap::new();
        let mut invalid = plan();
        invalid.options[0].size[0] = 0;
        assert!(p.begin(&mut host, &session, &invalid, "fixture", &root, &fonts).is_err());
        assert_eq!(p.failure_stage().unwrap().receipt_code(), "validation");

        let secret = "untrusted-id-not-in-receipt";
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Err(crate::error("INVALID_ARGUMENTS", secret, secret))).unwrap();
        p.begin(&mut host, &session, &plan(), "fixture", &root, &fonts).unwrap();
        p.choices[0].stage = Stage::Batch(rx);
        p.poll(&mut host, &session);
        assert_eq!(p.failure_stage().unwrap().receipt_code(), "creative_batch");
        assert_eq!(p.failure_reason().unwrap().receipt_code(), "arguments");
        assert!(!p.failure_reason().unwrap().receipt_code().contains(secret));
        assert_eq!(NativePreparationReason::from_host(&crate::error(secret, secret, secret)).receipt_code(), "other");
        assert!(p.apply(&mut host, &mut session, 0).is_err());
        p.cancel(&mut host);
        assert_eq!(p.failure_stage(),None);
        assert_eq!(session.snapshot().document,original);
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "Real native font, measured-flow properties and GPU preview"]
    fn native_measured_flow_fits_lines_and_panel_without_changing_typography() {
        use super::super::design_layout::{Align, Anchor, Direction, Flow, Panel};
        use super::super::design_plan::{Layer, Requirements};
        let font = creative::system_fonts()
            .get("arial")
            .expect("Arial fixture not installed")
            .clone();
        let root = std::env::temp_dir().join(format!("afs-measured-flow-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut left = plan().options.remove(0);
        left.id = "left".into();
        left.flow = Some(Flow {
            direction: Direction::Column,
            anchor: Anchor::BottomLeft,
            align: Align::Start,
            margin: [32., 24.],
            gap: 6.,
            panel: None,
            accent: None,
        });
        left.layers = [
            ("name", "Maya Chen", 32.),
            ("role", "Director of Photography", 20.),
            ("unit", "Field Unit", 16.),
        ]
        .into_iter()
        .map(|(id, text, size)| Layer::Text {
            id: id.into(),
            position: [9999., 9999.],
            text: text.into(),
            font_id: "native-arial".into(),
            size,
            color: "#ffffff".into(),
            weight: 400,
            motion: None,
        })
        .collect();
        let mut right = left.clone();
        right.id = "right".into();
        let f = right.flow.as_mut().unwrap();
        f.anchor = Anchor::BottomRight;
        f.align = Align::End;
        f.panel = Some(Panel {
            color: "#204080".into(),
            padding: [12., 8.],
        });
        f.accent = Some(super::super::design_layout::Accent {
            side: super::super::design_layout::Side::Right,
            thickness: 4.,
            fraction: 0.6,
            gap: 8.,
            color: "#ff0000".into(),
        });
        let design = Design {
            version: 1,
            message: "Measured generic flows".into(),
            requirements: Some(Requirements {
                option_count: 2,
                count_evidence: Some("two".into()),
                animation_required: false,
                distinct_options: true,
                stacked_lines: true,
                option_copy_lines: Default::default(),
                copy_lines: vec![
                    "Maya Chen".into(),
                    "Director of Photography".into(),
                    "Field Unit".into(),
                ],
            }),
            options: vec![left, right],
            copy_edits: vec![],
            changed_options: vec![],
        };
        let mut session = Session::new(editor::blank()).unwrap();
        let original = session.snapshot().document;
        let mut host = Host::default();
        let mut p = Proposals::default();
        p.begin(
            &mut host,
            &session,
            &design,
            "native-flow",
            &root,
            &BTreeMap::from([("native-arial".into(), font.clone())]),
        )
        .unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while std::time::Instant::now() < end && p.busy() {
            host.poll(&session);
            p.poll(&mut host, &session);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(p.ready(), "{}", p.message);
        assert_eq!(session.snapshot().document, original);
        for c in &p.choices {
            let resolved = c.resolved_plan.as_ref().unwrap();
            let mut bottom = 0.;
            for layer in &resolved.layers {
                if let Layer::Text {
                    id,
                    position,
                    text,
                    size,
                    ..
                } = layer
                {
                    let measured = c.measurements[id];
                    assert!(position[1] >= bottom);
                    assert!(position[0] + measured[0] <= 640.);
                    assert!(position[1] + measured[1] <= 336.);
                    bottom = position[1] + measured[1];
                    let old = c.plan.layers.iter().find(|l| l.id() == id).unwrap();
                    if let Layer::Text {
                        text: copy,
                        size: point,
                        ..
                    } = old
                    {
                        assert_eq!(copy, text);
                        assert_eq!(point, size);
                    }
                }
            }
            assert!(c
                .rendered
                .as_ref()
                .unwrap()
                .frame
                .readback_image()
                .unwrap()
                .pixels
                .iter()
                .any(|p| p[3] > 0.9));
        }
        assert_eq!(p.choices[0].resolved_plan.as_ref().unwrap().layers.len(), 3);
        assert_eq!(p.choices[1].resolved_plan.as_ref().unwrap().layers.len(), 5);
        let right = &p.choices[1];
        let resolved = right.resolved_plan.as_ref().unwrap();
        let accent = resolved
            .layers
            .iter()
            .find(|l| l.id() == "__flow_accent")
            .unwrap();
        let panel = resolved
            .layers
            .iter()
            .find(|l| l.id() == "__flow_panel")
            .unwrap();
        if let (
            Layer::Rect {
                position: a,
                size: asize,
                ..
            },
            Layer::Rect {
                position: b,
                size: bsize,
                ..
            },
        ) = (accent, panel)
        {
            assert!((a[0] - (b[0] + bsize[0] + 8.)).abs() < 1e-6);
            assert!((asize[1] - bsize[1] * 0.6).abs() < 1e-6);
            let image = right
                .rendered
                .as_ref()
                .unwrap()
                .frame
                .readback_image()
                .unwrap();
            let x = (a[0] + asize[0] / 2.).floor() as usize;
            let y = (a[1] + asize[1] / 2.).floor() as usize;
            let pixel = image.pixels[y * image.width as usize + x];
            assert!(
                (pixel[0] - 1.).abs() < 0.01
                    && pixel[1].abs() < 0.01
                    && pixel[2].abs() < 0.01
                    && (pixel[3] - 1.).abs() < 0.01,
                "Actual GPU accent center must be opaque red: {pixel:?}"
            );
        } else {
            panic!("Native measured panel/accent must be editable rectangles");
        }

        let chosen = p.choices[1].composition.clone();
        p.apply(&mut host, &mut session, 1).unwrap();
        assert!(session
            .document()
            .compositions
            .iter()
            .any(|c| c.id == chosen));
        assert_eq!(session.history().actions.len(), 1);
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, original);
        let mut duplicates = design.clone();
        duplicates.options[1] = duplicates.options[0].clone();
        duplicates.options[1].id = "duplicate".into();
        duplicates.options[1].label = "Different label, same measured design".into();
        p.begin(
            &mut host,
            &session,
            &duplicates,
            "identical-flow",
            &root,
            &BTreeMap::from([("native-arial".into(), font)]),
        )
        .unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while p.busy() && std::time::Instant::now() < end {
            host.poll(&session);
            p.poll(&mut host, &session);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            !p.ready(),
            "Identical measured designs must never become approvable"
        );
        assert!(
            p.message
                .contains("Native measured options are too similar"),
            "{}",
            p.message
        );
        assert!(p.apply(&mut host, &mut session, 0).is_err());
        assert_eq!(session.snapshot().document, original);
        p.cancel(&mut host);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "Native GPU option-journal validation; no model or network"]
    fn independent_native_options_discard_choose_one_undo_redo_no_replay() {
        let mut session = Session::new(editor::blank()).unwrap();
        let original = session.snapshot().document;
        let root =
            std::env::temp_dir().join(format!("afs-option-journals-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut design = plan();
        let mut second = design.options[0].clone();
        second.id = "two".into();
        second.label = "Second".into();
        if let super::super::design_plan::Layer::Rect {
            position, color, ..
        } = &mut second.layers[0]
        {
            *position = [200., 200.];
            *color = "#ff8040".into();
        }
        design.options.push(second);
        let mut host = Host::default();
        let mut p = Proposals::default();
        let drive = |p: &mut Proposals, host: &mut Host, session: &Session| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < end {
                host.poll(session);
                p.poll(host, session);
                if p.ready() || !p.busy() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(p.ready(), "{}", p.message);
            for c in &p.choices {
                assert!(c
                    .rendered
                    .as_ref()
                    .unwrap()
                    .frame
                    .readback_image()
                    .unwrap()
                    .pixels
                    .iter()
                    .any(|p| p[3] > 0.9));
            }
        };
        p.begin(
            &mut host,
            &session,
            &design,
            "options",
            &root,
            &BTreeMap::new(),
        )
        .unwrap();
        drive(&mut p, &mut host, &session);
        assert_eq!(session.snapshot().document, original);
        p.cancel(&mut host);
        assert_eq!(session.snapshot().document, original);
        assert!(session.history().actions.is_empty());
        p.begin(
            &mut host,
            &session,
            &design,
            "options",
            &root,
            &BTreeMap::new(),
        )
        .unwrap();
        drive(&mut p, &mut host, &session);
        let rejected = p.choices[0].composition.clone();
        let chosen = p.choices[1].composition.clone();
        p.apply(&mut host, &mut session, 1).unwrap();
        let applied = session.snapshot().document;
        assert!(applied.compositions.iter().any(|c| c.id == chosen));
        assert!(!applied.compositions.iter().any(|c| c.id == rejected));
        assert_eq!(applied.compositions.len(), original.compositions.len() + 1);
        assert_eq!(session.history().actions.len(), 1);
        assert!(p.apply(&mut host, &mut session, 1).is_err());
        assert_eq!(session.snapshot().document, applied);
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, original);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, applied);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "Requires the installed SF Georgian font; native outline qualification"]
    fn native_empty_outline_is_rejected_before_gpu_preview_or_apply() {
        let fonts = creative::system_fonts();
        let font = fonts
            .get("sfgeorgian")
            .expect("SF Georgian fixture not installed")
            .clone();
        let root = std::env::temp_dir().join(format!("afs-empty-outline-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let session = Session::new(editor::blank()).unwrap();
        let original = session.snapshot().document;
        let mut host = Host::default();
        let mut p = Proposals::default();
        let design=Design::parse(json!({"version":1,"message":"test","options":[{"id":"empty","label":"Missing Latin glyphs","size":[640,360],"seconds":3,"layers":[{"kind":"text","id":"name","position":[20,100],"text":"Maya Chen","fontId":"wrong-script","size":32,"color":"#ffffff"}]}]})).unwrap();
        p.begin(
            &mut host,
            &session,
            &design,
            "missing-glyph",
            &root,
            &BTreeMap::from([("wrong-script".into(), font)]),
        )
        .unwrap();
        for _ in 0..100 {
            host.poll(&session);
            p.poll(&mut host, &session);
            if !p.busy() {
                break;
            }
        }
        assert!(!p.ready());
        assert!(p.message.contains("no visible outline"), "{}", p.message);
        assert_eq!(session.snapshot().document, original);
        assert!(session.history().actions.is_empty());
        p.cancel(&mut host);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn cancelled_option_journals_cannot_apply_late_output() {
        let session = Session::new(editor::blank()).unwrap();
        let before = session.snapshot().document;
        let mut host = Host::default();
        let mut p = Proposals::default();
        let root = std::env::temp_dir().canonicalize().unwrap();
        p.begin(
            &mut host,
            &session,
            &plan(),
            "cancel-test",
            &root,
            &BTreeMap::new(),
        )
        .unwrap();
        let client = p.choices[0].client.id();
        host.poll(&session);
        p.poll(&mut host, &session);
        p.cancel(&mut host);
        host.poll(&session);
        p.poll(&mut host, &session);
        assert!(!p.pending());
        assert!(host.pending_summary(&session, client).is_none());
        assert_eq!(session.snapshot().document, before);
        assert!(session.history().actions.is_empty());
    }
    #[test]
    fn revision_change_invalidates_all_unapproved_options() {
        let mut session = Session::new(editor::blank()).unwrap();
        let mut host = Host::default();
        let mut p = Proposals::default();
        let root = std::env::temp_dir().canonicalize().unwrap();
        p.begin(
            &mut host,
            &session,
            &plan(),
            "stale-test",
            &root,
            &BTreeMap::new(),
        )
        .unwrap();
        let c = session.document().composition();
        let comp = c.id.clone();
        let layer = c.layers[0].id.clone();
        session
            .apply_named(
                session.revision(),
                &[Command::RenameLayer {
                    composition: comp,
                    layer,
                    name: "User edit".into(),
                }],
                "User edit",
            )
            .unwrap();
        p.poll(&mut host, &session);
        assert!(!p.pending());
        assert!(p.message.contains("expired"));
        assert!(p.apply(&mut host, &mut session, 0).is_err());
        assert_eq!(session.document().compositions.len(), 1);
    }
}

#[cfg(test)]
#[path = "vector_visibility_experiment.rs"]
mod vector_visibility_experiment;
