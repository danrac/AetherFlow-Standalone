#[path = "studio_support/alpha.rs"]
mod alpha;
#[path = "studio_support/authoring.rs"]
mod authoring;
#[path = "studio_support/detail_preview.rs"]
mod detail_preview;
#[path = "studio_support/docking.rs"]
mod docking;
#[path = "studio_support/font_panel.rs"]
mod font_panel;
#[path = "studio_support/graph_tangents.rs"]
mod graph_tangents;
#[path = "studio_support/icons.rs"]
mod icons;
#[path = "studio_support/key_selection.rs"]
mod key_selection;
#[cfg(target_os = "macos")]
#[path = "studio_support/menus.rs"]
mod menus;
#[path = "studio_support/node_editor.rs"]
mod node_editor;
#[cfg(test)]
#[path = "studio_support/panel_stack.rs"]
mod panel_stack;
#[path = "studio_support/pen.rs"]
mod pen;
#[path = "studio_support/point_editor.rs"]
mod point_editor;
#[path = "studio_support/preview.rs"]
mod preview;
#[path = "studio_support/project_properties.rs"]
mod project_properties;
#[path = "studio_support/timeline_columns.rs"]
mod timeline_columns;
#[path = "studio_support/timeline_layout.rs"]
mod timeline_layout;
#[path = "studio_support/timeline_zoom.rs"]
mod timeline_zoom;
#[path = "studio_support/ux.rs"]
mod ux;
#[path = "studio_support/view_navigation.rs"]
mod view_navigation;
#[path = "studio_support/workspace.rs"]
mod workspace;
use aetherflow_headless::{
    document::{Document, Layer, Time},
    editor, evaluate, export,
    gpu::{Generation, Gpu},
    movie, parenting, render,
    session::{Command, Session},
    storage,
};
use eframe::egui::{self, Color32, Rect, Vec2};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
struct RenderRequest {
    generation: u64,
    doc: Document,
    revision: u64,
    frame: i64,
    session: u64,
    started: Instant,
}
struct RenderResult {
    generation: u64,
    revision: u64,
    frame: i64,
    session: u64,
    started: Instant,
    result: Result<(egui::ColorImage, String), String>,
}
#[derive(Clone)]
enum Action {
    New,
    Example(Box<Document>),
    Open(PathBuf),
    Close,
}
struct KeyDrag {
    layer: String,
    track: aetherflow_headless::document::Track,
    key_time: Time,
    original: f64,
    origin_x: f32,
    frame: i64,
}
struct CompositionDraft {
    name: String,
    width: u32,
    height: u32,
    fps: Time,
    seconds: f64,
    error: String,
}
struct KeyDraft {
    layer: String,
    property: String,
    original_time: Time,
    original_frame: f64,
    frame: f64,
    position: [f64; 2],
    opacity: f64,
    session_id: u64,
    revision: u64,
    error: String,
}
struct ExportJob {
    encoding_movie: Arc<AtomicBool>,
    completed: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
    total: i64,
    result: mpsc::Receiver<Result<export::Report, String>>,
    path: PathBuf,
}
impl Drop for ExportJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct Studio {
    project_selection: String,
    item_editor: Option<workspace::ItemDraft>,
    expanded_layers: std::collections::BTreeSet<String>,
    layer_drag: Option<workspace::LayerDrag>,
    timeline_scrub: bool,
    clip_drag: Option<workspace::ClipDrag>,
    project_drag: Option<workspace::ProjectDrag>,
    timeline_drop: Rect,
    rotation: f64,
    anchor: [f64; 2],
    authoring: authoring::State,
    scale: [f64; 2],
    audio: Option<workspace::AudioPlayback>,
    audio_key: Option<(u64, u64, Instant, i64)>,
    #[cfg(target_os = "macos")]
    menus: Option<menus::Menus>,
    show_inspector: bool,
    show_layers: bool,
    show_help: bool,
    show_diagnostics: bool,
    workspace_generation: u64,
    session: Session,
    settings: Option<CompositionDraft>,
    key_editor: Option<KeyDraft>,
    export_dialog: bool,
    export_first: i64,
    export_last: i64,
    export_job: Option<ExportJob>,
    alpha: alpha::Alpha,
    ux: ux::State,
    last_export: Option<PathBuf>,
    include_movie: bool,
    selected: String,
    frame: i64,
    playing: bool,
    play_start: Instant,
    play_frame: i64,
    path: String,
    target: Option<(String, storage::SaveTarget)>,
    status: String,
    pending: Option<Action>,
    allow_close: bool,
    tx: mpsc::SyncSender<RenderRequest>,
    rx: mpsc::Receiver<RenderResult>,
    requested: Option<(u64, u64, i64)>,
    shown: Option<(u64, u64, i64)>,
    texture: Option<egui::TextureHandle>,
    preview_composition: Option<String>,
    pen: pen::State,
    detail: detail_preview::State,
    time_view: timeline_zoom::State,
    preview_cache: preview::Cache,
    backend: String,
    name: String,
    position: [f64; 2],
    opacity: f64,
    size: [f64; 2],
    color: [u8; 4],
    fields_for: Option<(u64, u64, i64, String)>,
    drag: Option<[f64; 2]>,
    drag_delta: Vec2,
    drag_origin: Option<egui::Pos2>,
    pointer_frame: Option<u64>,
    edit_started: Option<Instant>,
    latencies: Vec<f64>,
    stale_count: u64,
    zoom: f32,
    key_drag: Option<KeyDrag>,
    key_pointer_frame: Option<u64>,
    pointer_trace: Vec<serde_json::Value>,
}
fn preview_matches(completed: (u64, u64, i64), wanted: (u64, u64, i64), moving: bool) -> bool {
    completed.0 == wanted.0 && completed.1 == wanted.1 && (moving || completed.2 == wanted.2)
}
fn snap_dimensions_even(doc: &Document) -> bool {
    doc.composition().width.is_multiple_of(2) && doc.composition().height.is_multiple_of(2)
}
fn linear(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
fn worker(
    ctx: egui::Context,
) -> (
    mpsc::SyncSender<RenderRequest>,
    mpsc::Receiver<RenderResult>,
) {
    let (tx, requests) = mpsc::sync_channel::<RenderRequest>(1);
    let (results, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let gpu = Gpu::new();
        let gate = Generation::default();
        while let Ok(mut r) = requests.recv() {
            while let Ok(latest) = requests.try_recv() {
                r = latest;
            }
            let result = (|| {
                let time = evaluate::frame_time(r.doc.composition(), r.frame)
                    .map_err(|e| e.to_string())?;
                let (mut image, backend) = match &gpu {
                    Ok(g) if aetherflow_headless::gpu::supports(&r.doc) => (
                        g.render(&r.doc, time, &gate, gate.next(), || {})
                            .map_err(|e| e.to_string())?
                            .0,
                        "Metal GPU".to_string(),
                    ),
                    _ => (
                        render::at_time(&r.doc, time).map_err(|e| e.to_string())?,
                        "CPU source preview".into(),
                    ),
                };
                // Composite transparency in linear light before the sRGB display conversion.
                let background = project_properties::background(&r.doc)
                    .map(|rgb| rgb.map(|v| linear(v as f64 / 255.) as f32));
                for (i, p) in image.pixels.iter_mut().enumerate() {
                    let x = i as u32 % image.width;
                    let y = i as u32 / image.width;
                    let bg = if ((x / 16) + (y / 16)).is_multiple_of(2) {
                        0.12
                    } else {
                        0.18
                    };
                    let alpha = p[3];
                    for (channel, c) in p[..3].iter_mut().enumerate() {
                        let bg = background.map_or(bg, |rgb| rgb[channel]);
                        *c += bg * (1. - alpha);
                    }
                    p[3] = 1.;
                }
                let bytes = render::rgba8(&image);
                Ok((
                    egui::ColorImage::from_rgba_unmultiplied(
                        [image.width as usize, image.height as usize],
                        &bytes,
                    ),
                    backend,
                ))
            })();
            // Backpressure preserves the final requested preview; dropping a full
            // result slot could otherwise leave a paused viewer waiting forever.
            if results
                .send(RenderResult {
                    generation: r.generation,
                    revision: r.revision,
                    frame: r.frame,
                    session: r.session,
                    started: r.started,
                    result,
                })
                .is_err()
            {
                break;
            }
            ctx.request_repaint();
        }
    });
    (tx, rx)
}
impl Studio {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
        let (tx, rx) = worker(cc.egui_ctx.clone());
        let base = std::env::args()
            .nth(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| {
                        p.ancestors()
                            .find(|p| p.extension().is_some_and(|s| s == "app"))
                            .and_then(|p| p.parent())
                            .map(PathBuf::from)
                    })
                    .unwrap_or_else(|| std::env::current_dir().unwrap())
            });
        cc.egui_ctx.style_mut_of(egui::Theme::Dark, |style| {
            style.spacing.item_spacing = egui::vec2(5., 3.);
            style.spacing.interact_size = egui::vec2(30., 20.);
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(12.));
            style
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(12.));
            style.spacing.button_padding = egui::vec2(5., 2.);
            style.visuals.panel_fill = Color32::from_rgb(27, 29, 35);
            style.visuals.window_fill = Color32::from_rgb(32, 34, 41);
            style.visuals.selection.bg_fill = Color32::from_rgb(72, 62, 114);
            style.visuals.selection.stroke.color = Color32::from_rgb(224, 217, 255);
        });
        let mut studio = Self::from_parts(tx, rx, base);
        studio.load_preferences();
        cc.egui_ctx
            .set_zoom_factor(studio.ux.prefs.ui_scale.clamp(0.8, 1.5));
        #[cfg(target_os = "macos")]
        match menus::Menus::new(cc.egui_ctx.clone()) {
            Ok(menus) => studio.menus = Some(menus),
            Err(e) => studio.status = format!("Menus unavailable: {e}"),
        }
        studio
    }
    fn from_parts(
        tx: mpsc::SyncSender<RenderRequest>,
        rx: mpsc::Receiver<RenderResult>,
        base: PathBuf,
    ) -> Self {
        Self {
            project_selection: String::new(),
            item_editor: None,
            expanded_layers: Default::default(),
            layer_drag: None,
            timeline_scrub: false,
            clip_drag: None,
            project_drag: None,
            timeline_drop: Rect::NOTHING,
            rotation: 0.,
            anchor: [0., 0.],
            authoring: Default::default(),
            scale: [1., 1.],
            audio: None,
            audio_key: None,
            #[cfg(target_os = "macos")]
            menus: None,
            show_inspector: true,
            show_layers: true,
            show_help: false,
            show_diagnostics: false,
            workspace_generation: 0,
            session: Session::new(editor::demo()).unwrap(),
            settings: None,
            key_editor: None,
            export_dialog: false,
            export_first: 0,
            export_last: 95,
            export_job: None,
            alpha: Default::default(),
            ux: Default::default(),
            last_export: None,
            include_movie: true,
            selected: "solid-red".into(),
            frame: 0,
            playing: false,
            play_start: Instant::now(),
            play_frame: 0,
            path: base
                .join("My Composition.aetherflow.json")
                .display()
                .to_string(),
            target: None,
            status: "Drag the violet solid, change a value, or press Space to play.".into(),
            pending: None,
            allow_close: false,
            tx,
            rx,
            requested: None,
            shown: None,
            texture: None,
            preview_composition: None,
            pen: Default::default(),
            detail: Default::default(),
            time_view: Default::default(),
            preview_cache: Default::default(),
            backend: "Starting renderer…".into(),
            name: String::new(),
            position: [0.; 2],
            opacity: 1.,
            size: [1.; 2],
            color: [255; 4],
            fields_for: None,
            drag: None,
            drag_delta: Vec2::ZERO,
            drag_origin: None,
            pointer_frame: None,
            edit_started: None,
            latencies: vec![],
            stale_count: 0,
            zoom: 1.,
            key_drag: None,
            key_pointer_frame: None,
            pointer_trace: vec![],
        }
    }

    fn native_menus(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.menus.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
    fn dispatch(&mut self, id: &str, ctx: &egui::Context) {
        self.update_hover_panel(ctx);
        let text = ctx.egui_wants_keyboard_input();
        if !text && !self.dialog_open() {
            match id {
                "copy" => {
                    self.copy_authoring_selection();
                    return;
                }
                "paste" => {
                    self.paste_authoring_selection();
                    return;
                }
                "delete"
                    if self.ux.hover_panel == "Timeline"
                        && !self.authoring.selected_keys.is_empty() =>
                {
                    self.delete_selected_keys();
                    return;
                }
                "delete" if self.ux.project_focus => {
                    self.remove_project_selection();
                    return;
                }
                "duplicate" => {
                    self.duplicate_focused_selection();
                    return;
                }
                _ => (),
            }
        }
        if id == "deselect_all" && !text && !self.dialog_open() {
            self.deselect_layers();
            return;
        }
        if id == "select_all" && !text && !self.dialog_open() {
            if self.ux.project_focus {
                self.ux.project_selected = self.ux.project_visible.iter().cloned().collect();
                return;
            }
            self.ux.selected = self
                .session
                .snapshot()
                .document
                .composition()
                .layer_order
                .iter()
                .cloned()
                .collect();
            return;
        }
        if matches!(id, "copy" | "cut" | "paste" | "select_all")
            || (text && matches!(id, "undo" | "redo"))
        {
            if !text {
                return;
            }
            let event = match id {
                "copy" => Some(egui::Event::Copy),
                "cut" => Some(egui::Event::Cut),
                "paste" => {
                    #[cfg(target_os = "macos")]
                    {
                        arboard::Clipboard::new()
                            .ok()
                            .and_then(|mut c| c.get_text().ok())
                            .map(egui::Event::Paste)
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        None
                    }
                }
                _ => Some(egui::Event::Key {
                    key: if id == "select_all" {
                        egui::Key::A
                    } else {
                        egui::Key::Z
                    },
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        command: true,
                        mac_cmd: cfg!(target_os = "macos"),
                        shift: id == "redo",
                        ..Default::default()
                    },
                }),
            };
            if let Some(event) = event {
                ctx.input_mut(|i| i.events.push(event));
            }
            return;
        }
        if let Some(panel) = id.strip_prefix("panel_") {
            self.toggle_authoring_panel(panel);
            return;
        }
        if self.dialog_open() && !matches!(id, "help" | "diagnostics") {
            return;
        }
        if let Some(kind) = id.strip_prefix("effect_") {
            self.apply_effect_to_selection(kind);
            return;
        }
        match id {
            "new_camera" => self.new_camera(),
            "toggle_3d" => {
                let enabled = self.layer().is_none_or(|l| !l.scene_3d);
                self.set_layers_3d(enabled);
            }
            "effects_system" => self.ux.effects_browser = true,
            "preferences" => self.ux.preferences_open = true,
            "project_settings" => self.ux.project_settings = true,
            "effects" => self.ux.effects_open = true,
            "split_item" => self.toggle_split_view(),
            "import" => self.import_items(),
            "render_queue" => {
                self.alpha.queue_open = true;
                self.ux.prefs.hidden_panels.remove("Render Queue");
            }
            "item_viewer" => self.open_source_view(),
            "collect" => self.collect_project(),
            "new_item" => self.new_item(),
            "new_folder" => self.alpha.project_new_folder = true,
            "make_source" => self.make_source(),
            "edit_item" => self.edit_item(),
            "new_comp" => self.new_composition(),
            "new_text" => self.open_text_editor(false),
            "edit_text" => self.open_text_editor(true),
            "precompose" => self.precompose_selection(),
            "purge_cache" => {
                self.preview_cache.purge();
                self.detail = Default::default();
                self.texture = None;
                self.shown = None;
                self.requested = None;
                self.alpha.item_texture = None;
                self.alpha.item_key = None;
                self.alpha.item_pending = None;
                aetherflow_headless::media::purge_caches();
                self.status =
                    "All preview and source caches purged; rebuilding automatically".into();
            }
            "graph_editor" => self.authoring.graph = !self.authoring.graph,
            "add_instance" => self.add_instance(),
            "new" => self.action(Action::New, ctx),
            "open" => self.choose_open(ctx),
            "save" => {
                self.save(false);
            }
            "save_as" => {
                self.save(true);
            }
            "close" | "close_window" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "undo" => self.history(false),
            "redo" => self.history(true),
            "add" => self.add(),
            "duplicate" => self.duplicate_selected_layers(),
            "forward" => self.move_selected_layers(true),
            "backward" => self.move_selected_layers(false),
            "delete" if self.session.snapshot().document.composition().layers.len() > 1 => {
                self.delete_selected_layers();
            }
            "settings" => self.open_settings(),
            "demo" => self.action(Action::Example(Box::new(editor::demo())), ctx),
            "rhythms" => self.action(Action::Example(Box::new(editor::rhythms())), ctx),
            "export" if self.flush_fields() => {
                self.playing = false;
                let (first, last) = timeline_layout::work_area(&self.session.snapshot().document);
                self.export_first = first;
                self.export_last = last.min(first + export::MAX_EXPORT_FRAMES - 1);
                self.export_dialog = true;
            }
            "png" if self.flush_fields() => {
                self.playing = false;
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Export current frame")
                    .add_filter("PNG image", &["png"])
                    .set_file_name(format!("Frame {:04}.png", self.frame))
                    .save_file()
                {
                    self.status =
                        match render::at_frame(&self.session.snapshot().document, self.frame)
                            .and_then(|im| render::png_bytes(&im))
                            .and_then(|b| storage::atomic_write(&path, &b, storage::Fault::None))
                        {
                            Ok(()) => format!("Frame exported · {}", path.display()),
                            Err(e) => e.to_string(),
                        };
                    self.last_export = path.parent().map(PathBuf::from);
                }
            }
            "fit" => {
                self.zoom = 1.;
                self.alpha.pan = Vec2::ZERO;
            }
            "zoom_in" => self.zoom = (self.zoom * 1.25).min(2.),
            "zoom_out" => self.zoom = (self.zoom / 1.25).max(0.25),
            "inspector" => self.show_inspector = !self.show_inspector,
            "layers" => self.show_layers = !self.show_layers,
            "reset" => {
                self.ux.prefs.hidden_panels.clear();
                self.ux.prefs.dock_tree = None;
                self.ux.prefs.collapsed_panels.clear();
                self.ux.prefs.docks.clear();
                self.ux.prefs.floating.clear();
                self.ux.split_item = false;
                self.ux.effects_open = false;
                self.show_layers = true;
                self.show_inspector = true;
                self.zoom = 1.;
                self.workspace_generation += 1;
            }
            "help" => self.show_help = true,
            "diagnostics" => self.show_diagnostics = true,
            _ => (),
        }
    }
    fn auxiliary_windows(&mut self, ctx: &egui::Context) {
        self.project_folder_dialog(ctx, &self.session.snapshot().document);
        egui::Window::new("Quick guide")
            .open(&mut self.show_help)
            .default_width(430.)
            .show(ctx, |ui| {
                ui.heading("Make your first motion study");
                for line in [
                    "1. Composition → Example: Color Rhythms opens a motion study.",
                    "2. Drag layers in the stack to reorder; drag in the viewer to position.",
                    "3. Double-click a number in Properties to type an exact value.",
                    "4. Expand a layer: arrows seek keys, the circle adds or removes a key.",
                    "5. Drag timeline diamonds to retime; use Keyframe list for precision.",
                    "6. File → Export Animation saves PNGs and an optional MP4.",
                ] {
                    ui.label(line);
                }
                ui.separator();
                ui.label("Space  Play / pause     Arrow keys  Move selected layer");
                ui.label("Shift + arrows  Move 10 px     ⌘Z / ⇧⌘Z  Undo / redo");
                ui.label("⌘S  Save     ⌘D  Duplicate     ⌘K  Composition settings");
                ui.label("⌘0  Fit viewer     ⌘I  Show / hide Properties");
                ui.small("Drag panel edges to resize. View → Reset Workspace restores the layout.");
            });
        egui::Window::new("Preview diagnostics").open(&mut self.show_diagnostics).default_width(440.).show(ctx,|ui|{
            ui.label(&self.backend);
            ui.label(format!("Revision {} · {} stale previews discarded",self.session.revision(),self.stale_count));
            if let Some(ms)=self.latencies.last(){ui.label(format!("Last preview ready: {ms:.1} ms"));}
            ui.small("Input-to-texture-ready measurement; not physical screen presentation.");
            if ui.button("Save diagnostics and screenshot").clicked(){
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                let path=PathBuf::from(&self.path).with_extension("diagnostics.json");
                let report=serde_json::json!({"preview_ready_ms":self.latencies,"stale_results_discarded":self.stale_count,"pixels_per_point":ctx.pixels_per_point(),"backend":self.backend,"pointer_events":self.pointer_trace,"revision":self.session.revision()});
                self.status=match serde_json::to_vec_pretty(&report).map_err(|e|e.to_string()).and_then(|b|std::fs::write(&path,b).map_err(|e|e.to_string())){Ok(())=>format!("Diagnostics saved: {}",path.display()),Err(e)=>e};
            }
        });
    }

    fn composition_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, d: &Document) {
        let c = d.composition();
        let studio = self;

        let project_drop = studio.alpha.project_canvas_drop.take();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut studio.alpha.item_view, false, "Composition");
            ui.selectable_value(&mut studio.alpha.item_view, true, "Item viewer");
        });
        if studio.alpha.item_view {
            studio.ux.viewer_rect = None;
            studio.item_viewer(ui, ctx);
            studio.project_drag_feedback(ui, d, Rect::NOTHING, 1.);
            return;
        }
        egui::Panel::bottom("composition_overlays")
            .exact_size(25.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icons::button(ui, icons::Icon::Fit, false, "Fit composition").clicked() {
                        studio.zoom = 1.;
                        studio.alpha.pan = Vec2::ZERO;
                    }
                    ui.add(
                        icons::Number::new(&mut studio.zoom)
                            .range(0.1..=8.)
                            .speed(0.05)
                            .suffix("×"),
                    )
                    .on_hover_text("Composition zoom");
                    ui.separator();

                    if icons::button(
                        ui,
                        icons::Icon::Safe,
                        studio.pen.safe,
                        "Action safe 90% / Title safe 80%",
                    )
                    .clicked()
                    {
                        studio.pen.safe = !studio.pen.safe;
                    }
                    if icons::button(
                        ui,
                        icons::Icon::Thirds,
                        studio.pen.thirds,
                        "Rule of thirds grid",
                    )
                    .clicked()
                    {
                        studio.pen.thirds = !studio.pen.thirds;
                    }
                });
            });
        let viewport = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let mut canvas_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("composition_canvas")
                .max_rect(viewport)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        canvas_ui.set_clip_rect(viewport);
        let ui = &mut canvas_ui;
        let avail = ui.available_size();
        let scale = (avail.x / c.width as f32)
            .min(avail.y / c.height as f32)
            .min(1.5)
            * studio.zoom;
        let size = Vec2::new(c.width as f32 * scale, c.height as f32 * scale);
        let origin = ui.available_rect_before_wrap().center() - size * 0.5 + studio.alpha.pan;
        let canvas = Rect::from_min_size(origin, size).intersect(ui.clip_rect());
        if studio.alpha.tool == alpha::Tool::Select
            && !studio.dialog_open()
            && ctx.input(|i| i.pointer.primary_pressed())
        {
            if let Some(p) = ctx.pointer_hover_pos() {
                if ui.available_rect_before_wrap().contains(p)
                    && !canvas.contains(p)
                    && ctx.layer_id_at(p) == Some(ui.layer_id())
                {
                    studio.deselect_layers();
                }
            }
        }
        studio.ux.viewer_rect = Some(ui.available_rect_before_wrap());
        studio.ux.viewer_layer = Some(ui.layer_id());
        if let Some((source, point)) = project_drop {
            if canvas.contains(point)
                && ctx.layer_id_at(point) == Some(ui.layer_id())
                && !studio.dialog_open()
                && scale > 0.
            {
                studio.drop_instance_on_canvas(
                    &source,
                    [
                        ((point.x - origin.x) / scale) as f64,
                        ((point.y - origin.y) / scale) as f64,
                    ],
                );
                ctx.request_repaint();
                return;
            }
        }
        if let Some(texture) = studio
            .texture
            .as_ref()
            .filter(|_| studio.can_show_preview(d))
        {
            let hand_delta = if studio.alpha.tool == alpha::Tool::Hand {
                studio.alpha.gesture.map_or(Vec2::ZERO, |(a, b)| b - a)
            } else {
                Vec2::ZERO
            };
            let origin = ui.available_rect_before_wrap().center() - size * 0.5
                + studio.alpha.pan
                + hand_delta;
            let response = ui.put(
                Rect::from_min_size(origin, size),
                egui::Image::new((texture.id(), size)).sense(egui::Sense::click_and_drag()),
            );
            let rect = response.rect;
            studio.detail_preview(ui, d, origin, scale, canvas);
            if response.double_clicked()
                && studio.alpha.tool == alpha::Tool::Select
                && studio.authoring.live_layer.is_none()
            {
                let point = ctx.pointer_hover_pos().unwrap_or(rect.center());
                let local = [
                    ((point.x - rect.left()) / scale) as f64,
                    ((point.y - rect.top()) / scale) as f64,
                ];
                if let Some(layer) = c
                    .layer_order
                    .iter()
                    .rev()
                    .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
                    .find(|l| {
                        studio.hit_layer(d, l, local)
                            && l.source
                                .as_ref()
                                .and_then(|id| aetherflow_headless::text::source(d, id))
                                .is_some()
                    })
                {
                    studio.select_layer(&layer.id);
                    studio.begin_live_text();
                }
            }
            if ctx.input(|i| !i.events.is_empty()) {
                studio.pointer_trace.push(serde_json::json!({"pointer":ctx.input(|i|i.pointer.interact_pos().map(|p|[p.x,p.y])),"down":ctx.input(|i|i.pointer.primary_down()),"pointer_buttons":ctx.input(|i|i.events.iter().filter(|e|matches!(e,egui::Event::PointerButton{..})).map(|e|format!("{e:?}")).collect::<Vec<_>>()),"rect":[rect.min.x,rect.min.y,rect.max.x,rect.max.y],"drag_started":response.drag_started(),"dragged":response.dragged(),"drag_stopped":response.drag_stopped(),"total_delta":response.total_drag_delta().map(|v|[v.x,v.y])}));
                if studio.pointer_trace.len() > 100 {
                    studio.pointer_trace.remove(0);
                }
            }

            let selecting_before_events = studio.alpha.tool == alpha::Tool::Select;
            let tool_rect = if studio.alpha.tool == alpha::Tool::Hand {
                studio.ux.viewer_rect.unwrap_or(rect)
            } else {
                rect
            };
            if studio.authoring.live_layer.is_none() {
                studio.viewer_tool_events(ui, ctx, tool_rect, scale);
            }
            // Handle press/release positions directly as well as motion events:
            // a fast native drag can deliver its final motion with the release.
            let frame_nr = ctx.cumulative_frame_nr();
            if studio.authoring.live_layer.is_none()
                && selecting_before_events
                && studio.alpha.tool == alpha::Tool::Select
                && !studio.dialog_open()
                && studio.pointer_frame != Some(frame_nr)
            {
                studio.pointer_frame = Some(frame_nr);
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
                            studio.playing = false;
                            let picked_anchor = c
                                .layers
                                .iter()
                                .filter(|l| studio.selected_ids().contains(&l.id))
                                .find(|l| {
                                    let (p, _) = evaluate::layer_values(l, studio.time()).unwrap();
                                    let p = parenting::point(
                                        parenting::correction(d, l, studio.time()).unwrap(),
                                        p,
                                    );
                                    (rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                                        .distance(pos)
                                        < 9.
                                })
                                .cloned();
                            if let Some(layer) = picked_anchor {
                                studio.ux.anchor_drag = Some((layer, pos));
                                continue;
                            }
                            let mut handle = None;
                            for layer in c
                                .layers
                                .iter()
                                .filter(|l| studio.selected_ids().contains(&l.id) && !l.scene_3d)
                            {
                                let (p, _) = evaluate::layer_values(layer, studio.time()).unwrap();
                                let tr = evaluate::transform(layer, studio.time()).unwrap();
                                let (size, _) = evaluate::material(d, layer);
                                for corner in [[0., 0.], [size[0], 0.], size, [0., size[1]]] {
                                    let world = parenting::point(
                                        parenting::correction(d, layer, studio.time()).unwrap(),
                                        evaluate::world(corner, p, &tr),
                                    );
                                    if (rect.min
                                        + egui::vec2(world[0] as f32, world[1] as f32) * scale)
                                        .distance(pos)
                                        < 9.
                                    {
                                        handle = Some((layer.clone(), corner, pos));
                                        break;
                                    }
                                }
                            }
                            if handle.is_some() {
                                studio.authoring.scale_drag = handle;
                                continue;
                            }
                            let local = [
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64,
                            ];
                            let mut hit = false;
                            for id in c.layer_order.iter().rev() {
                                let l = c.layers.iter().find(|l| &l.id == id).unwrap();
                                if evaluate::layer_active(l, studio.time())
                                    && studio.hit_layer(d, l, local)
                                {
                                    hit = true;
                                    let mods = ctx.input(|i| i.modifiers);
                                    if mods.shift
                                        || mods.command
                                        || !studio.selected_ids().contains(id)
                                    {
                                        studio.select_with_modifiers(id, mods);
                                    }
                                    break;
                                }
                            }
                            if !hit {
                                studio.deselect_layers();
                            }
                            studio.drag = studio
                                .layer()
                                .map(|l| evaluate::layer_values(&l, studio.time()).unwrap().0);
                            studio.drag_origin = Some(pos);
                            studio.drag_delta = Vec2::ZERO;
                        }
                        egui::Event::PointerMoved(pos) => {
                            if let Some((_, _, point)) = &mut studio.authoring.scale_drag {
                                *point = pos;
                            }
                            if let Some((_, point)) = &mut studio.ux.anchor_drag {
                                *point = pos;
                            }
                            if let Some(origin) = studio.drag_origin {
                                studio.drag_delta = (pos - origin) / scale;
                            }
                        }
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            ..
                        } => {
                            if let Some((layer, corner, _)) = studio.authoring.scale_drag.take() {
                                let (size, _) = evaluate::material(d, &layer);
                                let (point, value) = preview::scale_corner(
                                    &layer,
                                    studio.time(),
                                    corner,
                                    size,
                                    parenting::point(
                                        parenting::inverse(
                                            parenting::correction(d, &layer, studio.time())
                                                .unwrap(),
                                        )
                                        .unwrap(),
                                        [
                                            ((pos.x - rect.left()) / scale) as f64,
                                            ((pos.y - rect.top()) / scale) as f64,
                                        ],
                                    ),
                                    ctx.input(|i| i.modifiers.shift),
                                );
                                if studio.flush_fields() {
                                    studio.apply(vec![
                                        editor::property(
                                            &layer,
                                            "position",
                                            serde_json::json!(point),
                                            studio.time(),
                                            false,
                                        ),
                                        editor::property(
                                            &layer,
                                            "scale",
                                            serde_json::json!(value),
                                            studio.time(),
                                            false,
                                        ),
                                    ]);
                                }
                            }
                            if let Some((layer, _)) = studio.ux.anchor_drag.take() {
                                studio.move_anchor_world(
                                    &layer,
                                    parenting::point(
                                        parenting::inverse(
                                            parenting::correction(d, &layer, studio.time())
                                                .unwrap(),
                                        )
                                        .unwrap(),
                                        [
                                            ((pos.x - rect.left()) / scale) as f64,
                                            ((pos.y - rect.top()) / scale) as f64,
                                        ],
                                    ),
                                );
                            }
                            if let (Some(origin), Some(p)) =
                                (studio.drag_origin.take(), studio.drag.take())
                            {
                                let delta = (pos - origin) / scale;
                                if delta.length() > 0.5 {
                                    studio.set_position([
                                        p[0] + delta.x as f64,
                                        p[1] + delta.y as f64,
                                    ]);
                                }
                            }
                            studio.drag_delta = Vec2::ZERO;
                        }
                        _ => {}
                    }
                }
            }
            let selected = studio.selected_ids();
            for l in c
                .layers
                .iter()
                .filter(|l| selected.contains(&l.id) && !workspace::is_audio(d, l))
            {
                let (mut p, _) = evaluate::layer_values(l, studio.time()).unwrap();
                let delta = if studio.drag.is_some() {
                    studio.drag_delta
                } else {
                    Vec2::ZERO
                };
                let mut tr = evaluate::transform(l, studio.time()).unwrap();
                let (size, _) = evaluate::material(d, l);
                if let Some((layer, corner, pos)) = studio
                    .authoring
                    .scale_drag
                    .as_ref()
                    .filter(|(layer, _, _)| layer.id == l.id)
                {
                    let (point, value) = preview::scale_corner(
                        layer,
                        studio.time(),
                        *corner,
                        size,
                        parenting::point(
                            parenting::inverse(
                                parenting::correction(d, layer, studio.time()).unwrap(),
                            )
                            .unwrap(),
                            [
                                ((pos.x - rect.left()) / scale) as f64,
                                ((pos.y - rect.top()) / scale) as f64,
                            ],
                        ),
                        ctx.input(|i| i.modifiers.shift),
                    );
                    p = point;
                    tr.scale = value;
                }
                let points: Vec<_> = [[0., 0.], [size[0], 0.], size, [0., size[1]], [0., 0.]]
                    .iter()
                    .map(|corner| {
                        let world = parenting::point(
                            parenting::correction(d, l, studio.time()).unwrap(),
                            evaluate::world(*corner, p, &tr),
                        );
                        rect.min
                            + egui::vec2(world[0] as f32 + delta.x, world[1] as f32 + delta.y)
                                * scale
                    })
                    .collect();
                if !l.scene_3d {
                    for point in points.iter().take(4) {
                        ui.painter().rect_filled(
                            Rect::from_center_size(*point, Vec2::splat(7.)),
                            1.,
                            Color32::WHITE,
                        );
                    }
                }
                ui.painter().add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5, Color32::from_rgb(215, 196, 255)),
                ));
                let p = parenting::point(parenting::correction(d, l, studio.time()).unwrap(), p);
                let anchor = studio
                    .ux
                    .anchor_drag
                    .as_ref()
                    .filter(|(layer, _)| layer.id == l.id)
                    .map_or(
                        rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale,
                        |(_, point)| *point,
                    );
                ui.painter()
                    .circle_stroke(anchor, 5., egui::Stroke::new(1., Color32::WHITE));
                for delta in [egui::vec2(8., 0.), egui::vec2(0., 8.)] {
                    ui.painter().line_segment(
                        [anchor - delta, anchor + delta],
                        egui::Stroke::new(1., Color32::WHITE),
                    );
                }
            }
        } else {
            ui.label("Preparing preview…");
        }
        studio.comp_guides(ui, Rect::from_min_size(origin, size));
        studio.canvas_authoring(ui, d, Rect::from_min_size(origin, size), scale);
        studio.live_text_overlay(ui, d, Rect::from_min_size(origin, size), scale);
        studio.project_drag_feedback(ui, d, canvas, scale);
    }
    fn can_show_preview(&self, doc: &Document) -> bool {
        self.shown.is_some_and(|(sid, _, _)| {
            sid == self.session.snapshot().session_id
                && self.preview_composition.as_ref() == Some(&doc.composition().id)
        })
    }
    fn ensure_selection(&mut self) {
        if !self.selected.is_empty() && self.layer().is_none() {
            self.selected = self
                .session
                .snapshot()
                .document
                .composition()
                .layer_order
                .last()
                .unwrap()
                .clone();
        }
    }
    fn dialog_open(&self) -> bool {
        self.ux.preferences_open
            || self.ux.project_settings
            || self.alpha.project_new_folder
            || self.item_editor.is_some()
            || self.settings.is_some()
            || self.key_editor.is_some()
            || self.export_dialog
            || self.pending.is_some()
    }
    fn inspector_ui(
        &mut self,
        ui: &mut egui::Ui,
        c: &aetherflow_headless::document::Composition,
        frames: i64,
    ) {
        if self.project_comp_properties(ui) {
            return;
        }
        if self.layer().and_then(|l| l.source).is_some_and(|id| {
            self.session
                .snapshot()
                .document
                .extensions
                .get("org.aetherflow.text")
                .and_then(|v| v.get(&id))
                .is_some()
        }) && ui.button("Edit text…").clicked()
        {
            self.open_text_editor(true);
        }
        if self
            .layer()
            .and_then(|l| l.source)
            .and_then(|id| {
                aetherflow_headless::text::source(&self.session.snapshot().document, &id)
            })
            .is_some()
        {
            egui::CollapsingHeader::new("Font")
                .default_open(true)
                .show(ui, |ui| self.font_panel(ui));
        }
        ui.separator();
        self.pen_properties(ui);
        if self.layer().is_none() {
            ui.label("Select a layer to edit.");
            return;
        }
        let inline_source = self.layer().is_some_and(|l| l.source.is_none());
        ui.label("Name");
        if ui.text_edit_singleline(&mut self.name).changed() {
            self.playing = false;
        }
        if let Some(layer) = self
            .layer()
            .filter(|l| workspace::is_audio(&self.session.snapshot().document, l))
        {
            ui.add_space(8.);
            ui.strong("Audio");
            if ui
                .add(egui::Slider::new(&mut self.opacity, 0.0..=1.0).text("Volume"))
                .changed()
            {
                self.playing = false;
            }
            if ui.button("Apply changes").clicked() {
                self.apply_fields();
            }
            ui.horizontal(|ui| {
                ui.label("Volume keys");
                self.key_controls(ui, &layer, "opacity");
            });
            if let Some(track) = layer.tracks.iter().find(|t| t.property == "opacity") {
                let mut mode = track.interpolation.clone();
                egui::ComboBox::from_id_salt("volume_interpolation")
                    .selected_text(&mode)
                    .show_ui(ui, |ui| {
                        for choice in ["linear", "smooth", "hold"] {
                            ui.selectable_value(&mut mode, choice.into(), choice);
                        }
                    });
                if mode != track.interpolation && self.flush_fields() {
                    if let Ok(command) = editor::interpolation(
                        &self.session.snapshot().document,
                        &layer.id,
                        "opacity",
                        &mode,
                    ) {
                        self.apply(vec![command]);
                    }
                }
            }
            ui.small("The layer checkbox mutes or enables audio.");
            return;
        }
        if let Some(layer) = self.layer().filter(|l| l.camera.is_some()) {
            self.object_controls(ui);
            self.graph_controls(ui, &layer);
            return;
        }
        egui::CollapsingHeader::new("Transform")
            .id_salt((self.selected.clone(), "inspector-transform"))
            .default_open(true)
            .show_unindented(ui, |ui| {
                self.object_controls(ui);
                icons::property_row(ui, "Position", |ui| {
                    for (value, label) in self.position.iter_mut().zip(["X ", "Y "]) {
                        if ui
                            .add_sized(
                                [52., 18.],
                                icons::Number::new(value).prefix(label).speed(1.),
                            )
                            .changed()
                        {
                            self.playing = false;
                        }
                    }
                });
                icons::property_row(ui, "Size", |ui| {
                    ui.add_enabled_ui(inline_source, |ui| {
                        for (value, label) in self.size.iter_mut().zip(["W ", "H "]) {
                            if ui
                                .add_sized(
                                    [52., 18.],
                                    icons::Number::new(value).prefix(label).range(1.0..=10000.),
                                )
                                .changed()
                            {
                                self.playing = false;
                            }
                        }
                    });
                });
                if ui
                    .add(egui::Slider::new(&mut self.opacity, 0.0..=1.0).text("Opacity"))
                    .changed()
                {
                    self.playing = false;
                }
                ui.add_enabled_ui(inline_source, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        if ui
                            .color_edit_button_srgba_unmultiplied(&mut self.color)
                            .changed()
                        {
                            self.playing = false;
                        }
                    });
                });
                self.transform_controls(ui);
            });
        if ui.button("Apply changes").clicked() {
            self.apply_fields();
        }
        ui.horizontal(|ui| {
            if ui.button("Center").clicked() && self.flush_fields() {
                let doc = self.session.snapshot().document;
                let l = self.layer().unwrap();
                let (size, _) = evaluate::material(&doc, &l);
                let tr = evaluate::transform(&l, self.time()).unwrap();
                let offset = evaluate::world([size[0] / 2., size[1] / 2.], [0., 0.], &tr);
                self.set_position([
                    c.width as f64 / 2. - offset[0],
                    c.height as f64 / 2. - offset[1],
                ]);
            }
            if ui.button("Fill canvas").clicked() && self.flush_fields() {
                let doc = self.session.snapshot().document;
                let l = self.layer().unwrap();
                let (size, _) = evaluate::material(&doc, &l);
                self.apply(vec![
                    editor::property(
                        &l,
                        "scale",
                        serde_json::json!([c.width as f64 / size[0], c.height as f64 / size[1]]),
                        self.time(),
                        false,
                    ),
                    editor::property(&l, "rotation", serde_json::json!(0.), self.time(), false),
                    editor::property(
                        &l,
                        "anchor",
                        serde_json::json!([0., 0.]),
                        self.time(),
                        false,
                    ),
                    editor::property(
                        &l,
                        "position",
                        serde_json::json!([0., 0.]),
                        self.time(),
                        false,
                    ),
                ]);
            }
        });
        ui.separator();
        ui.strong("Animation");
        ui.small(format!("Keys at frame {}", self.frame));
        if let Some(layer) = self.layer() {
            egui::Grid::new("property_key_navigation")
                .num_columns(2)
                .show(ui, |ui| {
                    for property in aetherflow_headless::document::PROPERTIES {
                        ui.label(match property {
                            "position" => "Position",
                            "anchor" => "Anchor",
                            "scale" => "Scale",
                            "rotation" => "Rotation",
                            _ => "Opacity",
                        });
                        ui.horizontal(|ui| self.key_controls(ui, &layer, property));
                        ui.end_row();
                    }
                });
        }
        if ui.button("Delete keys here").clicked() && self.flush_fields() {
            self.delete_keys();
        }

        if let Some(l) = self.layer() {
            self.graph_controls(ui, &l);
            ui.separator();
            ui.collapsing("Keyframe list", |ui| {
                for track in &l.tracks {
                    for key in &track.keys {
                        let key_frame = key.time.seconds() * c.fps.seconds();
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("{} · {:.2}", track.property, key_frame))
                                .clicked()
                                && self.flush_fields()
                            {
                                self.playing = false;
                                self.frame = (key_frame.round() as i64).clamp(0, frames - 1);
                            }
                            if ui
                                .button("Edit")
                                .on_hover_text(format!(
                                    "Edit {} key at frame {:.2}",
                                    track.property, key_frame
                                ))
                                .clicked()
                                && self.flush_fields()
                            {
                                let snap = self.session.snapshot();
                                let fresh = snap
                                    .document
                                    .composition()
                                    .layers
                                    .iter()
                                    .find(|x| x.id == l.id)
                                    .unwrap();
                                if let Some(value) = fresh
                                    .tracks
                                    .iter()
                                    .find(|t| t.property == track.property)
                                    .and_then(|t| {
                                        t.keys.iter().find(|k| k.time.compare(key.time).is_eq())
                                    })
                                {
                                    self.playing = false;
                                    self.key_editor = Some(KeyDraft {
                                        layer: l.id.clone(),
                                        property: track.property.clone(),
                                        original_time: key.time,
                                        original_frame: key_frame,
                                        frame: key_frame,
                                        position: if ["position", "anchor", "scale"]
                                            .contains(&track.property.as_str())
                                        {
                                            aetherflow_headless::document::position(&value.value)
                                                .unwrap()
                                        } else {
                                            [0.; 2]
                                        },
                                        opacity: if ["opacity", "rotation"]
                                            .contains(&track.property.as_str())
                                        {
                                            value.value.as_f64().unwrap()
                                        } else {
                                            1.
                                        },
                                        session_id: snap.session_id,
                                        revision: snap.revision,
                                        error: String::new(),
                                    });
                                }
                            }
                        });
                    }
                }
                if l.tracks.is_empty() {
                    ui.label("No keyframes on this layer");
                }
            });
        }
        self.mask_controls(ui);
        self.effects_controls(ui);
    }
    fn key_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.key_editor.take() else {
            return;
        };
        let mut keep = true;
        egui::Modal::new(egui::Id::new("key_editor")).show(ctx, |ui| {
            ui.heading(format!("Edit {} key", draft.property));
            ui.add(
                icons::Number::new(&mut draft.frame)
                    .prefix("Frame ")
                    .speed(0.1),
            );
            ui.small("Fractional frames are supported to 0.001 frame when retimed.");
            if ["position", "anchor", "scale"].contains(&draft.property.as_str()) {
                ui.horizontal(|ui| {
                    ui.add(icons::Number::new(&mut draft.position[0]).prefix("X "));
                    ui.add(icons::Number::new(&mut draft.position[1]).prefix("Y "));
                });
            } else {
                if draft.property == "opacity" {
                    ui.add(
                        egui::Slider::new(&mut draft.opacity, 0.0..=1.).text("Opacity / volume"),
                    );
                } else {
                    ui.add(icons::Number::new(&mut draft.opacity).prefix(
                        if draft.property == "rotation"
                            || draft.property.starts_with("objectRotation")
                        {
                            "Degrees "
                        } else {
                            "Value "
                        },
                    ));
                }
            }
            if !draft.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &draft.error);
            }
            ui.horizontal(|ui| {
                let apply = ui.button("Apply key").clicked();
                let remove = ui.button("Delete key").clicked();
                if apply || remove {
                    let snap = self.session.snapshot();
                    let result = (|| -> aetherflow_headless::Result<Vec<Command>> {
                        if snap.session_id != draft.session_id || snap.revision != draft.revision {
                            return Err(aetherflow_headless::error(
                                "REVISION_CONFLICT",
                                "key",
                                "document changed; reopen the key editor",
                            ));
                        }
                        let c = snap.document.composition();
                        let l = c.layers.iter().find(|l| l.id == draft.layer).unwrap();
                        let mut track = l
                            .tracks
                            .iter()
                            .find(|t| t.property == draft.property)
                            .unwrap()
                            .clone();
                        let index = track
                            .keys
                            .iter()
                            .position(|k| k.time.compare(draft.original_time).is_eq())
                            .unwrap();
                        if remove {
                            let removed = track.keys.remove(index);
                            if track.keys.is_empty() {
                                return Ok(vec![
                                    Command::RemoveTrack {
                                        layer: l.id.clone(),
                                        property: draft.property.clone(),
                                    },
                                    Command::Property {
                                        layer: l.id.clone(),
                                        property: draft.property.clone(),
                                        value: removed.value,
                                    },
                                ]);
                            }
                        } else {
                            if !draft.frame.is_finite()
                                || draft.frame.abs() > 86400. * c.fps.seconds()
                                || (l.timing.is_none() && draft.frame < 0.)
                            {
                                return Err(aetherflow_headless::error(
                                    "INVALID_TIME",
                                    "key",
                                    "frame is outside the timeline",
                                ));
                            }
                            if draft.frame != draft.original_frame {
                                track.keys[index].time = Time::wide(
                                    (draft.frame * 1000.).round() as i128 * c.fps.den as i128,
                                    1000 * c.fps.num as i128,
                                )?;
                            }
                            track.keys[index].value = if ["position", "anchor", "scale"]
                                .contains(&draft.property.as_str())
                            {
                                serde_json::json!(draft.position)
                            } else {
                                serde_json::json!(draft.opacity)
                            };
                            track.keys.sort_by(|a, b| a.time.compare(b.time));
                        }
                        Ok(vec![Command::Track {
                            layer: l.id.clone(),
                            value: track,
                        }])
                    })();
                    match result.and_then(|commands| self.session.apply(draft.revision, &commands))
                    {
                        Ok(_) => {
                            self.fields_for = None;
                            self.edit_started = Some(Instant::now());
                            self.status = "Key updated · Cmd+Z to undo".into();
                            keep = false;
                        }
                        Err(e) => draft.error = e.to_string(),
                    }
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            self.key_editor = Some(draft);
        }
    }
    fn duplicate(&mut self) {
        self.duplicate_focused_selection();
    }
    fn open_settings(&mut self) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let c = self.session.snapshot().document.composition().clone();
        self.settings = Some(CompositionDraft {
            name: c.name,
            width: c.width,
            height: c.height,
            fps: c.fps,
            seconds: c.duration.seconds(),
            error: String::new(),
        });
    }
    fn settings_ui(&mut self, ctx: &egui::Context) {
        let Some(mut settings) = self.settings.take() else {
            return;
        };
        let mut keep = true;
        egui::Modal::new(egui::Id::new("composition_settings")).show(ctx, |ui| {
            ui.heading("Composition settings");
            ui.label("Name"); ui.text_edit_singleline(&mut settings.name);
            ui.horizontal(|ui| {
                for (label, width, height) in [("HD",1280,720),("Full HD",1920,1080),("Square",1080,1080),("Portrait",1080,1920)] {
                    if ui.button(label).clicked() { settings.width = width; settings.height = height; }
                }
            });
            ui.horizontal(|ui| {
                ui.add(icons::Number::new(&mut settings.width).prefix("Width ").range(1..=4096));
                ui.add(icons::Number::new(&mut settings.height).prefix("Height ").range(1..=4096));
            });
            egui::ComboBox::from_label("Frame rate").selected_text(format!("{:.3} fps", settings.fps.seconds())).show_ui(ui, |ui| {
                for (num,den,label) in [(24,1,"24"),(25,1,"25"),(30,1,"30"),(60,1,"60"),(24000,1001,"23.976"),(30000,1001,"29.97"),(60000,1001,"59.94")] {
                    ui.selectable_value(&mut settings.fps, Time::new(num,den).unwrap(), label);
                }
            });
            ui.horizontal(|ui| { ui.label("Composition duration"); ui.add(icons::Number::new(&mut settings.seconds).suffix(" seconds").range(0.001..=3600.).speed(0.1)); ui.small(format!("{} frames", (settings.seconds * settings.fps.seconds()).ceil() as i64)); });
            ui.small("Layers keep their size and position. A shorter duration must still contain every keyframe.");
            if !settings.error.is_empty() { ui.colored_label(Color32::LIGHT_RED, &settings.error); }
            ui.horizontal(|ui| {
                if ui.button("Apply composition").clicked() {
                    let duration = Time::new((settings.seconds * 1000.).round() as i64,1000);
                    let result = duration.and_then(|duration| {
                        let command = Command::CompositionSettings { name: settings.name.clone(), width: settings.width,
                            height: settings.height, fps: settings.fps, duration };
                        let mut scratch = Session::new(self.session.snapshot().document)?;
                        scratch.apply(0, std::slice::from_ref(&command))?;
                        editor::timeline_frames(&scratch.snapshot().document)?;
                        Ok(command)
                    });
                    match result {
                        Ok(command) => { self.apply(vec![command]); self.frame = 0; keep = false; }
                        Err(e) => settings.error = e.to_string(),
                    }
                }
                if ui.button("Cancel").clicked() { keep = false; }
            });
        });
        if keep {
            self.settings = Some(settings);
        }
    }
    fn poll_export(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.export_job {
            match job.result.try_recv() {
                Ok(result) => {
                    self.status = match result {
                        Ok(report) => format!(
                            "Export {} · {} frames · {}",
                            report.status,
                            report.completed_frames,
                            job.path.display()
                        ),
                        Err(e) => format!("Export failed: {e}"),
                    };
                    self.alpha
                        .render_history
                        .push((job.path.clone(), self.status.clone()));
                    self.last_export = Some(job.path.clone());
                    self.export_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "Export worker stopped; output may be incomplete".into();
                    self.export_job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
    }
    fn export_ui(&mut self, ctx: &egui::Context) {
        if !self.export_dialog {
            return;
        }
        egui::Modal::new(egui::Id::new("export_sequence")).show(ctx, |ui| {
            ui.heading("Export animation");
            ui.label("PNG image sequence · full color and transparency");
            let movie_available = movie::helper().is_some() && snap_dimensions_even(&self.session.snapshot().document);
            ui.add_enabled(movie_available, egui::Checkbox::new(&mut self.include_movie, "Also encode video"));
            if self.include_movie { egui::ComboBox::from_id_salt("video_codec").selected_text(self.alpha.codec.label()).show_ui(ui,|ui| {for codec in movie::Codec::ALL {ui.selectable_value(&mut self.alpha.codec,codec,codec.label());}}); }
            ui.small("H.264 and ProRes 422 flatten transparency over black. ProRes 4444 retains alpha. Current video source precision is 8-bit RGBA; even dimensions required.");
            let snap = self.session.snapshot();
            let c = snap.document.composition();
            let frames = editor::timeline_frames(&snap.document).unwrap();
            ui.horizontal(|ui| {
                ui.add(icons::Number::new(&mut self.export_first).prefix("First frame ").range(0..=frames-1));
                ui.add(icons::Number::new(&mut self.export_last).prefix("Last frame ").range(0..=frames-1));
            });
            let count = (self.export_last - self.export_first + 1).max(0);
            ui.label(format!("{count} frames · {:.3} fps · {} × {}", c.fps.seconds(), c.width, c.height));
            ui.small(format!("Uncompressed pixels: about {:.1} MB; actual PNG size varies. Up to 3,600 frames per export.", count as f64 * c.width as f64 * c.height as f64 * 4. / 1_000_000.));
            ui.small("Choose a folder. A new subfolder will contain the frames, timing manifest and source project. You can keep editing during export.");
            let valid = export::validate_range(&snap.document, self.export_first, self.export_last);
            if let Err(e) = &valid { ui.colored_label(Color32::LIGHT_RED, e.to_string()); }
            ui.horizontal(|ui| {
                if ui.add_enabled(valid.is_ok() && self.alpha.queue.len()<32, egui::Button::new("Add to render queue")).clicked() {
                    if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
                        let path = parent.join(format!("AetherFlow Export {stamp}"));
                        self.alpha.queue.push_back(alpha::QueuedRender { document:snap.document.clone(),revision:snap.revision,path,first:self.export_first,last:self.export_last,movie:self.include_movie && movie_available,codec:self.alpha.codec });
                        self.alpha.queue_open=true;
                        self.ux.prefs.hidden_panels.remove("Render Queue");
                        self.alpha.queue_running=true;
                        self.export_dialog = false;
                    }
                }
                if ui.button("Cancel").clicked() { self.export_dialog = false; }
            });
        });
    }
    fn time(&self) -> Time {
        evaluate::frame_time(self.session.snapshot().document.composition(), self.frame).unwrap()
    }
    fn apply(&mut self, commands: Vec<Command>) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        match self.session.apply(self.session.revision(), &commands) {
            Ok(_) => {
                self.ensure_selection();
                self.fields_for = None;
                self.edit_started = Some(Instant::now());
                self.status = "Edit applied · Cmd+Z to undo".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn history(&mut self, redo: bool) {
        if self.pen_history(redo) {
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let r = if redo {
            self.session.redo(self.session.revision())
        } else {
            self.session.undo(self.session.revision())
        };
        match r {
            Ok(_) => {
                self.ensure_selection();
                self.sync_pen();
                self.playing = false;
                self.frame = self
                    .frame
                    .min(editor::timeline_frames(&self.session.snapshot().document).unwrap() - 1);
                self.fields_for = None;
                self.edit_started = Some(Instant::now());
                self.status = if redo { "Redone" } else { "Undone" }.into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn action(&mut self, a: Action, ctx: &egui::Context) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        if self.session.dirty() {
            self.pending = Some(a);
        } else {
            self.perform(a, ctx);
        }
    }
    fn perform(&mut self, a: Action, ctx: &egui::Context) {
        match a {
            Action::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::New => {
                self.session = Session::new(editor::blank()).unwrap();
                self.selected = self
                    .session
                    .snapshot()
                    .document
                    .composition()
                    .layer_order
                    .last()
                    .unwrap()
                    .clone();
                self.target = None;
                self.frame = 0;
                self.playing = false;
                self.fields_for = None;
                self.requested = None;
                self.shown = None;
                self.texture = None;
                self.edit_started = None;
                self.status = "New unsaved composition".into();
            }
            Action::Example(doc) => {
                self.selected = doc.composition().layer_order.last().unwrap().clone();
                self.session = Session::new(*doc).unwrap();
                self.target = None;
                self.frame = 0;
                self.playing = false;
                self.fields_for = None;
                self.requested = None;
                self.shown = None;
                self.texture = None;
                self.edit_started = None;
                self.status = "Example opened as an unsaved composition".into();
            }
            Action::Open(path) => match storage::open(&path).and_then(|d| {
                editor::timeline_frames(&d)?;
                Ok(d)
            }) {
                Ok(d) => match storage::SaveTarget::new(path.clone()) {
                    Ok(t) => {
                        self.selected = d.composition().layer_order.last().unwrap().clone();
                        self.session = Session::new(d).unwrap();
                        let snap = self.session.snapshot();
                        self.session.saved(&snap);
                        self.path = path.display().to_string();
                        self.target = Some((self.path.clone(), t));
                        self.frame = 0;
                        self.playing = false;
                        self.fields_for = None;
                        self.requested = None;
                        self.shown = None;
                        self.texture = None;
                        self.edit_started = None;
                        self.status = "Project opened".into();
                    }
                    Err(e) => self.status = e.to_string(),
                },
                Err(e) => self.status = e.to_string(),
            },
        }
    }
    fn file_dialog(&self) -> rfd::FileDialog {
        let path = PathBuf::from(&self.path);
        rfd::FileDialog::new()
            .add_filter("AetherFlow project", &["json"])
            .set_directory(path.parent().unwrap_or(std::path::Path::new(".")))
            .set_file_name(path.file_name().unwrap_or_default().to_string_lossy())
    }
    fn choose_open(&mut self, ctx: &egui::Context) {
        self.playing = false;
        if let Some(path) = self.file_dialog().pick_file() {
            self.action(Action::Open(path), ctx);
        }
    }
    fn save(&mut self, save_as: bool) -> bool {
        self.playing = false;
        if !self.flush_fields() {
            return false;
        }
        if save_as || self.target.is_none() {
            let Some(path) = self.file_dialog().save_file() else {
                self.status = "Save cancelled".into();
                return false;
            };
            // Keep the existing path and conflict baseline until the new write succeeds.
            // Re-selecting the current path must not bypass external-change protection.
            if path != std::path::Path::new(&self.path) || self.target.is_none() {
                let snap = self.session.snapshot();
                let result = storage::SaveTarget::new(path.clone()).and_then(|mut target| {
                    target.save(&snap.document, storage::Fault::None)?;
                    Ok(target)
                });
                return match result {
                    Ok(target) => {
                        self.path = path.display().to_string();
                        self.target = Some((self.path.clone(), target));
                        self.session.saved(&snap);
                        self.status = "Saved".into();
                        true
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        false
                    }
                };
            }
        }
        let snap = self.session.snapshot();
        match self
            .target
            .as_mut()
            .unwrap()
            .1
            .save(&snap.document, storage::Fault::None)
        {
            Ok(()) => {
                self.session.saved(&snap);
                self.status = "Saved".into();
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }
    fn flush_fields(&mut self) -> bool {
        let snap = self.session.snapshot();
        if let Some((sid, rev, frame, layer)) = self.fields_for.clone() {
            if sid == snap.session_id && rev == snap.revision {
                let next_frame = self.frame;
                let next_layer = self.selected.clone();
                self.frame = frame;
                self.selected = layer;
                if !self.apply_fields() {
                    return false;
                }
                self.frame = next_frame;
                self.selected = next_layer;
            }
        }
        true
    }
    fn select_layer(&mut self, id: &str) {
        self.ux.inspector_project = false;
        if self.selected != id {
            self.authoring.live_layer = None;
            self.authoring.text = None;
        }
        if self.flush_fields() {
            self.selected = id.to_owned();
            self.ux.selected.clear();
            self.ux.selected.insert(id.into());
            self.fields_for = None;
        }
    }
    fn layer(&self) -> Option<Layer> {
        self.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == self.selected)
            .cloned()
    }
    fn set_position(&mut self, p: [f64; 2]) {
        let Some(primary) = self.layer() else {
            return;
        };
        let current = evaluate::layer_values(&primary, self.time()).unwrap().0;
        let delta = [p[0] - current[0], p[1] - current[1]];
        let ids = self.selected_ids();
        let doc = self.session.snapshot().document;
        let commands = doc
            .composition()
            .layers
            .iter()
            .filter(|l| {
                if !ids.contains(&l.id) {
                    return false;
                }
                let mut next = parenting::link(&doc, &l.id).and_then(|p| p.parent);
                while let Some(id) = next {
                    if ids.contains(&id) {
                        return false;
                    }
                    next = parenting::link(&doc, &id).and_then(|p| p.parent);
                }
                true
            })
            .map(|l| {
                let value = evaluate::layer_values(l, self.time()).unwrap().0;
                let inv = parenting::inverse(parenting::correction(&doc, l, self.time()).unwrap())
                    .unwrap();
                let zero = parenting::point(inv, [0., 0.]);
                let moved = parenting::point(inv, delta);
                let delta = [moved[0] - zero[0], moved[1] - zero[1]];
                editor::property(
                    l,
                    "position",
                    serde_json::json!([value[0] + delta[0], value[1] + delta[1]]),
                    self.time(),
                    false,
                )
            })
            .collect();
        self.apply(commands);
    }
    fn sync_fields(&mut self) {
        // Commit drafts in their original layer/time context before navigation.
        // Invalid drafts keep that context visible so the user can correct them.
        if let Some((sid, rev, old_frame, old_layer)) = self.fields_for.clone() {
            let snap = self.session.snapshot();
            if sid == snap.session_id
                && rev == snap.revision
                && (old_frame != self.frame || old_layer != self.selected)
            {
                let next_frame = self.frame;
                let next_layer = self.selected.clone();
                self.frame = old_frame;
                self.selected = old_layer;
                if !self.apply_fields() {
                    self.playing = false;
                    return;
                }
                self.frame = next_frame;
                self.selected = next_layer;
            }
        }
        let snap = self.session.snapshot();
        let key = (
            snap.session_id,
            snap.revision,
            self.frame,
            self.selected.clone(),
        );
        if self.fields_for.as_ref() == Some(&key) {
            return;
        }
        if let Some(l) = self.layer() {
            let (p, o) = evaluate::layer_values(&l, self.time()).unwrap();
            self.name = l.name.clone();
            self.position = p;
            self.opacity = o;
            self.size = l.size;
            let tr = evaluate::transform(&l, self.time()).unwrap();
            self.rotation = tr.rotation;
            self.scale = tr.scale;
            self.anchor = tr.anchor;
            let im = render::Image {
                width: 1,
                height: 1,
                time: self.time(),
                pixels: vec![[
                    l.color_linear[0] as f32,
                    l.color_linear[1] as f32,
                    l.color_linear[2] as f32,
                    1.,
                ]],
            };
            self.color.copy_from_slice(&render::rgba8(&im));
            self.color[3] = (l.color_linear[3] * 255.).round() as u8;
        }
        self.fields_for = Some(key);
    }
    fn apply_fields(&mut self) -> bool {
        if let Some(l) = self.layer() {
            let t = self.time();
            let (position, opacity) = evaluate::layer_values(&l, t).unwrap();
            let mut commands = vec![
                Command::Name {
                    layer: l.id.clone(),
                    value: self.name.clone(),
                },
                Command::Size {
                    layer: l.id.clone(),
                    value: self.size,
                },
            ];
            let im = render::Image {
                width: 1,
                height: 1,
                time: t,
                pixels: vec![[
                    l.color_linear[0] as f32,
                    l.color_linear[1] as f32,
                    l.color_linear[2] as f32,
                    1.,
                ]],
            };
            let mut original = render::rgba8(&im);
            original[3] = (l.color_linear[3] * 255.).round() as u8;
            if original != self.color {
                commands.push(Command::Color {
                    layer: l.id.clone(),
                    value: [
                        linear(self.color[0] as f64 / 255.),
                        linear(self.color[1] as f64 / 255.),
                        linear(self.color[2] as f64 / 255.),
                        self.color[3] as f64 / 255.,
                    ],
                });
            }
            if self.position != position {
                commands.push(editor::property(
                    &l,
                    "position",
                    serde_json::json!(self.position),
                    t,
                    false,
                ));
            }
            if self.opacity != opacity {
                commands.push(editor::property(
                    &l,
                    "opacity",
                    serde_json::json!(self.opacity),
                    t,
                    false,
                ));
            }
            let tr = evaluate::transform(&l, t).unwrap();
            for (property, value, original) in [
                (
                    "rotation",
                    serde_json::json!(self.rotation),
                    serde_json::json!(tr.rotation),
                ),
                (
                    "scale",
                    serde_json::json!(self.scale),
                    serde_json::json!(tr.scale),
                ),
                (
                    "anchor",
                    serde_json::json!(self.anchor),
                    serde_json::json!(tr.anchor),
                ),
            ] {
                if value != original {
                    commands.push(editor::property(&l, property, value, t, false));
                }
            }
            let before = self.session.revision();
            match self.session.apply(before, &commands) {
                Ok(_) => {
                    if self.session.revision() != before {
                        self.playing = false;
                        self.edit_started = Some(Instant::now());
                        self.status = "Inspector changes applied · Cmd+Z to undo".into();
                    }
                    self.fields_for = None;
                }
                Err(e) => {
                    self.status = e.to_string();
                    return false;
                }
            }
        }
        true
    }
    fn delete_keys(&mut self) {
        if let Some(l) = self.layer() {
            let t = self.time();
            let mut commands = vec![];
            for track in &l.tracks {
                if track.keys.iter().any(|k| k.time.compare(t).is_eq()) {
                    let mut next = track.clone();
                    next.keys.retain(|k| !k.time.compare(t).is_eq());
                    if next.keys.is_empty() {
                        commands.push(Command::RemoveTrack {
                            layer: l.id.clone(),
                            property: track.property.clone(),
                        });
                        commands.push(Command::Property {
                            layer: l.id.clone(),
                            property: track.property.clone(),
                            value: evaluate::value(&l, &track.property, t).unwrap(),
                        });
                    } else {
                        commands.push(Command::Track {
                            layer: l.id.clone(),
                            value: next,
                        });
                    }
                }
            }
            self.apply(commands);
        }
    }
    fn add(&mut self) {
        let snap = self.session.snapshot();
        let id = editor::unique_layer_id(&snap.document);
        let c = snap.document.composition();
        let l = Layer {
            camera: None,
            matte: None,
            timing: None,
            object_transform: None,
            shape: None,
            masks: vec![],
            scene_3d: false,
            source: None,
            transform: Default::default(),
            effects: vec![],
            id: id.clone(),
            kind: "solid".into(),
            name: "New solid".into(),
            size: [120., 90.],
            color_linear: [0.95, 0.35, 0.12, 1.],
            position: [(c.width as f64 - 120.) / 2., (c.height as f64 - 90.) / 2.],
            opacity: 1.,
            visible: true,
            blend: "normal".into(),
            tracks: vec![],
        };
        let before = self.session.revision();
        self.apply(vec![Command::AddSolid { value: Box::new(l) }]);
        if self.session.revision() != before {
            self.selected = id;
        }
    }
    fn request_render(&mut self, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let key = (snap.session_id, snap.revision, self.frame);
        self.preview_cache
            .reset_scope((snap.session_id, snap.revision));
        while let Ok(r) = self.rx.try_recv() {
            if r.generation != self.preview_cache.generation
                || (r.session, r.revision) != (key.0, key.1)
            {
                self.stale_count += 1;
                continue;
            }
            if self.requested == Some((r.session, r.revision, r.frame)) {
                self.requested = None;
            }
            match r.result {
                Ok((image, backend)) => {
                    let texture = ctx.load_texture(
                        format!("preview-{}", r.frame),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.preview_cache.insert(r.frame, texture.clone());
                    if preview_matches(
                        (r.session, r.revision, r.frame),
                        key,
                        self.playing || self.timeline_scrub || self.authoring.graph_scrub,
                    ) {
                        self.texture = Some(texture);
                        self.preview_composition = Some(snap.document.composition().id.clone());
                        self.shown = Some((r.session, r.revision, r.frame));
                        self.backend = backend;
                    }
                    self.latencies.push(
                        self.edit_started
                            .take()
                            .unwrap_or(r.started)
                            .elapsed()
                            .as_secs_f64()
                            * 1000.,
                    );
                    if self.latencies.len() > 1000 {
                        self.latencies.remove(0);
                    }
                }
                Err(e) => {
                    self.status = e;
                    self.preview_cache.warming = false;
                }
            }
        }
        if let Some(texture) = self.preview_cache.get(self.frame) {
            self.texture = Some(texture);
            self.preview_composition = Some(snap.document.composition().id.clone());
            self.shown = Some(key);
        }
        let frames = editor::timeline_frames(&snap.document).unwrap_or(1);
        let mut target = if self.preview_cache.get(self.frame).is_none() {
            Some(self.frame)
        } else {
            None
        };
        if target.is_none() && (self.preview_cache.warming || self.playing) {
            let bytes = self.preview_cache.frames.front().map_or(0, |entry| entry.2);
            let room = self.preview_cache.bytes + bytes <= preview::BUDGET
                && self.preview_cache.frames.len() < 120;
            if room {
                target = (1..frames)
                    .map(|i| (self.frame + i) % frames)
                    .take(if self.preview_cache.warming { 120 } else { 12 })
                    .find(|frame| self.preview_cache.get(*frame).is_none());
            }
            if target.is_none() {
                self.preview_cache.warming = false;
            }
        }
        if let Some(frame) = target {
            let wanted = (key.0, key.1, frame);
            if self.requested != Some(wanted)
                && self
                    .tx
                    .try_send(RenderRequest {
                        generation: self.preview_cache.generation,
                        doc: snap.document,
                        revision: snap.revision,
                        frame,
                        session: snap.session_id,
                        started: Instant::now(),
                    })
                    .is_ok()
            {
                self.requested = Some(wanted);
            }
        }
        if self.shown != Some(key) || self.preview_cache.warming {
            ctx.request_repaint_after(Duration::from_millis(8));
        }
    }
}
impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "macos")]
        if let Some(menus) = &self.menus {
            let events = menus.drain();
            for id in events {
                self.dispatch(&id, &ctx);
            }
        }
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty()
            && !self.dialog_open()
            && self.ux.imported_drop_frame != Some(ctx.cumulative_frame_nr())
        {
            self.ux.imported_drop_frame = Some(ctx.cumulative_frame_nr());
            self.import_paths(dropped);
        }
        self.poll_export(&ctx);
        self.run_queue(&ctx);
        if self.dialog_open() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Finish or cancel the open dialog before closing.".into();
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.alpha.queue_running = false;
            if !self.alpha.queue.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.alpha.queue_open = true;
                self.status = "Save or clear pending render jobs before closing.".into();
                return;
            }
        }
        if let Some(job) = self
            .export_job
            .as_ref()
            .filter(|_| ctx.input(|i| i.viewport().close_requested()))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            job.cancel.store(true, Ordering::Release);
            self.status = "Cancelling export. Close again after it finishes.".into();
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let path = PathBuf::from(&self.path).with_extension("framebuffer.png");
                let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                    let file = std::fs::File::create(&path)?;
                    let mut encoder =
                        png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
                    let mut writer = encoder.write_header()?;
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    writer.write_image_data(&bytes)?;
                    Ok(())
                })();
                self.status = match result {
                    Ok(()) => format!("Diagnostics and viewer capture saved: {}", path.display()),
                    Err(e) => e.to_string(),
                };
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && !self.flush_fields()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Action::Close);
        }
        let d = self.session.snapshot().document;
        let c = d.composition();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — AetherFlow Studio",
            c.name,
            if self.session.dirty() { " •" } else { "" }
        )));
        let frames = editor::timeline_frames(&d).unwrap();
        self.frame = self.frame.clamp(0, frames - 1);
        if self.playing {
            let (first, last) = timeline_layout::work_area(&d);
            self.frame = first
                + (self.play_frame.clamp(first, last) - first
                    + (self.play_start.elapsed().as_secs_f64() * c.fps.seconds()) as i64)
                    .rem_euclid(last - first + 1);
            ctx.request_repaint_after(Duration::from_millis(8));
        }
        if !self.dialog_open() && !self.native_menus() {
            let mods = ctx.input(|i| i.modifiers);
            if mods.command && ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.save(mods.shift);
            }
            if mods.command && ctx.input(|i| i.key_pressed(egui::Key::O)) {
                self.choose_open(&ctx);
            }
        }
        self.app_shortcuts(&ctx);
        if !ctx.egui_wants_keyboard_input() && !self.dialog_open() {
            if self.ux.previous_tool.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.playing = !self.playing;
                self.play_start = Instant::now();
                self.play_frame = self.frame;
            }
            let mods = ctx.input(|i| i.modifiers);
            if !self.native_menus() && mods.command && ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                self.history(mods.shift);
            }
            if !self.native_menus() && mods.command && ctx.input(|i| i.key_pressed(egui::Key::D)) {
                self.duplicate();
            }
            let step = if mods.shift { 10. } else { 1. };
            let delta = ctx.input(|i| {
                [
                    (i.key_pressed(egui::Key::ArrowRight) as i32
                        - i.key_pressed(egui::Key::ArrowLeft) as i32) as f64
                        * step,
                    (i.key_pressed(egui::Key::ArrowDown) as i32
                        - i.key_pressed(egui::Key::ArrowUp) as i32) as f64
                        * step,
                ]
            });
            if delta != [0., 0.] {
                if let Some(l) = self.layer() {
                    let (p, _) = evaluate::layer_values(&l, self.time()).unwrap();
                    self.set_position([p[0] + delta[0], p[1] + delta[1]]);
                }
            }
        }
        self.auxiliary_windows(&ctx);
        self.application_windows(&ctx);
        #[cfg(target_os = "macos")]
        if let Some(menus) = &self.menus {
            menus.update(menus::State {
                blocked: self.dialog_open(),
                text: ctx.egui_wants_keyboard_input(),
                undo: self.session.can_undo(),
                redo: self.session.can_redo(),
                layers: c.layers.len(),
                inspector: self.show_inspector,
                show_layers: self.show_layers,
                panels: self.panel_visibility(),
            });
        }
        egui::Panel::top("document_header").show(ui, |ui| {
            ui.add_space(3.);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("A")
                        .size(22.)
                        .color(Color32::from_rgb(183, 160, 255)),
                );
                ui.separator();
                ui.strong(&c.name);
                ui.label(
                    egui::RichText::new(if self.session.dirty() {
                        "Edited"
                    } else {
                        "Saved"
                    })
                    .small()
                    .weak(),
                )
                .on_hover_text(&self.path);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            true,
                            egui::Button::new("Queue render…").fill(Color32::from_rgb(83, 65, 134)),
                        )
                        .clicked()
                    {
                        self.dispatch("export", &ctx);
                    }
                    if ui.button("↗ Guide").clicked() {
                        self.show_help = true;
                    }
                    if !self.native_menus() {
                        ui.menu_button("File", |ui| {
                            for (id, label) in [
                                ("new", "New"),
                                ("new_folder", "New Folder…"),
                                ("new_item", "New Solid Source"),
                                ("import", "Import Assets…"),
                                ("open", "Open…"),
                                ("save", "Save"),
                                ("save_as", "Save As…"),
                                ("png", "Export current frame…"),
                                ("rhythms", "Color rhythms example"),
                            ] {
                                if ui.button(label).clicked() {
                                    ui.close();
                                    self.dispatch(id, &ctx);
                                }
                            }
                        });
                        ui.menu_button("Composition", |ui| {
                            for (id, label) in [
                                ("new_comp", "New Composition"),
                                ("settings", "Composition Settings…"),
                                ("add_instance", "Add Selected Project Item"),
                                ("make_source", "Make Selected Layer a Project Item"),
                            ] {
                                if ui.button(label).clicked() {
                                    ui.close();
                                    self.dispatch(id, &ctx);
                                }
                            }
                        });
                    }
                });
            });
            ui.add_space(3.);
        });
        self.toolbar(ui, &ctx);
        egui::Panel::bottom("status").show(ui, |ui| {
            if let Some(job) = &self.export_job {
                let done = job.completed.load(Ordering::Acquire);
                ui.horizontal(|ui| {
                    ui.add(egui::ProgressBar::new(done as f32 / job.total as f32).text(
                        if job.encoding_movie.load(Ordering::Acquire) {
                            "Encoding MP4 preview…".into()
                        } else {
                            format!("Exporting {done} / {} frames", job.total)
                        },
                    ));
                    if ui.button("Cancel export").clicked() {
                        job.cancel.store(true, Ordering::Release);
                    }
                });
            }
            ui.horizontal(|ui| {
                // Reserve the reveal action before placing potentially long status text.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    #[cfg(target_os = "macos")]
                    if let Some(path) = &self.last_export {
                        if ui.button("Show export folder").clicked() {
                            if let Err(e) = std::process::Command::new("/usr/bin/open")
                                .arg(path)
                                .spawn()
                            {
                                self.status = e.to_string();
                            }
                        }
                    }
                    ui.allocate_ui_with_layout(
                        ui.available_size(),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(&self.status).truncate())
                                .on_hover_text(&self.status);
                        },
                    );
                });
            });
        });
        self.sync_fields();
        self.request_render(&ctx);
        self.docked_workspace(ui, &ctx, &d, frames);
        self.item_editor_ui(&ctx);
        self.sync_audio();
        self.settings_ui(&ctx);
        self.key_editor_ui(&ctx);
        self.export_ui(&ctx);
        self.alpha_windows(&ctx);
        if let Some(a) = self.pending.clone() {
            egui::Modal::new(egui::Id::new("Unsaved changes")).show(&ctx, |ui| {
                ui.heading("Unsaved changes");
                ui.label("Save this composition before continuing?");
                ui.horizontal(|ui| {
                    if ui.button("Save and continue").clicked() && self.save(false) {
                        self.pending = None;
                        self.perform(a.clone(), &ctx);
                    }
                    if ui.button("Discard changes").clicked() {
                        self.pending = None;
                        self.perform(a.clone(), &ctx);
                    }
                    if ui.button("Cancel").clicked() {
                        self.pending = None;
                    }
                });
            });
        }
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "AetherFlow Studio",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1200., 820.])
                .with_min_inner_size([960., 680.]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Studio::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.sync_fields();
        studio
    }
    #[test]
    fn composition_image_is_clipped_below_tabs_and_above_bottom_toolbar() {
        let mut s = studio();
        let ctx = egui::Context::default();
        s.zoom = 4.;
        s.alpha.pan = egui::vec2(0., 90.);
        let texture = ctx.load_texture(
            "clip-test",
            egui::ColorImage::new([4, 4], vec![Color32::WHITE; 16]),
            Default::default(),
        );
        let id = texture.id();
        let snapshot = s.session.snapshot();
        s.shown = Some((snapshot.session_id, snapshot.revision, 0));
        s.preview_composition = Some(snapshot.document.composition().id.clone());
        s.texture = Some(texture);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(650., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                s.composition_contents(ui, &ctx, &d);
            },
        );
        out.textures_delta.clear();
        let viewport = s.ux.viewer_rect.unwrap();
        assert!(viewport.top() > 20.);
        assert!(viewport.bottom() < 435.);
        let mut found = false;
        for clipped in ctx.tessellate(out.shapes.clone(), out.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive {
                if mesh.texture_id == id {
                    found = true;
                    assert!(clipped.clip_rect.top() >= viewport.top());
                    assert!(clipped.clip_rect.bottom() <= viewport.bottom());
                }
            }
        }
        assert!(found);
        out.textures_delta.clear();
    }
    #[test]
    fn native_action_dispatch_preserves_dialog_and_history_boundaries() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        assert!(!s.session.can_undo());
        s.dispatch("duplicate", &ctx);
        assert_eq!(s.session.snapshot().document.composition().layers.len(), 3);
        assert!(s.session.can_undo());
        s.dispatch("undo", &ctx);
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.session.can_redo());
        s.dispatch("redo", &ctx);
        assert_eq!(s.session.snapshot().document.composition().layers.len(), 3);
        s.open_settings();
        let revision = s.session.revision();
        for action in ["duplicate", "delete", "new", "undo", "add"] {
            s.dispatch(action, &ctx);
        }
        assert_eq!(s.session.revision(), revision);
        assert!(s.settings.is_some());
    }
    #[test]
    fn workspace_controls_never_modify_document_or_discard_drafts() {
        let mut s = studio();
        let ctx = egui::Context::default();
        s.name = "Pending name".into();
        let before = s.session.snapshot().document;
        for action in ["inspector", "layers", "zoom_in", "fit", "reset"] {
            s.dispatch(action, &ctx);
        }
        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.name, "Pending name");
        assert!(s.show_inspector && s.show_layers);
        assert_eq!(s.zoom, 1.);
        assert!(s.flush_fields());
        assert_eq!(s.layer().unwrap().name, "Pending name");
    }
    #[test]
    fn draft_navigation_keys_original_frame_and_undo_is_one_edit() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.position = [100., 125.];
        s.frame = 1;
        s.sync_fields();
        let l = s.layer().unwrap();
        assert_eq!(
            evaluate::layer_values(&l, Time::new(0, 1).unwrap())
                .unwrap()
                .0,
            [100., 125.]
        );
        assert_eq!(
            l.tracks
                .iter()
                .find(|t| t.property == "position")
                .unwrap()
                .keys
                .len(),
            2
        );
        assert_eq!(s.session.revision(), 1);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn timeline_click_commits_draft_before_changing_time_and_selection() {
        let mut s = studio();
        s.position = [120., 110.];
        s.frame = 72;
        s.select_layer("solid-red");
        s.sync_fields();
        assert_eq!(s.position, [400., 110.]);
        let l = s.layer().unwrap();
        assert_eq!(
            evaluate::layer_values(&l, Time::new(0, 1).unwrap())
                .unwrap()
                .0,
            [120., 110.]
        );
    }
    #[test]
    fn draft_layer_selection_preserves_name_and_color_precision() {
        let mut s = studio();
        let original = s.layer().unwrap().color_linear;
        s.name = "Café 日本語".into();
        let other = s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id != s.selected)
            .unwrap()
            .id
            .clone();
        s.select_layer(&other);
        s.sync_fields();
        let doc = s.session.snapshot().document;
        let edited = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == "solid-red")
            .unwrap();
        assert_eq!(edited.name, "Café 日本語");
        assert_eq!(edited.color_linear, original);
        assert_eq!(s.name, s.layer().unwrap().name);
    }
    #[test]
    fn invalid_draft_keeps_original_navigation_context() {
        let mut s = studio();
        s.size = [-1., 140.];
        s.frame = 12;
        s.sync_fields();
        assert_eq!(s.frame, 0);
        assert_eq!(s.size, [-1., 140.]);
        assert_eq!(s.session.revision(), 0);
        assert!(!s.flush_fields());
    }
    #[test]
    fn pending_open_saves_current_document_to_original_path() {
        let mut s = studio();
        let dir = std::env::temp_dir().join(format!(
            "afs-file-test-{}-{}",
            std::process::id(),
            s.session.snapshot().session_id
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("original.json");
        let next = dir.join("next.json");
        let next_bytes = editor::demo().serialize().unwrap();
        std::fs::write(&next, &next_bytes).unwrap();
        s.path = old.display().to_string();
        s.target = Some((
            s.path.clone(),
            storage::SaveTarget::new(old.clone()).unwrap(),
        ));
        s.name = "Save before open".into();
        s.action(Action::Open(next.clone()), &egui::Context::default());
        assert_eq!(s.path, old.display().to_string());
        assert!(s.save(false));
        let saved = storage::open(&old).unwrap();
        assert!(saved
            .composition()
            .layers
            .iter()
            .any(|l| l.name == "Save before open"));
        assert_eq!(std::fs::read(&next).unwrap(), next_bytes);
        let action = s.pending.take().unwrap();
        s.perform(action, &egui::Context::default());
        assert_eq!(s.path, next.display().to_string());
        assert!(!s.session.dirty());
        let external = b"external edit";
        std::fs::write(&next, external).unwrap();
        assert!(!s.save(false));
        assert_eq!(std::fs::read(&next).unwrap(), external);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod playback_regressions {
    use super::preview_matches;
    #[test]
    fn playback_accepts_completed_frames_but_never_old_edits() {
        assert!(preview_matches((1, 4, 10), (1, 4, 12), true));
        assert!(!preview_matches((1, 3, 10), (1, 4, 12), true));
        assert!(!preview_matches((0, 4, 10), (1, 4, 12), true));
        assert!(!preview_matches((1, 4, 10), (1, 4, 12), false));
        assert!(preview_matches((1, 4, 12), (1, 4, 12), false));
    }
}
