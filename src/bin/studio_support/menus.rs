//! macOS menus live on the UI thread; callbacks only enqueue IDs and wake egui.
use eframe::egui;
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    Menu, MenuEvent, MenuItem, PredefinedMenuItem as Native, Submenu,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc;

pub struct Menus {
    _root: Menu,
    items: Vec<(String, MenuItem)>,
    enabled: RefCell<HashMap<String, bool>>,
    text: RefCell<HashMap<String, String>>,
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
        item(
            &layer,
            &mut items,
            "adjustment",
            "New Adjustment Layer",
            None,
        )?;
        item(&layer, &mut items, "new_null", "New Null", None)?;
        item(&layer, &mut items, "new_text", "New Text Layer", None)?;
        for (id, label) in [
            ("new_cube", "New 3D Cube"),
            ("new_sphere", "New 3D Sphere"),
            ("new_cylinder", "New 3D Cylinder"),
        ] {
            item(&layer, &mut items, id, label, None)?;
        }
        item(
            &layer,
            &mut items,
            "new_light_controller",
            "New Key Light Controller",
            None,
        )?;
        item(
            &layer,
            &mut items,
            "new_directional_light",
            "New Directional Light",
            None,
        )?;
        item(
            &layer,
            &mut items,
            "new_point_light",
            "New Point Light",
            None,
        )?;
        item(&layer, &mut items, "new_camera", "New Camera", None)?;
        layer.append(&Native::separator())?;
        layer.append(&MenuItem::new("Edit", false, None))?;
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
            "Pre-compose Selected Layers",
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
            ("font", "Font"),
            ("effects", "Effects"),
            ("item", "Item viewer"),
            ("queue", "Render Queue"),
            ("nodes", "Node Editor"),
            ("tracking", "Tracking"),
            ("chroma", "Chroma Key"),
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
                    item(&group, &mut items, &format!("effect_{id}"), label, None)?;
                }
            }
            effects.append(&group)?;
        }
        root.append(&effects)?;
        let help = Submenu::new("Help", true);
        item(
            &help,
            &mut items,
            "check_updates",
            "Check for Updates…",
            None,
        )?;
        item(&help, &mut items, "help", "AetherFlow Quick Guide", None)?;
        item(
            &help,
            &mut items,
            "diagnostics",
            "Preview Diagnostics",
            None,
        )?;
        help.append(&Native::separator())?;
        item(
            &help,
            &mut items,
            "demo",
            "Example: First Motion Study",
            None,
        )?;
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
        })
    }
    pub fn drain(&self) -> Vec<String> {
        self.events.try_iter().collect()
    }
    pub fn update(&self, state: State) {
        for (id, item) in &self.items {
            let enabled = state.item_enabled(id);
            // Native macOS menu tracking can be dismissed when an NSMenuItem
            // is reconfigured while the pointer scrolls over the app window.
            // Apply changes only when the item state actually differs.
            if self.enabled.borrow().get(id) != Some(&enabled) {
                item.set_enabled(enabled);
                self.enabled.borrow_mut().insert(id.clone(), enabled);
            }
            let label = if let Some(key) = id.strip_prefix("panel_") {
                state
                    .panels
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .map(|(_, name, visible)| {
                        format!("{} {name}", if *visible { "Hide" } else { "Show" })
                    })
            } else if id == "inspector" {
                Some(
                    if state.inspector {
                        "Hide Properties"
                    } else {
                        "Show Properties"
                    }
                    .to_owned(),
                )
            } else if id == "layers" {
                Some(
                    if state.show_layers {
                        "Hide Project"
                    } else {
                        "Show Project"
                    }
                    .to_owned(),
                )
            } else if id == "duplicate" {
                Some(
                    if state.workflow_key_lane_focused {
                        "Duplicate Keys"
                    } else if state.workflow_node_editor_focused {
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
    pub text: bool,
    pub workflow_key_cut: bool,
    pub workflow_key_lane_focused: bool,
    pub workflow_key_duplicate: bool,
    pub workflow_node_editor_focused: bool,
    pub undo: bool,
    pub redo: bool,
    pub layers: usize,
    pub inspector: bool,
    pub show_layers: bool,
    pub panels: Vec<(String, String, bool)>,
}

impl State {
    fn item_enabled(&self, id: &str) -> bool {
        match id {
            "cut" => self.text || (!self.blocked && self.workflow_key_cut),
            "copy" | "paste" => self.text || !self.blocked,
            "select_all" => self.text || !self.blocked,
            "undo" => self.text || (!self.blocked && self.undo),
            "redo" => self.text || (!self.blocked && self.redo),
            "export" => !self.blocked,
            "delete" => !self.blocked && !self.text && self.layers > 0,
            "duplicate" if self.workflow_key_lane_focused => {
                !self.blocked && !self.text && self.workflow_key_duplicate
            }
            "add" | "adjustment" | "duplicate" | "forward" | "backward" => {
                !self.blocked && !self.text
            }
            "help" | "diagnostics" | "check_updates" => true,
            _ => !self.blocked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focused_modal_text_select_all_replaces_text_without_editing_the_project() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = crate::Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        studio.dispatch("preferences", &ctx);
        assert!(studio.dialog_open());
        let document = studio.session.snapshot().document;
        let mut draft = "Original preference value".to_owned();
        let draw = |studio: &mut crate::Studio,
                    draft: &mut String,
                    events: Vec<egui::Event>,
                    select_all: bool| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if select_all {
                        studio.dispatch("select_all", &ctx);
                    }
                    ui.add(egui::TextEdit::singleline(draft).id_salt("modal-preference"))
                        .request_focus();
                },
            );
            output.textures_delta.clear();
        };
        draw(&mut studio, &mut draft, vec![], false);
        let state = State {
            blocked: studio.dialog_open(),
            text: ctx.egui_wants_keyboard_input(),
            workflow_key_cut: false,
            workflow_key_lane_focused: false,
            workflow_key_duplicate: false,
            workflow_node_editor_focused: false,
            undo: false,
            redo: false,
            layers: 1,
            inspector: true,
            show_layers: true,
            panels: vec![],
        };
        assert!(state.text, "the actual egui text field must hold focus");
        for command in ["select_all", "cut", "copy", "paste", "undo", "redo"] {
            assert!(state.item_enabled(command), "focused text: {command}");
        }
        for command in ["add", "duplicate", "delete", "export"] {
            assert!(!state.item_enabled(command), "modal document: {command}");
        }
        draw(&mut studio, &mut draft, vec![], true);
        draw(
            &mut studio,
            &mut draft,
            vec![egui::Event::Text("Replacement".to_owned())],
            false,
        );
        assert_eq!(draft, "Replacement");
        assert_eq!(studio.session.snapshot().document, document);
        assert!(studio.ux.preferences_open);

        let unfocused = State {
            text: false,
            ..state
        };
        assert!(!unfocused.item_enabled("select_all"));
        assert!(unfocused.item_enabled("help"));
        assert!(unfocused.item_enabled("diagnostics"));
    }
}
