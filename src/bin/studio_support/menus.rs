//! macOS menus live on the UI thread; callbacks only enqueue IDs and wake egui.
use eframe::egui;
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    Menu, MenuEvent, MenuItem, PredefinedMenuItem as Native, Submenu,
};
use std::sync::mpsc;

pub struct Menus {
    _root: Menu,
    items: Vec<(String, MenuItem)>,
    events: mpsc::Receiver<String>,
}
impl Menus {
    pub fn new(ctx: egui::Context) -> muda::Result<Self> {
        let root = Menu::new();
        let app = Submenu::new("AetherFlow Studio", true);
        app.append(&Native::about(
            Some("About AetherFlow Studio"),
            Some(muda::AboutMetadata {
                name: Some("AetherFlow Studio".into()),
                version: Some("0.21.0 alpha".into()),
                comments: Some("A motion workspace · Alpha".into()),
                ..Default::default()
            }),
        ))?;
        app.append(&Native::separator())?;
        app.append(&Native::hide(None))?;
        app.append(&Native::hide_others(None))?;
        app.append(&Native::show_all(None))?;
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
            "close",
            "Quit AetherFlow Studio",
            Some((cmd, Code::KeyQ)),
        )?;
        item(
            &app,
            &mut items,
            "preferences",
            "Preferences…",
            Some((cmd, Code::Comma)),
        )?;
        let file = Submenu::new("File", true);
        for (id, label, key) in [
            ("new", "New Project", None),
            ("project_settings", "Project Settings…", None),
            ("new_folder", "New Folder…", None),
            ("new_item", "New Solid Source", Some((shift, Code::KeyN))),
            ("import", "Import Assets…", Some((shift, Code::KeyI))),
            ("open", "Open…", Some((cmd, Code::KeyO))),
            ("save", "Save", Some((cmd, Code::KeyS))),
            ("save_as", "Save As…", Some((shift, Code::KeyS))),
        ] {
            item(&file, &mut items, id, label, key)?;
        }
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
            "export",
            "Export Animation…",
            Some((cmd, Code::KeyE)),
        )?;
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
            "add_instance",
            "Add Selected Project Item",
            Some((cmd, Code::Slash)),
        )?;
        item(
            &composition,
            &mut items,
            "demo",
            "Example: First Motion Study",
            None,
        )?;
        item(
            &composition,
            &mut items,
            "rhythms",
            "Example: Color Rhythms",
            None,
        )?;
        root.append(&composition)?;
        let layer = Submenu::new("Layer", true);
        item(&layer, &mut items, "add", "New Solid Layer", None)?;
        item(&layer, &mut items, "new_text", "New Text Layer", None)?;
        item(&layer, &mut items, "new_camera", "New Camera", None)?;
        item(&layer, &mut items, "toggle_3d", "Toggle 3D Layer", None)?;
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
            "Pre-compose Selected Layers",
            Some((cmd | Modifiers::SHIFT, Code::KeyC)),
        )?;
        item(
            &layer,
            &mut items,
            "graph_editor",
            "Toggle Graph Editor",
            None,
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
        root.append(&layer)?;
        let project = Submenu::new("Project Item", true);
        for (id, label, key) in [
            ("make_source", "Make Selected Layer a Project Item", None),
            ("edit_item", "Source Properties…", None),
        ] {
            item(&project, &mut items, id, label, key)?;
        }
        root.append(&project)?;
        let view = Submenu::new("View", true);
        for (id, label, key) in [
            ("fit", "Fit Composition", Some((cmd, Code::Digit0))),
            ("zoom_in", "Zoom In", Some((cmd, Code::Equal))),
            ("zoom_out", "Zoom Out", Some((cmd, Code::Minus))),
            ("inspector", "Hide Properties", Some((cmd, Code::KeyI))),
            ("layers", "Hide Project", Some((shift, Code::KeyL))),
            ("reset", "Reset Workspace", None),
            ("render_queue", "Render Queue", None),
            ("item_viewer", "Item Viewer", None),
            ("split_item", "Split Composition and Item Views", None),
            ("effects", "Effects", None),
        ] {
            item(&view, &mut items, id, label, key)?;
        }
        root.append(&view)?;
        let window = Submenu::new("Window", true);
        item(&window, &mut items, "effects", "Effect Controls", None)?;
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
            ("properties", "Properties"),
            ("font", "Font"),
            ("effects", "Effects"),
            ("item", "Item viewer"),
            ("queue", "Render Queue"),
            ("nodes", "Node Editor"),
        ] {
            item(&window, &mut items, &format!("panel_{id}"), label, None)?;
        }
        window.append(&Native::minimize(None))?;
        window.append(&Native::maximize(None))?;
        window.append(&Native::fullscreen(None))?;
        root.append(&window)?;
        let effects = Submenu::new("Effects System", true);
        for (id, label) in [
            ("effects_system", "Browse Effects…"),
            ("effects", "Effect Controls"),
        ] {
            item(&effects, &mut items, id, label, None)?;
        }
        for category in ["Blur & Glow", "Generate", "Distort", "Color"] {
            let group = Submenu::new(category, true);
            for &(id, label, kind) in aetherflow_headless::effects::CATALOG {
                if kind == category {
                    item(&group, &mut items, &format!("effect_{id}"), label, None)?;
                }
            }
            effects.append(&group)?;
        }
        root.append(&effects)?;
        let help = Submenu::new("Help", true);
        item(&help, &mut items, "help", "AetherFlow Quick Guide", None)?;
        item(
            &help,
            &mut items,
            "diagnostics",
            "Preview Diagnostics",
            None,
        )?;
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
            events,
        })
    }
    pub fn drain(&self) -> Vec<String> {
        self.events.try_iter().collect()
    }
    pub fn update(&self, state: State) {
        let State {
            blocked,
            text,
            undo,
            redo,
            layers,
            inspector,
            show_layers,
            panels,
        } = state;
        for (id, item) in &self.items {
            let enabled = match id.as_str() {
                "cut" => text,
                "copy" | "paste" => text || !blocked,
                "select_all" => !blocked,
                "undo" => text || (!blocked && undo),
                "redo" => text || (!blocked && redo),
                "export" => !blocked,
                "delete" => !blocked && !text && layers > 0,
                "add" | "duplicate" | "forward" | "backward" => !blocked && !text,
                "help" | "diagnostics" => true,
                _ => !blocked,
            };
            item.set_enabled(enabled);
            if let Some(key) = id.strip_prefix("panel_") {
                if let Some((_, name, visible)) = panels.iter().find(|(k, _, _)| k == key) {
                    item.set_text(format!("{} {name}", if *visible { "Hide" } else { "Show" }));
                }
            }
            if id == "inspector" {
                item.set_text(if inspector {
                    "Hide Properties"
                } else {
                    "Show Properties"
                });
            }
            if id == "layers" {
                item.set_text(if show_layers {
                    "Hide Project"
                } else {
                    "Show Project"
                });
            }
        }
    }
}

pub struct State {
    pub blocked: bool,
    pub text: bool,
    pub undo: bool,
    pub redo: bool,
    pub layers: usize,
    pub inspector: bool,
    pub show_layers: bool,
    pub panels: Vec<(String, String, bool)>,
}
