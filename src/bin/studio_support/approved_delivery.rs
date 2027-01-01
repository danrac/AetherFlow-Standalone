use super::*;
use aetherflow_headless::{
    agents::{story_captions, story_plan},
    editorial_media::{self, FinalOutput},
    session::Snapshot,
};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct State {
    folder: Option<PathBuf>,
    name: Option<String>,
    master: bool,
    sidecar: bool,
    codec: Option<movie::Codec>,
    review: Option<Review>,
    error: Option<String>,
}

type Revision = (u64, u64);

enum Review {
    Checking {
        origin: Revision,
        cancel: Arc<AtomicBool>,
        result: mpsc::Receiver<Result<QueuedRender, String>>,
    },
    Ready {
        origin: Revision,
        job: Box<QueuedRender>,
    },
}

impl Review {
    fn origin(&self) -> Revision {
        match self {
            Self::Checking { origin, .. } | Self::Ready { origin, .. } => *origin,
        }
    }
}

impl Drop for Review {
    fn drop(&mut self) {
        if let Self::Checking { cancel, .. } = self {
            cancel.store(true, Ordering::Release);
        }
    }
}

pub(crate) struct Locked {
    saved: storage::SaveTarget,
    output: FinalOutput,
    srt: Option<String>,
}

fn require_unused(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot check delivery destination: {error}")),
        Ok(_) => Err(format!(
            "Choose a new delivery folder. {} already exists.",
            path.display()
        )),
    }
}

fn destination(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 96
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || "/\\:<>\"|?*".contains(c))
    {
        return Err("Enter one folder name without path separators or reserved characters.".into());
    }
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("Choose an existing delivery parent folder: {error}"))?;
    if !parent.is_dir() {
        return Err("Choose an existing delivery parent folder.".into());
    }
    let output = parent.join(name);
    require_unused(&output)?;
    Ok(output)
}

fn publish_package(
    stage: &Path,
    movie: &Path,
    path: &Path,
    srt: Option<&str>,
    revalidate: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if !movie
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
    {
        return Err("The staged movie is missing or empty.".into());
    }
    if let Some(srt) = srt {
        storage::atomic_write_new(&stage.join("Captions.srt"), srt.as_bytes())
            .map_err(|error| error.to_string())?;
    }
    revalidate()?;
    storage::publish_new_output(stage, path).map_err(|error| error.to_string())
}

fn kind(master: bool) -> &'static str {
    if master {
        "Original-quality master"
    } else {
        "Proxy review"
    }
}

fn movie_name(master: bool, codec: movie::Codec) -> String {
    format!(
        "{}.{}",
        if master { "Master" } else { "Review" },
        codec.extension()
    )
}

impl Locked {
    fn revalidate(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or("The reviewed delivery folder is missing its parent.")?;
        if parent.canonicalize().map_err(|error| error.to_string())? != parent {
            return Err(
                "The reviewed delivery parent folder has moved. Review a new destination.".into(),
            );
        }
        self.saved
            .verify_saved()
            .map_err(|error| error.to_string())?;
        self.output.revalidate_sources()?;
        require_unused(path)
    }

    pub(super) fn describe(&self, ui: &mut egui::Ui, job: &QueuedRender) {
        let composition = job.document.composition();
        ui.label(format!(
            "{} · {} · saved revision {}",
            kind(job.conform_originals),
            composition.name,
            job.revision
        ));
        ui.small(format!(
            "{} × {} · {:.3} fps · {} frames · {}",
            composition.width,
            composition.height,
            composition.fps.seconds(),
            job.last + 1,
            job.codec.label()
        ));
        ui.small(format!("Folder · {}", job.path.display()));
        ui.small(movie_name(job.conform_originals, job.codec));
        if aetherflow_headless::provenance::get(&job.document).is_some(){
            ui.small("Project link on · includes saved local path; XML may use adjacent sidecar if the codec strips metadata.");
        }
        if self.srt.is_some() {
            ui.small(
                "Captions.srt · same full timeline · visible text layers also appear in the movie",
            );
        }
        if job.conform_originals {
            ui.small(format!(
                "{} verified original substitutions. Unmarked footage is used as linked.",
                self.output.substitutions().len()
            ));
        } else {
            ui.small("Uses linked picture and sound as edited, including any proxies.");
        }
    }

    pub(super) fn render(
        &self,
        job: &QueuedRender,
        cancel: &AtomicBool,
        progress: impl FnMut(i64),
    ) -> Result<export::Report, String> {
        self.revalidate(&job.path)?;
        if cancel.load(Ordering::Acquire) {
            return Err("Approved delivery canceled before rendering.".into());
        }
        let stage = final_stage(&job.path)?;
        let movie = stage.0.join(movie_name(job.conform_originals, job.codec));
        let mut output_document=self.output.document().clone();
        output_document.extensions.remove(aetherflow_headless::provenance::EXT);
        if let Some(origin)=aetherflow_headless::provenance::get(&job.document) {
            output_document.extensions.insert(aetherflow_headless::provenance::EXT.into(),serde_json::to_value(origin).unwrap());
        }
        let mut report = movie::video_only(
            &output_document,
            job.revision,
            &movie,
            (job.first, job.last),
            job.codec,
            cancel,
            progress,
        )
        .map_err(|error| error.to_string())?;
        if !report.status.starts_with("complete")
            || report.error.is_some()
            || report.completed_frames != job.last - job.first + 1
        {
            return Err(format!("Delivery was not published. {}", report.status));
        }
        editorial_media::verify_delivery_movie(
            &movie,
            report.completed_frames,
            self.output.document().composition().fps,
            cancel,
        )?;
        publish_package(&stage.0, &movie, &job.path, self.srt.as_deref(), || {
            self.revalidate(&job.path)?;
            if cancel.load(Ordering::Acquire) {
                return Err("Approved delivery canceled before publication.".into());
            }
            Ok(())
        })?;
        report.status = format!(
            "complete · {}{}",
            kind(job.conform_originals),
            if self.srt.is_some() {
                " + matching SRT"
            } else {
                ""
            }
        );
        Ok(report)
    }
}

struct Preflight {
    snapshot: Snapshot,
    render_origin: Option<aetherflow_headless::provenance::Origin>,
    saved: storage::SaveTarget,
    transcript: story_plan::Transcript,
    path: PathBuf,
    master: bool,
    codec: movie::Codec,
    srt: Option<String>,
}

impl Preflight {
    fn run(self, cancel: &AtomicBool) -> Result<QueuedRender, String> {
        self.saved
            .verify_saved()
            .map_err(|error| error.to_string())?;
        require_unused(&self.path)?;
        if movie::helper().is_none() {
            return Err("The native movie helper is missing. Use a Studio build with movie export installed.".into());
        }
        if self.codec.hdr_profile().is_some(){return Err("HDR delivery is available in the standard Render Queue, not locked approved delivery.".into());}
        let document = &self.snapshot.document;
        let composition = &document.composition().id;
        let last =
            evaluate::frame_count(document.composition()).map_err(|error| error.to_string())? - 1;
        export::validate_range(document, 0, last).map_err(|error| error.to_string())?;
        let output =
            editorial_media::prepare_delivery_output(document, composition, self.master, cancel)?;
        for source in self.transcript.bindings() {
            let asset = document
                .assets
                .iter()
                .find(|asset| asset.id == source.source_id)
                .ok_or("An approved source is missing. Relink it before delivery.")?;
            let path = asset
                .path
                .as_deref()
                .ok_or("An approved source has no media path.")?;
            let actual = story_plan::source_file_fingerprint(Path::new(path), cancel)
                .map_err(|error| format!("Check the approved source {}: {error}", asset.name))?;
            if actual != source.source_fingerprint {
                return Err(format!("Approved speech source changed for {}. Restore the approved source before delivery.", asset.name));
            }
        }
        let locked = Locked {
            saved: self.saved,
            output,
            srt: self.srt,
        };
        locked.revalidate(&self.path)?;
        Ok(QueuedRender {
            enabled: true,
            revision: self.snapshot.revision,
            document: {
                let mut document=self.snapshot.document;
                document.extensions.remove(aetherflow_headless::provenance::EXT);
                if let Some(origin)=self.render_origin {
                    document.extensions.insert(aetherflow_headless::provenance::EXT.into(),serde_json::to_value(origin).unwrap());
                }
                document
            },
            path: self.path,
            first: 0,
            last,
            movie: true,
            codec: self.codec,
            keep_sequence: false,
            conform_originals: self.master,
            delivery: Some(Arc::new(locked)),
        })
    }
}

impl Studio {
    fn delivery_destination_available(&self, path: &Path) -> Result<(), String> {
        require_unused(path)?;
        if self.export_job.as_ref().is_some_and(|job| job.path == path)
            || self.alpha.queue.iter().any(|job| {
                job.path == path
                    || (job.delivery.is_none()
                        && job.movie
                        && !job.keep_sequence
                        && job.path.with_extension(job.codec.extension()) == path)
            })
        {
            return Err(
                "Another render already uses that destination. Choose a new delivery folder."
                    .into(),
            );
        }
        Ok(())
    }

    fn review_saved_delivery(&self, state: &State, ctx: &egui::Context) -> Result<Review, String> {
        if !cfg!(target_os = "macos") {
            return Err("Approved movie delivery requires the native macOS movie helper.".into());
        }
        let snapshot = self.session.snapshot();
        let saved = self
            .target
            .as_ref()
            .filter(|_| !self.session.dirty() && !self.inspector_field_dirty)
            .map(|(_, target)| target.clone())
            .ok_or("Save the current approved cut before reviewing delivery.")?;
        let document = &snapshot.document;
        let id = &document.composition().id;
        let approval = self.active_story_caption_approval(id)
            .ok_or("Open the saved project conversation and select its approved cut before reviewing delivery.")?;
        approval.composition(document)
            .ok_or("The active cut changed since approval. Restore or approve the current cut before delivery.")?;
        let story = approval
            .story
            .as_ref()
            .ok_or("The saved story approval is missing.")?;
        let transcript = story.transcript.as_ref()
            .filter(|transcript| story.plan.transcript_fingerprint == transcript.fingerprint)
            .ok_or("This story has no verified speech sources. Approve an edit with linked source evidence first.")?;
        transcript.validate()?;
        let srt = if state.sidecar {
            if !aetherflow_headless::captions::read(document)?
                .cues
                .is_empty()
            {
                return Err("A separate saved caption track exists. Resolve it before delivering approved story captions.".into());
            }
            Some(story_captions::approved_srt(document, &story.cues)?)
        } else {
            None
        };
        let path = destination(
            state
                .folder
                .as_deref()
                .ok_or("Choose the delivery parent folder.")?,
            state.name.as_deref().unwrap_or_default(),
        )?;
        self.delivery_destination_available(&path)?;
        let origin = (snapshot.session_id, snapshot.revision);
        let mut metadata_document= snapshot.document.clone();
        aetherflow_headless::provenance::attach(&mut metadata_document,std::path::Path::new(&self.path),
            self.ux.prefs.embed_project_path && self.target.as_ref().is_some_and(|(path,target)|path==&self.path && target.verify_saved().is_ok()));
        let preflight = Preflight {
            snapshot,
            render_origin:aetherflow_headless::provenance::get(&metadata_document),
            saved,
            transcript: transcript.clone(),
            path,
            master: state.master,
            codec: state.codec.unwrap_or_default(),
            srt,
        };
        let (send, result) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(preflight.run(&worker_cancel));
            repaint.request_repaint();
        });
        Ok(Review::Checking {
            origin,
            cancel,
            result,
        })
    }

    pub(super) fn approved_delivery_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut state = std::mem::take(&mut self.alpha.delivery);
        let current = (self.session.session_id(), self.session.revision());
        if state.review.as_ref().is_some_and(|review| {
            review.origin() != current || self.session.dirty() || self.inspector_field_dirty
        }) {
            state.review = None;
            state.error =
                Some("The cut changed during review. Save and review delivery again.".into());
        }
        if let Some(Review::Checking { origin, result, .. }) = &state.review {
            match result.try_recv() {
                Ok(Ok(job)) => {
                    state.review = Some(Review::Ready {
                        origin: *origin,
                        job: Box::new(job),
                    })
                }
                Ok(Err(error)) => {
                    state.review = None;
                    state.error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.review = None;
                    state.error =
                        Some("Delivery review stopped. Try reviewing the cut again.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.collapsing("Deliver approved cut", |ui| {
            if state.review.is_some() {
                match state.review.as_ref().unwrap() {
                    Review::Checking { .. } => {
                        ui.spinner();
                        ui.label("Checking the saved cut, media, and destination…");
                    }
                    Review::Ready { job, .. } => {
                        let locked = job.delivery.as_ref().unwrap();
                        locked.describe(ui, job);
                        let available = self.alpha.queue.len() < 32 && !self.alpha.queue_running;
                        if ui.add_enabled(available, egui::Button::new("Queue reviewed delivery"))
                            .on_disabled_hover_text("Pause the queue and make room before adding this delivery.")
                            .clicked()
                        {
                            let ready = self.delivery_destination_available(&job.path)
                                .and_then(|_| locked.revalidate(&job.path));
                            match ready {
                                Ok(()) => {
                                    self.alpha.queue.push_back(job.as_ref().clone());
                                    state.review = None;
                                    self.status = "Reviewed delivery queued. Click Render when ready to write the files.".into();
                                }
                                Err(error) => {
                                    state.review = None;
                                    state.error = Some(error);
                                }
                            }
                        }
                    }
                }
                if state.review.is_some() && ui.button("Cancel delivery review").clicked() {
                    state.review = None;
                }
            } else {
                let defaults = self.ux.prefs.render_defaults.clone().unwrap_or_default();
                ui.small("Uses the full saved, approved composition. Review the destination and settings before queuing.");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut state.master, true, "Original-quality master");
                    ui.selectable_value(&mut state.master, false, "Proxy review");
                });
                ui.checkbox(&mut state.sidecar, "Include matching SRT caption sidecar");
                let supported_default=if defaults.codec.hdr_profile().is_some(){movie::Codec::Hevc}else{defaults.codec};
                let codec = state.codec.get_or_insert(supported_default);
                ui.small("For native HDR Main10 delivery, use the standard Render Queue.");
                egui::ComboBox::from_id_salt("approved-delivery-codec")
                    .selected_text(codec.label()).show_ui(ui, |ui| {
                        for candidate in movie::Codec::DELIVERY_OPTIONS {
                            if candidate.hdr_profile().is_none(){ui.selectable_value(codec, candidate, candidate.label());}
                        }
                    });
                let folder = state.folder.get_or_insert(defaults.folder);
                ui.label(folder.display().to_string());
                if ui.button("Choose delivery parent…").clicked() {
                    if let Some(parent) = self.file_dialog().set_directory(folder.as_path()).pick_folder() {
                        *folder = parent;
                    }
                }
                ui.add(egui::TextEdit::singleline(state.name.get_or_insert_with(|| "Story Delivery".into()))
                    .hint_text("New delivery folder").char_limit(96));
                if ui.button("Review delivery").clicked() {
                    state.error = None;
                    match self.review_saved_delivery(&state, ctx) {
                        Ok(review) => state.review = Some(review),
                        Err(error) => state.error = Some(error),
                    }
                }
            }
            if let Some(error) = &state.error {
                ui.label(error);
            }
        });
        self.alpha.delivery = state;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn delivery_publication_keeps_movie_and_captions_together() {
        let root = std::env::temp_dir().join(format!("afs-delivery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let output = destination(&root, "Reviewed Cut").unwrap();
        let stage = final_stage(&output).unwrap();
        let movie = stage.0.join("Master.mov");
        std::fs::write(&movie, b"mock movie").unwrap();
        let srt = "1\n00:00:01,250 --> 00:00:02,500\nVerified speech.\n\n";

        assert!(
            publish_package(&stage.0, &movie, &output, Some(srt), || Err(
                "Saved revision changed".into()
            ))
            .is_err()
        );
        assert!(!output.exists());

        let stage = final_stage(&output).unwrap();
        let movie = stage.0.join("Master.mov");
        std::fs::write(&movie, b"mock movie").unwrap();
        publish_package(&stage.0, &movie, &output, Some(srt), || Ok(())).unwrap();
        assert_eq!(
            std::fs::read(output.join("Master.mov")).unwrap(),
            b"mock movie"
        );
        assert_eq!(
            std::fs::read_to_string(output.join("Captions.srt")).unwrap(),
            srt
        );
        assert!(destination(&root, "Reviewed Cut").is_err());
        assert!(destination(&root, "../other project").is_err());

        let competitor = final_stage(&output).unwrap();
        let competing_movie = competitor.0.join("Master.mov");
        std::fs::write(&competing_movie, b"competing movie").unwrap();
        assert!(
            publish_package(&competitor.0, &competing_movie, &output, None, || Ok(())).is_err()
        );
        assert_eq!(
            std::fs::read(output.join("Master.mov")).unwrap(),
            b"mock movie"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
