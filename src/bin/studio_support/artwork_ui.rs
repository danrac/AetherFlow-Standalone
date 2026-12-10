use super::*;
#[derive(Default)]
pub struct State {
    job: Option<Job>,
}
struct Job {
    session: u64,
    revision: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<std::sync::atomic::AtomicUsize>,
    rx: mpsc::Receiver<Result<(Document, String), String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Studio {
    pub(super) fn import_layered_psd(&mut self, ctx: &egui::Context) {
        self.import_artwork(ctx, false);
    }
    pub(super) fn import_artwork(&mut self, ctx: &egui::Context, vector: bool) {
        if self.artwork.job.is_some() || !self.flush_fields() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title(if vector {
                "Import Editable Illustrator Paths"
            } else {
                "Import PSD as Composition"
            })
            .add_filter(
                "Artwork",
                if vector {
                    &["ai", "pdf"][..]
                } else {
                    &["psd"][..]
                },
            )
            .pick_file()
        else {
            return;
        };
        let snap = self.session.snapshot();
        let directory = aetherflow_headless::media::media_directory(&self.path);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let progress = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let done = progress.clone();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = if vector {
                aetherflow_headless::artwork_import::editable_vector(&snap.document, &path, &stop)
            } else {
                aetherflow_headless::artwork_import::layered_psd(
                    &snap.document,
                    &path,
                    &directory,
                    &stop,
                    |n| {
                        done.store(n, Ordering::Release);
                        context.request_repaint();
                    },
                )
            }
            .map_err(|e| e.to_string());
            let _ = tx.send(result);
            context.request_repaint();
        });
        self.artwork.job = Some(Job {
            session: snap.session_id,
            revision: snap.revision,
            cancel,
            progress,
            rx,
        });
    }
    pub(super) fn poll_artwork(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.artwork.job else {
            return;
        };
        let snap = self.session.snapshot();
        if snap.session_id != job.session || snap.revision != job.revision {
            self.artwork.job = None;
            self.status = "Project changed; artwork import cancelled".into();
            return;
        }
        match job.rx.try_recv() {
            Ok(result) => {
                let cancelled = job.cancel.load(Ordering::Acquire);
                self.artwork.job = None;
                if cancelled {
                    self.status = "Artwork import cancelled".into();
                    return;
                }
                match result {
                    Ok((document, id)) => {
                        self.replace_project(document);
                        self.activate_comp(&id);
                        self.status =
                            "Imported artwork as a composition · Undo removes the import".into();
                    }
                    Err(e) => self.status = e,
                }
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.artwork.job = None;
                self.status = "Artwork import worker stopped".into();
                return;
            }
            Err(_) => (),
        }
        egui::Window::new("Importing artwork")
            .collapsible(false)
            .show(ctx, |ui| {
                if let Some(job) = &self.artwork.job {
                    ui.label(format!(
                        "{} layers decoded",
                        job.progress.load(Ordering::Acquire)
                    ));
                    if ui.button("Cancel").clicked() {
                        job.cancel.store(true, Ordering::Release);
                    }
                }
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}
