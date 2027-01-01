//! Single new-composition journal. Studio owns the Host pump and explicit approval.
//! Caption layers stay editable. Captions panel metadata is a separate operation.
use super::{
    design_proposals::{RenderJob, Rendered},
    editorial_handoff, editorial_roles, story_caption_timing, story_captions, story_graphics,
    story_plan::{Output, Plan, Transcript},
};
use crate::{
    capabilities::{
        dispatch::{Grant, Invocation},
        live::{Client, Host, Reply, Response},
    },
    captions::{Cue, Layout},
    creative::{Operation, Resources, TextStyle},
    document::Time,
    session::Session,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{File, Metadata},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

pub struct Input<'a> {
    pub plan: &'a Plan,
    pub transcript: &'a Transcript,
    pub requested: &'a BTreeSet<Output>,
    pub manual: &'a BTreeMap<String, String>,
    pub namespace: &'a str,
    pub fps: Time,
    pub typography: &'a TextStyle,
    pub layout: &'a Layout,
    pub resources: Resources,
}

/// Trusted choices for a later pass over an already locked editorial cut.
#[derive(Default)]
pub struct PostPreparation {
    pub finish: bool,
    pub review_transitions: bool,
    pub approved_fades: BTreeMap<String, [u8; 2]>,
    pub locked_cues: Option<Vec<Cue>>,
    pub sample_faces: bool,
    pub face_lanes: BTreeMap<String, [u32; 2]>,
    pub graphic_caption_bottom: Option<u32>,
    pub protected_picture: Option<Value>,
}

/// Identify an approved story's picture, timing, audio edits and non-caption
/// graphics independently of the IDs allocated to an editable revision.
pub fn protected_picture_state(
    doc: &crate::document::Document,
    composition: &str,
) -> Result<Value, String> {
    let scene = doc
        .compositions
        .iter()
        .find(|scene| scene.id == composition)
        .ok_or("The protected story composition is missing.")?;
    let namespace = composition
        .strip_suffix("-story")
        .ok_or("Invalid story composition binding.")?;
    let prefix = format!("{namespace}-");
    let mut layers = Vec::new();
    for id in &scene.layer_order {
        let slot = id
            .strip_prefix(&prefix)
            .ok_or("The protected story has an unrecognized layer.")?;
        if slot.starts_with("caption-") {
            continue;
        }
        let mut layer = scene
            .layers
            .iter()
            .find(|layer| &layer.id == id)
            .ok_or("The protected story layer is missing.")?
            .clone();
        layer.id = slot.into();
        let source = layer.source.as_deref();
        let asset = doc
            .assets
            .iter()
            .find(|item| Some(item.id.as_str()) == source);
        let mut text = source.and_then(|id| crate::text::source(doc, id));
        let mut material = asset.cloned();
        // Studio materializes legacy inline solids as project items on Open.
        // Compare their rendered source fields, irrespective of the storage form.
        if let Some(item) = material.as_ref().filter(|item| {
            slot.starts_with("g-")
                && item.kind == "solid"
                && item.path.is_none()
                && item.path_geometry.is_none()
                && item.primitive.is_none()
        }) {
            layer.size = item.size;
            layer.color_linear = item.color_linear;
            layer.shape = item.shape.clone();
            layer.source = None;
            material = None;
        }
        if let Some(style) = text.as_mut() {
            style.source = None;
            layer.source = None;
            if let Some(item) = material.as_mut() {
                item.id.clear();
                item.path = None;
            }
        }
        let fade = doc
            .extensions
            .get(crate::creative::AUDIO_MICROFADES_EXTENSION)
            .and_then(|entry| entry.get(id));
        layers.push(json!({"layer":layer,"media":material,"text":text,"fade":fade}));
    }
    Ok(
        json!({"canvas":[scene.width,scene.height],"fps":scene.fps,"duration":scene.duration,"layers":layers}),
    )
}

/// The transcript can establish punctuation evidence, but cannot establish
/// what preceded the start of an imported clip.
fn story_boundary_warnings(
    transcript: &Transcript,
    cuts: &[super::story_plan::Cut],
) -> Vec<String> {
    let Ok(view) = transcript.planning_view() else {
        return Vec::new();
    };
    let Some(segments) = view["segments"].as_array() else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    if let Some(first) = cuts.first() {
        let start = segments.iter().find(|segment| {
            segment["sourceId"].as_str() == Some(first.source_id.as_str())
                && segment["startMs"].as_u64() == Some(first.source_start_ms)
        });
        if start.is_none_or(|segment| segment["startBoundary"] != "sentence") {
            warnings.push("Listen to the opening: the transcript does not confirm a complete sentence start at this cut.".into());
        }
    }
    if let Some(last) = cuts.last() {
        let ending = segments.iter().find(|segment| {
            segment["sourceId"].as_str() == Some(last.source_id.as_str())
                && segment["endMs"].as_u64() == Some(last.source_end_ms)
        });
        if ending.is_none_or(|segment| segment["endsSentence"] != true) {
            warnings.push("Listen to the ending: the transcript does not confirm a complete sentence at this cut.".into());
        }
    }
    warnings
}

struct Worker<T> {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<T, String>>,
}
impl<T: Send + 'static> Worker<T> {
    fn spawn(
        work: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
    ) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(work(&token));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { cancel, rx })
    }
    fn poll(&self) -> Result<Option<T>, String> {
        match self.rx.try_recv() {
            Ok(v) => v.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(_) => Err("Story preparation worker disconnected".into()),
        }
    }
}
impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn same_source(a: &Metadata, b: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (a.dev(), a.ino(), a.ctime(), a.ctime_nsec())
            != (b.dev(), b.ino(), b.ctime(), b.ctime_nsec())
        {
            return false;
        }
    }
    a.is_file()
        && b.is_file()
        && a.len() == b.len()
        && a.modified().is_ok()
        && a.modified().ok() == b.modified().ok()
}

/// An actual sample in [start,end). Reject subframe-only cues instead of
/// manufacturing a visible duration or moving a cut off its audio timestamp.
pub(super) fn sample(start: u64, end: u64, fps: Time) -> Result<i64, String> {
    let fps = fps.validated().map_err(|e| e.to_string())?;
    if fps.num <= 0 || start >= end {
        return Err("Invalid story interval or timebase".into());
    }
    let ceil = |ms: u64| {
        let d = i128::from(fps.den) * 1000;
        (i128::from(ms) * i128::from(fps.num) + d - 1) / d
    };
    let first = ceil(start);
    let stop = ceil(end);
    if first >= stop {
        return Err(format!(
            "No frame sample in {start}–{end} ms at this frame rate"
        ));
    }
    i64::try_from(first + (stop - first) / 2).map_err(|e| e.to_string())
}

fn translation(
    [left, top, right, bottom]: [f64; 4],
    [x, y, w, h]: [f64; 4],
) -> Result<[f64; 2], String> {
    if ![left, top, right, bottom, x, y, w, h]
        .iter()
        .all(|x| x.is_finite())
        || w <= 0.
        || h <= 0.
        || w > right - left + 1e-6
        || h > bottom - top + 1e-6
    {
        return Err("Caption ink cannot fit the safe area. Revise wrapping or the caption split before preview.".into());
    }
    Ok([left + (right - left - w) / 2. - x, bottom - h - y])
}
struct Prepared {
    transitions: Vec<super::story_finish::TransitionFinding>,
    face_lanes: BTreeMap<String, [u32; 2]>,
    operations: Vec<Operation>,
    cues: Vec<Cue>,
    captions: Vec<Caption>,
    placements: Vec<story_graphics::Placement>,
    warnings: Vec<String>,
}
struct Caption {
    start: u64,
    end: u64,
    id: String,
    initial: [f64; 2],
    frame: i64,
    safe: [f64; 4],
}
enum Stage {
    Source(Worker<Prepared>, Value),
    Write(Reply),
    Inspect(Reply),
    Preview(Reply),
    Rendering(RenderJob),
    Ready(Rendered),
}
struct Pending {
    transitions: Vec<super::story_finish::TransitionFinding>,
    audio_only: bool,
    origin: (u64, u64),
    media: Vec<(PathBuf, Metadata)>,
    client: Client,
    composition: String,
    preview: u64,
    frame: i64,
    batches: VecDeque<Vec<Operation>>,
    captions: Vec<Caption>,
    fitted_cues: Option<Vec<Cue>>,
    face_lanes: BTreeMap<String, [u32; 2]>,
    graphic_caption_bottom: u32,
    protected_picture: Option<Value>,
    index: usize,
    positioned: bool,
    positions: Vec<Operation>,
    placements: Vec<story_graphics::Placement>,
    graphic_previews: Vec<(String, Rendered)>,
    warnings: Vec<String>,
    stage: Stage,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.client.cancel();
    }
}
struct ReviewMovie(PathBuf);
impl Drop for ReviewMovie {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub struct Proposal {
    active: Option<Pending>,
    movie_job: Option<Worker<ReviewMovie>>,
    movie: Option<ReviewMovie>,
    pub movie_error: Option<String>,
    pub message: String,
    pub warnings: Vec<String>,
    pub cues: Vec<Cue>,
}

impl Proposal {
    pub fn pending(&self) -> bool {
        self.active.is_some()
    }
    pub fn busy(&self) -> bool {
        self.pending() && !self.ready()
    }
    pub fn ready(&self) -> bool {
        self.rendered().is_some()
    }
    pub fn rendered(&self) -> Option<&Rendered> {
        match &self.active.as_ref()?.stage {
            Stage::Ready(r) => Some(r),
            _ => None,
        }
    }
    pub fn transition_findings(&self) -> &[super::story_finish::TransitionFinding] {
        self.active
            .as_ref()
            .map_or(&[], |pending| pending.transitions.as_slice())
    }
    pub fn face_lanes(&self) -> Option<&BTreeMap<String, [u32; 2]>> {
        Some(&self.active.as_ref()?.face_lanes)
    }
    pub fn graphic_caption_bottom(&self) -> Option<u32> {
        Some(self.active.as_ref()?.graphic_caption_bottom)
    }
    pub fn graphic_previews(&self) -> &[(String, Rendered)] {
        self.active
            .as_ref()
            .filter(|_| self.ready())
            .map_or(&[], |p| p.graphic_previews.as_slice())
    }
    pub fn request_review_movie(&mut self, host: &Host, session: &Session) -> Result<(), String> {
        let pending = self
            .active
            .as_ref()
            .filter(|_| self.ready())
            .ok_or("The cut preview is not ready")?;
        pending.current(session)?;
        if self.movie_job.is_some() || self.movie.is_some() {
            return Ok(());
        }
        let request = host
            .owner_preview(
                session,
                pending.client.id(),
                pending.preview,
                &pending.composition,
            )
            .map_err(|error| error.to_string())?;
        self.movie_error = None;
        self.movie_job = Some(Worker::spawn(move |cancel| {
            let root =
                std::env::temp_dir().join(format!("afs-story-review-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&root).map_err(|error| error.to_string())?;
            let movie = ReviewMovie(root);
            request
                .story_movie(&movie.0.join("Rough cut.mp4"), cancel)
                .map_err(|error| error.to_string())?;
            Ok(movie)
        })?);
        Ok(())
    }
    pub fn review_movie_busy(&self) -> bool {
        self.movie_job.is_some()
    }
    pub fn review_movie(&self) -> Option<PathBuf> {
        self.movie
            .as_ref()
            .map(|movie| movie.0.join("Rough cut.mp4"))
    }
    pub fn cancel_review_movie(&mut self) {
        self.movie_job = None;
        self.movie = None;
        self.movie_error = None;
    }
    fn poll_review_movie(&mut self) {
        let Some(job) = &self.movie_job else {
            return;
        };
        match job.poll() {
            Ok(None) => {}
            Ok(Some(movie)) => {
                self.movie_job = None;
                self.movie = Some(movie);
            }
            Err(error) => {
                self.movie_job = None;
                self.movie_error = Some(error);
            }
        }
    }
    pub fn cancel(&mut self, host: &mut Host) {
        self.cancel_review_movie();
        if let Some(old) = self.active.take() {
            host.disconnect(old.client.id());
        }
        self.cues.clear();
        self.warnings.clear();
        self.message = "Story preview discarded.".into();
    }
    pub fn begin(
        &mut self,
        host: &mut Host,
        session: &Session,
        input: Input<'_>,
    ) -> Result<(), String> {
        self.begin_with_post(host, session, input, PostPreparation::default())
    }

    pub fn begin_with_post(
        &mut self,
        host: &mut Host,
        session: &Session,
        input: Input<'_>,
        post: PostPreparation,
    ) -> Result<(), String> {
        self.cancel(host);
        let result = self.prepare(host, session, input, post);
        if let Err(error) = &result {
            self.message = error.clone();
        }
        result
    }
    fn prepare(
        &mut self,
        host: &mut Host,
        session: &Session,
        input: Input<'_>,
        post: PostPreparation,
    ) -> Result<(), String> {
        let Input {
            plan,
            transcript,
            requested,
            manual,
            namespace,
            fps,
            typography,
            layout,
            mut resources,
        } = input;
        let mut cut = plan.compile(transcript, requested, &BTreeMap::new(), namespace)?;
        let derived = story_caption_timing::derive(plan, &cut, transcript, manual, 8, 4000)?;
        let cues_locked = post.locked_cues.is_some();
        cut.captions = if let Some(locked) = post.locked_cues {
            if locked
                .iter()
                .flat_map(|c| c.text.split_whitespace())
                .ne(derived.cues.iter().flat_map(|c| c.text.split_whitespace()))
                || locked.iter().any(|cue| {
                    !cut.cuts.iter().any(|span| {
                        cue.start_ms >= span.timeline_start_ms && cue.end_ms <= span.timeline_end_ms
                    })
                })
            {
                return Err(
                    "Post-processing cannot change locked caption copy or cross source cuts".into(),
                );
            }
            locked
        } else {
            derived.cues
        };
        editorial_roles::validate(plan, &cut)?;
        let briefs = editorial_handoff::prepare(plan, &cut).map_err(|e| e.to_string())?;
        let retained = cut
            .cuts
            .iter()
            .map(|c| c.source_id.clone())
            .collect::<BTreeSet<_>>();
        let doc = session.document();
        let mut by_id = BTreeMap::new();
        let mut paths = BTreeMap::new();
        let mut media = Vec::new();
        let mut verification = Vec::new();
        let mut video_canvas = None;
        for binding in transcript.bindings() {
            let source = doc
                .assets
                .iter()
                .find(|asset| {
                    asset.id == binding.source_id
                        && matches!(asset.kind.as_str(), "video" | "audio")
                })
                .ok_or("A transcribed clip is missing from this project")?;
            let path = PathBuf::from(source.path.as_ref().ok_or("Relink the transcribed media")?);
            if !path.is_absolute() {
                return Err("Resolve the project media path before preparation".into());
            }
            let stamp = std::fs::metadata(&path).map_err(|error| error.to_string())?;
            if !stamp.is_file()
                || stamp.len() == 0
                || source.kind == "video"
                    && source
                        .size
                        .iter()
                        .any(|n| !n.is_finite() || n.fract() != 0. || !(1.0..=16384.).contains(n))
            {
                return Err("Invalid media file or dimensions".into());
            }
            if source.kind == "video" {
                video_canvas.get_or_insert(source.size.map(|value| value as u32));
            }
            let file = File::open(&path).map_err(|error| error.to_string())?;
            if !same_source(&stamp, &file.metadata().map_err(|error| error.to_string())?) {
                return Err("Source changed while opening the media".into());
            }
            verification.push((
                file,
                stamp.len(),
                binding.source_fingerprint.to_ascii_lowercase(),
            ));
            paths.insert(source.id.clone(), path.clone());
            media.push((path, stamp));
            by_id.insert(source.id.clone(), source);
        }
        let audio_only = retained.iter().all(|id| by_id[id].kind == "audio");
        let canvas = video_canvas.unwrap_or_else(|| {
            let comp = doc.composition();
            [comp.width, comp.height]
        });
        let mut operations = Vec::new();
        for operation in cut.operations {
            if let Operation::Instance {
                source, id, name, ..
            } = operation
            {
                let asset = by_id
                    .get(&source)
                    .ok_or("Compiled select has no bound source")?;
                let (scale, position) = if asset.kind == "video" {
                    let width = f64::from(canvas[0]);
                    let height = f64::from(canvas[1]);
                    let fit = (width / asset.size[0]).min(height / asset.size[1]);
                    (
                        fit,
                        [
                            (width - asset.size[0] * fit) / 2.,
                            (height - asset.size[1] * fit) / 2.,
                        ],
                    )
                } else {
                    (1., [0., 0.])
                };
                operations.push(Operation::Instance {
                    source,
                    id: id.clone(),
                    name,
                    position,
                });
                if scale != 1. {
                    operations.push(Operation::Property {
                        layer: id,
                        property: "scale".into(),
                        value: json!([scale, scale]),
                    });
                }
            } else {
                operations.push(operation);
            }
        }
        let duration = Time::new(cut.actual_ms as i64, 1000).map_err(|e| e.to_string())?;
        let caption_safe_bottom = (f64::from(canvas[1]) * (1. - layout.vertical_margin)
            - 1.25 * typography.size * f64::from(layout.max_lines))
        .floor()
        .clamp(0., f64::from(canvas[1])) as u32;
        let graphic_caption_bottom = post.graphic_caption_bottom.unwrap_or(caption_safe_bottom);
        let protected_picture = post.protected_picture.clone();
        let graphics = story_graphics::bind(briefs, cut.graphics, namespace, canvas, &resources)?;
        let base_commands = 1
            + operations.len()
            + graphics.iter().map(|g| g.commands).sum::<usize>()
            + if post.finish {
                cut.cuts.len()
            } else {
                post.approved_fades.len()
            };
        let capacity = (128usize.saturating_sub(base_commands) / 3).min(64);
        let allow_split = !cues_locked && manual.is_empty() && !cut.captions.is_empty();
        let commands = base_commands
            + 3 * if allow_split {
                capacity
            } else {
                cut.captions.len()
            };
        if base_commands + 3 * cut.captions.len() > 128 {
            return Err("Caption and graphic layers exceed the 128-command story journal. Reduce selects, graphic layers or cue count.".into());
        }
        let frames = cut
            .cuts
            .iter()
            .map(|c| sample(c.timeline_start_ms, c.timeline_end_ms, fps))
            .collect::<Result<Vec<_>, _>>()?;
        let frame = *frames.first().ok_or("Missing story sample")?;
        let composition = format!("{namespace}-story");
        let label = if audio_only {
            "Audio-only story edit"
        } else {
            "Story cut"
        };
        let create = json!({"id":composition,"name":label,"width":canvas[0],"height":canvas[1],"fps":fps,"duration":duration});
        resources.fonts.retain(|id, _| {
            (!cut.captions.is_empty() && id == &typography.font_id)
                || graphics.iter().any(|g| g.fonts.contains(id))
        });
        resources.references.clear();
        if !cut.captions.is_empty() && !resources.fonts.contains_key(&typography.font_id) {
            return Err("The selected caption font is unavailable".into());
        }
        let measurement_resources = resources.clone();
        let layout = layout.clone();
        let cues = cut.captions.clone();
        let typography = typography.clone();
        let namespace = namespace.to_owned();
        let timed_words = derived.timed_words;
        let mut grant = Grant::read_only(session, &[]).map_err(|e| e.to_string())?;
        grant
            .allow_asset_sources(session, &retained.into_iter().collect::<Vec<_>>())
            .map_err(|e| e.to_string())?;
        grant
            .allow_creative(session, &[], resources, true)
            .map_err(|e| e.to_string())?;
        grant
            .allow_scoped_command_budget(session, commands)
            .map_err(|e| e.to_string())?;
        let video_sources = by_id
            .values()
            .filter(|source| source.kind == "video")
            .map(|source| (source.id.clone(), source.size))
            .collect::<BTreeMap<_, _>>();
        let audio_cuts = cut.cuts;
        let boundary_warnings = story_boundary_warnings(transcript, &audio_cuts);
        let verify = Worker::spawn(move |cancel| {
            use std::io::Read;
            for (file, len, hash) in verification {
                crate::model_library::verify_reader_digest(&mut file.take(len),len,&hash,cancel)
                    .map_err(|_|"Media bytes no longer match the source transcript. Transcribe the current media.".to_owned())?;
            }
            let (layers, cues) = story_captions::fit(
                &cues,
                &timed_words,
                story_captions::Fit {
                    canvas,
                    duration,
                    fps,
                    typography: &typography,
                    layout: &layout,
                    namespace: &namespace,
                    resources: &measurement_resources,
                    capacity,
                    allow_split,
                },
                cancel,
            )?;
            let mut captions = Vec::new();
            for (pair, cue) in layers.operations.chunks_exact(2).zip(&cues) {
                let Operation::Text { id, position, .. } = &pair[0] else {
                    return Err("Expected editable caption text".into());
                };
                captions.push(Caption {
                    start: cue.start_ms,
                    end: cue.end_ms,
                    id: id.clone(),
                    initial: *position,
                    frame: sample(cue.start_ms, cue.end_ms, fps)?,
                    safe: layers.safe_rect.ok_or("Missing caption safe area")?,
                });
            }
            let mut warnings = layers.warnings;
            warnings.extend(boundary_warnings);
            let mut transitions = Vec::new();
            if post.finish {
                let finishing =
                    super::story_finish::finish(&paths, &audio_cuts, &namespace, cancel)?;
                operations.extend(finishing.operations);
                warnings.extend(finishing.notes);
                if post.review_transitions {
                    transitions = finishing.findings;
                }
            } else {
                if post.review_transitions {
                    transitions = super::story_finish::review(&paths, &audio_cuts, cancel)?;
                }
                for cut in &audio_cuts {
                    if let Some(&[fade_in_ms, fade_out_ms]) = post.approved_fades.get(&cut.id) {
                        operations.push(Operation::AudioMicrofade {
                            layer: format!("{namespace}-{}", cut.id),
                            fade_in_ms,
                            fade_out_ms,
                        });
                    }
                }
            }
            let mut placements = vec![];
            let mut face_lanes = post.face_lanes;
            for graphic in graphics {
                let mut lane = face_lanes.get(&graphic.id).copied();
                if post.sample_faces {
                    if let Some((source, start, end)) = graphic.speaker_span.as_ref() {
                        if let Some(size) = video_sources.get(source) {
                            let width = f64::from(canvas[0]);
                            let fit = (width / size[0]).min(f64::from(canvas[1]) / size[1]);
                            let padding = (width - size[0] * fit) / 2.;
                            let path = paths.get(source).ok_or("Speaker source missing")?;
                            match story_graphics::face_lane(path, (*start, *end), size[0] as u32) {
                                Ok(Some(measured)) => {
                                    let measured = [(padding + f64::from(measured[0]) * fit).floor() as u32,
                                        (padding + f64::from(measured[1]) * fit).ceil() as u32];
                                    lane = Some(measured);
                                    face_lanes.insert(graphic.id.clone(), measured);
                                    warnings.push(format!("{}: native face clearance sampled over the speaker interval.",graphic.id));
                                }
                                Ok(None) => warnings.push(format!("{}: no face was detected in sampled frames. Inspect the label visually.", graphic.id)),
                                Err(error) => return Err(format!("{}: face clearance unavailable. {error}", graphic.id)),
                            }
                        }
                    }
                }
                placements.push(graphic.compile(
                    &measurement_resources,
                    (fps, graphic_caption_bottom, lane),
                    cancel,
                    &mut operations,
                    &mut warnings,
                )?);
            }
            operations.extend(layers.operations);
            Ok(Prepared {
                transitions,
                face_lanes,
                operations,
                cues,
                captions,
                placements,
                warnings,
            })
        })?;
        let client = host.connect(session, grant).map_err(|e| e.to_string())?;
        self.active = Some(Pending {
            audio_only,
            origin: (session.session_id(), session.revision()),
            media,
            client,
            composition,
            preview: 0,
            frame,
            batches: VecDeque::new(),
            captions: vec![],
            fitted_cues: None,
            face_lanes: BTreeMap::new(),
            graphic_caption_bottom,
            protected_picture,
            transitions: Vec::new(),
            index: 0,
            positioned: false,
            positions: vec![],
            placements: vec![],
            graphic_previews: vec![],
            warnings: vec![],
            stage: Stage::Source(verify, create),
        });
        self.message = "Checking media against the source transcript…".into();
        self.cues = cut.captions;
        self.warnings.clear();
        if !derived.unapplied_manual_ids.is_empty() {
            self.warnings.push(format!(
                "{} manual corrections no longer match retained speech.",
                derived.unapplied_manual_ids.len()
            ));
        }
        Ok(())
    }

    /// Call after Studio pumps its existing Host.
    pub fn poll(&mut self, host: &mut Host, session: &Session) {
        self.poll_review_movie();
        let Some(p) = &mut self.active else {
            return;
        };
        match p.advance(host, session) {
            Ok(()) => {
                if let Some(cues) = p.fitted_cues.take() {
                    self.cues = cues;
                }
                self.warnings.append(&mut p.warnings);
                self.message = match p.stage {
                    Stage::Source(..) => "Verifying media and measuring caption wraps…",
                    Stage::Write(_) => "Preparing a new composition in preview…",
                    Stage::Inspect(_) => "Measuring editable caption outlines…",
                    Stage::Preview(_) | Stage::Rendering(_) => "Rendering the story preview…",
                    Stage::Ready(_) if !p.placements.is_empty()=>"Story and timed graphic previews ready. Review each before applying the complete edit.",
                    Stage::Ready(_) if p.audio_only => "Audio-only editable sequence ready. Preview shows the canvas without source picture.",
                    Stage::Ready(_) => {
                        "Story frame ready. Apply to create the editable cut in one undo step."
                    }
                }
                .into()
            }
            Err(error) => {
                self.cancel(host);
                self.message = error;
            }
        }
    }
    pub fn apply(&mut self, host: &mut Host, session: &mut Session) -> Result<String, String> {
        let p = self.active.as_ref().ok_or("No pending story")?;
        if !self.ready() {
            return Err("Review the rendered story before applying".into());
        }
        let result = p.current(session).and_then(|_| {
            if !host.pending_is_current(session, p.client.id(), p.preview) {
                return Err("Story preview expired".into());
            }
            host.approve(
                session,
                p.client.id(),
                p.preview,
                "Creative Assistant: story edit",
            )
            .map(|_| p.composition.clone())
            .map_err(|e| e.to_string())
        });
        self.cancel(host);
        self.message = match &result {
            Ok(_) => "Applied story as one undoable edit.".into(),
            Err(e) => e.clone(),
        };
        result
    }
}

impl Pending {
    fn current(&self, session: &Session) -> Result<(), String> {
        if self.origin != (session.session_id(), session.revision())
            || self.media.iter().any(|(path, stamp)| {
                !std::fs::metadata(path).is_ok_and(|current| same_source(stamp, &current))
            })
        {
            return Err(
                "Project, revision or media changed. Prepare a fresh story preview.".into(),
            );
        }
        Ok(())
    }
    fn invocation(&self, capability: &str, arguments: Value) -> Invocation {
        Invocation {
            version: 1,
            session_id: self.origin.0,
            expected_revision: self.origin.1,
            capability: capability.into(),
            arguments,
        }
    }
    fn advance(&mut self, host: &Host, session: &Session) -> Result<(), String> {
        self.current(session)?;
        if self.preview != 0
            && !matches!(self.stage, Stage::Write(_))
            && !host.pending_is_current(session, self.client.id(), self.preview)
        {
            return Err("Story journal expired".into());
        }
        let reply = match &self.stage {
            Stage::Ready(_) => return Ok(()),
            Stage::Source(job, create) => {
                if let Some(prepared) = job.poll()? {
                    self.placements = prepared.placements;
                    self.warnings = prepared.warnings;
                    self.fitted_cues = Some(prepared.cues);
                    self.face_lanes = prepared.face_lanes;
                    self.transitions = prepared.transitions;
                    self.captions = prepared.captions;
                    if let Some(caption) = self.captions.first() {
                        self.frame = caption.frame;
                    }
                    self.batches = prepared
                        .operations
                        .chunks(32)
                        .map(|chunk| chunk.to_vec())
                        .collect();
                    let invoke = self.invocation("composition.create", create.clone());
                    self.stage =
                        Stage::Write(self.client.invoke(invoke).map_err(|e| e.to_string())?);
                }
                return Ok(());
            }
            Stage::Rendering(job) => {
                if let Some(rendered) = job.poll()? {
                    if let Some(slot) = self.placements.get(self.graphic_previews.len()) {
                        self.graphic_previews.push((slot.id.clone(), rendered));
                        self.stage = self.next_preview()?;
                    } else {
                        self.stage = Stage::Ready(rendered);
                    }
                }
                return Ok(());
            }
            Stage::Write(r) | Stage::Inspect(r) | Stage::Preview(r) => match r.try_recv() {
                Ok(v) => v.map_err(|e| e.to_string())?,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(_) => return Err("Story host disconnected".into()),
            },
        };
        match (&self.stage, reply) {
            (Stage::Write(_), Response::Prepared(v)) => {
                self.preview = v["previewId"].as_u64().ok_or("Missing story journal")?;
                if !host.pending_is_current(session, self.client.id(), self.preview) {
                    return Err("Story journal changed".into());
                }
            }
            (Stage::Inspect(_), Response::Inspected(v)) => {
                let c = &self.captions[self.index];
                if v["previewId"] != self.preview
                    || v["layerId"] != c.id
                    || v["compositionId"] != self.composition
                    || v["frame"] != c.frame
                    || v["boundsFormat"] != "xywh"
                {
                    return Err("Unexpected caption measurement identity".into());
                }
                let bounds = serde_json::from_value(v["compositionInkBounds"].clone())
                    .map_err(|e| e.to_string())?;
                let delta = translation(c.safe, bounds)?;
                let [x, y, w, h] = bounds;
                for graphic in &self.placements {
                    graphic.check_caption(c.start, c.end, [x + delta[0], y + delta[1], w, h])?;
                }
                if delta.iter().any(|d| d.abs() > 1e-5) {
                    if self.positioned {
                        return Err(
                            "Native caption placement differs from measured safe bounds".into()
                        );
                    }
                    self.positions.push(Operation::Property {
                        layer: c.id.clone(),
                        property: "position".into(),
                        value: json!([c.initial[0] + delta[0], c.initial[1] + delta[1]]),
                    });
                }
                self.index += 1;
                if self.index == self.captions.len() && !self.positions.is_empty() {
                    self.batches
                        .extend(self.positions.chunks(32).map(|chunk| chunk.to_vec()));
                    self.positions.clear();
                    self.index = 0;
                    self.positioned = true;
                }
            }
            (Stage::Preview(_), Response::Preview(request)) => {
                if let Some(expected) = &self.protected_picture {
                    let actual = request.story_picture_state()?;
                    if &actual != expected {
                        let detail = expected["layers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .zip(actual["layers"].as_array().unwrap())
                            .find(|(left, right)| left != right)
                            .map(|(before, after)| {
                                let section = before
                                    .as_object()
                                    .unwrap()
                                    .iter()
                                    .find(|(key, value)| &after[*key] != *value)
                                    .map(|(key, _)| key.as_str())
                                    .unwrap_or("layer");
                                let property = if section == "layer" {
                                    before[section]
                                        .as_object()
                                        .unwrap()
                                        .iter()
                                        .find(|(key, value)| &after[section][*key] != *value)
                                        .map(|(key, _)| key.as_str())
                                        .unwrap_or(section)
                                } else {
                                    section
                                };
                                format!(" ({}, {property})", before["layer"]["name"])
                            })
                            .unwrap_or_default();
                        return Err(format!("The restyle would change the approved picture, audio or graphics{detail}. The existing cut was preserved."));
                    }
                }
                self.stage = Stage::Rendering(RenderJob::spawn(request));
                return Ok(());
            }
            _ => return Err("Unexpected story preparation response".into()),
        }
        self.stage = if let Some(operations) = self.batches.pop_front() {
            let invoke = self.invocation(
                "creative.edit",
                json!({"compositionId":self.composition,"operation":Operation::Batch{operations}}),
            );
            Stage::Write(
                self.client
                    .extend(self.preview, invoke)
                    .map_err(|e| e.to_string())?,
            )
        } else if let Some(c) = self.captions.get(self.index) {
            let invoke = self.invocation(
                "text.bounds",
                json!({"compositionId":self.composition,"layerId":c.id,"frame":c.frame}),
            );
            Stage::Inspect(
                self.client
                    .extend(self.preview, invoke)
                    .map_err(|e| e.to_string())?,
            )
        } else {
            self.next_preview()?
        };
        Ok(())
    }
    fn next_preview(&self) -> Result<Stage, String> {
        let frame = self
            .placements
            .get(self.graphic_previews.len())
            .map_or(self.frame, |slot| slot.frame);
        Ok(Stage::Preview(
            self.client
                .preview(self.preview, self.composition.clone(), frame, 1)
                .map_err(|e| e.to_string())?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_respects_rational_fps_and_exclusive_out() {
        let fps = Time::new(30000, 1001).unwrap();
        assert!(sample(1, 33, fps).is_err());
        assert_eq!(sample(33, 34, fps).unwrap(), 1);
        assert!(sample(1000, 1001, fps).is_err());
        assert_eq!(sample(1001, 1002, fps).unwrap(), 30);
    }
    #[test]
    fn measured_ink_is_centered_above_bottom_margin_without_scaling() {
        let safe = [50., 20., 590., 320.];
        assert_eq!(
            translation(safe, [12., 18., 400., 62.]).unwrap(),
            [108., 240.]
        );
        assert_eq!(
            translation(safe, [120., 258., 400., 62.]).unwrap(),
            [0., 0.]
        );
        assert!(translation(safe, [0., 0., 541., 62.]).is_err());
        assert!(translation(safe, [0., 0., 400., 301.]).is_err());
        assert!(translation(safe, [0., 0., 0., 0.]).is_err());
    }

    /// Byte fixture only. Stop before decoding or asking for a GPU frame.
    #[test]
    fn two_native_batches_cancel_and_source_replacement_revoke_the_pending_journal() {
        check_source(false, 17);
    }
    #[test]
    fn audio_uses_current_canvas_and_scoped_65_command_journal() {
        check_source(true, 32);
    }
    fn check_source(audio: bool, count: u64) {
        use crate::{
            editor,
            language::{ResultData, Word},
        };
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("story-check-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join(if audio { "source.wav" } else { "source.mp4" });
        let bytes = b"synthetic source identity, no decoder";
        std::fs::write(&path, bytes).unwrap();
        let mut doc = editor::blank();
        for feature in [
            "project-items.v1",
            "media-sources.v1",
            "composition-instances.v1",
            "layer-timing.v1",
        ] {
            editor::feature(&mut doc, feature);
        }
        doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: Some(count as f64),
            id: "clip".into(),
            name: "Synthetic clip".into(),
            kind: if audio { "audio" } else { "video" }.into(),
            size: if audio { [1., 1.] } else { [640., 360.] },
            color_linear: [1.; 4],
        });
        let mut session = Session::new(doc.clone()).unwrap();
        let mut host = Host::default();
        let source = Transcript::from_results(
            "clip".into(),
            crate::creative_knowledge::content_sha256(bytes),
            count * 1000,
            &[ResultData {
                cues: vec![Cue {
                    id: "cue".into(),
                    start_ms: 0,
                    end_ms: count * 1000,
                    text: "Synthetic words".into(),
                }],
                words: (0..count)
                    .map(|i| Word {
                        text: format!("word{i}"),
                        start_ms: i * 1000,
                        end_ms: i * 1000 + 900,
                    })
                    .collect(),
                language: "en".into(),
                model: "fixture".into(),
            }],
        )
        .unwrap();
        let plan = Plan {
            writing: None,
            version: 1,
            transcript_fingerprint: source.fingerprint.clone(),
            goal: "Reverse order".into(),
            audience: "Editors".into(),
            target_ms: count * 1000,
            outputs: BTreeSet::from([Output::Cut]),
            selects: source
                .words
                .iter()
                .rev()
                .enumerate()
                .map(|(i, w)| super::super::story_plan::Select {
                    id: format!("s{i}"),
                    first_word: w.id.clone(),
                    last_word: w.id.clone(),
                })
                .collect(),
            title_counts_in_target: None,
            graphics: vec![],
        };
        let mut story = Proposal::default();
        for replace in [false, true] {
            story
                .begin(
                    &mut host,
                    &session,
                    Input {
                        plan: &plan,
                        transcript: &source,
                        requested: &plan.outputs,
                        manual: &BTreeMap::new(),
                        namespace: "check",
                        fps: Time::new(30, 1).unwrap(),
                        typography: &serde_json::from_value(
                            json!({"fontId":"unused","content":"","size":20}),
                        )
                        .unwrap(),
                        layout: &Layout::default(),
                        resources: Resources::new(&root, BTreeMap::new()).unwrap(),
                    },
                )
                .unwrap();
            let Some(Stage::Source(_, create)) = story.active.as_ref().map(|p| &p.stage) else {
                panic!("Expected source verification")
            };
            let canvas = if audio {
                [doc.composition().width, doc.composition().height]
            } else {
                [640, 360]
            };
            assert_eq!(create["width"], canvas[0]);
            assert_eq!(create["height"], canvas[1]);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                host.poll(&session);
                story.poll(&mut host, &session);
                assert!(
                    story.pending() && std::time::Instant::now() < deadline,
                    "{}",
                    story.message
                );
                if matches!(story.active.as_ref().unwrap().stage, Stage::Preview(_)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let client = story.active.as_ref().unwrap().client.id();
            assert!(host.pending_summary(&session, client).is_some());
            assert!(story.apply(&mut host, &mut session).is_err());
            if replace {
                std::fs::write(&path, b"replacement").unwrap();
                story.poll(&mut host, &session);
                assert!(story.message.contains("media changed"));
            } else {
                story.cancel(&mut host);
            }
            host.poll(&session);
            assert!(!story.pending());
            assert!(host.pending_summary(&session, client).is_none());
            assert_eq!(session.document(), &doc);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
