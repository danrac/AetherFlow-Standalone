//! An optional prelap on a quiet audio join, preserving the reference edit.
use super::*;
use aetherflow_headless::{
    creative::{LayerSetting, AUDIO_MICROFADES_EXTENSION},
    document::{Key, LayerTiming, ProjectItem, Track},
    editorial_media::{verify_quiet_audio_range, VerifiedQuietAudioRange},
};
use std::{
    io::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const OVERLAP_MS: u8 = 12;
const ROUTES: &str = "org.aetherflow.audio-routing.v1";
const PICTURE_ONLY: &str = "org.aetherflow.picture-only.v1";
type Evidence = [VerifiedQuietAudioRange; 2];

#[derive(Default)]
pub(super) struct State {
    phase: Option<Phase>,
    listening: Option<workspace::AudioPlayback>,
    status: String,
}

struct Proposal {
    session: u64,
    revision: u64,
    composition: String,
    reference: Arc<Document>,
    scratch: Arc<Document>,
    commands: Vec<Command>,
    sources: [(ProjectItem, Time, Time); 2],
    cut: Time,
    listen_from: f64,
    listen_to: f64,
}
impl Proposal {
    fn matches(&self, session: &Session) -> bool {
        self.session == session.session_id()
            && self.revision == session.revision()
            && self.composition == session.document().composition().id
    }

    fn recheck(&self, doc: &Document, evidence: &Evidence) -> Result<(), String> {
        for (proof, (source, _, _)) in evidence.iter().zip(&self.sources) {
            let item = doc
                .assets
                .iter()
                .find(|item| item.id == source.id)
                .ok_or("A source was removed. Prepare a new preview.")?;
            proof.recheck(item)?;
        }
        Ok(())
    }
}

struct Worker {
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Evidence, String>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

enum Phase {
    Verifying(Box<Proposal>, Worker),
    Ready(Box<Proposal>, Evidence),
}
impl Phase {
    fn proposal(&self) -> &Proposal {
        match self {
            Self::Verifying(proposal, _) | Self::Ready(proposal, _) => proposal,
        }
    }
}
fn plus(time: Time, amount: Time) -> Result<Time, String> {
    evaluate::add_time(time, amount).map_err(|error| error.to_string())
}
fn minus(time: Time, amount: Time) -> Result<Time, String> {
    evaluate::subtract_time(time, amount).map_err(|error| error.to_string())
}
fn overlaps(timing: Option<&LayerTiming>, start: Time, end: Time) -> bool {
    timing.is_none_or(|timing| {
        timing.in_point.compare(end).is_lt() && start.compare(timing.out_point).is_lt()
    })
}

fn stage(session: &Session, frame: i64) -> Result<Proposal, String> {
    let doc = session.document();
    let comp = doc.composition();
    if comp.layers.iter().any(|layer| layer.solo)
        || doc
            .extensions
            .get(PICTURE_ONLY)
            .and_then(|flags| flags[&comp.id].as_bool())
            == Some(true)
    {
        return Err("Choose an ordinary audio-enabled composition with no soloed layers.".into());
    }
    let route = doc
        .extensions
        .get(ROUTES)
        .map(|value| {
            value
                .as_object()
                .ok_or("The composition has an invalid audio route.")
        })
        .transpose()?
        .and_then(|routes| routes.get(&comp.id))
        .map(|ids| {
            serde_json::from_value::<Vec<String>>(ids.clone())
                .map_err(|_| "The composition has an invalid audio route.")
        })
        .transpose()?;
    let routed =
        |layer: &Layer| layer.visible && route.as_ref().is_none_or(|ids| ids.contains(&layer.id));
    let direct = comp
        .layers
        .iter()
        .filter(|layer| routed(layer))
        .filter_map(|layer| {
            let id = layer.source.as_deref()?;
            doc.assets
                .iter()
                .find(|item| item.id == id && matches!(item.kind.as_str(), "audio" | "video"))
                .map(|item| (layer, item))
        })
        .collect::<Vec<_>>();
    let cursor = evaluate::frame_time(comp, frame).map_err(|error| error.to_string())?;
    let frame_time = evaluate::frame_time(comp, 1).map_err(|error| error.to_string())?;
    let near = |time: Time| (time.seconds() - cursor.seconds()).abs() <= frame_time.seconds() / 2.;
    let outgoing = direct
        .iter()
        .filter_map(|(layer, item)| {
            layer
                .timing
                .as_ref()
                .filter(|time| near(time.out_point))
                .map(|timing| (*layer, *item, timing))
        })
        .collect::<Vec<_>>();
    let incoming = direct
        .iter()
        .filter_map(|(layer, item)| {
            layer
                .timing
                .as_ref()
                .filter(|time| near(time.in_point))
                .map(|timing| (*layer, *item, timing))
        })
        .collect::<Vec<_>>();
    let ([(left, left_source, left_timing)], [(right, right_source, right_timing)]) =
        (outgoing.as_slice(), incoming.as_slice())
    else {
        return Err(
            "Place the playhead on a join with one outgoing and one incoming linked audio clip."
                .into(),
        );
    };
    let cut = right_timing.in_point;
    if !left_timing.out_point.compare(cut).is_eq() || left.id == right.id {
        return Err("The linked audio clips must meet at an exact cut.".into());
    }
    let len = Time::new(i64::from(OVERLAP_MS), 1000).map_err(|error| error.to_string())?;
    let prelap = minus(cut, len)?;
    if !prelap.compare(left_timing.in_point).is_gt() || !cut.compare(right_timing.out_point).is_lt()
    {
        return Err("The retained clips are too short to review this join.".into());
    }
    let prior_audio = doc
        .extensions
        .get(AUDIO_MICROFADES_EXTENSION)
        .map(|value| {
            value
                .as_object()
                .ok_or("The native audio fades are invalid.")
        })
        .transpose()?;
    let fade = |id: &str| {
        prior_audio
            .and_then(|values| values.get(id))
            .map(|value| {
                serde_json::from_value::<[u8; 2]>(value.clone())
                    .map_err(|_| "The native audio fades are invalid.")
            })
            .transpose()
            .map(|fade| fade.unwrap_or_default())
    };
    let [outgoing_fade_in, outgoing_fade_out] = fade(&left.id)?;
    let [incoming_fade_in, _] = fade(&right.id)?;
    if ![0, OVERLAP_MS].contains(&outgoing_fade_out) || incoming_fade_in != 0 {
        return Err("This join already has different audio fades. Keep them or remove them before preparing an overlap.".into());
    }
    for layer in [left, right] {
        if layer.opacity <= 0.
            || layer.tracks.iter().any(|track| track.property == "opacity")
            || layer.expressions.contains_key("opacity")
            || !layer.modifiers.is_empty()
            || doc
                .extensions
                .get("org.aetherflow.audio-fades.v1")
                .is_some_and(|fades| fades.get(&layer.id).is_some())
        {
            return Err("This join requires steady clip volume without overlapping authored fades or expressions.".into());
        }
    }
    let audition = 0.75;
    let listen_from = (cut.seconds() - audition).max(left_timing.in_point.seconds());
    let listen_to = (cut.seconds() + audition)
        .min(right_timing.out_point.seconds())
        .min(comp.duration.seconds());
    // Additional audible layers in the overlap prevent an isolated quiet-edge review.
    if direct.iter().any(|(layer, _)| {
        layer.id != left.id && layer.id != right.id && overlaps(layer.timing.as_ref(), prelap, cut)
    }) || comp
        .layers
        .iter()
        .filter(|layer| routed(layer))
        .any(|layer| {
            layer.source.as_deref().is_some_and(|source| {
                doc.compositions.iter().any(|child| child.id == source)
                    && doc
                        .extensions
                        .get(PICTURE_ONLY)
                        .and_then(|flags| flags[source].as_bool())
                        != Some(true)
            }) && overlaps(layer.timing.as_ref(), prelap, cut)
        })
    {
        return Err("Other routed audio overlaps the cut. Keep the reference join or review it on an isolated track.".into());
    }
    let captions = aetherflow_headless::captions::read(doc)?;
    if captions.cues.iter().any(|cue| {
        (cue.start_ms as f64) / 1000. < cut.seconds()
            && prelap.seconds() < (cue.end_ms as f64) / 1000.
    }) || comp.layers.iter().any(|layer| {
        layer.visible
            && layer.name.starts_with("Caption · ")
            && overlaps(layer.timing.as_ref(), prelap, cut)
    }) {
        return Err(
            "A caption covers the outgoing edge. The original join was kept to protect dialogue."
                .into(),
        );
    }
    let outgoing_start = minus(prelap, left_timing.start)?;
    let outgoing_end = minus(cut, left_timing.start)?;
    let handle_end = minus(cut, right_timing.start)?;
    let handle_start = minus(handle_end, len)?;
    if outgoing_start.num < 0
        || handle_start.num < 0
        || (left_source.path == right_source.path && outgoing_end.compare(handle_end).is_eq())
    {
        return Err("The join has no useful, separate incoming audio handle.".into());
    }
    let mut draft = doc.clone();
    let source = if right_source.kind == "audio" {
        right_source.id.clone()
    } else {
        let mut alias = (*right_source).clone();
        alias.id = format!("audio-handle-{}", uuid::Uuid::new_v4().simple());
        alias.name = "Incoming source audio".into();
        alias.kind = "audio".into();
        alias.size = [1., 1.];
        alias.shape = None;
        alias.path_geometry = None;
        alias.primitive = None;
        let id = alias.id.clone();
        draft.assets.push(alias);
        editor::feature(&mut draft, "project-items.v1");
        id
    };
    // instance gives the existing layer/source semantics, including audio-only
    // rendering. Its native result is staged and committed with the gain ramp.
    let (
        handle,
        Command::ReplaceDocument {
            document: mut draft,
        },
    ) = editor::instance(&draft, &source).map_err(|error| error.to_string())?
    else {
        return Err("Could not stage the native editable handle layer.".into());
    };
    let layer = draft
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == handle)
        .ok_or("The incoming handle layer is missing.")?;
    layer.name = "Audio overlap · Incoming handle".into();
    layer.opacity = right.opacity;
    layer.timing = Some(LayerTiming {
        start: right_timing.start,
        in_point: prelap,
        out_point: cut,
    });
    layer.tracks.push(Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: prelap,
                tangents: None,
                value: serde_json::json!(0.),
            },
            Key {
                time: cut,
                tangents: None,
                value: serde_json::json!(right.opacity),
            },
        ],
    });
    if let Some(mut route) = route {
        route.push(handle);
        draft.extensions.get_mut(ROUTES).unwrap()[&comp.id] = serde_json::json!(route);
    }
    let mut commands = vec![Command::ReplaceDocument { document: draft }];
    if outgoing_fade_out != OVERLAP_MS {
        commands.push(Command::CreativeLayer {
            composition: comp.id.clone(),
            layer: left.id.clone(),
            setting: LayerSetting::AudioMicrofade {
                fade_in_ms: outgoing_fade_in,
                fade_out_ms: OVERLAP_MS,
            },
        });
    }
    let mut scratch = Session::new(doc.clone()).map_err(|error| error.to_string())?;
    scratch
        .apply(scratch.revision(), &commands)
        .map_err(|error| error.to_string())?;
    Ok(Proposal {
        session: session.session_id(),
        revision: session.revision(),
        composition: comp.id.clone(),
        reference: session.shared_document(),
        scratch: scratch.shared_document(),
        commands,
        sources: [
            ((*left_source).clone(), outgoing_start, outgoing_end),
            ((*right_source).clone(), handle_start, handle_end),
        ],
        cut,
        listen_from,
        listen_to,
    })
}

fn start_verification(proposal: &Proposal) -> Result<Worker, String> {
    let [left, right] = proposal.sources.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = stop.clone();
    let (send, result) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("audio-handle-verification".into())
        .spawn(move || {
            let verifications = (|| {
                let left = verify_quiet_audio_range(&left.0, left.1, left.2, &cancel)?;
                let right = verify_quiet_audio_range(&right.0, right.1, right.2, &cancel)?;
                Ok([left, right])
            })();
            let _ = send.send(verifications);
        })
        .map_err(|error| error.to_string())?;
    Ok(Worker { stop, result })
}

fn audition(document: &Document, begin: f64, end: f64) -> Result<workspace::AudioPlayback, String> {
    let helper = movie::helper().ok_or("The native audio preview runtime is unavailable.")?;
    let file =
        std::env::temp_dir().join(format!("afs-audio-overlap-{}.json", uuid::Uuid::new_v4()));
    let bytes = document.serialize().map_err(|error| error.to_string())?;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(&file).map_err(|error| error.to_string())?;
    let launch = output.write_all(&bytes).and_then(|()| {
        std::process::Command::new(helper)
            .arg("play")
            .arg(&file)
            .args([begin.to_string(), end.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    });
    match launch {
        Ok(child) => Ok(workspace::AudioPlayback { child, file }),
        Err(error) => {
            let _ = std::fs::remove_file(file);
            Err(error.to_string())
        }
    }
}

impl Studio {
    pub(super) fn cancel_audio_overlap(&mut self) {
        self.creative_assistant.audio_overlap.phase = None;
        self.creative_assistant.audio_overlap.listening = None;
    }

    pub(super) fn poll_audio_overlap(&mut self, ctx: &egui::Context) {
        let state = &mut self.creative_assistant.audio_overlap;
        if state
            .phase
            .as_ref()
            .is_some_and(|phase| !phase.proposal().matches(&self.session))
        {
            state.phase = None;
            state.listening = None;
            state.status = "The reference edit changed. Prepare the overlap again.".into();
            return;
        }
        if let Some(player) = &mut state.listening {
            match player.child.try_wait() {
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(40)),
                Ok(Some(status)) => {
                    state.listening = None;
                    if !status.success() {
                        state.status = "The native audio preview could not play the join.".into();
                    }
                }
                Err(error) => {
                    state.listening = None;
                    state.status = error.to_string();
                }
            }
        }
        let (proposal, worker) = match state.phase.take() {
            Some(Phase::Verifying(proposal, worker)) => (proposal, worker),
            other => {
                state.phase = other;
                return;
            }
        };
        match worker.result.try_recv() {
            Ok(Ok(evidence)) => {
                state.status =
                    "Both source ranges were measured quiet. Listen to the reference and overlap."
                        .into();
                state.phase = Some(Phase::Ready(proposal, evidence));
            }
            Ok(Err(error)) => state.status = error,
            Err(mpsc::TryRecvError::Disconnected) => {
                state.status = "Native quiet-edge verification stopped.".into()
            }
            Err(mpsc::TryRecvError::Empty) => {
                state.phase = Some(Phase::Verifying(proposal, worker));
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }
    }

    pub(super) fn audio_overlap_contents(&mut self, ui: &mut egui::Ui) {
        let state = &mut self.creative_assistant.audio_overlap;
        let mut play = None;
        let mut prepare = false;
        let mut discard = false;
        let mut apply = false;
        ui.collapsing("Audio overlap at playhead", |ui| {
            ui.small("Blend a 12 ms incoming handle over the quiet outgoing edge. Picture and dialogue selections stay fixed.");
            match &state.phase {
                None => prepare = ui.button("Check handles and prepare A/B").clicked(),
                Some(Phase::Verifying(..)) => {
                    ui.spinner();
                    discard = ui.button("Cancel preparation").clicked();
                }
                Some(Phase::Ready(proposal, evidence)) => {
                    ui.label(format!("Join at {:.3}s · outgoing peak {:.4} · handle peak {:.4}",
                        proposal.cut.seconds(), evidence[0].peak(), evidence[1].peak()));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Play A · Reference").clicked() { play = Some(false); }
                        if ui.button("Play B · Overlap").clicked() { play = Some(true); }
                        if state.listening.is_some() && ui.button("Stop").clicked() { state.listening = None; }
                    });
                    ui.horizontal(|ui| {
                        apply = ui.button("Apply editable overlap").clicked();
                        discard = ui.button("Discard").clicked();
                    });
                }
            }
            if !state.status.is_empty() { ui.small(&state.status); }
        });
        if discard {
            self.cancel_audio_overlap();
            return;
        }
        if prepare && self.flush_fields() {
            match stage(&self.session, self.frame).and_then(|proposal| {
                let worker = start_verification(&proposal)?;
                Ok(Phase::Verifying(Box::new(proposal), worker))
            }) {
                Ok(phase) => {
                    self.creative_assistant.audio_overlap.phase = Some(phase);
                    self.creative_assistant.audio_overlap.status =
                        "Checking source handles and quiet-edge evidence…".into();
                    ui.ctx().request_repaint();
                }
                Err(error) => self.creative_assistant.audio_overlap.status = error,
            }
        }
        if let Some(proposed) = play {
            self.playing = false;
            self.audio = None;
            self.audio_key = None;
            let state = &mut self.creative_assistant.audio_overlap;
            state.listening = None;
            if let Some(Phase::Ready(proposal, evidence)) = &state.phase {
                match proposal
                    .recheck(self.session.document(), evidence)
                    .and_then(|()| {
                        let document = if proposed {
                            &proposal.scratch
                        } else {
                            &proposal.reference
                        };
                        audition(document, proposal.listen_from, proposal.listen_to)
                    }) {
                    Ok(playback) => {
                        state.listening = Some(playback);
                        ui.ctx().request_repaint();
                    }
                    Err(error) => state.status = error,
                }
            }
        }
        if apply && self.flush_fields() {
            let state = &mut self.creative_assistant.audio_overlap;
            state.listening = None;
            if let Some(Phase::Ready(proposal, evidence)) = state.phase.take() {
                let result = if proposal.matches(&self.session) {
                    proposal
                        .recheck(self.session.document(), &evidence)
                        .and_then(|()| {
                            self.session
                                .apply_named(
                                    proposal.revision,
                                    &proposal.commands,
                                    "Apply quiet audio overlap",
                                )
                                .map(|_| ())
                                .map_err(|error| error.to_string())
                        })
                } else {
                    Err("The reference edit changed. Prepare the overlap again.".into())
                };
                state.status = match result {
                    Ok(()) => {
                        self.edit_started = Some(Instant::now());
                        "Editable audio overlap applied · one Undo available.".into()
                    }
                    Err(error) => error,
                };
            }
        }
    }
}
