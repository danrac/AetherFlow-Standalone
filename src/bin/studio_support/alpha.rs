use super::*;
use std::collections::VecDeque;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct QueuedRender {
    pub document: Document,
    pub revision: u64,
    pub path: PathBuf,
    pub first: i64,
    pub last: i64,
    pub movie: bool,
    #[serde(default)]
    pub codec: movie::Codec,
}
type ItemResult = (String, i64, u64, u64, Result<egui::ColorImage, String>);
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSort {
    #[default]
    Name,
    Kind,
    Size,
    Duration,
}
#[derive(Default)]
pub struct Alpha {
    pub panel_positions: std::collections::BTreeMap<String, egui::Pos2>,
    pub panel_sizes: std::collections::BTreeMap<String, Vec2>,
    pub panel_drag: Option<(String, egui::Pos2, egui::Pos2, Vec2, bool)>,
    pub tool: Tool,
    pub project_search: String,
    pub project_filter: String,
    pub project_folder_filter: String,
    pub project_new_folder: bool,
    pub project_new_folder_name: String,
    pub project_folder_targets: Vec<(String, Rect, egui::LayerId)>,
    pub project_canvas_drop: Option<(String, egui::Pos2)>,
    pub project_sort: ProjectSort,
    pub project_sort_reverse: bool,
    pub pan: Vec2,
    pub gesture: Option<(egui::Pos2, egui::Pos2)>,
    pub float_project: bool,
    pub float_inspector: bool,
    pub float_timeline: bool,
    pub item_view: bool,
    pub item_window: bool,
    pub item_frame: i64,
    pub item_navigation: super::view_navigation::Navigation,
    pub item_key: Option<(String, i64, u64, u64)>,
    pub item_pending: Option<mpsc::Receiver<ItemResult>>,
    pub item_error: Option<String>,
    pub item_texture: Option<egui::TextureHandle>,
    pub queue: VecDeque<QueuedRender>,
    pub queue_open: bool,
    pub codec: movie::Codec,
    pub queue_running: bool,
    pub render_history: Vec<(PathBuf, String)>,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Text,
    Pen,
    Points,
    Tangent,
    Hand,
    Zoom,
    Rectangle,
    Ellipse,
    MaskRectangle,
    MaskEllipse,
    Orbit,
}
impl Studio {
    pub(super) fn run_queue(&mut self, ctx: &egui::Context) {
        if self.export_job.is_some() || !self.alpha.queue_running {
            return;
        }
        let Some(item) = self.alpha.queue.pop_front() else {
            self.alpha.queue_running = false;
            return;
        };
        let completed = Arc::new(AtomicI64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let encoding_movie = Arc::new(AtomicBool::new(false));
        let (tx, result) = mpsc::sync_channel(1);
        let progress = completed.clone();
        let cancelled = cancel.clone();
        let encoding = encoding_movie.clone();
        let repaint = ctx.clone();
        let path = item.path.clone();
        let total = item.last - item.first + 1;
        std::thread::spawn(move || {
            let result = export::sequence(
                &item.document,
                item.revision,
                &item.path,
                item.first,
                item.last,
                &cancelled,
                |n| {
                    progress.store(n, Ordering::Release);
                    repaint.request_repaint();
                },
            )
            .map_err(|e| e.to_string())
            .map(|mut report| {
                if report.status == "complete" && item.movie {
                    encoding.store(true, Ordering::Release);
                    repaint.request_repaint();
                    report.status = match movie::helper() {
                        Some(helper) => match movie::encode_with_codec(
                            &helper, &item.path, &cancelled, item.codec,
                        ) {
                            Ok(status) => format!("complete; {} {status}", item.codec.label()),
                            Err(e) => format!("PNG complete; {} failed: {e}", item.codec.label()),
                        },
                        None => "PNG complete; movie helper missing".into(),
                    };
                }
                report
            });
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        self.export_job = Some(ExportJob {
            completed,
            cancel,
            encoding_movie,
            total,
            result,
            path,
        });
    }
    pub(super) fn alpha_windows(&mut self, ctx: &egui::Context) {
        if self.alpha.item_window {
            let mut open = true;
            let result = self
                .floating("Item viewer", [600., 440.])
                .open(&mut open)
                .show(ctx, |ui| {
                    self.item_viewer(ui, ctx);
                });
            if let Some(r) = result {
                self.floating_events(ctx, "Item viewer", &r.response);
            }
            self.alpha.item_window = open;
        }
    }
    pub(super) fn queue_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if ui.button("Add composition…").clicked() {
                self.dispatch("export", ctx);
            }
            if ui
                .button(if self.alpha.queue_running {
                    "Pause after current"
                } else {
                    "Start queue"
                })
                .clicked()
            {
                self.alpha.queue_running = !self.alpha.queue_running;
            }
            if ui.button("Save queue…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Render Queue.json")
                    .save_file()
                {
                    match serde_json::to_vec_pretty(&self.alpha.queue)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()))
                    {
                        Ok(()) => self.status = "Pending render queue saved".into(),
                        Err(e) => self.status = e,
                    }
                }
            }
            if ui.button("Load queue…").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    let result = (|| -> Result<VecDeque<QueuedRender>, String> {
                        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                        if bytes.len() > 32 * 1024 * 1024 {
                            return Err("Queue exceeds 32 MB".into());
                        }
                        let jobs: VecDeque<QueuedRender> =
                            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                        if jobs.len() > 32 {
                            return Err("Queue exceeds 32 jobs".into());
                        }
                        for j in &jobs {
                            j.document.validate().map_err(|e| e.to_string())?;
                            export::validate_range(&j.document, j.first, j.last)
                                .map_err(|e| e.to_string())?;
                        }
                        Ok(jobs)
                    })();
                    match result {
                        Ok(jobs) => {
                            self.alpha.queue = jobs;
                            self.alpha.queue_running = false
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
        });
        if let Some(job) = &self.export_job {
            ui.separator();
            ui.label(format!("Rendering {}", job.path.display()));
            ui.add(
                egui::ProgressBar::new(
                    job.completed.load(Ordering::Acquire) as f32 / job.total as f32,
                )
                .show_percentage(),
            );
            if ui.button("Cancel current render").clicked() {
                job.cancel.store(true, Ordering::Release);
            }
        }
        ui.separator();
        if ui.small_button("Clear pending jobs").clicked() {
            self.alpha.queue.clear();
        }
        ui.strong(format!("{} pending", self.alpha.queue.len()));
        let mut remove = None;
        let mut swap = None;
        let pending_count = self.alpha.queue.len();
        for (i, item) in self.alpha.queue.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} · {} · {}–{} · {}",
                    i + 1,
                    item.document.composition().name,
                    item.first,
                    item.last,
                    if item.movie {
                        item.codec.label()
                    } else {
                        "PNG"
                    }
                ));
                if i > 0 && ui.small_button("↑").clicked() {
                    swap = Some((i, i - 1));
                }
                if i + 1 < pending_count && ui.small_button("↓").clicked() {
                    swap = Some((i, i + 1));
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut item.movie, "Encode video");
                if item.movie {
                    egui::ComboBox::from_id_salt(("queue_codec", i))
                        .selected_text(item.codec.label())
                        .show_ui(ui, |ui| {
                            for codec in movie::Codec::ALL {
                                ui.selectable_value(&mut item.codec, codec, codec.label());
                            }
                        });
                }
            });
            ui.small(item.path.display().to_string());
        }
        if let Some(i) = remove {
            self.alpha.queue.remove(i);
        }
        if let Some((a, b)) = swap {
            self.alpha.queue.swap(a, b);
        }
        ui.separator();
        for (path, status) in self.alpha.render_history.iter().rev().take(20) {
            ui.label(status);
            if ui
                .small_button(format!(
                    "Show {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
                .clicked()
            {
                let _ = std::process::Command::new("/usr/bin/open")
                    .arg(path)
                    .spawn();
            }
        }
    }
}

impl Studio {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::top("tools").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                use icons::Icon;
                for (tool, icon, name) in [
                    (Tool::Select, Icon::Select, "Selection"),
                    (Tool::Text, Icon::Text, "Text · click in Composition"),
                    (
                        Tool::Pen,
                        Icon::Pen,
                        "Pen · click / drag vertices; close first point or Enter",
                    ),
                    (
                        Tool::Points,
                        Icon::Points,
                        "Path selection · Shift-click or marquee points",
                    ),
                    (
                        Tool::Tangent,
                        Icon::Tangent,
                        "Convert point · click for corner, drag for tangents",
                    ),
                    (Tool::Hand, Icon::Hand, "Hand · drag to pan"),
                    (Tool::Zoom, Icon::Zoom, "Zoom · Shift to zoom out"),
                    (Tool::Rectangle, Icon::Rectangle, "Rectangle shape"),
                    (Tool::Ellipse, Icon::Ellipse, "Ellipse shape"),
                    (Tool::MaskRectangle, Icon::MaskRect, "Rectangle mask"),
                    (Tool::MaskEllipse, Icon::MaskEllipse, "Ellipse mask"),
                    (Tool::Orbit, Icon::Orbit, "Orbit 3D"),
                ] {
                    if icons::button(ui, icon, self.alpha.tool == tool, name).clicked() {
                        if self.pen.drawing && matches!(tool, Tool::Points | Tool::Tangent) {
                            self.commit_pen();
                            if self.pen.drawing {
                                continue;
                            }
                        }
                        self.alpha.tool = tool;
                        self.alpha.gesture = None;
                    }
                }
                ui.separator();
                if icons::button(ui, Icon::Fit, false, "Fit composition").clicked() {
                    self.zoom = 1.;
                    self.alpha.pan = Vec2::ZERO;
                }
                if icons::button(ui, Icon::Save, false, "Save project").clicked() {
                    self.save(false);
                }
                if icons::button(ui, Icon::Queue, self.alpha.queue_open, "Render queue").clicked() {
                    self.alpha.queue_open = true;
                    self.ux.prefs.hidden_panels.remove("Render Queue");
                }
                ui.menu_button("Effects System", |ui| self.effects_system_menu(ui));
                if icons::button(
                    ui,
                    Icon::Composition,
                    self.ux.split_item,
                    "Split Composition and Item viewers",
                )
                .clicked()
                {
                    self.toggle_split_view();
                }
                let workspace_menu = ui.menu_button("    ", |ui| {
                    for name in [
                        "Project",
                        "Properties",
                        "Timeline",
                        "Composition",
                        "Effects",
                        "Item viewer",
                    ] {
                        ui.menu_button(name, |ui| {
                            for (id, label) in [
                                ("left", "Dock left"),
                                ("right", "Dock right"),
                                ("bottom", "Dock bottom"),
                                ("floating", "Float"),
                            ] {
                                if ui.button(label).clicked() {
                                    self.dock_panel_edge(name, id);
                                    self.workspace_generation += 1;
                                    ui.close();
                                }
                            }
                        });
                    }
                    if ui
                        .checkbox(&mut self.ux.split_item, "Split Composition and Item views")
                        .changed()
                    {
                        self.alpha.item_view = false;
                    }
                    ui.checkbox(&mut self.ux.effects_open, "Effects panel");
                    if ui.button("Save workspace").clicked() {
                        self.save_preferences();
                        self.status = self.ux.preference_error.clone();
                    }
                    ui.checkbox(&mut self.alpha.item_window, "Separate Item viewer");
                    if ui.button("Reset layout").clicked() {
                        self.ux.prefs.docks.clear();
                        self.ux.split_item = false;
                        self.ux.effects_open = false;
                        self.alpha.float_project = false;
                        self.alpha.float_inspector = false;
                        self.alpha.float_timeline = false;
                        self.alpha.pan = Vec2::ZERO;
                        self.alpha.panel_positions.clear();
                        self.alpha.panel_sizes.clear();
                        self.alpha.panel_drag = None;
                        self.alpha.item_window = false;
                        self.dispatch("reset", ctx);
                        ui.close();
                    }
                });
                workspace_menu.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Workspace layout")
                });
                icons::paint(
                    ui,
                    workspace_menu.response.rect,
                    Icon::Workspace,
                    Color32::from_gray(178),
                );
                workspace_menu.response.on_hover_text("Workspace layout");
            });
        });
    }
    pub(super) fn viewer_tool_events(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        scale: f32,
    ) {
        if self.dialog_open() {
            return;
        }
        let viewport = self.ux.viewer_rect.unwrap_or(rect);
        if let Some(pos) = ctx
            .pointer_hover_pos()
            .filter(|p| viewport.contains(*p) && ctx.layer_id_at(*p) == Some(ui.layer_id()))
        {
            let delta = ctx.input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            if delta != 0. {
                let old = self.zoom;
                self.zoom = (old * (delta * 0.003).exp()).clamp(0.1, 8.);
                let relative = pos - viewport.center();
                self.alpha.pan = relative - (relative - self.alpha.pan) * (self.zoom / old);
            }
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    ..
                } if viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    self.ux.middle_zoom = Some(pos);
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(previous) = self.ux.middle_zoom.replace(pos) {
                        let old = self.zoom;
                        self.zoom = (old * ((previous.y - pos.y) * 0.01).exp()).clamp(0.1, 8.);
                        let relative = pos - viewport.center();
                        self.alpha.pan = relative - (relative - self.alpha.pan) * (self.zoom / old);
                    } else {
                        self.ux.middle_zoom = None;
                    }
                }
                egui::Event::PointerButton {
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    ..
                }
                | egui::Event::WindowFocused(false) => {
                    self.ux.middle_zoom = None;
                    self.ux.anchor_drag = None;
                    self.authoring.scale_drag = None;
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.ux.middle_zoom = None;
                    self.ux.anchor_drag = None;
                    self.authoring.scale_drag = None;
                }
                _ => (),
            }
        }
        if matches!(
            self.alpha.tool,
            Tool::Select | Tool::Pen | Tool::Points | Tool::Tangent | Tool::Text
        ) || self.dialog_open()
        {
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(pos)
                    && ui.clip_rect().contains(pos)
                    && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    self.playing = false;
                    self.alpha.gesture = Some((pos, pos));
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((_, last)) = &mut self.alpha.gesture {
                        *last = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some((start, _)) = self.alpha.gesture.take() {
                        let delta = pos - start;
                        let tool = self.alpha.tool;
                        match tool {
                            Tool::Hand => self.alpha.pan += delta,
                            Tool::Zoom => {
                                self.zoom = (self.zoom
                                    * if ctx.input(|i| i.modifiers.shift) {
                                        0.8
                                    } else {
                                        1.25
                                    })
                                .clamp(0.1, 8.)
                            }
                            Tool::Orbit => {
                                if let Some(layer) =
                                    self.layer().filter(|l| l.object_transform.is_some())
                                {
                                    if self.flush_fields() {
                                        let x =
                                            evaluate::value(&layer, "objectRotationX", self.time())
                                                .unwrap()
                                                .as_f64()
                                                .unwrap();
                                        let y =
                                            evaluate::value(&layer, "objectRotationY", self.time())
                                                .unwrap()
                                                .as_f64()
                                                .unwrap();
                                        self.apply(vec![
                                            editor::property(
                                                &layer,
                                                "objectRotationX",
                                                serde_json::json!(x + delta.y as f64 * 0.5),
                                                self.time(),
                                                false,
                                            ),
                                            editor::property(
                                                &layer,
                                                "objectRotationY",
                                                serde_json::json!(y + delta.x as f64 * 0.5),
                                                self.time(),
                                                false,
                                            ),
                                        ]);
                                    }
                                }
                            }
                            Tool::Rectangle
                            | Tool::Ellipse
                            | Tool::MaskRectangle
                            | Tool::MaskEllipse
                                if delta.length() > 3. && self.flush_fields() =>
                            {
                                let a = [
                                    ((start.x - rect.left()) / scale) as f64,
                                    ((start.y - rect.top()) / scale) as f64,
                                ];
                                let b = [
                                    ((pos.x - rect.left()) / scale) as f64,
                                    ((pos.y - rect.top()) / scale) as f64,
                                ];
                                self.draw_geometry(a, b);
                                if matches!(tool, Tool::Rectangle | Tool::Ellipse) {
                                    self.alpha.tool = Tool::Select;
                                }
                            }
                            _ => (),
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => self.alpha.gesture = None,
                _ => (),
            }
        }
        if let Some((a, b)) = self.alpha.gesture {
            let r = Rect::from_two_pos(a, b);
            ui.painter().rect_stroke(
                r,
                0.,
                egui::Stroke::new(1.5, Color32::from_rgb(100, 220, 225)),
                egui::StrokeKind::Inside,
            );
        }
    }
    fn draw_geometry(&mut self, a: [f64; 2], b: [f64; 2]) {
        use aetherflow_headless::document::{Mask, Shape};
        let mut next = self.session.snapshot().document;
        editor::feature(&mut next, "shape-masks.v1");
        let kind = if matches!(self.alpha.tool, Tool::Ellipse | Tool::MaskEllipse) {
            "ellipse"
        } else {
            "rectangle"
        };
        if matches!(self.alpha.tool, Tool::MaskRectangle | Tool::MaskEllipse) {
            if let Some(layer) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == self.selected)
            {
                let (p, _) = evaluate::layer_values(layer, self.time()).unwrap();
                let tr = evaluate::transform(layer, self.time()).unwrap();
                layer.masks.push(Mask {
                    shape: Shape {
                        kind: kind.into(),
                        points: vec![evaluate::local(a, p, &tr), evaluate::local(b, p, &tr)],
                    },
                    inverted: false,
                    enabled: true,
                });
                self.replace_project(next);
            }
        } else {
            let mut layer = editor::blank().composition().layers[0].clone();
            let id = editor::unique_layer_id(&next);
            layer.id = id.clone();
            layer.name = format!(
                "{} shape",
                if kind == "ellipse" {
                    "Ellipse"
                } else {
                    "Rectangle"
                }
            );
            layer.position = [a[0].min(b[0]), a[1].min(b[1])];
            layer.size = [(a[0] - b[0]).abs().max(1.), (a[1] - b[1]).abs().max(1.)];
            layer.color_linear = [0.5, 0.2, 0.9, 1.];
            layer.opacity = 1.;
            layer.tracks.clear();
            layer.shape = Some(Shape {
                kind: kind.into(),
                points: vec![[0., 0.], layer.size],
            });
            let source = id.clone();
            next.assets
                .push(aetherflow_headless::document::ProjectItem {
                    id: source.clone(),
                    name: layer.name.clone(),
                    kind: "solid".into(),
                    size: layer.size,
                    color_linear: layer.color_linear,
                    shape: layer.shape.clone(),
                    path: None,
                    duration: None,
                });
            layer.source = Some(source.clone());
            editor::feature(&mut next, "project-items.v1");
            editor::feature(&mut next, "project-shapes.v1");
            self.project_selection = source;
            let id = editor::unique_layer_id(&next);
            layer.id = id.clone();
            next.composition_mut().layer_order.push(id.clone());
            next.composition_mut().layers.push(layer);
            self.replace_project(next);
            self.select_layer(&id);
        }
    }
    pub(super) fn mask_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer() else {
            return;
        };
        if layer.masks.is_empty() {
            return;
        }
        ui.separator();
        ui.strong("Masks");
        let mut masks = layer.masks.clone();
        let mut changed = false;
        let mut remove = None;
        for (i, m) in masks.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                changed |= ui
                    .checkbox(&mut m.enabled, format!("{} {}", i + 1, m.shape.kind))
                    .changed();
                changed |= ui.checkbox(&mut m.inverted, "Invert").changed();
                if ui.small_button("×").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            masks.remove(i);
            changed = true;
        }
        if changed && self.flush_fields() {
            let mut d = self.session.snapshot().document;
            d.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap()
                .masks = masks;
            self.replace_project(d);
        }
    }
    pub(super) fn item_viewer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let id = self.project_selection.clone();
        let asset = snap.document.assets.iter().find(|a| a.id == id).cloned();
        let comp = snap
            .document
            .compositions
            .iter()
            .find(|c| c.id == id)
            .cloned();
        if asset.is_none() && comp.is_none() {
            ui.label("Select a Project item to inspect its source.");
            return;
        }
        let fps = comp.as_ref().map_or(24., |c| c.fps.seconds());
        let duration = comp
            .as_ref()
            .map(|c| c.duration.seconds())
            .or_else(|| asset.as_ref().and_then(|a| a.duration))
            .unwrap_or(1.);
        let last = (duration * fps).ceil() as i64 - 1;
        ui.label(
            asset
                .as_ref()
                .map_or_else(|| comp.as_ref().unwrap().name.clone(), |a| a.name.clone()),
        );
        ui.add(egui::Slider::new(&mut self.alpha.item_frame, 0..=last.max(0)).text("Source frame"));
        if let Some(a) = &asset {
            ui.small(format!(
                "{} · {} × {} · {:.3} s",
                a.kind, a.size[0], a.size[1], duration
            ));
            if a.kind == "audio" {
                ui.label(
                    "Audio source · add an instance to a composition for playback and mixing.",
                );
                return;
            }
        }
        let key = (
            id.clone(),
            self.alpha.item_frame,
            snap.revision,
            snap.session_id,
        );
        if let Some(rx) = &self.alpha.item_pending {
            match rx.try_recv() {
                Ok((id, frame, rev, session, result)) => {
                    self.alpha.item_pending = None;
                    if (id, frame, rev, session) == key {
                        self.alpha.item_texture = None;
                        self.alpha.item_error = None;
                        match result {
                            Ok(image) => {
                                self.alpha.item_texture = Some(ctx.load_texture(
                                    "item-viewer",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ));
                                self.alpha.item_key = Some(key.clone());
                            }
                            Err(e) => {
                                self.alpha.item_error = Some(e);
                                self.alpha.item_key = Some(key.clone());
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.alpha.item_pending = None,
                Err(_) => {
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            }
        }
        if self.alpha.item_key.as_ref() != Some(&key) && self.alpha.item_pending.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            self.alpha.item_pending = Some(rx);
            let mut d = snap.document;
            let frame = key.1;
            let rev = key.2;
            let session = key.3;
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<egui::ColorImage, String> {
                    if let Some(comp) = comp {
                        d.active_composition = Some(comp.id);
                        let image = render::at_frame(&d, frame).map_err(|e| e.to_string())?;
                        Ok(egui::ColorImage::from_rgba_unmultiplied(
                            [image.width as usize, image.height as usize],
                            &render::rgba8(&image),
                        ))
                    } else {
                        let a = asset.unwrap();
                        if let Some(shape) = &a.shape {
                            let mut source = editor::blank();
                            editor::feature(&mut source, "shape-masks.v1");
                            if shape.kind == "bezier" {
                                editor::feature(&mut source, "bezier-paths.v1");
                            }
                            let c = source.composition_mut();
                            let scale = (640. / a.size[0]).min(360. / a.size[1]).min(1.);
                            c.width = (a.size[0] * scale).ceil().max(1.) as u32;
                            c.height = (a.size[1] * scale).ceil().max(1.) as u32;
                            let layer = &mut c.layers[0];
                            layer.shape = Some(shape.clone());
                            layer.size = a.size;
                            layer.position = [0., 0.];
                            layer.transform.scale = [scale, scale];
                            layer.color_linear = a.color_linear;
                            let image = render::at_frame(&source, 0).map_err(|e| e.to_string())?;
                            return Ok(egui::ColorImage::from_rgba_unmultiplied(
                                [image.width as usize, image.height as usize],
                                &render::rgba8(&image),
                            ));
                        }
                        if a.kind == "solid" {
                            let mut rgb = a
                                .color_linear
                                .map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
                            for (i, x) in a.color_linear[..3].iter().enumerate() {
                                let x = x.clamp(0., 1.);
                                let encoded = if x <= 0.0031308 {
                                    12.92 * x
                                } else {
                                    1.055 * x.powf(1. / 2.4) - 0.055
                                };
                                rgb[i] = (encoded * 255.).round() as u8;
                            }
                            return Ok(egui::ColorImage::filled(
                                [64, 64],
                                Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], rgb[3]),
                            ));
                        }
                        let raster =
                            aetherflow_headless::media::raster(&a, Time::new(frame, 24).unwrap())
                                .map_err(|e| e.to_string())?;
                        Ok(egui::ColorImage::from_rgba_unmultiplied(
                            [raster.width as usize, raster.height as usize],
                            &raster.rgba,
                        ))
                    }
                })();
                let _ = tx.send((id, frame, rev, session, result));
                repaint.request_repaint();
            });
        }
        if self
            .alpha
            .item_key
            .as_ref()
            .is_some_and(|k| k.0 == key.0 && k.3 == key.3)
        {
            if let Some(error) = &self.alpha.item_error {
                ui.label(error);
            }
            if let Some(t) = &self.alpha.item_texture {
                self.alpha.item_navigation.show(ui, t, self.alpha.tool);
            }
        } else {
            ui.spinner();
        }
    }
}
impl Studio {
    pub(super) fn floating<'a>(&self, name: &'static str, size: [f32; 2]) -> egui::Window<'a> {
        let position = self
            .alpha
            .panel_positions
            .get(name)
            .copied()
            .unwrap_or(egui::pos2(35., 120.));
        let size = self
            .alpha
            .panel_sizes
            .get(name)
            .copied()
            .unwrap_or(Vec2::new(size[0], size[1]));
        egui::Window::new(name)
            .fixed_pos(position)
            .fixed_size(size)
            .scroll([false, true])
            .movable(false)
            .resizable(false)
    }
    pub(super) fn floating_events(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        response: &egui::Response,
    ) {
        let rect = response.rect;
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(pos) && ctx.layer_id_at(pos) == Some(response.layer_id) => {
                    let resize = pos.x > rect.right() - 18. && pos.y > rect.bottom() - 18.;
                    if resize || (pos.y < rect.top() + 28. && pos.x > rect.left() + 24.) {
                        self.alpha.panel_drag =
                            Some((name.into(), pos, rect.min, rect.size(), resize));
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((id, start, base, size, resize)) = &self.alpha.panel_drag {
                        if id == name {
                            let delta = pos - *start;
                            if *resize {
                                self.alpha.panel_sizes.insert(
                                    name.into(),
                                    (*size + delta).max(egui::vec2(220., 160.)),
                                );
                            } else {
                                self.alpha
                                    .panel_positions
                                    .insert(name.into(), *base + delta);
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } if self.alpha.panel_drag.as_ref().is_some_and(|d| d.0 == name) => {
                    let (_, start, base, size, resize) = self.alpha.panel_drag.take().unwrap();
                    if resize {
                        self.alpha.panel_sizes.insert(
                            name.into(),
                            (size + (pos - start)).max(egui::vec2(220., 160.)),
                        );
                    } else {
                        self.alpha
                            .panel_positions
                            .insert(name.into(), base + (pos - start));
                    }
                    ctx.request_repaint();
                }
                _ => (),
            }
        }
        ctx.layer_painter(response.layer_id).line_segment(
            [
                rect.right_bottom() - egui::vec2(13., 3.),
                rect.right_bottom() - egui::vec2(3., 13.),
            ],
            egui::Stroke::new(1., Color32::GRAY),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }
    #[test]
    fn queue_codecs_round_trip_and_old_jobs_default_to_h264() {
        let job = QueuedRender {
            document: editor::demo(),
            revision: 0,
            path: std::env::temp_dir().join("unused-queue-codec-test"),
            first: 0,
            last: 2,
            movie: true,
            codec: movie::Codec::Prores4444,
        };
        let mut encoded = serde_json::to_value(&job).unwrap();
        let reloaded: QueuedRender = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(reloaded.codec, movie::Codec::Prores4444);
        encoded.as_object_mut().unwrap().remove("codec");
        let legacy: QueuedRender = serde_json::from_value(encoded).unwrap();
        assert_eq!(legacy.codec, movie::Codec::H264);
    }
    #[test]
    fn shape_and_mask_are_separate_atomic_undo_steps() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.alpha.tool = Tool::Ellipse;
        s.draw_geometry([10., 10.], [100., 90.]);
        let shape = s.session.snapshot().document;
        assert_eq!(shape.assets.len(), before.assets.len() + 1);
        let source = shape
            .assets
            .iter()
            .find(|a| Some(&a.id) == s.layer().unwrap().source.as_ref())
            .unwrap();
        assert_eq!(source.shape, s.layer().unwrap().shape);
        let reopened = Document::parse(&shape.serialize().unwrap()).unwrap();
        let (
            copy,
            Command::ReplaceDocument {
                document: instanced,
            },
        ) = editor::instance_at(&reopened, &source.id, 0).unwrap()
        else {
            panic!("instance document");
        };
        assert_eq!(
            instanced
                .composition()
                .layers
                .iter()
                .find(|l| l.id == copy)
                .unwrap()
                .shape,
            source.shape
        );
        assert_eq!(
            shape.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        s.alpha.tool = Tool::MaskRectangle;
        s.draw_geometry([10., 10.], [50., 90.]);
        assert_eq!(s.layer().unwrap().masks.len(), 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, shape);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn fast_floating_panel_drag_is_not_lost() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let mut draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |_ui| {
                    let r = s
                        .floating("Project", [260., 300.])
                        .show(&ctx, |ui| {
                            ui.label("Project");
                        })
                        .unwrap();
                    rect = r.response.rect;
                    s.floating_events(&ctx, "Project", &r.response);
                },
            );
            output.textures_delta.clear();
            rect
        };
        let r = draw(&mut s, vec![]);
        let start = r.min + egui::vec2(70., 12.);
        let end = start + egui::vec2(180., 65.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(
            &mut s,
            vec![
                egui::Event::PointerMoved(start),
                button(start, true),
                egui::Event::PointerMoved(end),
                button(end, false),
            ],
        );
        assert_eq!(
            s.alpha.panel_positions["Project"],
            r.min + egui::vec2(180., 65.)
        );
        assert!(s.alpha.panel_drag.is_none());
    }
    #[test]
    fn queue_renders_two_immutable_snapshots_in_order() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let root = std::env::temp_dir().join(format!("afs-alpha-queue-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut d = editor::blank();
        d.composition_mut().width = 4;
        d.composition_mut().height = 4;
        for i in 0..2 {
            let path = root.join(format!("job-{i}"));
            s.alpha.queue.push_back(QueuedRender {
                document: d.clone(),
                revision: i,
                path,
                first: 0,
                last: 1,
                movie: false,
                codec: movie::Codec::default(),
            });
        }
        s.alpha.queue_running = true;
        let start = Instant::now();
        while s.alpha.queue_running || s.export_job.is_some() {
            s.poll_export(&ctx);
            s.run_queue(&ctx);
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.alpha.render_history.len(), 2);
        for i in 0..2 {
            assert!(root.join(format!("job-{i}/frame-000001.png")).exists());
            assert!(s.alpha.render_history[i].1.contains("complete"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
