//! Preview and explicitly apply a silent cutaway over a retained picture edit.

use super::*;
use aetherflow_headless::{
    agents::design_proposals::RenderJob,
    capabilities::dispatch::{preview_current, Grant},
    document::{LayerTiming, ProjectItem, Time},
    editorial_media::{verify_picture_range, VerifiedPictureRange},
};

const PICTURE_ONLY: &str = "org.aetherflow.picture-only.v1";

#[derive(Default)]
pub(super) struct State {
    item: Option<String>,
    source_start_ms: i64,
    frames_per_side: Option<i64>,
    phase: Option<Phase>,
    image: Option<NativePreviewTexture>,
    status: String,
    send: Option<SendBinding>,
    from_send: bool,
}

impl State {
    pub(super) fn pending(&self) -> bool {
        self.phase.is_some()
    }
}

struct SendBinding {
    frame: i64,
    asset: Option<String>,
}

struct Proposal {
    session: u64,
    revision: u64,
    composition: String,
    item: ProjectItem,
    frame: i64,
    source_in: Time,
    source_out: Time,
    start: Time,
    end: Time,
    command: Command,
}

struct Verification {
    cancel: Arc<AtomicBool>,
    receiver: mpsc::Receiver<Result<VerifiedPictureRange, String>>,
}

impl Drop for Verification {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

enum Phase {
    Verifying(Box<Proposal>, Verification),
    Rendering(Box<Proposal>, VerifiedPictureRange, RenderJob, Box<Grant>),
    Ready(Box<Proposal>, VerifiedPictureRange),
}

impl Phase {
    fn proposal(&self) -> &Proposal {
        match self {
            Self::Verifying(proposal, _)
            | Self::Rendering(proposal, _, _, _)
            | Self::Ready(proposal, _) => proposal,
        }
    }
}

impl Proposal {
    fn matches(&self, session: &Session) -> bool {
        self.session == session.session_id()
            && self.revision == session.revision()
            && self.composition == session.document().composition().id
    }
}

fn stage(
    session: &Session,
    frame: i64,
    frames_per_side: i64,
    item: ProjectItem,
    source_start_ms: i64,
) -> Result<Proposal, String> {
    let doc = session.document();
    let comp = doc.composition();
    if !(1..=48).contains(&frames_per_side) || !(0..=86_400_000).contains(&source_start_ms) {
        return Err("Choose a bounded cutaway length and source offset.".into());
    }
    if comp
        .layers
        .iter()
        .any(|layer| layer.solo || layer.scene_3d || layer.matte.is_some())
    {
        return Err(
            "This cutaway requires a 2D timeline without soloed layers or track mattes.".into(),
        );
    }
    let pictures: Vec<_> = comp
        .layers
        .iter()
        .filter(|layer| {
            layer.visible
                && layer.source.as_ref().is_some_and(|source| {
                    doc.assets
                        .iter()
                        .any(|asset| &asset.id == source && asset.kind == "video")
                        || doc
                            .compositions
                            .iter()
                            .any(|composition| &composition.id == source)
                })
        })
        .collect();
    let cursor = evaluate::frame_time(comp, frame).map_err(|error| error.to_string())?;
    let one_frame = evaluate::frame_time(comp, 1).map_err(|error| error.to_string())?;
    let span = Time::wide(
        i128::from(one_frame.num) * i128::from(frames_per_side),
        i128::from(one_frame.den),
    )
    .map_err(|error| error.to_string())?;
    let near = |time: Time| (time.seconds() - cursor.seconds()).abs() <= one_frame.seconds() / 2.;
    let ends: Vec<_> = pictures
        .iter()
        .filter_map(|layer| {
            layer
                .timing
                .as_ref()
                .filter(|timing| near(timing.out_point))
                .map(|timing| (*layer, timing))
        })
        .collect();
    let starts: Vec<_> = pictures
        .iter()
        .filter_map(|layer| {
            layer
                .timing
                .as_ref()
                .filter(|timing| near(timing.in_point))
                .map(|timing| (*layer, timing))
        })
        .collect();
    let ([(left_layer, left)], [(right_layer, right)]) = (ends.as_slice(), starts.as_slice())
    else {
        return Err(
            "Place the playhead on an exact join with one outgoing and one incoming picture clip."
                .into(),
        );
    };
    if left_layer.id == right_layer.id || !left.out_point.compare(right.in_point).is_eq() {
        return Err("The two picture clips must meet exactly.".into());
    }
    if left_layer.source.as_deref() == Some(item.id.as_str())
        || right_layer.source.as_deref() == Some(item.id.as_str())
    {
        return Err("Choose linked cutaway material separate from the adjoining clips.".into());
    }
    let start = evaluate::subtract_time(right.in_point, span).map_err(|error| error.to_string())?;
    let end = evaluate::add_time(right.in_point, span).map_err(|error| error.to_string())?;
    if start.num < 0
        || start.compare(left.in_point).is_lt()
        || end.compare(right.out_point).is_gt()
        || end.compare(comp.duration).is_gt()
    {
        return Err("The cutaway exceeds the retained picture. Choose fewer frames.".into());
    }
    if pictures.iter().any(|layer| {
        layer.id != left_layer.id
            && layer.id != right_layer.id
            && layer.timing.as_ref().is_none_or(|timing| {
                timing.in_point.compare(end).is_lt() && timing.out_point.compare(start).is_gt()
            })
    }) {
        return Err(
            "Other picture overlaps the join. Isolate the intended transition first.".into(),
        );
    }
    let top_picture = comp
        .layer_order
        .iter()
        .rposition(|id| id == &left_layer.id || id == &right_layer.id)
        .ok_or("No picture layer order is available")?;
    if comp.layer_order[..=top_picture].iter().any(|id| {
        comp.layers
            .iter()
            .find(|layer| &layer.id == id)
            .is_some_and(|layer| {
                layer.visible
                    && layer.source.as_deref().is_some_and(|source| {
                        aetherflow_headless::text::source(doc, source).is_some()
                    })
            })
    }) {
        return Err(
            "Move the text and captions above the picture before adding the cutaway.".into(),
        );
    }
    let source_in = Time::new(source_start_ms, 1000).map_err(|error| error.to_string())?;
    let duration = evaluate::subtract_time(end, start).map_err(|error| error.to_string())?;
    let source_out = evaluate::add_time(source_in, duration).map_err(|error| error.to_string())?;
    if item
        .size
        .iter()
        .any(|size| !size.is_finite() || *size <= 0.)
    {
        return Err("The linked video has invalid picture dimensions.".into());
    }

    let mut draft = doc.clone();
    let mut child = comp.clone();
    child.id = editor::unique_layer_id(&draft);
    child.name = "Cutaway · Picture only".into();
    child.duration = duration;
    child.layers.clear();
    child.layer_order.clear();
    let child_id = child.id.clone();
    draft.compositions.push(child);
    editor::feature(&mut draft, "composition-instances.v1");
    draft.active_composition = Some(child_id.clone());
    let (
        child_layer,
        Command::ReplaceDocument {
            document: mut draft,
        },
    ) = editor::centered_instance(&draft, &item.id).map_err(|error| error.to_string())?
    else {
        unreachable!()
    };
    let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
    let layer = draft
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == child_layer)
        .ok_or("The editable source layer was not created")?;
    let scale = (f64::from(comp.width) / item.size[0]).max(f64::from(comp.height) / item.size[1]);
    layer.transform.scale = [scale; 2];
    layer.timing = Some(LayerTiming {
        start: evaluate::subtract_time(zero, source_in).map_err(|error| error.to_string())?,
        in_point: zero,
        out_point: duration,
    });
    let flags = draft
        .extensions
        .entry(PICTURE_ONLY.into())
        .or_insert_with(|| serde_json::json!({}));
    let flags = flags
        .as_object_mut()
        .ok_or("Invalid picture-only composition policy")?;
    if flags.values().any(|value| !value.is_boolean()) || flags.contains_key(&child_id) {
        return Err("Invalid or conflicting picture-only composition policy.".into());
    }
    flags.insert(child_id.clone(), true.into());
    editor::feature(&mut draft, "layer-timing.v1");
    draft.active_composition = doc.active_composition.clone();
    let (
        overlay,
        Command::ReplaceDocument {
            document: mut draft,
        },
    ) = editor::instance(&draft, &child_id).map_err(|error| error.to_string())?
    else {
        unreachable!()
    };
    let target = draft.composition_mut();
    let layer = target
        .layers
        .iter_mut()
        .find(|layer| layer.id == overlay)
        .ok_or("The editable cutaway layer was not created")?;
    layer.name = format!("Cutaway · {}", item.name);
    layer.timing = Some(LayerTiming {
        start,
        in_point: start,
        out_point: end,
    });
    target.layer_order.retain(|id| id != &overlay);
    target.layer_order.insert(top_picture + 1, overlay.clone());

    let mut preserved = draft.clone();
    preserved
        .composition_mut()
        .layers
        .retain(|layer| layer.id != overlay);
    preserved
        .composition_mut()
        .layer_order
        .retain(|id| id != &overlay);
    preserved.compositions.retain(|comp| comp.id != child_id);
    preserved
        .required_features
        .clone_from(&doc.required_features);
    if let Some(flags) = doc.extensions.get(PICTURE_ONLY) {
        let Some(added) = preserved
            .extensions
            .get_mut(PICTURE_ONLY)
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Err("The cutaway picture-only policy was lost.".into());
        };
        added.remove(&child_id);
        if serde_json::Value::Object(added.clone()) != *flags {
            return Err("The cutaway changed existing picture-only routing.".into());
        }
    } else {
        preserved.extensions.remove(PICTURE_ONLY);
    }
    if &preserved != doc {
        return Err("The proposal changed existing picture, captions, or audio routing.".into());
    }
    draft.validate().map_err(|error| error.to_string())?;
    Ok(Proposal {
        session: session.session_id(),
        revision: session.revision(),
        composition: comp.id.clone(),
        item,
        frame,
        source_in,
        source_out,
        start,
        end,
        command: Command::ReplaceDocument { document: draft },
    })
}

fn begin_verification(proposal: &Proposal) -> Verification {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker = cancel.clone();
    let item = proposal.item.clone();
    let (start, end) = (proposal.source_in, proposal.source_out);
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = sender.send(verify_picture_range(&item, start, end, &worker));
    });
    Verification { cancel, receiver }
}

fn render_preview(proposal: &Proposal, frame: i64) -> Result<(RenderJob, Box<Grant>), String> {
    let Command::ReplaceDocument { document } = &proposal.command else {
        unreachable!()
    };
    let scratch = Session::new(document.clone()).map_err(|error| error.to_string())?;
    let grant = Grant::read_only(&scratch, std::slice::from_ref(&proposal.composition))
        .map_err(|error| error.to_string())?;
    let request = preview_current(
        &scratch,
        &grant,
        &proposal.composition,
        frame,
        2,
        &AtomicBool::new(false),
    )
    .map_err(|error| error.to_string())?;
    Ok((RenderJob::spawn(request), Box::new(grant)))
}

fn requested_join(brief: &str) -> Result<Option<f64>, String> {
    let tokens = brief.split_whitespace().collect::<Vec<_>>();
    let mut join = None;
    for (i, pair) in tokens.windows(2).enumerate() {
        if !pair[0].eq_ignore_ascii_case("at") {
            continue;
        }
        let value = pair[1].trim_matches([',', '.', ';', '!', '?', '"', '(', ')']);
        let scalar = if let Some((minutes, seconds)) = value.split_once(':') {
            minutes
                .parse::<u32>()
                .ok()
                .zip(seconds.parse::<f64>().ok())
                .filter(|(_, seconds)| (0. ..60.).contains(seconds))
                .map(|(minutes, seconds)| f64::from(minutes) * 60. + seconds)
        } else if tokens.get(i + 2).is_some_and(|unit| {
            matches!(
                unit.trim_matches(|c: char| !c.is_ascii_alphabetic())
                    .to_ascii_lowercase()
                    .as_str(),
                "s" | "sec" | "second" | "seconds"
            )
        }) {
            value.parse::<f64>().ok()
        } else {
            continue;
        };
        let time = scalar
            .filter(|time| (0. ..=86_400.).contains(time))
            .ok_or("Set the playhead on the picture join or enter one time in m:ss.mmm.")?;
        if join.replace(time).is_some() {
            return Err("Which one timeline join should this cutaway cover? Set the playhead there or give one time in m:ss.mmm.".into());
        }
    }
    Ok(join)
}

impl Studio {
    pub(super) fn bind_cutaway_send(&mut self) -> Option<ProjectItem> {
        let item = self
            .session
            .document()
            .assets
            .iter()
            .find(|item| {
                item.id == self.project_selection && item.kind == "video" && item.path.is_some()
            })
            .cloned();
        self.creative_assistant.cutaway_transition.send = Some(SendBinding {
            frame: self.frame,
            asset: item.as_ref().map(|item| item.id.clone()),
        });
        item
    }

    pub(super) fn start_scoped_picture_cutaway(
        &mut self,
        order: &aetherflow_headless::agents::work_order::WorkOrder,
    ) -> Result<(), String> {
        use aetherflow_headless::agents::work_order::{PostPass, WorkKind};

        if order.kind != WorkKind::Story
            || order
                .post
                .iter()
                .any(|pass| !matches!(pass, PostPass::PictureCutaway | PostPass::ReuseReference))
        {
            return Err(
                "Send the picture cutaway separately from other changes to the approved cut."
                    .into(),
            );
        }
        let doc = self.session.document();
        let i = self.creative_assistant.selected;
        let approval = self.creative_assistant.contexts[i]
            .bookmark
            .as_ref()
            .filter(|approval| approval.story.is_some())
            .and_then(|approval| approval.composition(doc))
            .ok_or("Resume a current approved story before preparing a picture cutaway.")?;
        if approval.id != doc.composition().id {
            return Err("Resume the approved composition before choosing the picture join.".into());
        }
        let binding = self
            .creative_assistant
            .cutaway_transition
            .send
            .take()
            .ok_or("Resend with a linked cutaway selected in Project.")?;
        let item = doc
            .assets
            .iter()
            .find(|item| Some(&item.id) == binding.asset.as_ref())
            .cloned()
            .ok_or("Which linked video should cover the join? Select it in Project and resend.")?;
        if order.source_id.as_ref().is_some_and(|id| id != &item.id) || !order.source_ids.is_empty()
        {
            return Err("Select only the linked video you want to use for this picture cutaway in Project and resend.".into());
        }
        let explicit = requested_join(&self.creative_assistant.scope_brief)?;
        let frame = explicit.map_or(binding.frame, |time| {
            (time * approval.fps.seconds()).round() as i64
        });
        let proposal = stage(&self.session, frame, 6, item, 0)?;
        self.begin_cutaway_proposal(proposal, true);
        self.creative_assistant.artist_active = false;
        self.creative_assistant.controller.message =
            "Preparing a picture-only preview from the video selected when you sent the request."
                .into();
        Ok(())
    }

    fn begin_cutaway_proposal(&mut self, proposal: Proposal, from_send: bool) {
        let job = begin_verification(&proposal);
        let state = &mut self.creative_assistant.cutaway_transition;
        state.from_send = from_send;
        state.phase = Some(Phase::Verifying(Box::new(proposal), job));
        state.status = "Checking source timing and rendering the cutaway preview.".into();
    }

    pub(super) fn cancel_cutaway_transition(&mut self) {
        self.creative_assistant.cutaway_transition.phase = None;
        let image = self.creative_assistant.cutaway_transition.image.take();
        self.release_native_preview(image);
    }

    pub(super) fn poll_cutaway_transition(&mut self, ctx: &egui::Context) {
        let state = &mut self.creative_assistant.cutaway_transition;
        let Some(phase) = state.phase.take() else {
            return;
        };
        if !phase.proposal().matches(&self.session) {
            state.status = "The edit changed. Prepare the cutaway again.".into();
            self.cancel_cutaway_transition();
            return;
        }
        state.phase = match phase {
            Phase::Verifying(proposal, job) => match job.receiver.try_recv() {
                Ok(Ok(verified)) => match render_preview(&proposal, proposal.frame) {
                    Ok((render, grant)) => {
                        Some(Phase::Rendering(proposal, verified, render, grant))
                    }
                    Err(error) => {
                        state.status = error;
                        None
                    }
                },
                Err(mpsc::TryRecvError::Empty) => Some(Phase::Verifying(proposal, job)),
                Ok(Err(error)) => {
                    state.status = error;
                    None
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.status = "Cutaway verification worker disconnected.".into();
                    None
                }
            },
            Phase::Rendering(proposal, verified, render, grant) => match render.poll() {
                Ok(Some(rendered)) => {
                    let Some(gpu) = &self.gpu_render_state else {
                        state.status = "Native picture preview is unavailable.".into();
                        return;
                    };
                    let output = rendered.display;
                    let id = gpu.renderer.write().register_native_texture(
                        &gpu.device,
                        output.view(),
                        eframe::wgpu::FilterMode::Linear,
                    );
                    state.status.clear();
                    state.image = Some(NativePreviewTexture { id, output });
                    Some(Phase::Ready(proposal, verified))
                }
                Ok(None) => Some(Phase::Rendering(proposal, verified, render, grant)),
                Err(error) => {
                    state.status = error;
                    None
                }
            },
            ready @ Phase::Ready(..) => Some(ready),
        };
        if matches!(
            state.phase,
            Some(Phase::Rendering(..) | Phase::Verifying(..))
        ) {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    pub(super) fn cutaway_transition_contents(&mut self, ui: &mut egui::Ui) {
        let mut prepare = false;
        let mut apply = false;
        let mut discard = false;
        let state = &mut self.creative_assistant.cutaway_transition;
        let items: Vec<_> = self
            .session
            .document()
            .assets
            .iter()
            .filter(|item| item.kind == "video" && item.path.is_some())
            .collect();
        let heading = if state.from_send {
            "Picture cutaway proposal"
        } else {
            "Picture cutaway at playhead"
        };
        let show_proposal = state.from_send && state.phase.is_some();
        egui::CollapsingHeader::new(heading).default_open(show_proposal).show(ui, |ui| {
            ui.small("Cover a picture join with linked footage while the original audio and captions continue.");
            if let Some(phase) = &state.phase {
                let proposal = phase.proposal();
                ui.label(format!("{} · Picture {:.3}–{:.3}s · Source {:.3}–{:.3}s",
                    proposal.item.name, proposal.start.seconds(), proposal.end.seconds(),
                    proposal.source_in.seconds(), proposal.source_out.seconds()));
                match phase {
                    Phase::Ready(..) => {
                        if let Some(image) = &state.image {
                            let width = ui.available_width().clamp(1., 400.);
                            let height = width * image.output.height() as f32 / image.output.width() as f32;
                            ui.image((image.id, egui::vec2(width, height)));
                        }
                        ui.horizontal(|ui| {
                            apply = ui.button("Apply editable cutaway").clicked();
                            discard = ui.button("Discard").clicked();
                        });
                    }
                    _ => {
                        ui.spinner();
                        discard = ui.button("Cancel preparation").clicked();
                    }
                }
            } else {
                let selected = items.iter().find(|item| Some(&item.id) == state.item.as_ref()).copied();
                egui::ComboBox::from_id_salt("cutaway_source")
                    .selected_text(selected.map_or("Choose linked video", |item| item.name.as_str()))
                    .show_ui(ui, |ui| {
                        for item in &items {
                            let label = format!("{} · {}", item.name, item.id);
                            ui.selectable_value(&mut state.item, Some(item.id.clone()), label);
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label("Source start (ms)");
                    ui.add(egui::DragValue::new(&mut state.source_start_ms).range(0..=86_400_000));
                });
                ui.horizontal(|ui| {
                    ui.label("Frames each side");
                    ui.add(egui::DragValue::new(state.frames_per_side.get_or_insert(6)).range(1..=48));
                });
                prepare = ui.add_enabled(state.item.as_ref().is_some_and(|id| items.iter().any(|item| &item.id == id)),
                    egui::Button::new("Prepare picture cutaway")).clicked();
            }
            if !state.status.is_empty() {
                ui.small(&state.status);
            }
        });
        if discard {
            self.cancel_cutaway_transition();
            self.creative_assistant.cutaway_transition.status.clear();
        }
        if prepare && self.flush_fields() {
            let state = &mut self.creative_assistant.cutaway_transition;
            let item = self
                .session
                .document()
                .assets
                .iter()
                .find(|item| Some(&item.id) == state.item.as_ref())
                .cloned();
            let result = item
                .ok_or("Choose a linked video first.".to_owned())
                .and_then(|item| {
                    stage(
                        &self.session,
                        self.frame,
                        state.frames_per_side.unwrap_or(6),
                        item,
                        state.source_start_ms,
                    )
                });
            match result {
                Ok(proposal) => {
                    self.begin_cutaway_proposal(proposal, false);
                    ui.ctx().request_repaint();
                }
                Err(error) => state.status = error,
            }
        }
        if apply && self.flush_fields() {
            let result = self.apply_cutaway_transition();
            self.cancel_cutaway_transition();
            self.creative_assistant.cutaway_transition.status = match result {
                Ok(()) => "Editable picture cutaway added · Undo available.".into(),
                Err(error) => error,
            };
        }
    }

    fn apply_cutaway_transition(&mut self) -> Result<(), String> {
        if !self.flush_fields() {
            return Err("Finish the current field edit first.".into());
        }
        let Some(Phase::Ready(proposal, verified)) =
            &self.creative_assistant.cutaway_transition.phase
        else {
            return Err("Prepare the cutaway preview before applying it.".into());
        };
        if !proposal.matches(&self.session) {
            return Err("The edit changed. Prepare the cutaway again.".into());
        }
        let item = self
            .session
            .document()
            .assets
            .iter()
            .find(|item| item.id == proposal.item.id)
            .ok_or("The linked cutaway was removed.")?;
        verified.recheck(item)?;
        let i = self.creative_assistant.selected;
        let updated_approval = if self.creative_assistant.cutaway_transition.from_send {
            let [Command::ReplaceDocument { document }] = std::slice::from_ref(&proposal.command)
            else {
                return Err("The verified cutaway proposal is invalid.".into());
            };
            let bookmark = self.creative_assistant.contexts[i]
                .bookmark
                .as_ref()
                .and_then(|bookmark| {
                    bookmark.after_picture_cutaway(self.session.document(), document)
                })
                .ok_or("The approved edit changed. Review it before applying the cutaway.")?;
            let comp = bookmark
                .composition(document)
                .ok_or("The prepared cutaway could not be bound to the approved story.")?;
            let story = bookmark.story.clone().map(|recipe| {
                super::creative_assistant_story::ApprovedStory::from_recipe(comp, recipe)
            });
            Some((bookmark, story))
        } else {
            None
        };
        self.session
            .apply_named(
                proposal.revision,
                std::slice::from_ref(&proposal.command),
                "Add picture cutaway",
            )
            .map_err(|error| error.to_string())?;
        self.edit_started = Some(Instant::now());
        if let Some((bookmark, story)) = updated_approval {
            self.creative_assistant.contexts[i].approved_story = story;
            self.creative_assistant.contexts[i].bookmark = Some(bookmark);
            self.creative_assistant.record(
                i,
                "Applied editable picture cutaway · one Undo available".into(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutaway_keeps_retained_layers_and_audio_routes_and_undo_restores_reference() {
        let mut doc = Document::parse(include_bytes!("../../../examples/two-solids.json")).unwrap();
        for feature in ["project-items.v1", "media-sources.v1", "layer-timing.v1"] {
            editor::feature(&mut doc, feature);
        }
        for id in ["interview", "cutaway"] {
            doc.assets.push(serde_json::from_value(serde_json::json!({
                "id": id, "name": id, "type": "video", "size": [640, 360],
                "colorLinear": [1, 1, 1, 1], "path": format!("/fixtures/{id}.mp4"), "duration": 10.0
            })).unwrap());
        }
        let item = doc.assets.last().unwrap().clone();
        let comp = doc.composition_mut();
        comp.fps = Time::new(24, 1).unwrap();
        let time = |seconds| Time::new(seconds, 1).unwrap();
        comp.duration = time(4);
        for (layer, (start, end)) in comp.layers.iter_mut().zip([(0, 2), (2, 4)]) {
            layer.source = Some("interview".into());
            layer.timing = Some(LayerTiming {
                start: time(start),
                in_point: time(start),
                out_point: time(end),
            });
        }
        let routes = serde_json::json!({comp.id.clone(): comp.layer_order.clone()});
        doc.extensions
            .insert("org.aetherflow.audio-routing.v1".into(), routes.clone());

        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = Session::new(doc.clone()).unwrap();
        assert!(stage(&studio.session, 24, 6, item, 1000).is_err());
        let recipe = super::super::creative_assistant::ApprovedStoryRecipe {
            plan: serde_json::from_value(serde_json::json!({
                "version":1,"transcriptFingerprint":"","goal":"fixture","audience":"",
                "targetMs":4000,"outputs":["cut"],"selects":[],"titleCountsInTarget":null,"graphics":[]
            })).unwrap(),
            cues: vec![], caption: None, source_id: "interview".into(), source_ids: vec![],
            duration_policy: Default::default(), transcript: None,
            face_lanes: Default::default(), graphic_caption_bottom: None,
        };
        let bookmark = super::super::creative_assistant::ApprovedArtifact::new(
            &doc,
            &doc.composition().id,
            Some(recipe),
        )
        .unwrap();
        studio
            .creative_assistant
            .contexts
            .resize_with(1, Default::default);
        studio.creative_assistant.contexts[0].bookmark = Some(bookmark.clone());
        studio.project_selection = "cutaway".into();
        studio.frame = 24;
        studio.bind_cutaway_send();
        studio.project_selection = "interview".into();
        let brief = "Cover the picture join at 0:02.000 with the selected clip, keeping the dialogue and captions.";
        studio.creative_assistant.scope_brief = brief.into();
        studio.creative_assistant.plan_origin =
            Some((studio.session.session_id(), studio.session.revision()));
        let order = aetherflow_headless::agents::work_order::parse_scoped(
            serde_json::json!({"kind":"story","goal":"Cover the picture join","audience":"",
                "directives":[{"output":"pictureCutaway","scope":"requested","clauseId":0},
                              {"output":"reuseReference","scope":"requested","clauseId":0}]}),
            brief,
            &["interview".into()],
            true,
        )
        .unwrap();
        studio.accept_work_order(order).unwrap();
        let Some(Phase::Verifying(proposal, _)) =
            studio.creative_assistant.cutaway_transition.phase.take()
        else {
            panic!("Scoped Send must prepare a native cutaway proposal");
        };
        let session = &mut studio.session;
        assert_eq!(session.document(), &doc);
        assert_eq!(proposal.item.id, "cutaway");
        assert_eq!(proposal.source_out, Time::new(1, 2).unwrap());
        session
            .apply_named(
                proposal.revision,
                &[proposal.command],
                "Add picture cutaway",
            )
            .unwrap();
        let updated = bookmark
            .after_picture_cutaway(&doc, session.document())
            .unwrap();
        assert!(updated.composition(session.document()).is_some());
        let after = session.document();
        assert_eq!(after.composition().duration, doc.composition().duration);
        assert_eq!(&after.composition().layers[..2], &doc.composition().layers);
        assert_eq!(after.extensions["org.aetherflow.audio-routing.v1"], routes);
        let overlay = &after.composition().layers[2];
        assert_eq!(
            overlay.timing.as_ref().unwrap().in_point,
            Time::new(7, 4).unwrap()
        );
        assert_eq!(
            after.extensions[PICTURE_ONLY][overlay.source.as_deref().unwrap()],
            true
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(session.document(), &doc);
        assert!(updated.composition(session.document()).is_some());
    }
}
