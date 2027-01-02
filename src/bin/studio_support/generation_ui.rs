use super::*;
use aetherflow_headless::{generation, media, workflows as wf};
#[derive(Default)]
pub struct State {
    job: Option<aetherflow_headless::generation::Job>,
    context: Option<(u64, u64, String, String)>,
    directory: PathBuf,
    started: Option<Instant>,
    pub message: String,
    long_video: bool,
    prompt_drafts: Vec<PromptDraft>,
}
/// Prompt editing stays local until editing ends; the baseline protects
/// a different node/project or a concurrently authored prompt from overwrite.
#[derive(Clone,Debug)]
struct PromptDraft{
    session:u64,workflow:String,node:String,baseline:String,value:String,
    shown_frame:u64,focused:bool,blocked:bool,
}
fn trim_prompt_bytes(value:&mut String){
    if value.len()>4096{
        let mut end=4096;while !value.is_char_boundary(end){end-=1;}value.truncate(end);
    }
}
impl State {
    pub(super) fn is_running(&self) -> bool {
        self.job.is_some()
    }

    fn stop(&mut self) {
        self.job = None; // Kill and reap before removing this job's scratch directory.
        if !self.directory.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.directory);
            self.directory.clear();
        }
        self.context = None;
        self.started = None;
        self.long_video = false;
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.stop();
    }
}
const IMAGE_GENERATION_SHAPES: [(u32, u32); 6] = [
    (128, 128),
    (512, 512),
    (640, 384),
    (384, 640),
    (768, 768),
    (1024, 1024),
];

pub(super) fn bind_new_image_node(node:&mut wf::Node,snapshot:Option<&aetherflow_headless::runtime_locations::Snapshot>){
    if node.kind!="image_generate" {return}
    let Some(settings)=node.generation.as_mut() else{return};
    if settings.image_workflow.is_none(){
        settings.image_workflow=image_workflow_from_snapshot(settings,snapshot).filter(|&id|image_model_status(id,snapshot).0);
    }
}

fn image_workflow_from_snapshot(
    settings: &generation::Settings,
    snapshot: Option<&aetherflow_headless::runtime_locations::Snapshot>,
) -> Option<generation::ImageWorkflow> {
    settings.image_workflow.or_else(|| {
        let snapshot=snapshot?;
        use generation::ImageWorkflow::{Flux2Klein,LegacyPackage};
        let preferred=match snapshot.image_provider {
            aetherflow_headless::runtime_locations::ImageProvider::Flux2Klein=>Flux2Klein,
            aetherflow_headless::runtime_locations::ImageProvider::LegacySelectedPackage=>LegacyPackage,
        };
        [preferred,Flux2Klein,LegacyPackage].into_iter().find(|&id|image_model_status(id,Some(snapshot)).0).or(Some(preferred))
    })
}

#[cfg(all(test, unix))]
fn supported_image_generation_shape(width: u32, height: u32) -> bool {
    generation::image_resolution_limits(generation::ImageWorkflow::Flux2Klein)
        .accepts(width, height)
}

#[cfg(all(test, unix))]
fn generation_shape_ready(kind: &str, width: u32, height: u32) -> bool {
    kind != "image_generate" || supported_image_generation_shape(width, height)
}

fn select_image_generation_shape(
    settings: &mut generation::Settings,
    workflow: generation::ImageWorkflow,
    shape: (u32, u32),
) -> bool {
    if !generation::image_resolution_limits(workflow).accepts(shape.0, shape.1) {
        return false;
    }
    settings.width = shape.0;
    settings.height = shape.1;
    true
}

fn select_image_workflow(
    settings: &mut generation::Settings,
    workflow: Option<generation::ImageWorkflow>,
) {
    // Model selection is authored on this node; output history and typed sizes stay intact.
    settings.image_workflow = workflow;
}

/// Narrow node inspectors stack labels above their fields so the shared
/// property-row label column cannot place editable controls outside the panel.
fn generation_property_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let width = ui
        .available_width()
        .min(ui.clip_rect().right() - ui.cursor().left())
        .max(1.);
    if width < 260. {
        ui.vertical(|ui| {
            ui.set_min_width(0.);
            ui.set_max_width(width);
            if !label.is_empty() {
                ui.add(egui::Label::new(label).wrap());
            }
            body(ui)
        })
        .inner
    } else {
        icons::property_row(ui, label, body)
    }
}

fn pixel_dimension_controls(
    ui: &mut egui::Ui,
    settings: &mut generation::Settings,
    fixed: bool,
) -> [egui::Rect; 2] {
    ui.add_enabled_ui(!fixed, |ui| {
        let width = generation_property_row(ui, "Width (px)", |ui| {
            ui.add_sized(
                [ui.available_width().max(1.), 20.],
                icons::Number::new(&mut settings.width).range(1..=4096),
            )
            .rect
        });
        let height = generation_property_row(ui, "Height (px)", |ui| {
            ui.add_sized(
                [ui.available_width().max(1.), 20.],
                icons::Number::new(&mut settings.height).range(1..=4096),
            )
            .rect
        });
        [width, height]
    })
    .inner
}

fn image_model_status(
    workflow: generation::ImageWorkflow,
    snapshot: Option<&aetherflow_headless::runtime_locations::Snapshot>,
) -> (bool, &'static str) {
    use aetherflow_headless::runtime_locations::{ComponentId, ComponentStatus};
    let Some(snapshot) = snapshot else {
        return (false, "Checking installed models");
    };
    let status = |id| {
        snapshot
            .components
            .iter()
            .find(|component| component.id == id)
            .map(|component| component.status)
    };
    match workflow {
        generation::ImageWorkflow::Flux2Klein => {
            if !snapshot.flux_enabled {
                return (
                    false,
                    "Disabled · enable model and runtime in Runtime Manager",
                );
            }
            if status(ComponentId::Flux2KleinModel) == Some(ComponentStatus::Qualified)
                && status(ComponentId::MfluxRuntime) == Some(ComponentStatus::Verified)
            {
                (true, "Ready · local Metal")
            } else if status(ComponentId::Flux2KleinModel)
                .is_some_and(|status| status != ComponentStatus::Missing)
            {
                (
                    false,
                    "Installed · verify model and runtime in Runtime Manager",
                )
            } else {
                (
                    false,
                    "Unavailable · install model and runtime in Runtime Manager",
                )
            }
        }
        generation::ImageWorkflow::LegacyPackage => {
            if snapshot.legacy_image_available {
                (true, "Ready · accepted image package")
            } else {
                (
                    false,
                    "Unavailable · select an accepted image package in Runtime Manager",
                )
            }
        }
        generation::ImageWorkflow::ZImageTurbo => {
            if status(ComponentId::ZImageModel)
                .is_some_and(|status| status != ComponentStatus::Missing)
            {
                (
                    false,
                    "Installed · image generation workflow is not available",
                )
            } else {
                (
                    false,
                    "Unavailable · image generation workflow is not available",
                )
            }
        }
    }
}

fn import_reference_pose(settings: &mut generation::Settings, bytes: &[u8]) -> Result<(), String> {
    let pose = generation::ImportedReferencePose::parse_json(bytes)?;
    settings.reference_pose = Some(pose);
    settings.reference_pose_mode = generation::ReferencePoseMode::ManualImported;
    Ok(())
}

fn normalized_crop_controls(ui: &mut egui::Ui, label: &str, crop: &mut [f64; 4]) -> bool {
    let mut changed = false;
    generation_property_row(ui, label, |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        for (axis, value) in ["Left ", "Top "].into_iter().zip(&mut crop[..2]) {
            changed |= ui
                .add_sized(
                    [width, 20.],
                    icons::Number::new(value)
                        .prefix(axis)
                        .speed(0.002)
                        .range(0.0..=1.0),
                )
                .changed();
        }
    });
    generation_property_row(ui, "", |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        for (axis, value) in ["Right ", "Bottom "].into_iter().zip(&mut crop[2..]) {
            changed |= ui
                .add_sized(
                    [width, 20.],
                    icons::Number::new(value)
                        .prefix(axis)
                        .speed(0.002)
                        .range(0.0..=1.0),
                )
                .changed();
        }
    });
    if !generation::normalized_subject_bbox_valid(crop) {
        ui.colored_label(
            Color32::from_rgb(235, 184, 95),
            "Crop requires Left < Right and Top < Bottom.",
        );
    }
    changed
}

fn one_to_all_motion_controls(
    ui: &mut egui::Ui,
    node_id: &str,
    settings: &mut generation::Settings,
) {
    let mut motion = settings.motion.clone().unwrap_or_default();
    let mut start = motion.start_frame.saturating_add(1);
    let mut end = motion.end_frame.saturating_add(1);
    let mut changed = false;
    generation_property_row(ui, "Source frames", |ui| {
        let width = icons::property_field_width(ui.available_width(), 2);
        changed |= ui
            .add_sized(
                [width, 20.],
                icons::Number::new(&mut start)
                    .prefix("First ")
                    .range(1..=216001),
            )
            .changed();
        changed |= ui
            .add_sized(
                [width, 20.],
                icons::Number::new(&mut end)
                    .prefix("Last ")
                    .range(1..=216001),
            )
            .changed();
    });
    motion.start_frame = start.saturating_sub(1);
    motion.end_frame = end.saturating_sub(1);
    ui.small("Source frame numbers start at 1; both endpoints are included. Source timing is preserved when sampling output frames.");
    changed |= normalized_crop_controls(ui, "Motion crop", &mut motion.subject_bbox);
    ui.small("Crop coordinates are fractions of the original source. Use a box containing the whole subject; aspect is preserved during extraction.");
    if settings.motion.is_none() && ui.small_button("Apply source range").clicked() {
        changed = true;
    }
    if changed {
        settings.motion = Some(motion.clone());
    }
    if settings.motion.is_none() {
        ui.small("Apply a source range before generating.");
    } else if !motion.valid() {
        ui.colored_label(
            Color32::from_rgb(235, 184, 95),
            "Choose an ordered source interval of at most 4096 frames and a valid crop.",
        );
    }
    let mut reference_crop = settings.reference_subject_bbox.unwrap_or([0., 0., 1., 1.]);
    if normalized_crop_controls(ui, "Reference crop", &mut reference_crop) {
        settings.reference_subject_bbox = Some(reference_crop);
    }
    generation_property_row(ui, "Reference pose", |ui| {
        egui::ComboBox::from_id_salt(("reference-pose-mode", node_id))
            .width(ui.available_width().max(1.))
            .truncate()
            .selected_text(match settings.reference_pose_mode {
                generation::ReferencePoseMode::Automatic => "Automatic",
                generation::ReferencePoseMode::ManualImported => "Imported BODY18",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut settings.reference_pose_mode,
                    generation::ReferencePoseMode::Automatic,
                    "Automatic",
                );
                ui.add_enabled_ui(settings.reference_pose.is_some(), |ui| {
                    ui.selectable_value(
                        &mut settings.reference_pose_mode,
                        generation::ReferencePoseMode::ManualImported,
                        "Imported BODY18",
                    );
                });
            });
    });
    if settings.reference_pose_mode == generation::ReferencePoseMode::Automatic {
        ui.small("Automatic uses observed neck and limb joints. Facial motion is omitted by this body-motion workflow; unreliable body predictions require review.");
    }
    let error_id = ui.id().with(("reference-pose-import-error", node_id));
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Import reference pose…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("BODY18 reference pose", &["json"])
                .pick_file()
            {
                let result = (|| {
                    use std::io::Read;
                    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
                    let mut bytes = Vec::new();
                    file.take(32769)
                        .read_to_end(&mut bytes)
                        .map_err(|error| error.to_string())?;
                    import_reference_pose(settings, &bytes)
                })();
                match result {
                    Ok(()) => {
                        ui.data_mut(|data| data.remove::<String>(error_id));
                    }
                    Err(error) => {
                        ui.data_mut(|data| data.insert_temp(error_id, error));
                    }
                }
            }
        }
        if settings.reference_pose.is_some() && ui.small_button("Clear imported pose").clicked() {
            settings.reference_pose = None;
            settings.reference_pose_mode = generation::ReferencePoseMode::Automatic;
            ui.data_mut(|data| data.remove::<String>(error_id));
        }
    });
    if let Some(error) = ui.data(|data| data.get_temp::<String>(error_id)) {
        ui.colored_label(Color32::from_rgb(235, 184, 95), error);
    }
    if let Some(pose) = &settings.reference_pose {
        let visible = pose.body.iter().filter(|joint| joint.visible).count();
        ui.small(format!(
            "Imported points: {visible}/18 · image SHA-256 {}…",
            &pose.reference_image_sha256[..12]
        ));
        if settings.reference_pose_mode == generation::ReferencePoseMode::Automatic {
            ui.small("Imported points are retained but are not used in Automatic mode.");
        }
        egui::CollapsingHeader::new("Imported BODY18 points")
            .id_salt(("imported-body18", node_id))
            .show(ui, |ui| {
                ui.monospace(&pose.reference_image_sha256);
                egui::Grid::new(("imported-body18-table", node_id)).show(ui, |ui| {
                    ui.strong("Joint");
                    ui.strong("Position / confidence");
                    ui.end_row();
                    for (name, joint) in generation::REFERENCE_BODY18_JOINT_NAMES
                        .iter()
                        .zip(&pose.body)
                    {
                        ui.label(*name);
                        if joint.visible {
                            ui.monospace(format!(
                                "{:.4}, {:.4} · {:.3}",
                                joint.position[0], joint.position[1], joint.confidence
                            ));
                        } else {
                            ui.label("Absent");
                        }
                        ui.end_row();
                    }
                });
            });
    }
    ui.small("Imported points are explicit reference controls tied to the original image SHA-256. Missing joints stay absent; automatic detection never falls back to imported points silently.");
}

impl Studio {
    fn generation_prompt_field(&mut self,ui:&mut egui::Ui,node:&str,authored:&str){
        let session=self.session.session_id();
        let workflow=self.authoring.nodes.workflows.active.clone();
        let drafts=&mut self.authoring.nodes.workflows.generation.prompt_drafts;
        let index=drafts.iter().position(|d|d.session==session&&d.workflow==workflow&&d.node==node);
        let mut value=index.map_or_else(||authored.into(),|i|drafts[i].value.clone());
        let id=ui.id().with(("generation-prompt-draft",session,&workflow,node));
        let response=ui.add(egui::TextEdit::multiline(&mut value).id(id)
                .desired_width(ui.available_width().max(1.)).char_limit(4096)
                .hint_text("Describe the image, environment or video"));
        trim_prompt_bytes(&mut value);
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("generation-prompt-rect",node)),response.rect));
        let focused=response.has_focus()&&ui.input(|i|i.focused);
        let cancel=(response.has_focus()||response.lost_focus())&&ui.input(|i|i.key_pressed(egui::Key::Escape));
        if cancel{
            if let Some(i)=index{drafts.remove(i);}
            response.surrender_focus();return;
        }
        if let Some(i)=index{
            let d=&mut drafts[i];
            if d.value!=value{d.blocked=false;}
            d.value=value;d.focused=focused;d.shown_frame=ui.ctx().cumulative_frame_nr();
            if d.baseline!=authored{
                ui.colored_label(Color32::from_rgb(235,184,95),"The authored prompt changed while editing.");
                let mut discard=false;
                ui.horizontal(|ui|{
                    if ui.button("Use saved prompt").clicked(){discard=true;}
                    if ui.button("Keep my draft").clicked(){d.baseline=authored.into();d.blocked=false;d.focused=false;}
                });
                if discard{drafts.remove(i);return;}
            }
            if drafts[i].value==drafts[i].baseline{drafts.remove(i);}
        }else if value!=authored{
            drafts.push(PromptDraft{session,workflow,node:node.into(),baseline:authored.into(),value,shown_frame:ui.ctx().cumulative_frame_nr(),focused,blocked:false});
        }
    }
    /// Blur, hidden/switch owner or explicit save/undo/generate commits once.
    /// Keep a failed draft visible; never start inference with an old prompt.
    pub(super) fn flush_generation_prompts(&mut self,frame:Option<u64>)->bool{
        let session=self.session.session_id();
        let drafts=&mut self.authoring.nodes.workflows.generation.prompt_drafts;
        drafts.retain(|d|d.session==session);
        let pending:Vec<_>=drafts.iter().filter(|d|match frame{
            None=>true,Some(frame)=>!d.blocked&&(!d.focused||d.shown_frame!=frame)
        }).cloned().collect();
        let mut success=true;
        for draft in pending{
            let snap=self.session.snapshot();
            let result=(||->Result<bool,String>{
                let mut book=wf::read(&snap.document)?;
                let Some(n)=book.workflows.iter_mut().find(|w|w.id==draft.workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==draft.node))else{return Ok(false)}; // explicitly deleted owner
                let settings=n.generation.as_mut().ok_or("Prompt owner no longer supports generation")?;
                if settings.prompt==draft.value{return Ok(false);}
                if settings.prompt!=draft.baseline{return Err("Prompt changed elsewhere. Reopen its node and choose Keep my draft or Use saved prompt.".into());}
                settings.prompt=draft.value.clone();
                let mut d=snap.document.clone();wf::store(&mut d,&book)?;d.validate().map_err(|e|e.to_string())?;
                self.session.apply(snap.revision,&[Command::ReplaceDocument{document:d}]).map_err(|e|e.to_string())?;
                Ok(true)
            })();
            let drafts=&mut self.authoring.nodes.workflows.generation.prompt_drafts;
            let scope=|d:&PromptDraft|d.session==draft.session&&d.workflow==draft.workflow&&d.node==draft.node;
            match result{
                Ok(changed)=>{
                    drafts.retain(|d|!scope(d));
                    if changed{
                        self.playing=false;self.ensure_selection();self.fields_for=None;self.edit_started=Some(Instant::now());
                        self.status="Prompt saved · Cmd+Z to undo".into();
                    }
                }
                Err(error)=>{
                    success=false;self.status=error;
                    if let Some(d)=drafts.iter_mut().find(|d|scope(d)){d.blocked=true;}
                }
            }
        }
        success
    }
    pub(super) fn generation_controls(
        &mut self,
        ui: &mut egui::Ui,
        doc: &aetherflow_headless::document::Document,
        n: &mut wf::Node,
    ) -> bool {
        if generation::is_video_kind(&n.kind) {
            let selection_error = ui.id().with(("video-workflow-selection-error", &n.id));
            if let Some(provider) = n
                .generation
                .as_ref()
                .and_then(|settings| generation::video_provider(&n.kind, settings))
            {
                let mut selected = provider.id;
                generation_property_row(ui, "Workflow / Model", |ui| {
                    egui::ComboBox::from_id_salt(("video-workflow", &n.id))
                        .width(ui.available_width().max(1.))
                        .truncate()
                        .selected_text(provider.label)
                        .show_ui(ui, |ui| {
                            for option in generation::VIDEO_PROVIDERS {
                                ui.selectable_value(&mut selected, option.id, option.label);
                            }
                        });
                });
                if selected != provider.id {
                    match wf::select_video_workflow(n, selected) {
                        Ok(()) => {
                            ui.data_mut(|data| data.remove::<String>(selection_error));
                        }
                        Err(error) => {
                            ui.data_mut(|data| data.insert_temp(selection_error, error));
                        }
                    }
                }
            }
            if let Some(error) = ui.data(|data| data.get_temp::<String>(selection_error)) {
                ui.colored_label(Color32::from_rgb(235, 184, 95), error);
                ui.small("Disconnect the incompatible input explicitly before changing workflow. Saved versions are kept.");
            }
        }
        let mut original_motion_inputs_ready = true;
        let Some(s) = n.generation.as_mut() else {
            return false;
        };
        let mut image_model_ready = true;
        let mut image_dimensions_ready = true;
        if n.kind == "image_generate" {
            let snapshot = self.cached_runtime_locations_snapshot();
            let current = image_workflow_from_snapshot(s, snapshot);
            let mut selected = s.image_workflow;
            let selected_label = current
                .and_then(|workflow| {
                    generation::IMAGE_PROVIDERS
                        .iter()
                        .find(|provider| provider.id == workflow)
                })
                .map(|provider| provider.label)
                .unwrap_or("Checking image model");
            generation_property_row(ui, "Workflow / Model", |ui| {
                egui::ComboBox::from_id_salt(("image-workflow", &n.id))
                    .width(ui.available_width().max(1.))
                    .truncate()
                    .selected_text(if s.image_workflow.is_none() {
                        format!("{selected_label} · default")
                    } else {
                        selected_label.to_owned()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected, None, "Auto · preferred available local model");
                        for provider in generation::IMAGE_PROVIDERS {
                            let (_, status) = image_model_status(provider.id, snapshot);
                            ui.selectable_value(
                                &mut selected,
                                Some(provider.id),
                                format!("{} · {status}", provider.label),
                            );
                        }
                    });
            });
            if selected != s.image_workflow {
                select_image_workflow(s, selected);
            }
            let effective = image_workflow_from_snapshot(s, snapshot);
            if let Some(workflow) = effective {
                let (ready, status) = image_model_status(workflow, snapshot);
                image_model_ready = ready;
                ui.small(status);
                if let Some(reason) = generation::IMAGE_PROVIDERS
                    .iter()
                    .find(|provider| provider.id == workflow)
                    .and_then(|provider| provider.blocked_reason)
                {
                    ui.small(reason);
                }
            } else {
                image_model_ready = false;
                ui.small("Model availability is loading");
            }
        }
        self.generation_prompt_field(ui,&n.id,&s.prompt);
        if generation::is_video_kind(&n.kind) {
            let Some(provider) = generation::video_provider(&n.kind, s) else {
                ui.colored_label(
                    Color32::from_rgb(235, 184, 95),
                    "Unknown video workflow. Choose a supported model.",
                );
                return false;
            };
            if provider.experimental {
                ui.small("Experimental workflow · quality and runtime acceptance are limited.");
            }
            if let Some(reason) = provider.blocked_reason {
                ui.colored_label(Color32::from_rgb(235, 184, 95), reason);
            }
            if provider.id == generation::VideoWorkflow::OneToAll13bV1 {
                ui.small("Character Image supplies identity and style. Motion Video supplies movement. Text guides the result.");
                one_to_all_motion_controls(ui, &n.id, s);
                match generation::workflow_original_inputs(
                    doc,
                    &self.authoring.nodes.workflows.active,
                    &n.id,
                ) {
                    Ok(inputs) => {
                        ui.small(format!(
                            "Original reference: {} × {} · motion: {} × {}",
                            inputs.reference.width,
                            inputs.reference.height,
                            inputs.motion.width,
                            inputs.motion.height
                        ));
                    }
                    Err(error) => {
                        original_motion_inputs_ready = false;
                        ui.colored_label(Color32::from_rgb(235, 184, 95), error);
                    }
                }
                ui.small("Connect original image and video Objects directly. Transformed branches cannot supply original motion timing or reference anchors.");
            }
            for (slot, input) in provider.inputs.iter().enumerate() {
                let connected = n.inputs.get(slot).is_some_and(Option::is_some);
                let state = if !input.supported {
                    if connected {
                        "connected · unsupported; disconnect to generate"
                    } else {
                        "unsupported by this model"
                    }
                } else if connected {
                    "connected"
                } else if input.required {
                    "required · connect an input"
                } else {
                    "optional"
                };
                ui.small(format!("{}: {state}", input.label));
            }
            ui.small("Connected Text overrides the prompt textbox.");
            if !provider.resolutions.is_empty() {
                generation_property_row(ui, "Seed", |ui| {
                    ui.add(icons::Number::new(&mut s.seed));
                });
                generation_property_row(ui, "Size preset", |ui| {
                    egui::ComboBox::from_id_salt(("wan-resolution", &n.id))
                        .width(ui.available_width().max(1.))
                        .truncate()
                        .selected_text(format!("{} × {}", s.width, s.height))
                        .show_ui(ui, |ui| {
                            for &(width, height) in provider.resolutions {
                                if ui
                                    .selectable_label(
                                        (s.width, s.height) == (width, height),
                                        format!("{width} × {height}"),
                                    )
                                    .clicked()
                                {
                                    s.width = width;
                                    s.height = height;
                                }
                            }
                        });
                });
                let resolution_limits = generation::video_resolution_limits(provider.id);
                pixel_dimension_controls(ui, s, resolution_limits.fixed.is_some());
                ui.small(resolution_limits.description());
                if !resolution_limits.accepts(s.width, s.height) {
                    ui.colored_label(
                        Color32::from_rgb(235, 184, 95),
                        "These pixel dimensions are not supported by the selected video model.",
                    );
                }
                let limit =
                    generation::video_frame_limit_for(&n.kind, s, s.width, s.height).unwrap_or(0);
                if let Some(video) = s.video.as_mut() {
                    generation_property_row(ui, "Video length", |ui| {
                        egui::ComboBox::from_id_salt(("wan-length", &n.id))
                            .width(ui.available_width().max(1.))
                            .truncate()
                            .selected_text(format!(
                                "{:.2} s · {} frames",
                                video.frames as f64 / video.fps as f64,
                                video.frames
                            ))
                            .show_ui(ui, |ui| {
                                for frames in (provider.min_frames..=limit)
                                    .step_by(provider.frame_step as usize)
                                {
                                    let label = format!(
                                        "{:.2} s · {frames} frames",
                                        frames as f64 / video.fps as f64
                                    );
                                    ui.selectable_value(&mut video.frames, frames, label);
                                }
                            });
                    });
                    generation_property_row(ui, "Frame rate", |ui| {
                        egui::ComboBox::from_id_salt(("wan-fps", &n.id))
                            .width(ui.available_width().max(1.))
                            .truncate()
                            .selected_text(format!("{} fps", video.fps))
                            .show_ui(ui, |ui| {
                                for &fps in provider.frame_rates {
                                    ui.selectable_value(&mut video.fps, fps, format!("{fps} fps"));
                                }
                            });
                    });
                    ui.small(format!(
                        "Maximum at this resolution: {:.2} s at {} fps",
                        limit as f64 / video.fps as f64,
                        video.fps
                    ));
                }
                ui.small("Generation can take several minutes. Smaller resolutions and shorter clips finish sooner. Some temporal shimmer may remain.");
                if provider.blocked_reason.is_none()
                    && !generation::video_settings_ready(&n.kind, s)
                {
                    ui.colored_label(
                        Color32::from_rgb(235, 184, 95),
                        if provider.id == generation::VideoWorkflow::OneToAll13bV1 {
                            "Choose 384 × 512, 25 output frames at 24 fps, and apply a valid source range."
                        } else {
                            "Choose a supported resolution and shorter video length."
                        },
                    );
                }
            }
        } else if n.kind == "hdri_generate" {
            ui.small("Research HDRI · 256×128 · semantic lighting model, limited vocabulary · not production accepted");
            let hdri=generation::hdri_runtime::status();
            ui.small(&hdri.message);
            if hdri.message.starts_with("Checking"){ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));}
        } else {
            if let Some(workflow) =
                image_workflow_from_snapshot(s, self.cached_runtime_locations_snapshot())
            {
                let limits = generation::image_resolution_limits(workflow);
                generation_property_row(ui, "Size preset", |ui| {
                    let current = (s.width, s.height);
                    egui::ComboBox::from_id_salt(("image-generation-size", &n.id))
                        .width(ui.available_width().max(1.))
                        .truncate()
                        .selected_text(format!("{} × {}", current.0, current.1))
                        .show_ui(ui, |ui| {
                            for shape in IMAGE_GENERATION_SHAPES {
                                if limits.accepts(shape.0, shape.1)
                                    && ui
                                        .selectable_label(
                                            current == shape,
                                            format!("{} × {}", shape.0, shape.1),
                                        )
                                        .clicked()
                                {
                                    let _ = select_image_generation_shape(s, workflow, shape);
                                }
                            }
                        });
                });
                pixel_dimension_controls(ui, s, limits.fixed.is_some());
                ui.small(limits.description());
                image_dimensions_ready = limits.accepts(s.width, s.height);
                if !image_dimensions_ready {
                    ui.colored_label(
                        Color32::from_rgb(235, 184, 95),
                        "These pixel dimensions are not supported by the selected image model.",
                    );
                }
            } else {
                pixel_dimension_controls(ui, s, false);
                image_dimensions_ready = false;
            }
            generation_property_row(ui, "Seed", |ui| {
                ui.add_sized(
                    [ui.available_width().max(1.), 18.],
                    icons::Number::new(&mut s.seed),
                )
            });
        }
        let active = self.authoring.nodes.workflows.generation.is_running();
        let image_size_ready = (n.kind != "image_generate"
            || (image_model_ready && image_dimensions_ready))
            && (!generation::is_video_kind(&n.kind)
                || generation::video_settings_ready(&n.kind, s));
        let image_size_ready = image_size_ready
            && original_motion_inputs_ready
            && (!generation::is_video_kind(&n.kind)
                || generation::video_provider(&n.kind, s).is_some_and(|provider| {
                    provider.blocked_reason.is_none()
                        && provider.inputs.iter().enumerate().all(|(slot, input)| {
                            let connected = n.inputs.get(slot).is_some_and(Option::is_some);
                            (input.supported || !connected) && (!input.required || connected)
                        })
                }));
        let hdri_ready=n.kind!="hdri_generate"||generation::hdri_runtime::status().ready;
        let generate = ui
            .add_enabled(!active && image_size_ready && hdri_ready, egui::Button::new("Generate"))
            .clicked();
        if active && ui.button("Cancel generation").clicked() {
            self.authoring.nodes.workflows.generation.stop();
            self.authoring.nodes.workflows.generation.message =
                "Cancelled · saved versions kept".into();
        }
        ui.small(&self.authoring.nodes.workflows.generation.message);
        if ui
            .add(egui::Button::new("Runtime Manager…").wrap())
            .clicked()
        {
            self.roto.manager_open = true;
        }
        if wf::flux_placeholder(n) {
            ui.small("Output: neutral gray placeholder · not generated");
        }
        output_version_control(ui, doc, n);
        generate
    }
    pub(super) fn start_generation(&mut self, workflow: &str, node: &str) {
        if self.capability_tools.host.hdri_generation_busy(){self.authoring.nodes.workflows.generation.message="Wait for the active local HDRI generation job".into();return;}
        self.start_generation_using(workflow, node, generation::start);
    }
    fn start_generation_using(
        &mut self,
        workflow: &str,
        node: &str,
        start: impl FnOnce(
            &str,
            &generation::Settings,
            &std::path::Path,
        ) -> Result<generation::Job, String>,
    ) {
        if !self.flush_generation_prompts(None){
            self.authoring.nodes.workflows.generation.message="Generation not started: resolve the pending prompt edit.".into();return;
        }
        let snap = self.session.snapshot();
        let Ok(book) = wf::read(&snap.document) else {
            return;
        };
        let Some(n) = book
            .workflows
            .iter()
            .find(|w| w.id == workflow)
            .and_then(|w| w.nodes.iter().find(|n| n.id == node))
        else {
            return;
        };
        if n.generation.is_none() {
            return;
        }
        let mut settings = match generation::workflow_settings(&snap.document, workflow, node) {
            Ok(settings) => settings,
            Err(error) => {
                self.authoring.nodes.workflows.generation.message = error;
                return;
            }
        };
        if n.kind=="image_generate" && settings.image_workflow.is_none(){
            settings.image_workflow=image_workflow_from_snapshot(&settings,self.cached_runtime_locations_snapshot());
        }
        let scratch_root = match aetherflow_headless::runtime_locations::generation_scratch_root() {
            Ok(root) => root,
            Err(error) => {
                self.authoring.nodes.workflows.generation.message = error;
                return;
            }
        };
        let directory = scratch_root.join(format!(
            "afs-generation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state = &mut self.authoring.nodes.workflows.generation;
        match start(&n.kind, &settings, &directory) {
            Ok(job) => {
                state.job = Some(job);
                state.context =
                    Some((snap.session_id, snap.revision, workflow.into(), node.into()));
                state.directory = directory;
                state.started = Some(Instant::now());
                state.long_video = generation::is_video_kind(&n.kind);
                state.message = if state.long_video {
                    "Preparing WAN quality generation".into()
                } else {
                    "Verifying GPU package".into()
                };
            }
            Err(e) => state.message = e,
        }
    }
    pub(super) fn poll_generation(&mut self, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let state = &mut self.authoring.nodes.workflows.generation;
        if state.job.is_none() {
            return;
        }
        if state
            .context
            .as_ref()
            .is_none_or(|(s, r, _, _)| *s != snap.session_id || *r != snap.revision)
            || state.started.is_some_and(|t| {
                t.elapsed() > Duration::from_secs(if state.long_video { 5400 } else { 1800 })
            })
        {
            state.stop();
            state.message = "Project changed or time limit reached · saved versions kept".into();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let Some(event) = state.job.as_mut().and_then(|j| j.poll()) else {
            return;
        };
        if let Some(e) = event["error"].as_str() {
            state.stop();
            state.message = e.into();
            return;
        }
        if let Some(p) = event["progress"].as_str() {
            state.message = p.into();
        }
        if let Some(result) = event.get("result") {
            state.job = None;
            let (_, _, workflow, node) = state.context.clone().unwrap();
            let filename = result["file"].as_str().unwrap_or("");
            if !["result.png", "result.exr", "result.mp4"].contains(&filename) {
                state.stop();
                state.message = "Invalid generated output".into();
                return;
            }
            let file = state.directory.join(filename);
            // Committing an in-progress field edit can advance the document revision.
            // Recheck after flushing, before importing or replacing any content.
            if !self.flush_fields() || self.session.revision() != snap.revision {
                self.authoring.nodes.workflows.generation.stop();
                self.authoring.nodes.workflows.generation.message =
                    "Pending edit changed the project · generation discarded".into();
                return;
            }
            let accepted = generation::accept(
                &snap.document,
                &workflow,
                &node,
                &file,
                &media::media_directory(&self.path),
                result["provider"].as_str().unwrap_or(""),
            );
            self.authoring.nodes.workflows.generation.stop();
            match accepted {
                Ok(doc) => {
                    self.replace_project(doc);
                    self.authoring.nodes.workflows.generation.message = if self.session.revision()
                        != snap.revision
                    {
                        "Generated · connect output to Composition Input → Timeline Layers, Viewer or Render".into()
                    } else {
                        self.status.clone()
                    };
                }
                Err(e) => self.authoring.nodes.workflows.generation.message = e,
            }
        }
    }
}

fn output_version_control(
    ui: &mut egui::Ui,
    doc: &aetherflow_headless::document::Document,
    node: &mut wf::Node,
) -> bool {
    let Some(settings) = node.generation.as_ref() else {
        return false;
    };
    if settings.versions.is_empty() {
        return false;
    }
    let selected_index = settings
        .versions
        .iter()
        .position(|version| node.item.as_deref() == Some(version.asset.as_str()));
    let selected_label = selected_index
        .map(|index| format!("Version {}", index + 1))
        .unwrap_or_else(|| "Choose a saved output…".to_owned());
    let mut selected_asset = None;
    generation_property_row(ui, "Output version", |ui| {
        egui::ComboBox::from_id_salt(("generation-output-version", &node.id))
            .width(ui.available_width().max(1.))
            .truncate()
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for (index, version) in settings.versions.iter().enumerate() {
                    let Some(asset) = doc.assets.iter().find(|asset| asset.id == version.asset)
                    else {
                        continue;
                    };
                    let label = format!("Version {} · {}", index + 1, asset.name);
                    if ui
                        .selectable_label(selected_index == Some(index), label)
                        .clicked()
                    {
                        selected_asset = Some(asset);
                    }
                }
            });
    });
    let Some(asset) = selected_asset else {
        return false;
    };
    let changed = node.item.as_deref() != Some(asset.id.as_str())
        || node.item_name != asset.name
        || node.item_kind != asset.kind;
    if changed {
        node.item = Some(asset.id.clone());
        node.item_name = asset.name.clone();
        node.item_kind = asset.kind.clone();
    }
    changed
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn native_image_prompt_pointer_typing_blur_switch_generate_undo_no_inference(){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        studio.gpu_device_lost=Some("CPU prompt pointer test".into());
        let mut doc=studio.session.snapshot().document;let mut w=wf::new_workflow("prompt-test","Image Prompt Test");
        let mut node=wf::new_node(&w,"image_generate");node.generation.as_mut().unwrap().prompt="Stone".into();let id=node.id.clone();w.nodes.push(node);
        let mut other=wf::new_node(&w,"image_generate");other.generation.as_mut().unwrap().prompt="Other".into();let other_id=other.id.clone();w.nodes.push(other);
        wf::store(&mut doc,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();studio.replace_project(doc);
        let ctx=egui::Context::default();ctx.all_styles_mut(|s|s.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1400.,900.));
        let draw=|studio:&mut Studio,events,visible:bool|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|if visible{studio.node_editor(ui)});
                studio.flush_generation_prompts(Some(ctx.cumulative_frame_nr()));
            });out.textures_delta.clear();
        };
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let click=|st:&mut Studio,p|{draw(st,vec![egui::Event::PointerMoved(p),button(p,true)],true);draw(st,vec![button(p,false)],true);};
        let prompt=|st:&Studio,node:&str|wf::read(st.session.document()).unwrap().workflows.iter().find(|w|w.id=="prompt-test").unwrap().nodes.iter().find(|n|n.id==node).unwrap().generation.as_ref().unwrap().prompt.clone();
        let key=|key|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()};
        draw(&mut studio,vec![],true);studio.authoring.nodes.workflows.active=w.id.clone();studio.authoring.nodes.workflows.selected=Some(id.clone());
        draw(&mut studio,vec![],true);draw(&mut studio,vec![],true);
        let baseline=studio.session.snapshot();
        let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("generation-prompt-rect",id.as_str())))).unwrap();
        click(&mut studio,rect.center());draw(&mut studio,vec![key(egui::Key::End)],true);
        for text in [" wall"," with"," cracks"]{
            draw(&mut studio,vec![egui::Event::Text(text.into())],true);
            assert_eq!(studio.session.revision(),baseline.revision,"No actual document change in focused prompt");
            assert_eq!(prompt(&studio,&id),"Stone");assert!(!studio.authoring.nodes.workflows.generation.is_running());
        }
        assert_eq!(studio.authoring.nodes.workflows.generation.prompt_drafts[0].value,"Stone wall with cracks");
        draw(&mut studio,vec![],false);assert_eq!(studio.session.revision(),baseline.revision+1);
        assert_eq!(prompt(&studio,&id),"Stone wall with cracks");assert_eq!(prompt(&studio,&other_id),"Other");
        studio.history(false);assert_eq!(studio.session.snapshot().document,baseline.document);
        studio.authoring.nodes.workflows.selected=Some(id.clone());draw(&mut studio,vec![],true);
        let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("generation-prompt-rect",id.as_str())))).unwrap();
        click(&mut studio,rect.center());draw(&mut studio,vec![key(egui::Key::End),egui::Event::Text(" test".into())],true);
        let revision=studio.session.revision();draw(&mut studio,vec![key(egui::Key::Escape)],true);
        assert_eq!(studio.session.revision(),revision);assert_eq!(prompt(&studio,&id),"Stone");
        assert!(studio.authoring.nodes.workflows.generation.prompt_drafts.is_empty());
        click(&mut studio,rect.center());draw(&mut studio,vec![key(egui::Key::End),egui::Event::Text(" detailed".into())],true);
        studio.authoring.nodes.workflows.selected=Some(other_id.clone());draw(&mut studio,vec![],true);
        assert_eq!(prompt(&studio,&id),"Stone detailed");assert_eq!(prompt(&studio,&other_id),"Other");
        let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("generation-prompt-rect",other_id.as_str())))).unwrap();
        click(&mut studio,rect.center());draw(&mut studio,vec![key(egui::Key::End),egui::Event::Text(" prompt".into())],true);
        let expected=studio.authoring.nodes.workflows.generation.prompt_drafts.iter().find(|d|d.node==other_id).unwrap().value.clone();
        let mut seen=None;studio.start_generation_using(&w.id,&other_id,|_,settings,_|{seen=Some(settings.prompt.clone());Err("Fake no-inference fixture".into())});
        assert_eq!(seen,Some(expected.clone()));assert_eq!(prompt(&studio,&other_id),expected);assert!(!studio.authoring.nodes.workflows.generation.is_running());
        let target=std::env::temp_dir().join(format!("afs-prompt-save-{}-{}.afp",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        assert!(studio.save_project_to_new_path(target.clone()));
        draw(&mut studio,vec![],true);let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("generation-prompt-rect",other_id.as_str())))).unwrap();
        click(&mut studio,rect.center());draw(&mut studio,vec![key(egui::Key::End),egui::Event::Text(" saved".into())],true);
        let expected=studio.authoring.nodes.workflows.generation.prompt_drafts.iter().find(|d|d.node==other_id).unwrap().value.clone();
        assert!(studio.save(false));assert_eq!(prompt(&studio,&other_id),expected);assert!(!studio.session.dirty());
        std::fs::remove_file(target).unwrap();
    }
    #[test]
    fn generation_prompt_utf8_and_stale_drafts_refuse_overwrite(){
        let mut long="é".repeat(2049);trim_prompt_bytes(&mut long);assert_eq!(long.len(),4096);
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut doc=s.session.snapshot().document;let mut w=wf::new_workflow("draft-cas","Draft CAS");
        let mut node=wf::new_node(&w,"image_generate");node.generation.as_mut().unwrap().prompt="Newest authored".into();let id=node.id.clone();w.nodes.push(node);
        wf::store(&mut doc,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();s.replace_project(doc);
        let revision=s.session.revision();let session=s.session.session_id();
        s.authoring.nodes.workflows.generation.prompt_drafts.push(PromptDraft{session,workflow:w.id.clone(),node:id,baseline:"Old".into(),value:"Draft".into(),shown_frame:0,focused:true,blocked:false});
        assert!(!s.flush_generation_prompts(None));assert_eq!(s.session.revision(),revision);assert!(s.authoring.nodes.workflows.generation.prompt_drafts[0].blocked);
        assert!(s.flush_generation_prompts(Some(2)));assert_eq!(s.session.revision(),revision);
    }

    use super::*;
    #[test]
    fn changed_document_cancels_unread_pending_generation_and_preserves_newer_edit() {
        use std::os::unix::fs::PermissionsExt;
        let root =
            std::env::temp_dir().join(format!("afs-generation-ui-pending-{}", std::process::id()));
        let package = root.join("out/generation-package");
        let worker_dir = package.join("afs-generation");
        let models = package.join("models/hdri");
        std::fs::create_dir_all(&worker_dir).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        let worker = worker_dir.join("afs-generation");
        let worker_bytes = b"#!/bin/sh\nIFS= read -r request\n/bin/sleep 30 &\nchild=$!\ntmp=\"$1/../processes.tmp.$$\"\nprintf '%s %s\\n' \"$$\" \"$child\" > \"$tmp\"\nmv \"$tmp\" \"$1/../processes\"\nwait \"$child\"\n";
        std::fs::write(&worker, worker_bytes).unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(
            models.join("model.pt"),
            b"metadata-only synthetic model marker",
        )
        .unwrap();
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            "linux"
        };
        let backend = if cfg!(target_os = "macos") {
            "mps"
        } else {
            "cuda"
        };
        let manifest = serde_json::json!({
            "format":"aetherflow.generation-runtime", "version":1, "platform":platform,
            "adapter_source_sha256":"a".repeat(64),
            "worker_sha256":"34aef14480698329304ac4eadeff6b1db7c47c9ee167cbc6c48144e5a8a691d2",
            "operations":{
                "hdri_generate":{"accepted":true,"gpu_required":true,"backends":[backend]},
                "image_generate":{"accepted":false,"gpu_required":true,"backends":[]}
            }
        });
        std::fs::write(
            package.join("package.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let marker = package.join("processes");

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut book = wf::Book {
            version: 1,
            workflows: vec![],
        };
        let mut workflow = wf::new_workflow("pending-ui", "Pending UI");
        let mut node = wf::new_node(&workflow, "hdri_generate");
        node.generation.as_mut().unwrap().prompt = "bright studio softbox warm lights".into();
        let node_id = node.id.clone();
        workflow.nodes.push(node);
        book.workflows.push(workflow.clone());
        let mut doc = studio.session.snapshot().document;
        wf::store(&mut doc, &book).unwrap();
        studio.replace_project(doc);
        let snap = studio.session.snapshot();
        studio.start_generation_using(&workflow.id, &node_id, |kind, settings, directory| {
            generation::start_in_package(&package, kind, settings, directory)
        });
        assert!(
            studio.authoring.nodes.workflows.generation.job.is_some(),
            "{}",
            studio.authoring.nodes.workflows.generation.message
        );
        let output_directory = studio
            .authoring
            .nodes
            .workflows
            .generation
            .directory
            .clone();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !marker.exists() {
            assert!(
                Instant::now() < deadline,
                "pending worker did not write its PID witness"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let pids: Vec<i32> = std::fs::read_to_string(&marker)
            .unwrap()
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(pids.len(), 2);
        for pid in &pids {
            assert_eq!(unsafe { libc::kill(*pid, 0) }, 0);
        }
        studio
            .session
            .apply(
                snap.revision,
                &[Command::Name {
                    layer: snap.document.composition().layers[0].id.clone(),
                    value: "Newer edit".into(),
                }],
            )
            .unwrap();
        let expected = studio.session.snapshot().document;
        // This is the first poll: the job remains Pending until the revision guard drops it.
        studio.poll_generation(&egui::Context::default());
        assert!(studio.authoring.nodes.workflows.generation.job.is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .generation
            .directory
            .as_os_str()
            .is_empty());
        assert!(!output_directory.exists());
        assert_eq!(studio.session.snapshot().document, expected);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if pids.iter().all(|pid| unsafe { libc::kill(*pid, 0) } != 0) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "revision cancellation left pending worker alive: {pids:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn pending_field_commit_cannot_be_overwritten_by_generated_result() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.sync_fields();
        let snap = studio.session.snapshot();
        let id = studio.selected.clone();
        studio.name = "Pending artist name".into();
        let directory =
            std::env::temp_dir().join(format!("afs-generation-pending-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let job=aetherflow_headless::language::Job::spawn(std::path::Path::new("/bin/sh"),&[PathBuf::from("-c"),PathBuf::from(r#"read request; printf '%s\n' '{"result":{"file":"result.png","provider":"lifecycle-fixture"}}'"#)],&serde_json::json!({})).unwrap();
        let state = &mut studio.authoring.nodes.workflows.generation;
        state.job = Some(generation::Job::from_running(job));
        state.directory = directory.clone();
        state.context = Some((
            snap.session_id,
            snap.revision,
            "workflow".into(),
            "node".into(),
        ));
        state.started = Some(Instant::now());
        let start = Instant::now();
        while studio.authoring.nodes.workflows.generation.job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(3));
            studio.poll_generation(&egui::Context::default());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(studio
            .authoring
            .nodes
            .workflows
            .generation
            .message
            .contains("Pending edit"));
        assert_eq!(
            studio
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .name,
            "Pending artist name"
        );
        assert!(!directory.exists());
    }
    #[test]
    #[ignore = "requires an isolated profile enrolled with qualified local FLUX"]
    fn plume_local_image_generator(){
        let out=PathBuf::from(std::env::var_os("PLUME_OUTPUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        let (tx,_)=mpsc::sync_channel(1);
        let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,out.clone());
        studio.sync_fields();
        let snap=aetherflow_headless::runtime_locations::snapshot().unwrap();
        println!("FLUX {:?}",image_model_status(generation::ImageWorkflow::Flux2Klein,Some(&snap)));
        let mut w=wf::new_workflow("generator","generator");
        w.width=128;w.height=128;w.frames=1;
        let mut n=wf::new_node(&w,"image_generate");
        bind_new_image_node(&mut n,Some(&snap));
        let settings=n.generation.as_mut().unwrap();
        assert_eq!(settings.image_workflow,Some(generation::ImageWorkflow::Flux2Klein));
        settings.width=128;settings.height=128;
        settings.prompt="A copper bowl on black stone in a softly lit studio".into();
        let id=n.id.clone();
        w.nodes.push(n);
        let mut doc=studio.session.snapshot().document;
        wf::store(&mut doc,&wf::Book{version:1,workflows:vec![w]}).unwrap();
        studio.replace_project(doc);
        studio.sync_fields();
        studio.start_generation("generator",&id);
        let begin=Instant::now();
        while studio.authoring.nodes.workflows.generation.job.is_some(){
            assert!(begin.elapsed()<Duration::from_secs(240));
            studio.poll_generation(&egui::Context::default());
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{} {:?}",studio.authoring.nodes.workflows.generation.message,begin.elapsed());
        let book=wf::read(&studio.session.snapshot().document).unwrap();
        assert_eq!(book.workflows[0].nodes[0].generation.as_ref().unwrap().versions.len(),1);
    }

    #[test]
    #[ignore = "requires the installed offline generation package and actual GPU"]
    fn real_models_commit_through_live_editor_handlers() {
        let out = PathBuf::from(
            std::env::var_os("AFS_GENERATION_RESULT_ROOT")
                .expect("create-only private Studio acceptance output root"),
        );
        assert!(
            !out.exists(),
            "acceptance output root must be unique and create-only"
        );
        std::fs::create_dir_all(&out).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, out.clone());
        studio.sync_fields();
        let mut book = wf::Book {
            version: 1,
            workflows: vec![],
        };
        let image_shape = match std::env::var("AFS_IMAGE_GENERATION_SIZE").as_deref() {
            Ok("512") => (512, 512),
            Ok("128") | Err(_) => (128, 128),
            other => panic!("AFS_IMAGE_GENERATION_SIZE must be 128 or 512, got {other:?}"),
        };
        for (kind, width, height) in [
            ("image_generate", image_shape.0, image_shape.1),
            ("hdri_generate", 256, 128),
        ] {
            let mut w = wf::new_workflow(kind, kind);
            w.width = width;
            w.height = height;
            w.frames = 1;
            let mut n = wf::new_node(&w, kind);
            let id = n.id.clone();
            let settings = n.generation.as_mut().unwrap();
            settings.width = width;
            settings.height = height;
            settings.prompt = if kind == "image_generate" {
                "A studio photograph of a copper sphere on a dark stone pedestal, soft lighting"
            } else {
                "bright studio softbox warm lights"
            }
            .into();
            w.nodes.push(n);
            for output in ["image_output", "render_output"] {
                let node = wf::new_node(&w, output);
                let oid = node.id.clone();
                w.nodes.push(node);
                wf::connect(
                    &mut w,
                    &oid,
                    0,
                    Some(wf::Link {
                        node: id.clone(),
                        port: "Image".into(),
                    }),
                )
                .unwrap();
            }
            book.workflows.push(w);
        }
        let mut doc = studio.session.snapshot().document;
        wf::store(&mut doc, &book).unwrap();
        studio.replace_project(doc);
        studio.sync_fields();
        for w in &book.workflows {
            let before = studio.session.snapshot();
            studio.start_generation(&w.id, &w.nodes[0].id);
            assert!(
                studio.authoring.nodes.workflows.generation.job.is_some(),
                "{}",
                studio.authoring.nodes.workflows.generation.message
            );
            let started = Instant::now();
            let mut last = String::new();
            while studio.authoring.nodes.workflows.generation.job.is_some() {
                assert!(
                    started.elapsed() < Duration::from_secs(600),
                    "generation timed out"
                );
                studio.poll_generation(&egui::Context::default());
                let message = &studio.authoring.nodes.workflows.generation.message;
                if message != &last {
                    println!("{}: {}", w.id, message);
                    last = message.clone();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let after = studio.session.snapshot();
            assert!(
                after.revision > before.revision,
                "{}",
                studio.authoring.nodes.workflows.generation.message
            );
            studio.session.undo(after.revision).unwrap();
            assert_eq!(studio.session.snapshot().document, before.document);
            studio.session.redo(studio.session.revision()).unwrap();
            let wb = wf::read(&studio.session.snapshot().document).unwrap();
            let workflow = wb.workflows.iter().find(|v| v.id == w.id).unwrap();
            assert_eq!(
                workflow.nodes[0]
                    .generation
                    .as_ref()
                    .unwrap()
                    .versions
                    .len(),
                1
            );
            for (_, built) in
                wf::render_batch(&studio.session.snapshot().document, workflow).unwrap()
            {
                let rendered = aetherflow_headless::render::at_frame(&built, 0).unwrap();
                std::fs::write(
                    out.join(format!("{}.png", w.id)),
                    aetherflow_headless::render::png_bytes(&rendered).unwrap(),
                )
                .unwrap();
            }
            println!(
                "{}: {:.2}s total, imported through editor, undo/redo/render passed",
                w.id,
                started.elapsed().as_secs_f64()
            );
            studio.sync_fields();
        }
        let path = out.join("generation-editor.afp");
        aetherflow_headless::storage::atomic_write(
            &path,
            &aetherflow_headless::storage::project_bytes(
                &studio.session.snapshot().document,
                &path,
            )
            .unwrap(),
            aetherflow_headless::storage::Fault::None,
        )
        .unwrap();
        let reopened = aetherflow_headless::storage::open(&path).unwrap();
        let reopened_book = wf::read(&reopened).unwrap();
        for original in &book.workflows {
            let restored = reopened_book
                .workflows
                .iter()
                .find(|w| w.id == original.id)
                .unwrap();
            let node = &restored.nodes[0];
            let settings = node.generation.as_ref().unwrap();
            assert_eq!(settings.versions.len(), 1);
            let version = &settings.versions[0];
            assert_eq!(node.item.as_deref(), Some(version.asset.as_str()));
            assert_eq!(version.prompt, settings.prompt);
            let asset = reopened
                .assets
                .iter()
                .find(|item| item.id == version.asset)
                .unwrap();
            let stored = std::path::PathBuf::from(asset.path.as_ref().unwrap());
            assert!(
                stored.is_file(),
                "reopened generated asset missing: {}",
                stored.display()
            );
            assert_eq!(asset.size, [settings.width as f64, settings.height as f64]);
            if original.nodes[0].kind == "image_generate" {
                assert!(supported_image_generation_shape(
                    settings.width,
                    settings.height
                ));
            }
        }
    }

    #[test]
    #[ignore = "unaccepted V6 package refusal in an isolated local-test profile; no worker launch expected"]
    fn unaccepted_image_package_refuses_without_creating_a_job_or_output() {
        let profile = std::path::PathBuf::from(
            std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").expect("isolated profile required"),
        );
        let selected = generation::location().expect("profile-selected package");
        let package = selected
            .0
            .parent()
            .and_then(std::path::Path::parent)
            .unwrap()
            .to_path_buf();
        let expected = std::path::PathBuf::from(
            std::env::var_os("AFS_UNACCEPTED_IMAGE_PACKAGE").expect("V6 package path required"),
        );
        assert_eq!(
            std::fs::read(profile.join(".aetherflow-local-test-profile")).unwrap(),
            b"AetherFlow local test profile v1\n"
        );
        let selection: std::path::PathBuf = serde_json::from_slice(
            &std::fs::read(profile.join("AetherFlow/generation-package.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            selection.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
        assert_eq!(
            package.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
        assert!(!generation::operation_available(&package, "image_generate"));
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, profile.join("refusal.afp"));
        let mut workflow = wf::new_workflow("unaccepted-image", "Unaccepted image");
        let mut node = wf::new_node(&workflow, "image_generate");
        node.generation.as_mut().unwrap().prompt = "refusal fixture".into();
        node.generation.as_mut().unwrap().width = 512;
        node.generation.as_mut().unwrap().height = 512;
        let node_id = node.id.clone();
        workflow.nodes.push(node);
        let mut document = studio.session.snapshot().document;
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(document);
        let mut attempted_directory = None;
        studio.start_generation_using(&workflow.id, &node_id, |kind, settings, directory| {
            attempted_directory = Some(directory.to_path_buf());
            generation::start(kind, settings, directory)
        });
        assert!(studio.authoring.nodes.workflows.generation.job.is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .generation
            .directory
            .as_os_str()
            .is_empty());
        assert!(
            !attempted_directory.unwrap().exists(),
            "refusal created a worker output directory"
        );
        assert!(
            studio
                .authoring
                .nodes
                .workflows
                .generation
                .message
                .contains("not GPU-accepted"),
            "actual refusal: {}",
            studio.authoring.nodes.workflows.generation.message
        );
    }

    #[test]
    fn image_size_selection_preserves_unsupported_saved_values_and_hdri_is_independent() {
        let mut settings = generation::Settings {
            width: 257,
            height: 1024,
            ..Default::default()
        };
        let saved = settings.clone();
        assert!(!supported_image_generation_shape(
            settings.width,
            settings.height
        ));
        assert!(!select_image_generation_shape(
            &mut settings,
            generation::ImageWorkflow::Flux2Klein,
            (257, 256)
        ));
        assert_eq!(
            settings, saved,
            "unsupported dimensions stay intact until a user choice"
        );
        assert!(select_image_generation_shape(
            &mut settings,
            generation::ImageWorkflow::Flux2Klein,
            (512, 512)
        ));
        assert_eq!((settings.width, settings.height), (512, 512));
        assert!(supported_image_generation_shape(128, 128));
        assert!(supported_image_generation_shape(256, 256));
        let hdri = generation::Settings {
            width: 256,
            height: 128,
            ..Default::default()
        };
        assert!(supported_image_generation_shape(hdri.width, hdri.height));
        assert!(generation_shape_ready(
            "hdri_generate",
            hdri.width,
            hdri.height
        ));
    }

    #[test]
    fn synthetic_image_lifecycle_commits_and_reopens_without_claiming_gpu_acceptance() {
        use std::path::PathBuf;
        let root = std::env::temp_dir().join(format!(
            "afs-generation-synthetic-reopen-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let project = root.join("My Composition.afp");
        let fixture = root.join("synthetic.png");
        let pixels = vec![255u8; 128 * 128 * 4];
        image::save_buffer(&fixture, &pixels, 128, 128, image::ColorType::Rgba8).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, root.clone());
        let mut workflow = wf::new_workflow("synthetic-image", "Synthetic image lifecycle");
        let mut node = wf::new_node(&workflow, "image_generate");
        let node_id = node.id.clone();
        node.generation.as_mut().unwrap().prompt = "synthetic lifecycle fixture".into();
        node.generation.as_mut().unwrap().seed = 77;
        node.generation.as_mut().unwrap().width = 128;
        node.generation.as_mut().unwrap().height = 128;
        workflow.nodes.push(node);
        let mut document = studio.session.snapshot().document;
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        studio.replace_project(document);
        let image_path = fixture.clone();
        studio.start_generation_using(&workflow.id, &node_id, move |_kind, _settings, directory| {
            let script = r#"IFS= read -r request; mkdir -p "$1"; cp "$2" "$1/result.png"; printf '%s\n' '{"result":{"file":"result.png","width":128,"height":128,"seed":77,"provider":"synthetic-test-only"}}'"#;
            let args = [PathBuf::from("-c"), PathBuf::from(script), PathBuf::from("synthetic-worker"), directory.to_path_buf(), image_path];
            let running = aetherflow_headless::language::Job::spawn(std::path::Path::new("/bin/sh"), &args, &serde_json::json!({})).map_err(|e| e.to_string())?;
            Ok(generation::Job::from_running(running))
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while studio.authoring.nodes.workflows.generation.job.is_some() {
            assert!(Instant::now() < deadline, "synthetic lifecycle timed out");
            studio.poll_generation(&egui::Context::default());
            std::thread::sleep(Duration::from_millis(10));
        }
        let doc = studio.session.snapshot().document;
        let committed = wf::read(&doc).unwrap();
        let saved_node = committed.workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == node_id)
            .unwrap();
        let version = &saved_node.generation.as_ref().unwrap().versions[0];
        assert_eq!(version.provider, "synthetic-test-only");
        assert_eq!(saved_node.item.as_deref(), Some(version.asset.as_str()));
        let media_dir = media::media_directory(project.to_str().unwrap());
        aetherflow_headless::storage::atomic_write(
            &project,
            &aetherflow_headless::storage::project_bytes(&doc, &project).unwrap(),
            aetherflow_headless::storage::Fault::None,
        )
        .unwrap();
        let reopened = aetherflow_headless::storage::open(&project).unwrap();
        let reopened_book = wf::read(&reopened).unwrap();
        let reopened_node = reopened_book.workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == node_id)
            .unwrap();
        let reopened_version = &reopened_node.generation.as_ref().unwrap().versions[0];
        assert_eq!(reopened_version, version);
        assert_eq!(
            reopened_node.item.as_deref(),
            Some(reopened_version.asset.as_str())
        );
        let asset = reopened
            .assets
            .iter()
            .find(|asset| asset.id == reopened_version.asset)
            .unwrap();
        let stored = std::path::PathBuf::from(asset.path.as_ref().unwrap());
        assert!(stored.is_file());
        assert!(stored
            .canonicalize()
            .unwrap()
            .starts_with(media_dir.canonicalize().unwrap()));
        // This injected shell worker is synthetic lifecycle coverage, not GPU acceptance evidence.
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "native MPS packaged HDRI gate; run with AFS_HDRI_PACKAGE and AFS_HDRI_RESULT_ROOT"]
    fn packaged_hdri_completes_studio_commit_and_gpu_exr_readback() {
        let package = std::path::PathBuf::from(
            std::env::var_os("AFS_HDRI_PACKAGE").expect("verified private generation package"),
        );
        let base = std::path::PathBuf::from(
            std::env::var_os("AFS_HDRI_RESULT_ROOT").expect("private integration result root"),
        );
        std::fs::create_dir_all(&base).unwrap();
        let refusal_directory = base.join("image-generate-refusal");
        let settings = generation::Settings {
            conditioning_png: None,
            prompt: "blue studio with softboxes".into(),
            seed: 12345,
            width: 128,
            height: 128,
            versions: vec![],
            video: None,
            video_workflow: None,
            ..Default::default()
        };
        assert!(generation::operation_available(&package, "hdri_generate"));
        let refusal =
            generation::start_in_package(&package, "image_generate", &settings, &refusal_directory)
                .err()
                .expect("HDRI-only package must refuse image generation before worker launch");
        assert!(refusal.contains("not GPU-accepted"), "{refusal}");
        assert!(!refusal_directory.exists());

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, base.clone());
        let mut book = wf::Book {
            version: 1,
            workflows: vec![],
        };
        let mut workflow = wf::new_workflow("packaged-hdri", "Packaged HDRI");
        let mut node = wf::new_node(&workflow, "hdri_generate");
        node.generation = Some(settings.clone());
        let node_id = node.id.clone();
        workflow.nodes.push(node);
        book.workflows.push(workflow.clone());
        let mut document = studio.session.snapshot().document;
        wf::store(&mut document, &book).unwrap();
        studio.replace_project(document);
        studio.start_generation_using(&workflow.id, &node_id, |kind, request, directory| {
            generation::start_in_package(&package, kind, request, directory)
        });
        assert!(
            studio.authoring.nodes.workflows.generation.job.is_some(),
            "{}",
            studio.authoring.nodes.workflows.generation.message
        );
        let deadline = Instant::now() + Duration::from_secs(180);
        let mut last_message = String::new();
        while studio.authoring.nodes.workflows.generation.job.is_some() {
            assert!(
                Instant::now() < deadline,
                "packaged HDRI generation timed out: {}",
                studio.authoring.nodes.workflows.generation.message
            );
            let message = &studio.authoring.nodes.workflows.generation.message;
            if message != &last_message {
                eprintln!("packaged HDRI status: {message}");
                last_message = message.clone();
            }
            studio.poll_generation(&egui::Context::default());
            std::thread::sleep(Duration::from_millis(20));
        }
        let document = studio.session.snapshot().document;
        let committed = wf::read(&document).unwrap();
        let generated_node = committed
            .workflows
            .iter()
            .find(|w| w.id == workflow.id)
            .and_then(|w| w.nodes.iter().find(|n| n.id == node_id))
            .unwrap();
        let generated = generated_node.generation.as_ref().unwrap();
        assert_eq!(generated.versions.len(), 1);
        let version = &generated.versions[0];
        assert!(
            version.provider.contains(":device=mps"),
            "{}",
            version.provider
        );
        let asset = document
            .assets
            .iter()
            .find(|item| item.id == version.asset)
            .unwrap();
        let output = std::path::PathBuf::from(asset.path.as_ref().unwrap());
        assert_eq!(output.extension().and_then(|v| v.to_str()), Some("exr"));
        let bytes = std::fs::read(&output).unwrap();
        assert!(bytes.len() > 128);
        assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01], "OpenEXR magic");

        let (decoded, key) = media::decode_gpu_source_with_key(&output).unwrap();
        assert_eq!((decoded.width, decoded.height), (256, 128));
        let resident = aetherflow_headless::gpu_media::upload_static_legacy_thumbnail_cached(
            &key,
            &decoded,
            Time::new(0, 1).unwrap(),
            32,
            true,
        )
        .unwrap();
        let readback = resident.readback_image().unwrap();
        assert_eq!(
            (readback.width, readback.height),
            (decoded.width, decoded.height)
        );
        assert!(readback
            .pixels
            .iter()
            .flatten()
            .all(|value| value.is_finite()));
        assert!(readback
            .pixels
            .iter()
            .any(|pixel| pixel[0] > 0.01 || pixel[1] > 0.01 || pixel[2] > 0.01));
        eprintln!(
            "PACKAGED_HDRI_STUDIO_RESULT provider={} output={} bytes={} gpu_readback={}x{}",
            version.provider,
            output.display(),
            bytes.len(),
            readback.width,
            readback.height,
        );
    }
    #[test]
    fn wan_quality_inspector_changes_resolution_and_length_and_blocks_invalid_job() {
        fn frame(
            studio: &mut Studio,
            node: &mut wf::Node,
            ctx: &egui::Context,
            events: Vec<egui::Event>,
        ) -> (bool, Vec<egui::epaint::ClippedShape>) {
            let doc = studio.session.snapshot().document;
            let mut generate = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 1200.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(500.);
                    generate = studio.generation_controls(ui, &doc, node);
                },
            );
            output.textures_delta.clear();
            (generate, std::mem::take(&mut output.shapes))
        }
        fn center(shapes: &[egui::epaint::ClippedShape], label: &str) -> egui::Pos2 {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text) if text.galley.job.text == label => {
                        Some(egui::Rect::from_min_size(text.pos, text.galley.size()).center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Inspector label missing: {label}"))
        }
        fn click(
            studio: &mut Studio,
            node: &mut wf::Node,
            ctx: &egui::Context,
            pos: egui::Pos2,
        ) -> (bool, Vec<egui::epaint::ClippedShape>) {
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(
                studio,
                node,
                ctx,
                vec![egui::Event::PointerMoved(pos), event(true)],
            );
            frame(studio, node, ctx, vec![event(false)])
        }
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut node = wf::new_node(&wf::new_workflow("wan-ui", "WAN UI"), "wan_video_generate");
        node.generation.as_mut().unwrap().prompt = "A red sailboat on a blue lake".into();
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "832 × 480");
        click(&mut studio, &mut node, &ctx, pos);
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "416 × 240");
        click(&mut studio, &mut node, &ctx, pos);
        assert_eq!(
            (
                node.generation.as_ref().unwrap().width,
                node.generation.as_ref().unwrap().height
            ),
            (416, 240)
        );
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "0.75 s · 9 frames");
        click(&mut studio, &mut node, &ctx, pos);
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "1.42 s · 17 frames");
        click(&mut studio, &mut node, &ctx, pos);
        assert_eq!(
            node.generation
                .as_ref()
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .frames,
            17
        );
        let settings = node.generation.as_mut().unwrap();
        settings.width = 832;
        settings.height = 480;
        settings.video.as_mut().unwrap().frames = 65;
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "Generate");
        assert!(!click(&mut studio, &mut node, &ctx, pos).0);
        assert_eq!(
            node.generation
                .as_ref()
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .frames,
            65
        );
        node.generation
            .as_mut()
            .unwrap()
            .video
            .as_mut()
            .unwrap()
            .frames = 9;
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "Generate");
        assert!(click(&mut studio, &mut node, &ctx, pos).0);

        // Select workflows through actual inspector events. This keeps the same
        // node and authored recipe, updates ports, and refuses unsafe switches.
        let canonical_kind = node.kind.clone();
        let legacy = generation::VIDEO_PROVIDERS
            .iter()
            .find(|p| p.id == generation::VideoWorkflow::WanLegacy)
            .unwrap();
        let fast = generation::VIDEO_PROVIDERS
            .iter()
            .find(|p| p.id == generation::VideoWorkflow::WanFast)
            .unwrap();
        let animation = generation::VIDEO_PROVIDERS
            .iter()
            .find(|p| p.id == generation::VideoWorkflow::OneToAll13bV1)
            .unwrap();
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(&mut studio, &mut node, &ctx, center(&shapes, legacy.label));
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(&mut studio, &mut node, &ctx, center(&shapes, fast.label));
        assert_eq!(node.kind, canonical_kind);
        assert_eq!(
            node.generation.as_ref().unwrap().video_workflow,
            Some(fast.id)
        );
        assert_eq!(node.generation.as_ref().unwrap().width, 832);
        let image_link = wf::Link {
            node: "character".into(),
            port: "Layer".into(),
        };
        node.inputs[0] = Some(image_link.clone());
        let before = node.clone();
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(&mut studio, &mut node, &ctx, center(&shapes, fast.label));
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(&mut studio, &mut node, &ctx, center(&shapes, legacy.label));
        assert_eq!(
            node, before,
            "Refused selection preserves all authored node data"
        );
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(&mut studio, &mut node, &ctx, center(&shapes, fast.label));
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        click(
            &mut studio,
            &mut node,
            &ctx,
            center(&shapes, animation.label),
        );
        assert_eq!(node.kind, canonical_kind);
        assert_eq!(node.inputs[0], Some(image_link));
        assert_eq!(node.inputs.len(), animation.inputs.len());
        let (_, shapes) = frame(&mut studio, &mut node, &ctx, vec![]);
        let pos = center(&shapes, "Generate");
        assert!(
            !click(&mut studio, &mut node, &ctx, pos).0,
            "Incomplete animation inputs and recipe must not launch"
        );
    }
    #[test]
    fn imported_reference_controls_preserve_missing_joints_and_refuse_bad_json_atomically() {
        let mut body = [generation::ReferenceBodyJoint::default(); 18];
        body[1] = generation::ReferenceBodyJoint {
            position: [0.5, 0.55],
            visible: true,
            confidence: 1.0,
        };
        let pose = generation::ImportedReferencePose {
            reference_image_sha256: "a".repeat(64),
            body,
        };
        let mut settings = generation::Settings {
            prompt: "Keep the authored prompt".into(),
            ..Default::default()
        };
        import_reference_pose(&mut settings, &serde_json::to_vec(&pose).unwrap()).unwrap();
        assert_eq!(
            settings.reference_pose_mode,
            generation::ReferencePoseMode::ManualImported
        );
        assert_eq!(settings.reference_pose, Some(pose));
        assert_eq!(settings.prompt, "Keep the authored prompt");
        let prior = settings.clone();
        assert!(import_reference_pose(&mut settings, br#"{"body":[]}"#).is_err());
        assert_eq!(settings, prior);
        settings.reference_pose_mode = generation::ReferencePoseMode::Automatic;
        assert!(
            settings.reference_pose.is_some(),
            "Automatic mode keeps imported controls for an explicit later switch"
        );
        let mut hidden = settings.reference_pose.clone().unwrap();
        hidden.body[0].position = [0.3, 0.2];
        let prior = settings.clone();
        assert!(
            import_reference_pose(&mut settings, &serde_json::to_vec(&hidden).unwrap()).is_err()
        );
        assert_eq!(
            settings, prior,
            "Invisible joints must remain explicit absence markers"
        );
    }
    #[test]
    fn image_model_selection_is_per_node_and_preserves_custom_size_and_versions() {
        use generation::ImageWorkflow;
        let mut settings = generation::Settings {
            width: 640,
            height: 384,
            prompt: "Preserve this prompt".into(),
            versions: vec![generation::Version {
                asset: "saved-result".into(),
                prompt: "Earlier prompt".into(),
                seed: 42,
                provider: "earlier-provider".into(),
            }],
            ..Default::default()
        };
        let original = settings.clone();
        select_image_workflow(&mut settings, Some(ImageWorkflow::LegacyPackage));
        assert_eq!((settings.width, settings.height), (640, 384));
        assert_eq!(settings.prompt, original.prompt);
        assert_eq!(settings.versions, original.versions);
        assert!(
            !generation::image_resolution_limits(ImageWorkflow::LegacyPackage)
                .accepts(settings.width, settings.height)
        );
        let bytes = serde_json::to_vec(&settings).unwrap();
        let restored: generation::Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored, settings);
        select_image_workflow(&mut settings, Some(ImageWorkflow::Flux2Klein));
        assert!(
            generation::image_resolution_limits(ImageWorkflow::Flux2Klein)
                .accepts(settings.width, settings.height)
        );
        select_image_workflow(&mut settings, None);
        assert_eq!(
            settings, original,
            "Choosing the default retains every authored setting and result"
        );
    }

    #[test]
    fn image_model_availability_comes_from_cached_verified_components() {
        use aetherflow_headless::runtime_locations::{
            ComponentId, ComponentResolution, ComponentStatus, ImageProvider, Snapshot,
        };
        use generation::ImageWorkflow;
        let mut snapshot = Snapshot {
            models_root: Some(PathBuf::from("/model-library")),
            image_provider: ImageProvider::Flux2Klein,
            legacy_image_available: false,
            flux_enabled: true,
            components: vec![
                ComponentResolution {
                    id: ComponentId::Flux2KleinModel,
                    path: None,
                    status: ComponentStatus::Qualified,
                    bytes: None,
                    detail: String::new(),
                },
                ComponentResolution {
                    id: ComponentId::MfluxRuntime,
                    path: None,
                    status: ComponentStatus::Verified,
                    bytes: None,
                    detail: String::new(),
                },
            ],
            caption_transcribe: ComponentStatus::Missing,
            caption_translate: ComponentStatus::Missing,
        };
        assert_eq!(
            image_workflow_from_snapshot(&generation::Settings::default(), Some(&snapshot)),
            Some(ImageWorkflow::Flux2Klein)
        );
        assert!(image_model_status(ImageWorkflow::Flux2Klein, Some(&snapshot)).0);
        assert!(!image_model_status(ImageWorkflow::Flux2Klein, None).0);
        snapshot.image_provider=ImageProvider::LegacySelectedPackage;
        let workflow=wf::new_workflow("test","test");
        let mut new=wf::new_node(&workflow,"image_generate");
        bind_new_image_node(&mut new,Some(&snapshot));
        assert_eq!(new.generation.as_ref().unwrap().image_workflow,Some(ImageWorkflow::Flux2Klein));
        new.generation.as_mut().unwrap().image_workflow=Some(ImageWorkflow::LegacyPackage);
        bind_new_image_node(&mut new,Some(&snapshot));
        assert_eq!(new.generation.as_ref().unwrap().image_workflow,Some(ImageWorkflow::LegacyPackage));
        snapshot.flux_enabled = false;
        assert!(!image_model_status(ImageWorkflow::Flux2Klein, Some(&snapshot)).0);
        snapshot.flux_enabled = true;
        snapshot.components[0].status = ComponentStatus::Detected;
        assert!(!image_model_status(ImageWorkflow::Flux2Klein, Some(&snapshot)).0);
        assert!(!image_model_status(ImageWorkflow::LegacyPackage, Some(&snapshot)).0);
        snapshot.legacy_image_available = true;
        assert!(image_model_status(ImageWorkflow::LegacyPackage, Some(&snapshot)).0);
        assert!(!image_model_status(ImageWorkflow::ZImageTurbo, Some(&snapshot)).0);
        let explicit = generation::Settings {
            image_workflow: Some(ImageWorkflow::LegacyPackage),
            ..Default::default()
        };
        assert_eq!(
            image_workflow_from_snapshot(&explicit, Some(&snapshot)),
            Some(ImageWorkflow::LegacyPackage)
        );
    }
    #[test]
    fn custom_pixel_fields_accept_typed_dimensions_without_rounding_model_invalid_values() {
        fn frame(
            ctx: &egui::Context,
            settings: &mut generation::Settings,
            events: Vec<egui::Event>,
            fixed: bool,
        ) -> Vec<egui::epaint::ClippedShape> {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(500.);
                    pixel_dimension_controls(ui, settings, fixed);
                },
            );
            output.textures_delta.clear();
            output.shapes
        }
        let mut settings = generation::Settings {
            width: 512,
            height: 384,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let shapes = frame(&ctx, &mut settings, vec![], false);
        let position = shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == "512" => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()).center())
                }
                _ => None,
            })
            .expect("Editable width field");
        let pointer = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &ctx,
            &mut settings,
            vec![egui::Event::PointerMoved(position), pointer(true)],
            false,
        );
        frame(&ctx, &mut settings, vec![pointer(false)], false);
        frame(
            &ctx,
            &mut settings,
            vec![
                egui::Event::Text("257".into()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
            ],
            false,
        );
        assert_eq!((settings.width, settings.height), (257, 384));
        assert!(!generation::image_resolution_limits(generation::ImageWorkflow::Flux2Klein).accepts(settings.width, settings.height), "Misaligned authored values stay visible for correction instead of being silently rounded");
        settings.width = 640;
        assert!(
            generation::image_resolution_limits(generation::ImageWorkflow::Flux2Klein)
                .accepts(settings.width, settings.height)
        );
        assert!(
            generation::video_resolution_limits(generation::VideoWorkflow::WanFast)
                .accepts(settings.width, settings.height)
        );
        let prior = settings.clone();
        frame(
            &ctx,
            &mut settings,
            vec![egui::Event::PointerMoved(position), pointer(true)],
            true,
        );
        frame(
            &ctx,
            &mut settings,
            vec![pointer(false), egui::Event::Text("768".into())],
            true,
        );
        assert_eq!(settings, prior, "Fixed model dimensions are read-only");
    }
    #[test]
    fn narrow_generation_inspector_keeps_pixel_fields_visible_and_typeable() {
        fn frame(
            ctx: &egui::Context,
            settings: &mut generation::Settings,
            events: Vec<egui::Event>,
        ) -> ([egui::Rect; 2], egui::Rect, egui::Rect) {
            let mut result = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(140., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(120.);
                    let available = ui.available_rect_before_wrap();
                    generation_property_row(ui, "Workflow / Model", |ui| {
                        egui::ComboBox::from_id_salt("narrow-model-selector")
                            .width(ui.available_width().max(1.))
                            .truncate()
                            .selected_text("FLUX.2 Klein 4B · MLX Metal · default")
                            .show_ui(ui, |_| {});
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut settings.prompt)
                            .desired_width(ui.available_width().max(1.)),
                    );
                    let fields = pixel_dimension_controls(ui, settings, false);
                    result = Some((fields, available, ui.min_rect()));
                },
            );
            output.textures_delta.clear();
            result.unwrap()
        }
        let ctx = egui::Context::default();
        let mut settings = generation::Settings {
            width: 512,
            height: 384,
            prompt: "A sailboat on a quiet lake beneath mountains".into(),
            ..Default::default()
        };
        let (fields, available, bounds) = frame(&ctx, &mut settings, vec![]);
        for field in fields {
            assert!(
                field.left() >= available.left() && field.right() <= available.right() + 0.01,
                "Pixel control {field:?} must be entirely inside narrow inspector {available:?}"
            );
            assert!(field.width() >= 70., "The numeric field must remain usable");
        }
        assert!(
            bounds.right() <= available.right() + 0.01,
            "Long model/prompt text must not expand the inspector beyond its available width"
        );
        for typed in ["640", "257"] {
            let (fields, _, _) = frame(&ctx, &mut settings, vec![]);
            let position = fields[0].center();
            let event = |pressed| egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(
                &ctx,
                &mut settings,
                vec![egui::Event::PointerMoved(position), event(true)],
            );
            frame(&ctx, &mut settings, vec![event(false)]);
            frame(
                &ctx,
                &mut settings,
                vec![
                    egui::Event::Text(typed.into()),
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    },
                ],
            );
            assert_eq!(settings.width, typed.parse::<u32>().unwrap());
            assert_eq!(settings.height, 384);
        }
        let encoded = serde_json::to_vec(&settings).unwrap();
        let restored: generation::Settings = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            restored.width, 257,
            "Invalid model multiples stay authored and visible for correction"
        );
        assert!(
            !generation::image_resolution_limits(generation::ImageWorkflow::Flux2Klein)
                .accepts(restored.width, restored.height)
        );
    }
}

#[cfg(test)]
mod verified_review_enrollment {
    use super::*;
    #[test]
    #[ignore = "requires artist-authorized local verified FLUX enrollment; no inference"]
    fn artist_actual_enrolled_flux_defaults_and_generate_button_is_enabled() {
        let snapshot=aetherflow_headless::runtime_locations::snapshot().unwrap();
        assert!(image_model_status(generation::ImageWorkflow::Flux2Klein,Some(&snapshot)).0);
        assert!(!image_model_status(generation::ImageWorkflow::LegacyPackage,Some(&snapshot)).0);
        assert!(!image_model_status(generation::ImageWorkflow::ZImageTurbo,Some(&snapshot)).0);
        assert!(matches!(aetherflow_headless::runtime_locations::resolve_image_provider().unwrap(),aetherflow_headless::runtime_locations::ResolvedImageProvider::Flux2Klein{..}));
        let (tx,_) = mpsc::sync_channel(1);
        let (_,rx) = mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        let ctx=egui::Context::default();
        for _ in 0..200 {
            studio.poll_runtime_locations(&ctx);
            if studio.cached_runtime_locations_snapshot().is_some() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(studio.cached_runtime_locations_snapshot(),Some(&snapshot));
        let mut node=wf::new_node(&wf::new_workflow("enrollment","Enrollment"),"image_generate");
        bind_new_image_node(&mut node,Some(&snapshot));
        let settings=node.generation.as_mut().unwrap();
        assert_eq!(settings.image_workflow,Some(generation::ImageWorkflow::Flux2Klein));
        settings.prompt="Temporary local test".into(); settings.width=512; settings.height=512;
        let doc=studio.session.snapshot().document;
        let frame=|studio:&mut Studio,node:&mut wf::Node,events|{
            let mut generate=false;
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(550.,1100.))),events,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|{generate=studio.generation_controls(ui,&doc,node);});
            });
            let center=out.shapes.iter().find_map(|s|if let egui::Shape::Text(t)=&s.shape{(t.galley.text()=="Generate").then_some(t.pos+t.galley.size()*0.5)}else{None}).unwrap();
            out.textures_delta.clear(); (generate,center)
        };
        let (_,p)=frame(&mut studio,&mut node,vec![]);
        let click=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        frame(&mut studio,&mut node,vec![egui::Event::PointerMoved(p),click(true)]);
        assert!(frame(&mut studio,&mut node,vec![click(false)]).0,"actual native Generate button must admit a click without launching inference");
        assert!(!studio.authoring.nodes.workflows.generation.is_running());
    }
}
