use super::*;
use aetherflow_headless::{generation, media, workflows as wf};
#[derive(Default)]
pub struct State {
    job: Option<aetherflow_headless::generation::Job>,
    context: Option<(u64, u64, String, String)>,
    directory: PathBuf,
    started: Option<Instant>,
    pub message: String,
}
impl State {
    #[cfg(test)]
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
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.stop();
    }
}
const IMAGE_GENERATION_SHAPES: [(u32, u32); 2] = [(128, 128), (512, 512)];

fn supported_image_generation_shape(width: u32, height: u32) -> bool {
    IMAGE_GENERATION_SHAPES.contains(&(width, height))
}

fn generation_shape_ready(kind: &str, width: u32, height: u32) -> bool {
    kind != "image_generate" || supported_image_generation_shape(width, height)
}

fn select_image_generation_shape(settings: &mut generation::Settings, shape: (u32, u32)) -> bool {
    if !IMAGE_GENERATION_SHAPES.contains(&shape) {
        return false;
    }
    settings.width = shape.0;
    settings.height = shape.1;
    true
}

impl Studio {
    pub(super) fn generation_controls(
        &mut self,
        ui: &mut egui::Ui,
        doc: &aetherflow_headless::document::Document,
        n: &mut wf::Node,
    ) -> bool {
        let Some(s) = n.generation.as_mut() else {
            return false;
        };
        ui.add(
            egui::TextEdit::multiline(&mut s.prompt).hint_text("Describe the image or environment"),
        );
        if n.kind == "hdri_generate" {
            ui.small("Research HDRI · 256×128 · semantic lighting model, limited vocabulary · not production accepted");
        } else {
            let label = match self.cached_runtime_locations_snapshot() {
                None => "Runtime provider status is loading".to_owned(),
                Some(snapshot) => match snapshot.image_provider {
                    aetherflow_headless::runtime_locations::ImageProvider::LegacySelectedPackage => {
                        "Legacy generation package selected · operation checked when generating".to_owned()
                    }
                    aetherflow_headless::runtime_locations::ImageProvider::Flux2Klein => {
                        let status = |id| snapshot.components.iter().find(|component| component.id == id).map(|component| component.status);
                        if status(aetherflow_headless::runtime_locations::ComponentId::Flux2KleinModel)
                            == Some(aetherflow_headless::runtime_locations::ComponentStatus::Qualified)
                            && status(aetherflow_headless::runtime_locations::ComponentId::MfluxRuntime)
                                == Some(aetherflow_headless::runtime_locations::ComponentStatus::Verified)
                        {
                            "FLUX.2 Klein selected · GPU-qualified at 128×128 and 512×512".to_owned()
                        } else {
                            "FLUX.2 Klein selected · model/runtime verification or GPU qualification is incomplete".to_owned()
                        }
                    }
                },
            };
            ui.small(format!("Image provider: {label}"));
            icons::property_row(ui, "Output size", |ui| {
                let current = (s.width, s.height);
                let selected = format!("{} × {}", current.0, current.1);
                egui::ComboBox::from_id_salt(("image-generation-size", &n.id))
                    .width(ui.available_width().max(1.))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for shape in IMAGE_GENERATION_SHAPES {
                            let label = format!("{} × {}", shape.0, shape.1);
                            if ui.selectable_label(current == shape, label).clicked() {
                                let _ = select_image_generation_shape(s, shape);
                            }
                        }
                    });
            });
            icons::property_row(ui, "Seed", |ui| {
                ui.add_sized(
                    [ui.available_width().max(1.), 18.],
                    icons::Number::new(&mut s.seed),
                )
            });
            if !supported_image_generation_shape(s.width, s.height) {
                ui.colored_label(
                    Color32::from_rgb(235, 184, 95),
                    "Choose 128 × 128 or 512 × 512.",
                );
            }
        }
        let active = self.authoring.nodes.workflows.generation.job.is_some();
        let image_size_ready = generation_shape_ready(&n.kind, s.width, s.height);
        let generate = ui
            .add_enabled(!active && image_size_ready, egui::Button::new("Generate"))
            .clicked();
        if active && ui.button("Cancel generation").clicked() {
            self.authoring.nodes.workflows.generation.stop();
            self.authoring.nodes.workflows.generation.message =
                "Cancelled · saved versions kept".into();
        }
        ui.small(&self.authoring.nodes.workflows.generation.message);
        if ui.button("Runtime Manager…").clicked() {
            self.roto.manager_open = true;
        }
        output_version_control(ui, doc, n);
        generate
    }
    pub(super) fn start_generation(&mut self, workflow: &str, node: &str) {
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
        let Some(settings) = &n.generation else {
            return;
        };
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
        match start(&n.kind, settings, &directory) {
            Ok(job) => {
                state.job = Some(job);
                state.context =
                    Some((snap.session_id, snap.revision, workflow.into(), node.into()));
                state.directory = directory;
                state.started = Some(Instant::now());
                state.message = "Verifying GPU package".into();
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
            || state
                .started
                .is_some_and(|t| t.elapsed() > Duration::from_secs(1800))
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
            if !["result.png", "result.exr"].contains(&filename) {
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
                        "Generated · connect Image to Composition Input → Timeline Layers, Viewer or Render".into()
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
    icons::property_row(ui, "Output version", |ui| {
        egui::ComboBox::from_id_salt(("generation-output-version", &node.id))
            .width(ui.available_width().max(1.))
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
            width: 256,
            height: 1024,
            ..Default::default()
        };
        let saved = settings.clone();
        assert!(!supported_image_generation_shape(
            settings.width,
            settings.height
        ));
        assert!(!select_image_generation_shape(&mut settings, (256, 256)));
        assert_eq!(
            settings, saved,
            "unsupported dimensions stay intact until a user choice"
        );
        assert!(select_image_generation_shape(&mut settings, (512, 512)));
        assert_eq!((settings.width, settings.height), (512, 512));
        assert!(supported_image_generation_shape(128, 128));
        assert!(!supported_image_generation_shape(256, 256));
        let hdri = generation::Settings {
            width: 256,
            height: 128,
            ..Default::default()
        };
        assert!(!supported_image_generation_shape(hdri.width, hdri.height));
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
            prompt: "blue studio with softboxes".into(),
            seed: 12345,
            width: 128,
            height: 128,
            versions: vec![],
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
}
