//! Manual binding for the native lower-third fitter. Nothing here grants tools or
//! sends project data to a provider.
use super::Studio;
use aetherflow_headless::{
    document::{Composition, Document},
    production::{self, Binding, MaskBinding, Request, Variation},
    runtime_locations,
    session::{Command, Session},
    text,
};
use eframe::egui;
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::Duration,
};

#[derive(Default)]
pub(super) struct State {
    scope: Option<(u64, String)>,
    name_layer: String,
    title_layer: String,
    backing: String,
    masks: BTreeSet<(String, String)>,
    frame: i64,
    name: String,
    title: String,
    task: Option<Preparation>,
    proposal: Option<Proposal>,
    status: String,
}

pub(super) struct OutlineDirectory {
    pub(super) path: PathBuf,
    pub(super) applied: bool,
}

impl OutlineDirectory {
    pub(super) fn new() -> Result<Self, String> {
        Self::under(&runtime_locations::application_directory()?.join("Agent Assets"))
    }

    pub(super) fn under(parent: &std::path::Path) -> Result<Self, String> {
        fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        let path = parent
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join(format!("lower-third-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self {
            path,
            applied: false,
        })
    }
}

impl Drop for OutlineDirectory {
    fn drop(&mut self) {
        if !self.applied {
            // Only this newly created, uniquely owned directory is removed.
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

struct Proposal {
    origin: (u64, u64, String),
    commands: Vec<Command>,
    result_id: String,
    frames: i64,
    baseline_clipping: bool,
    outlines: OutlineDirectory,
}

struct Preparation {
    origin: (u64, u64, String),
    result: Receiver<Result<Proposal, String>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Preparation {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl State {
    pub(super) fn discard(&mut self) {
        self.task.take();
        self.proposal.take();
        self.status.clear();
    }

    fn poll(&mut self, origin: &(u64, u64, String)) {
        let stale = self
            .task
            .as_ref()
            .is_some_and(|task| &task.origin != origin)
            || self
                .proposal
                .as_ref()
                .is_some_and(|proposal| &proposal.origin != origin);
        if stale {
            self.discard();
            self.status = "The project changed. Prepare a fresh proposal.".into();
            return;
        }
        let Some(task) = &self.task else { return };
        match task.result.try_recv() {
            Ok(Ok(proposal)) => {
                self.proposal = Some(proposal);
                self.status.clear();
            }
            Ok(Err(error)) => self.status = error,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => self.status = "Template preparation stopped.".into(),
        }
        self.task.take();
    }

    fn start(
        &mut self,
        document: Arc<Document>,
        request: Request,
        origin: (u64, u64, String),
    ) -> Result<(), String> {
        let (sender, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let token = Arc::clone(&cancelled);
        let worker_origin = origin.clone();
        thread::Builder::new()
            .name("studio-prepare-lower-third".into())
            .spawn(move || {
                let result = prepare(document, request, worker_origin, &token);
                if !token.load(Ordering::Acquire) {
                    let _ = sender.send(result);
                }
            })
            .map_err(|error| error.to_string())?;
        self.task = Some(Preparation {
            origin,
            result,
            cancelled,
        });
        self.status = "Measuring the editable copy in scratch…".into();
        Ok(())
    }
}

fn prepare(
    document: Arc<Document>,
    request: Request,
    origin: (u64, u64, String),
    cancelled: &AtomicBool,
) -> Result<Proposal, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Template preparation cancelled.".into());
    }
    let outlines = OutlineDirectory::new()?;
    let (commands, ids) =
        production::prepare(&document, &request, &outlines.path).map_err(|e| e.to_string())?;
    if cancelled.load(Ordering::Acquire) {
        return Err("Template preparation cancelled.".into());
    }
    let [result_id]: [String; 1] = ids.try_into().map_err(|_| "Expected one editable copy.")?;
    let mut scratch = Session::new((*document).clone()).map_err(|e| e.to_string())?;
    scratch
        .apply(scratch.revision(), &commands)
        .map_err(|e| e.to_string())?;
    let result = production::validate_fit(scratch.document(), &request.binding, &result_id)
        .map_err(|e| e.to_string())?;
    let frames = result["framesChecked"]
        .as_i64()
        .ok_or("Missing frame count from the native fitter.")?;
    let baseline_clipping = result["baselineEntranceClipping"]
        .as_bool()
        .ok_or("Missing clipping status from the native fitter.")?;
    Ok(Proposal {
        origin,
        commands,
        result_id,
        frames,
        baseline_clipping,
        outlines,
    })
}

fn pick_layer(ui: &mut egui::Ui, label: &str, selected: &mut String, candidates: &[(&str, &str)]) {
    if !candidates.iter().any(|(id, _)| *id == selected.as_str()) {
        selected.clear();
    }
    let name = candidates
        .iter()
        .find(|(id, _)| *id == selected.as_str())
        .map_or("Choose a layer", |(_, name)| *name);
    egui::ComboBox::from_id_salt(label)
        .selected_text(format!("{label} · {name}"))
        .show_ui(ui, |ui| {
            for (id, name) in candidates {
                ui.selectable_value(selected, (*id).to_owned(), format!("{name} · {id}"));
            }
        });
}

impl Studio {
    pub(super) fn template_adapt_contents(&mut self, ui: &mut egui::Ui) {
        let document = self.session.shared_document();
        let composition = document.composition();
        let origin = (
            self.session.session_id(),
            self.session.revision(),
            composition.id.clone(),
        );
        let scope = (origin.0, origin.2.clone());
        if self.template_adapt.scope.as_ref() != Some(&scope) {
            self.template_adapt.discard();
            self.template_adapt = State {
                scope: Some(scope),
                frame: self.frame,
                ..State::default()
            };
        }
        self.template_adapt.poll(&origin);

        let mut start = None;
        let mut apply = false;
        ui.push_id("native-lower-third-adapt", |ui| {
            ui.heading("Adapt editable lower third");
            ui.small(format!("Active template · {}", composition.name));
            let state = &mut self.template_adapt;
            if state.task.is_none() && state.proposal.is_none() {
                let request = adaptation_fields(ui, &document, composition, state);
                if ui.add_enabled(request.is_some(), egui::Button::new("Prepare editable copy")).clicked() {
                    start = request;
                }
            }
            if state.task.is_some() {
                ui.ctx().request_repaint_after(Duration::from_millis(60));
                ui.spinner();
                if ui.button("Cancel preparation").clicked() {
                    state.discard();
                }
            }
            if let Some(proposal) = &state.proposal {
                ui.label(format!("Native geometry checked across {} frames.", proposal.frames));
                ui.small("Typography and authored transforms are preserved. Apply creates a separate editable composition.");
                if proposal.baseline_clipping {
                    ui.small("The template already clips during its entrance. Review that motion in Studio.");
                }
                apply = ui.button("Apply editable copy").clicked();
                if ui.button("Discard").clicked() {
                    state.discard();
                }
            }
            if !state.status.is_empty() {
                ui.label(&state.status);
            }
        });

        if let Some(request) = start {
            if self.flush_fields() {
                let origin = (
                    self.session.session_id(),
                    self.session.revision(),
                    self.session.document().composition().id.clone(),
                );
                if request.binding.composition_id == origin.2 {
                    if let Err(error) =
                        self.template_adapt
                            .start(self.session.shared_document(), request, origin)
                    {
                        self.template_adapt.status = error;
                    }
                }
            }
        }

        if apply && self.flush_fields() {
            let origin = (
                self.session.session_id(),
                self.session.revision(),
                self.session.document().composition().id.clone(),
            );
            self.template_adapt.poll(&origin);
            if let Some(mut proposal) = self.template_adapt.proposal.take() {
                match self.session.apply_named(
                    origin.1,
                    &proposal.commands,
                    "Adapt editable lower third",
                ) {
                    Ok(_) => {
                        proposal.outlines.applied = true;
                        self.ensure_selection();
                        self.sync_pen();
                        self.activate_comp(&proposal.result_id);
                        self.edit_started = Some(std::time::Instant::now());
                        self.template_adapt.status =
                            "Editable copy applied · Undo available".into();
                    }
                    Err(error) => self.template_adapt.status = error.to_string(),
                }
            }
        }
    }
}

fn adaptation_fields(
    ui: &mut egui::Ui,
    document: &Document,
    composition: &Composition,
    state: &mut State,
) -> Option<Request> {
    let text_layers = composition
        .layers
        .iter()
        .filter(|layer| {
            layer
                .source
                .as_deref()
                .and_then(|source| text::source(document, source))
                .is_some()
        })
        .map(|layer| (layer.id.as_str(), layer.name.as_str()))
        .collect::<Vec<_>>();
    let backing = composition
        .layers
        .iter()
        .filter(|layer| {
            layer.kind == "solid"
                && layer.source.as_ref().is_none_or(|id| {
                    document
                        .assets
                        .iter()
                        .any(|asset| &asset.id == id && asset.kind == "solid")
                })
        })
        .map(|layer| (layer.id.as_str(), layer.name.as_str()))
        .collect::<Vec<_>>();
    pick_layer(ui, "Name layer", &mut state.name_layer, &text_layers);
    pick_layer(ui, "Title layer", &mut state.title_layer, &text_layers);
    pick_layer(ui, "Backing", &mut state.backing, &backing);

    let mut unsupported = false;
    let mut masks = Vec::new();
    for layer in &composition.layers {
        for mask in layer.masks.iter().filter(|mask| mask.enabled) {
            if mask.inverted
                || mask.feather_axes().iter().any(|v|*v!=0.)
                || mask.expansion != 0.
                || mask.opacity != 1.
                || mask.shape.kind != "rectangle"
                || !matches!(mask.mode.as_str(), "add" | "intersect")
            {
                unsupported = true;
                continue;
            }
            if let Some(id) = &mask.id {
                masks.push((layer, id));
            } else {
                unsupported = true;
            }
        }
    }
    state.masks.retain(|(layer, mask)| {
        masks
            .iter()
            .any(|(owner, id)| &owner.id == layer && *id == mask)
    });
    if !masks.is_empty() {
        ui.small("Bind every enabled rectangular mask.");
        for (layer, id) in &masks {
            let key = (layer.id.clone(), (*id).clone());
            let mut checked = state.masks.contains(&key);
            if ui
                .checkbox(&mut checked, format!("{} · {}", layer.name, id))
                .changed()
            {
                if checked {
                    state.masks.insert(key);
                } else {
                    state.masks.remove(&key);
                }
            }
        }
    }
    if unsupported {
        ui.small("This fitter requires enabled masks to be hard, non-inverted rectangles with stable IDs.");
    }
    let max_frame = (composition.duration.seconds() * composition.fps.seconds())
        .ceil()
        .max(1.) as i64
        - 1;
    state.frame = state.frame.clamp(0, max_frame);
    ui.horizontal(|ui| {
        ui.label("Visible reference frame");
        ui.add(egui::DragValue::new(&mut state.frame).range(0..=max_frame));
    });
    ui.label("New name");
    ui.add(egui::TextEdit::singleline(&mut state.name).char_limit(1024));
    ui.label("New title");
    ui.add(egui::TextEdit::singleline(&mut state.title).char_limit(1024));

    if unsupported
        || state.masks.len() != masks.len()
        || masks.len() > 8
        || [&state.name_layer, &state.title_layer, &state.backing]
            .iter()
            .any(|id| id.is_empty())
        || state.name_layer == state.title_layer
        || state.name_layer == state.backing
        || state.title_layer == state.backing
        || state.name.trim().is_empty()
        || state.title.trim().is_empty()
        || state.name.len() > 1024
        || state.title.len() > 1024
    {
        return None;
    }
    Some(Request {
        binding: Binding {
            composition_id: composition.id.clone(),
            name_layer_id: state.name_layer.clone(),
            title_layer_id: state.title_layer.clone(),
            background_layer_id: state.backing.clone(),
            masks: state
                .masks
                .iter()
                .map(|(layer_id, mask_id)| MaskBinding {
                    layer_id: layer_id.clone(),
                    mask_id: mask_id.clone(),
                })
                .collect(),
            frame: state.frame,
        },
        variations: vec![Variation {
            name: state.name.clone(),
            title: state.title.clone(),
        }],
    })
}
