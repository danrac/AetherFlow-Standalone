//! Artist-approved local narration and an undoable insert into a locked cut.
use super::*;
use aetherflow_headless::{
    agents::{
        editorial_roles::WritingRequest,
        story_plan::{Compiled, Plan},
    },
    captions::{self, Cue},
    document::{LayerTiming, Time},
    narration_runtime::{Prepared, Rendered, Runtime},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

pub(super) struct Context {
    pub composition: String,
    pub plan: Plan,
    pub compiled: Compiled,
}

struct Pending {
    result: mpsc::Receiver<Result<(Rendered, Vec<Cue>), String>>,
    stop: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct State {
    origin: Option<(u64, u64, String)>,
    runtime: Option<Runtime>,
    discovery: Option<mpsc::Receiver<Result<Runtime, String>>>,
    voice: usize,
    draft_text: Option<String>,
    prepared: Option<Prepared>,
    running: Option<Pending>,
    output: Option<(Rendered, Vec<Cue>)>,
    status: String,
}
impl State {
    pub(super) fn cancel(&mut self) {
        *self = Self::default();
    }
}

fn add_gap(time: Time, at: Time, skip: Time) -> Result<Time, String> {
    if time.compare(at).is_lt() {
        Ok(time)
    } else {
        aetherflow_headless::evaluate::add_time(time, skip).map_err(|e| e.to_string())
    }
}

fn ripple_caption(cue: &mut Cue, anchor_ms: u64, gap_ms: u64) -> Result<(), String> {
    if cue.start_ms < anchor_ms && cue.end_ms > anchor_ms {
        return Err("A caption crosses the narration insertion point.".into());
    }
    if cue.start_ms >= anchor_ms {
        cue.start_ms = cue
            .start_ms
            .checked_add(gap_ms)
            .ok_or("Caption time overflow")?;
        cue.end_ms = cue
            .end_ms
            .checked_add(gap_ms)
            .ok_or("Caption time overflow")?;
    }
    Ok(())
}

pub(super) fn check_insertion_point(
    document: &Document,
    composition: &str,
    insert_at_ms: u64,
) -> Result<Time, String> {
    let at = Time::new(
        i64::try_from(insert_at_ms).map_err(|error| error.to_string())?,
        1000,
    )
    .map_err(|error| error.to_string())?;
    if aetherflow_headless::workflows::timeline_bridges(document)?
        .bridges
        .iter()
        .any(|bridge| bridge.target_composition == composition)
    {
        return Err("Detach graph-driven timeline inputs before inserting narration.".into());
    }
    let sequence_fades = document.extensions.get("org.aetherflow.audio-fades.v1");
    let target = document
        .compositions
        .iter()
        .find(|comp| comp.id == composition)
        .ok_or("The approved story composition is missing")?;
    if at.num <= 0 || !at.compare(target.duration).is_lt() {
        return Err("Narration must start between retained clips.".into());
    }
    for layer in &target.layers {
        let Some(timing) = &layer.timing else {
            return Err(
                "An untimed layer prevents a safe narration ripple. Review the approved cut."
                    .into(),
            );
        };
        if timing.in_point.compare(at).is_lt() && timing.out_point.compare(at).is_gt() {
            return Err(
                "A layer crosses this insertion point. Choose a clean edit boundary.".into(),
            );
        }
        if !timing.in_point.compare(at).is_lt()
            && sequence_fades
                .and_then(|fades| fades.get(&layer.id))
                .is_some()
        {
            return Err("Review the absolute audio fades before moving this clip.".into());
        }
    }
    Ok(at)
}

/// Work only against the exact approved Studio revision. This creates a visible
/// picture gap as disclosed by the Apply control, leaving a place for B-roll.
fn insert(
    document: &Document,
    composition: &str,
    rendered: &Rendered,
    path: &std::path::Path,
    narration_cues: &[Cue],
) -> Result<Document, String> {
    let mut candidate = document.clone();
    candidate.active_composition = Some(composition.into());
    let at = check_insertion_point(document, composition, rendered.insert_at_ms)?;
    // A whole-millisecond gap covers the measured PCM duration without rounding any
    // existing source or keyframe time. At most one millisecond remains silent.
    let gap = Time::new(
        i64::try_from(rendered.duration_ms).map_err(|e| e.to_string())?,
        1000,
    )
    .map_err(|e| e.to_string())?;
    let end = aetherflow_headless::evaluate::add_time(at, gap).map_err(|e| e.to_string())?;
    let target = candidate
        .compositions
        .iter_mut()
        .find(|comp| comp.id == composition)
        .ok_or("The approved story composition is missing")?;
    for layer in &mut target.layers {
        let timing = layer
            .timing
            .as_mut()
            .ok_or("Missing checked layer timing")?;
        if !timing.in_point.compare(at).is_lt() {
            timing.start = aetherflow_headless::evaluate::add_time(timing.start, gap)
                .map_err(|e| e.to_string())?;
            timing.in_point = add_gap(timing.in_point, at, gap)?;
            timing.out_point = add_gap(timing.out_point, at, gap)?;
            for track in &mut layer.tracks {
                for key in &mut track.keys {
                    key.time = aetherflow_headless::evaluate::add_time(key.time, gap)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    target.duration =
        aetherflow_headless::evaluate::add_time(target.duration, gap).map_err(|e| e.to_string())?;
    let source = format!("narration-{}", uuid::Uuid::new_v4().simple());
    candidate.assets.push(
        serde_json::from_value(serde_json::json!({
            "id":source, "name":"New local narration", "type":"audio",
            "size":[1,1], "colorLinear":[1,1,1,1], "path":path,
            "duration": rendered.sample_frames as f64 / f64::from(rendered.sample_rate_hz)
        }))
        .map_err(|e| e.to_string())?,
    );
    editor::feature(&mut candidate, "project-items.v1");
    editor::feature(&mut candidate, "media-sources.v1");
    let (
        layer,
        Command::ReplaceDocument {
            document: mut candidate,
        },
    ) = editor::instance(&candidate, &source).map_err(|e| e.to_string())?
    else {
        return Err("Native narration layer could not be prepared".into());
    };
    let narration = candidate
        .composition_mut()
        .layers
        .iter_mut()
        .find(|value| value.id == layer)
        .ok_or("Native narration layer is missing")?;
    narration.name = "New local narration".into();
    narration.timing = Some(LayerTiming {
        start: at,
        in_point: at,
        out_point: end,
    });
    let mut track = captions::read(&candidate)?;
    if !track.published.is_empty()
        || !track.versions.is_empty()
        || track.graph_owner.is_some()
        || track.graph_published.is_some()
    {
        return Err(
            "Review the published captions, active caption graph or versions before inserting narration.".into(),
        );
    }
    for cue in &mut track.cues {
        ripple_caption(cue, rendered.insert_at_ms, rendered.duration_ms)?;
    }
    for cue in narration_cues {
        let mut cue = cue.clone();
        cue.start_ms = cue
            .start_ms
            .checked_add(rendered.insert_at_ms)
            .ok_or("Caption time overflow")?;
        cue.end_ms = cue
            .end_ms
            .checked_add(rendered.insert_at_ms)
            .ok_or("Caption time overflow")?;
        track.cues.push(cue);
    }
    track.cues.sort_by_key(|cue| cue.start_ms);
    captions::store(&mut candidate, &track)?;
    let mut markers = aetherflow_headless::markers::read(&candidate);
    let mut moved_markers = false;
    for marker in &mut markers {
        if marker.composition == composition
            && marker.layer.is_none()
            && !marker.time.compare(at).is_lt()
        {
            marker.time = add_gap(marker.time, at, gap)?;
            moved_markers = true;
        }
    }
    if moved_markers {
        aetherflow_headless::markers::store(&mut candidate, &markers)
            .map_err(|error| error.to_string())?;
    }
    candidate.validate().map_err(|e| e.to_string())?;
    Ok(candidate)
}

fn transcribe(rendered: &Rendered, cancelled: &AtomicBool) -> Result<Vec<Cue>, String> {
    let folder = std::env::temp_dir()
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(format!("afs-narration-cues-{}", uuid::Uuid::new_v4()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let owned = Scratch(folder);
    let path = owned.0.join("narration.wav");
    rendered.write_new(&path)?;
    let duration_ms =
        rendered.sample_frames.saturating_mul(1000) / u64::from(rendered.sample_rate_hz);
    let request = serde_json::json!({
        "version": 1, "operation": "transcribe", "path": path, "source_item": "narration",
        "start_ms": 0, "end_ms": duration_ms, "destination_ms": 0,
    });
    let mut job = aetherflow_headless::language::Job::start(&request)?;
    let limit = std::time::Instant::now() + Duration::from_secs(90);
    loop {
        if cancelled.load(Ordering::Acquire) || std::time::Instant::now() >= limit {
            return Err("Narration transcription cancelled or timed out.".into());
        }
        if let Some(event) = job.poll() {
            if let Some(error) = event["error"].as_str() {
                return Err(error.into());
            }
            if let Some(result) = event.get("result") {
                let result: aetherflow_headless::language::ResultData =
                    serde_json::from_value(result.clone()).map_err(|e| e.to_string())?;
                result.validate()?;
                let cues = result
                    .cues
                    .into_iter()
                    .filter_map(|mut cue| {
                        cue.end_ms = cue.end_ms.min(duration_ms);
                        cue.id = format!("narration-{}", uuid::Uuid::new_v4());
                        (cue.start_ms < cue.end_ms).then_some(cue)
                    })
                    .collect::<Vec<_>>();
                if cues.is_empty() {
                    return Err("The local speech runtime found no usable narration cues.".into());
                }
                return Ok(cues);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

impl Studio {
    pub(super) fn narration_insert_controls(&mut self, ui: &mut egui::Ui, mut context: Context) {
        let origin = (
            self.session.session_id(),
            self.session.revision(),
            context.composition.clone(),
        );
        let state = &mut self.creative_assistant.narration;
        if state.origin.as_ref() != Some(&origin) {
            state.cancel();
            state.origin = Some(origin.clone());
        }
        if let Some(job) = state.running.as_ref() {
            match job.result.try_recv() {
                Ok(result) => {
                    state.running.take();
                    match result {
                        Ok(output) => {
                            state.output = Some(output);
                            state.status =
                                "Measured narration is ready for timeline placement.".into();
                        }
                        Err(error) => state.status = error,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.running.take();
                    state.status = "Local narration ended without a result.".into();
                }
            }
        }
        if let Some(discovery) = &state.discovery {
            match discovery.try_recv() {
                Ok(result) => {
                    state.discovery = None;
                    match result {
                        Ok(runtime) => {
                            state.runtime = Some(runtime);
                            state.status.clear();
                        }
                        Err(error) => state.status = error,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.discovery = None;
                    state.status = "Voice discovery ended without a result.".into();
                }
            }
        }
        let mut apply = false;
        let request = WritingRequest {
            requested_original_copy: true,
            requested_story_beats: context
                .plan
                .writing
                .as_ref()
                .is_some_and(|draft| !draft.beats.is_empty()),
        };
        egui::CollapsingHeader::new("New narration draft")
            .default_open(true)
            .show(ui, |ui| {
            ui.small("Proposed new audio. The recorded dialogue and captions stay unchanged until Apply.");
            let can_edit = state.prepared.is_none() && state.running.is_none() && state.output.is_none();
            if let Some(narration) = context.plan.writing.as_mut().and_then(|draft| draft.narration.as_mut()) {
                let draft = state.draft_text.get_or_insert_with(|| narration.text.clone());
                ui.add_enabled(can_edit, egui::TextEdit::multiline(draft).char_limit(512).desired_rows(2));
                narration.text.clone_from(draft);
            }
            let valid_draft = match aetherflow_headless::agents::editorial_writing::narration_review(
                &context.plan, &context.compiled, request,
            ) {
                Ok(Some(review)) => {
                    ui.small(format!(
                        "Insert at {:.3}s · estimate {:.3}s · available {:.3}s",
                        review.insert_at_ms as f64 / 1000.,
                        review.estimated_ms as f64 / 1000.,
                        review.available_ms.min(15_000) as f64 / 1000.,
                    ));
                    ui.small(&review.purpose);
                    true
                }
                Ok(None) => false,
                Err(error) => {
                    ui.small(error);
                    false
                }
            };
            if state.runtime.is_none() && state.discovery.is_none()
                && state.prepared.is_none() && state.running.is_none()
                && state.output.is_none() && ui.button("Find enrolled local voices").clicked() {
                let (send, receive) = mpsc::sync_channel(1);
                let ctx = ui.ctx().clone();
                match std::thread::Builder::new().name("narration-discovery".into()).spawn(move || {
                    let _ = send.send(Runtime::discover());
                    ctx.request_repaint();
                }) {
                    Ok(_) => {
                        state.discovery = Some(receive);
                        state.status = "Checking the signed local narration runtime…".into();
                    }
                    Err(error) => state.status = error.to_string(),
                }
            }
            if can_edit {
                if let Some(runtime) = &state.runtime {
                    if let Some(voice) = runtime.voices().get(state.voice) {
                    egui::ComboBox::from_id_salt("local-narration-voice").selected_text(&voice.label)
                        .show_ui(ui, |ui| {
                            for (index, voice) in runtime.voices().iter().enumerate() {
                                use aetherflow_headless::narration_runtime::VoiceKind;
                                let kind = match voice.kind {
                                    VoiceKind::Stock => "stock",
                                    VoiceKind::Consented => "consented",
                                };
                                ui.selectable_value(&mut state.voice, index, format!("{} · {kind}", voice.label));
                            }
                        });
                        if ui.add_enabled(valid_draft, egui::Button::new("Review narration request")).clicked() {
                            let voice_id = &runtime.voices()[state.voice].id;
                            match runtime.prepare(&context.plan, &context.compiled, request, voice_id) {
                                Ok(prepared) => state.prepared = Some(prepared),
                                Err(error) => state.status = error,
                            }
                        }
                    }
                }
            }
            if let Some(prepared) = &state.prepared {
                let review = prepared.review();
                ui.label(&review.text);
                use aetherflow_headless::narration_runtime::VoiceKind;
                let kind = match review.voice.kind {
                    VoiceKind::Stock => "stock",
                    VoiceKind::Consented => "consented",
                };
                ui.small(format!("Voice · {} ({kind}) · insert at {:.3}s · estimate {:.3}s · budget {:.3}s",
                    review.voice.label, review.insert_at_ms as f64 / 1000.,
                    review.estimated_ms as f64 / 1000., review.available_ms.min(15_000) as f64 / 1000.));
                if ui.button("Edit draft or voice").clicked() {
                    state.prepared.take();
                } else if ui.button("Approve local synthesis").clicked() {
                    let approved = state.prepared.take().unwrap().approve();
                    let captions_requested = context.plan.outputs.contains(&aetherflow_headless::agents::story_plan::Output::Captions);
                    let cancel = Arc::new(AtomicBool::new(false));
                    let stop = cancel.clone();
                    let (send, result) = mpsc::sync_channel(1);
                    let ctx = ui.ctx().clone();
                    match std::thread::Builder::new().name("approved-narration".into()).spawn(move || {
                        let output = approved.synthesize(&cancel).and_then(|rendered| {
                            let cues = if captions_requested { transcribe(&rendered, &cancel)? } else { Vec::new() };
                            Ok((rendered, cues))
                        });
                        let _ = send.send(output);
                        ctx.request_repaint();
                    }) {
                        Ok(_) => {
                            state.running = Some(Pending { result, stop });
                            state.status = "Preparing the approved narration locally…".into();
                        }
                        Err(error) => state.status = error.to_string(),
                    }
                }
            }
            if state.running.is_some() && ui.button("Cancel narration").clicked() {
                state.running.take();
                state.status = "Narration cancelled.".into();
            }
            if let Some((rendered, cues)) = &state.output {
                ui.small(format!("{:.3}s of measured audio · {} timed caption cues",
                    rendered.duration_ms as f64 / 1000., cues.len()));
                ui.small("Insertion adds a picture gap for a cutaway, ripples picture and dialogue together, and adds narration cues to the Captions panel.");
                apply = ui.button("Apply editable narration insert").clicked();
                if ui.button("Discard prepared narration").clicked() {
                    state.output.take();
                    state.status = "Prepared narration discarded. The edit is unchanged.".into();
                }
            }
            if !state.status.is_empty() {
                ui.small(&state.status);
            }
        });
        if !apply || !self.flush_fields() {
            return;
        }
        let mut result = (|| -> Result<(), String> {
            if (
                self.session.session_id(),
                self.session.revision(),
                context.composition.clone(),
            ) != origin
                || self.session.document().composition().id != context.composition
            {
                return Err("Project changed. Review the narration again.".into());
            }
            let (rendered, cues) = self
                .creative_assistant
                .narration
                .output
                .as_ref()
                .ok_or("No approved narration synthesis is ready")?;
            let folder = aetherflow_headless::runtime_locations::application_directory()?
                .join("Narration Audio");
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let path = folder
                .canonicalize()
                .map_err(|e| e.to_string())?
                .join(format!("{}.wav", uuid::Uuid::new_v4()));
            let document = insert(
                self.session.document(),
                &context.composition,
                rendered,
                &path,
                cues,
            )?;
            rendered.write_new(&path)?;
            if let Err(error) = self.session.apply_named(
                self.session.revision(),
                &[Command::ReplaceDocument { document }],
                "Insert approved narration and captions",
            ) {
                let _ = std::fs::remove_file(path);
                return Err(error.to_string());
            }
            Ok(())
        })();
        if result.is_ok() {
            self.creative_assistant.narration.cancel();
            self.activate_comp(&context.composition);
            let selected = self.creative_assistant.selected;
            self.creative_assistant.record(
                selected,
                "Applied measured local narration · Undo available".into(),
            );
            self.creative_assistant.controller.message =
                "Editable narration and timed caption cues applied · one Undo available".into();
        } else if let Err(error) = result.as_mut() {
            self.creative_assistant.narration.status = std::mem::take(error);
        }
    }
}
