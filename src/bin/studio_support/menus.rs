//! macOS menus live on the UI thread; callbacks only enqueue IDs and wake egui.
use eframe::egui;
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    Menu, MenuEvent, MenuItem, PredefinedMenuItem as Native, Submenu,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc;
use std::path::PathBuf;

pub struct Menus {
    _root: Menu,
    items: Vec<(String, MenuItem)>,
    enabled: RefCell<HashMap<String, bool>>,
    text: RefCell<HashMap<String, String>>,
    events: mpsc::Receiver<String>,
    recent: Submenu,
    recent_entries: RefCell<Vec<(String, PathBuf, MenuItem)>>,
    recent_enabled: std::cell::Cell<bool>,
}
impl Menus {
    pub fn new(ctx: egui::Context) -> muda::Result<Self> {
        let root = Menu::new();
        let app = Submenu::new("AetherFlow Studio", true);
        app.append(&Native::about(
            Some("About AetherFlow Studio"),
            Some(muda::AboutMetadata {
                name: Some("AetherFlow Studio".into()),
                version: Some(format!("{} · developer preview", crate::APP_VERSION)),
                comments: Some("A motion workspace · Alpha".into()),
                ..Default::default()
            }),
        ))?;
        app.append(&Native::separator())?;
        root.append(&app)?;
        let mut items = vec![];
        fn item(
            menu: &Submenu,
            items: &mut Vec<(String, MenuItem)>,
            id: &str,
            text: &str,
            key: Option<(Modifiers, Code)>,
        ) -> muda::Result<()> {
            let entry = MenuItem::with_id(
                id,
                text,
                true,
                key.map(|(m, k)| Accelerator::new(Some(m), k)),
            );
            menu.append(&entry)?;
            items.push((id.into(), entry));
            Ok(())
        }
        let cmd = Modifiers::SUPER;
        let shift = cmd | Modifiers::SHIFT;
        item(
            &app,
            &mut items,
            "preferences",
            "Preferences…",
            Some((cmd, Code::Comma)),
        )?;
        app.append(&Native::separator())?;
        app.append(&Native::hide(None))?;
        app.append(&Native::hide_others(None))?;
        app.append(&Native::show_all(None))?;
        app.append(&Native::separator())?;
        item(
            &app,
            &mut items,
            "close",
            "Quit AetherFlow Studio",
            Some((cmd, Code::KeyQ)),
        )?;
        let file = Submenu::new("File", true);
        let recent = Submenu::new("Open Recent", false);
        for (id, label, key) in [
            ("new", "New Project", None),
            ("project_settings", "Project Settings…", None),
            ("new_folder", "New Folder", None),
            ("new_item", "New Solid Source", Some((shift, Code::KeyN))),
            ("import", "Import Assets…", Some((shift, Code::KeyI))),
            ("open", "Open Project…", Some((cmd, Code::KeyO))),
            ("recover", "Recover Project…", None),
            ("crash_reports", "Crash Reports…", None),
            ("scripts", "Scripts…", None),
            ("storyboard", "Storyboard Pilot…", None),
            ("open_render_project", "Open Project from Render…", None),
            ("save", "Save", Some((cmd, Code::KeyS))),
            ("save_as", "Save As…", Some((shift, Code::KeyS))),
        ] {
            if ["import", "save"].contains(&id) {
                file.append(&Native::separator())?;
            }
            item(&file, &mut items, id, label, key)?;
            if id == "open" { file.append(&recent)?; }
        }
        item(
            &file,
            &mut items,
            "import_layered_psd",
            "Import PSD as Composition…",
            None,
        )?;
        item(
            &file,
            &mut items,
            "import_vector",
            "Import Editable Illustrator Paths…",
            None,
        )?;
        item(
            &file,
            &mut items,
            "collect",
            "Collect Project and Media…",
            None,
        )?;
        file.append(&Native::separator())?;
        item(
            &file,
            &mut items,
            "png",
            "Export Current Frame…",
            Some((shift, Code::KeyE)),
        )?;
        file.append(&Native::separator())?;
        item(
            &file,
            &mut items,
            "close_window",
            "Close Window",
            Some((cmd, Code::KeyW)),
        )?;
        root.append(&file)?;
        let edit = Submenu::new("Edit", true);
        item(
            &edit,
            &mut items,
            "deselect_all",
            "Deselect All Layers",
            Some((shift, Code::KeyA)),
        )?;
        for (id, label, key) in [
            ("undo", "Undo", Code::KeyZ),
            ("redo", "Redo", Code::KeyZ),
            ("cut", "Cut", Code::KeyX),
            ("copy", "Copy", Code::KeyC),
            ("paste", "Paste", Code::KeyV),
            ("select_all", "Select All", Code::KeyA),
        ] {
            item(
                &edit,
                &mut items,
                id,
                label,
                Some((if id == "redo" { shift } else { cmd }, key)),
            )?;
            if id == "redo" {
                edit.append(&Native::separator())?;
            }
        }
        item(&edit, &mut items, "purge_cache", "Purge All Caches", None)?;
        root.append(&edit)?;
        let composition = Submenu::new("Composition", true);
        item(
            &composition,
            &mut items,
            "new_comp",
            "New Composition",
            Some((cmd, Code::KeyN)),
        )?;
        item(
            &composition,
            &mut items,
            "settings",
            "Composition Settings…",
            Some((cmd, Code::KeyK)),
        )?;
        composition.append(&Native::separator())?;
        item(
            &composition,
            &mut items,
            "comp_marker",
            "Add Composition Marker",
            None,
        )?;
        item(
            &composition,
            &mut items,
            "export",
            "Add to Render Queue",
            Some((cmd, Code::KeyE)),
        )?;
        root.append(&composition)?;
        let layer = Submenu::new("Layer", true);
        layer.append(&MenuItem::new("Create", false, None))?;
        item(&layer, &mut items, "add", "New Solid Layer…", None)?;
        item(&layer, &mut items, "solid_settings", "Edit selected Solid Source…", None)?;
        item(
            &layer,
            &mut items,
            "adjustment",
            "New Adjustment Layer",
            None,
        )?;
        item(&layer, &mut items, "new_null", "New Null", None)?;
        item(&layer, &mut items, "new_null_3d", "New 3D Null", None)?;
        item(&layer, &mut items, "new_text", "New Text Layer", None)?;
        item(&layer, &mut items, "new_rectangle_shape", "New Rectangle Shape Layer", None)?;
        item(&layer, &mut items, "new_ellipse_shape", "New Ellipse Shape Layer", None)?;
        for &(title,entries) in super::LAYER_CREATION_SUBMENUS{
            let submenu=Submenu::new(title,true);
            for &(id,label) in entries{
                item(&submenu,&mut items,id,label,None)?;
            }
            layer.append(&submenu)?;
        }
        // This is the distinct legacy surface-light controller, not a
        // native 3D scene-light type. Keep its existing command separate.
        item(
            &layer,
            &mut items,
            "new_light_controller",
            "New Key Light Controller",
            None,
        )?;
        item(&layer, &mut items, "new_camera", "New Camera", None)?;
        layer.append(&Native::separator())?;
        layer.append(&MenuItem::new("Edit", false, None))?;
        item(&layer,&mut items,"convert_curve3d","Convert to 3D Curve",None)?;
        item(
            &layer,
            &mut items,
            "split_layer",
            "Split at Playhead",
            Some((cmd | Modifiers::SHIFT, Code::KeyD)),
        )?;
        item(
            &layer,
            &mut items,
            "detect_shots",
            "Detect Shot Changes…",
            None,
        )?;
        item(
            &layer,
            &mut items,
            "edit_text",
            "Edit Text in Composition",
            None,
        )?;
        item(
            &layer,
            &mut items,
            "precompose",
            "Pre-compose Selected Layers…",
            Some((cmd | Modifiers::SHIFT, Code::KeyC)),
        )?;
        for (id, label, key) in [
            ("duplicate", "Duplicate Layer", Some((cmd, Code::KeyD))),
            ("forward", "Move Layer Up", Some((cmd, Code::BracketRight))),
            (
                "backward",
                "Move Layer Down",
                Some((cmd, Code::BracketLeft)),
            ),
            ("delete", "Delete Layer", None),
        ] {
            item(&layer, &mut items, id, label, key)?;
        }
        item(&layer, &mut items, "layer_marker", "Add Layer Marker", None)?;
        layer.append(&Native::separator())?;
        layer.append(&MenuItem::new("View", false, None))?;
        item(&layer, &mut items, "toggle_3d", "Toggle 3D Layer", None)?;
        item(
            &layer,
            &mut items,
            "graph_editor",
            "Toggle Graph Editor",
            None,
        )?;

        let transform = Submenu::new("Transform", true);
        for (id, label) in [
            ("fit_layer_comp", "Fit to Comp"),
            ("fit_layer_width", "Fit to Comp Width"),
            ("fit_layer_height", "Fit to Comp Height"),
        ] {
            item(&transform, &mut items, id, label, None)?;
        }
        layer.append(&transform)?;
        root.append(&layer)?;
        let view = Submenu::new("View", true);
        for (id, label, key) in [
            ("fit", "Fit Composition", Some((cmd, Code::Digit0))),
            ("zoom_in", "Zoom In", Some((cmd, Code::Equal))),
            ("zoom_out", "Zoom Out", Some((cmd, Code::Minus))),
            ("inspector", "Hide Properties", Some((cmd, Code::KeyI))),
            ("layers", "Hide Project", Some((shift, Code::KeyL))),
            ("reset", "Reset Workspace", None),
        ] {
            item(&view, &mut items, id, label, key)?;
        }
        root.append(&view)?;
        let window = Submenu::new("Window", true);
        item(&window, &mut items, "captions", "Captions…", None)?;
        item(
            &window,
            &mut items,
            "runtime_manager",
            "Runtime Manager…",
            None,
        )?;
        item(
            &window,
            &mut items,
            "plugin_manager",
            "Plugin Manager…",
            None,
        )?;
        item(&window, &mut items, "workspaces", "Saved Workspaces…", None)?;
        item(
            &window,
            &mut items,
            "split_item",
            "Split Composition and Item Viewers",
            None,
        )?;
        for (id, label) in [
            ("project", "Project"),
            ("composition", "Composition"),
            ("timeline", "Timeline"),
            ("preview", "Preview"),
            ("history", "History"),
            ("properties", "Properties"),
            ("alignment", "Alignment"),
            ("font", "Font"),
            ("shaders", "Shaders"),
            ("profiler", "Profiler"),
            ("scopes", "Scopes"),
            ("effects", "Effects"),
            ("item", "Item viewer"),
            ("queue", "Render Queue"),
            ("nodes", "Node Editor"),
            ("tracking", "Tracker"),
            ("chroma", "Chroma Key"),
        ] {
            item(&window, &mut items, &format!("panel_{id}"), label, None)?;
        }
        for &(id, label) in super::creative_assistant::window_commands() {
            item(&window, &mut items, id, label, None)?;
        }
        window.append(&Native::minimize(None))?;
        window.append(&Native::maximize(None))?;
        window.append(&Native::fullscreen(None))?;
        root.append(&window)?;
        let effects = Submenu::new("Effects System", true);
        for (id, label) in [
            ("effects_system", "Browse Effects…"),
            ("effect_picker", "Search and Apply Effect…"),
            ("effects", "Effect Controls"),
        ] {
            item(&effects, &mut items, id, label, None)?;
        }
        for category in [
            "Blur & Glow",
            "Generate",
            "Distort",
            "Stylize",
            "Transition",
            "Color",
            "Legacy Color",
            "Keying",
            "Tracking & Stabilization",
        ] {
            let group = Submenu::new(category, true);
            for (id, label, kind) in aetherflow_headless::effects::menu_catalog() {
                if kind == category {
                    // Preferences trust choices take effect at restart, and
                    // native menus are constructed after that registry is loaded.
                    // An unavailable choice opens Plugin Manager, not an invalid
                    // effect instance; the shared Studio command also preflights.
                    item(&group, &mut items, &format!("effect_{id}"),
                        &super::ux::effect_picker_label(id,label), None)?;
                }
            }
            effects.append(&group)?;
        }
        root.append(&effects)?;
        let help = Submenu::new("Help", true);
        item(&help, &mut items, "help", "AetherFlow Quick Guide", None)?;
        // Internal diagnostics remain available to development builds and
        // the local afs-diagnostics CLI, not production artist menus.
        #[cfg(debug_assertions)]
        item(
            &help,
            &mut items,
            "diagnostics",
            "Preview Diagnostics",
            None,
        )?;
        help.append(&Native::separator())?;
        item(&help, &mut items, "rhythms", "Example: Color Rhythms", None)?;
        root.append(&help)?;
        root.init_for_nsapp();
        window.set_as_windows_menu_for_nsapp();
        help.set_as_help_menu_for_nsapp();
        let (tx, events) = mpsc::channel();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let _ = tx.send(e.id.0);
            ctx.request_repaint();
        }));
        Ok(Self {
            _root: root,
            items,
            enabled: RefCell::new(HashMap::new()),
            text: RefCell::new(HashMap::new()),
            events,
            recent,
            recent_entries: RefCell::new(Vec::new()),
            recent_enabled: std::cell::Cell::new(false),
        })
    }
    pub fn drain(&self) -> Vec<String> {
        self.events.try_iter().collect()
    }
    pub fn update_recent_projects(&self, paths: &[PathBuf], blocked: bool) {
        let mut entries = self.recent_entries.borrow_mut();
        if !entries.iter().map(|(_, p, _)| p).eq(paths.iter()) {
            for (_, _, item) in entries.iter() { let _ = self.recent.remove(item); }
            entries.clear();
            for path in paths {
                let id = format!("recent_project:{}", uuid::Uuid::new_v4());
                // Full path distinguishes same-named projects on different volumes.
                let label = path.display().to_string().replace("&", "&&");
                let item = MenuItem::with_id(&id, &label, true, None);
                if self.recent.append(&item).is_ok() {
                    entries.push((id, path.clone(), item));
                }
            }
        }
        let enabled = !blocked && !entries.is_empty();
        if self.recent_enabled.get() != enabled {
            self.recent.set_enabled(enabled);
            self.recent_enabled.set(enabled);
        }
    }
    /// IDs belong to individual current entries, never an array index. A
    /// delayed event for a replaced menu generation cannot open another file.
    pub fn recent_project(&self, id: &str) -> Option<PathBuf> {
        self.recent_entries.borrow().iter().find(|(key, _, _)|key==id).map(|(_, path, _)|path.clone())
    }
    pub fn update(&self, state: State) {
        let State {
            blocked,
            close_blocked,
            timeline_tab_context,
            text,
            workflow_key_cut,
            workflow_key_lane_focused,
            workflow_key_duplicate,
            workflow_node_editor_focused,
            undo,
            redo,
            layers,
            curve_convertible,
            inspector,
            show_layers,
            panels,
        } = state;
        for (id, item) in &self.items {
            let enabled = match id.as_str() {
                "close_window" => !close_blocked,
                // Explicit Quit remains invokable so pending modal/edit
                // blockers are surfaced rather than silently swallowing Q.
                "close" => true,
                "cut" => text || (!blocked && workflow_key_cut),
                "copy" | "paste" => text || !blocked,
                "select_all" => !blocked,
                "undo" => text || (!blocked && undo),
                "redo" => text || (!blocked && redo),
                "export" => !blocked,
                "delete" => !blocked && !text && layers > 0,
                "convert_curve3d" => !blocked && !text && curve_convertible,
                "duplicate" if workflow_key_lane_focused => {
                    !blocked && !text && workflow_key_duplicate
                }
                "add" | "adjustment" | "duplicate" | "forward" | "backward" => !blocked && !text,
                "help" | "diagnostics" => true,
                _ => !blocked,
            };
            // Native macOS menu tracking can be dismissed when an NSMenuItem
            // is reconfigured while the pointer scrolls over the app window.
            // Apply changes only when the item state actually differs.
            if self.enabled.borrow().get(id) != Some(&enabled) {
                item.set_enabled(enabled);
                self.enabled.borrow_mut().insert(id.clone(), enabled);
            }
            let label = if let Some(key) = id.strip_prefix("panel_") {
                panels
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .map(|(_, name, visible)| {
                        format!("{} {name}", if *visible { "Hide" } else { "Show" })
                    })
            } else if id == "close_window" {
                Some(if timeline_tab_context {"Close Composition Tab"}else{"Close Window"}.into())
            } else if id == "inspector" {
                Some(
                    if inspector {
                        "Hide Properties"
                    } else {
                        "Show Properties"
                    }
                    .to_owned(),
                )
            } else if id == "layers" {
                Some(
                    if show_layers {
                        "Hide Project"
                    } else {
                        "Show Project"
                    }
                    .to_owned(),
                )
            } else if id == "duplicate" {
                Some(
                    if workflow_key_lane_focused {
                        "Duplicate Keys"
                    } else if workflow_node_editor_focused {
                        "Duplicate Node"
                    } else {
                        "Duplicate Layer"
                    }
                    .to_owned(),
                )
            } else {
                None
            };
            if let Some(label) = label {
                if self.text.borrow().get(id) != Some(&label) {
                    item.set_text(&label);
                    self.text.borrow_mut().insert(id.clone(), label);
                }
            }
        }
    }
}

pub struct State {
    pub blocked: bool,
    pub close_blocked: bool,
    pub timeline_tab_context: bool,
    pub text: bool,
    pub workflow_key_cut: bool,
    pub workflow_key_lane_focused: bool,
    pub workflow_key_duplicate: bool,
    pub workflow_node_editor_focused: bool,
    pub undo: bool,
    pub redo: bool,
    pub layers: usize,
    pub curve_convertible:bool,
    pub inspector: bool,
    pub show_layers: bool,
    pub panels: Vec<(String, String, bool)>,
}
