use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("select", "Selection tool", "V"),
    ("hand", "Hand tool", "H"),
    ("zoom", "Zoom tool", "Z"),
    ("shape", "Cycle rectangle / ellipse", "Q"),
    ("orbit", "Orbit 3D", "C"),
    ("position", "Show Position", "P"),
    ("scale", "Show Scale", "S"),
    ("rotation", "Show Rotation", "R"),
    ("opacity", "Show Opacity", "T"),
    ("anchor", "Show Anchor", "A"),
    ("animated", "Show animated properties", "U"),
];
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub node_positions: BTreeMap<String, [f32; 2]>,
    pub keys: BTreeMap<String, String>,
    pub space_hand: bool,
    pub ui_scale: f32,
    pub docks: BTreeMap<String, String>,
    pub floating: BTreeMap<String, [f32; 4]>,
    pub split_item: bool,
    pub effects: bool,
    pub font: bool,
    pub hidden_panels: BTreeSet<String>,
    pub collapsed_panels: BTreeSet<String>,
    pub timeline_width: f32,
    #[serde(default = "timeline_columns::defaults")]
    pub timeline_columns: [f32; 5],
    pub dock_tree: Option<super::docking::Node>,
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
    fn hover_routes_project_and_composition_without_clicking() {
        let mut s = studio();
        let ctx = egui::Context::default();
        for x in [50., 50., 250.] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 200.),
                    )),
                    events: vec![egui::Event::PointerMoved(egui::pos2(x, 50.))],
                    ..Default::default()
                },
                |root| {
                    let ctx = root.ctx().clone();
                    egui::CentralPanel::default().show(root, |ui| {
                        s.ux.panel_regions.insert(
                            "Project".into(),
                            (
                                Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(190., 200.)),
                                ui.layer_id(),
                            ),
                        );
                        s.ux.panel_regions.insert(
                            "Composition".into(),
                            (
                                Rect::from_min_max(egui::pos2(200., 0.), egui::pos2(400., 200.)),
                                ui.layer_id(),
                            ),
                        );
                        s.update_hover_panel(&ctx);
                    });
                },
            );
            output.textures_delta.clear();
            if ctx.cumulative_frame_nr() > 1 {
                assert_eq!(s.ux.project_focus, x < 190.);
            }
        }
        assert_eq!(s.ux.hover_panel, "Composition");
    }
    #[test]
    fn copied_layers_paste_into_another_composition_and_undo_once() {
        let mut s = studio();
        let original = s.layer().unwrap();
        s.copy_authoring_selection();
        s.new_composition();
        let before = s.session.snapshot().document;
        s.paste_authoring_selection();
        let after = s.session.snapshot().document;
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        let copy = after
            .composition()
            .layers
            .iter()
            .find(|l| s.ux.selected.contains(&l.id))
            .unwrap();
        assert_eq!(copy.tracks, original.tracks);
        assert_eq!(copy.position, original.position);
        assert_ne!(copy.id, original.id);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn project_composition_duplicate_remaps_layer_ids_and_is_undoable() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.ux.project_focus = true;
        s.project_selection = before.composition().id.clone();
        s.duplicate_focused_selection();
        let after = s.session.snapshot().document;
        assert_eq!(
            after.compositions.len(),
            before.compositions.len() + 1,
            "{}",
            s.status
        );
        let copy = after
            .compositions
            .iter()
            .find(|c| s.ux.project_selected.contains(&c.id))
            .unwrap();
        assert_eq!(copy.layers.len(), before.composition().layers.len());
        for layer in &copy.layers {
            assert!(!before
                .composition()
                .layers
                .iter()
                .any(|old| old.id == layer.id));
        }
        after.validate().unwrap();
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn anchor_move_keeps_rotated_scaled_artwork_fixed_and_undoes() {
        let mut s = studio();
        let mut doc = s.session.snapshot().document;
        let layer = &mut doc.composition_mut().layers[0];
        layer.tracks.clear();
        layer.transform.rotation = 37.;
        layer.transform.scale = [1.8, 0.7];
        let id = layer.id.clone();
        s.replace_project(doc);
        s.select_layer(&id);
        s.sync_fields();
        let layer = s.layer().unwrap();
        let before = s.session.snapshot().document;
        let (p, _) = evaluate::layer_values(&layer, s.time()).unwrap();
        let tr = evaluate::transform(&layer, s.time()).unwrap();
        let expected = evaluate::world([23., 41.], p, &tr);
        s.move_anchor_world(&layer, [p[0] + 17., p[1] - 11.]);
        let moved = s.layer().unwrap();
        let (p, _) = evaluate::layer_values(&moved, s.time()).unwrap();
        let tr = evaluate::transform(&moved, s.time()).unwrap();
        let actual = evaluate::world([23., 41.], p, &tr);
        assert!((actual[0] - expected[0]).abs() < 1e-8 && (actual[1] - expected[1]).abs() < 1e-8);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn multi_selection_duplicate_move_delete_are_atomic() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        let ids = before.composition().layer_order.clone();
        s.select_layer(&ids[0]);
        s.select_with_modifiers(
            ids.last().unwrap(),
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert_eq!(s.selected_ids().len(), ids.len());
        s.duplicate_selected_layers();
        let duplicated = s.session.snapshot().document;
        assert_eq!(
            duplicated.composition().layers.len(),
            before.composition().layers.len() * 2
        );
        assert_eq!(s.selected_ids().len(), ids.len());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
        s.session.redo(s.session.revision()).unwrap();
        let primary = s.layer().unwrap();
        let p = evaluate::layer_values(&primary, s.time()).unwrap().0;
        let moving = s.selected_ids();
        s.set_position([p[0] + 17., p[1] - 9.]);
        let moved = s.session.snapshot().document;
        for layer in &duplicated.composition().layers {
            let after = moved
                .composition()
                .layers
                .iter()
                .find(|l| l.id == layer.id)
                .unwrap();
            let p = evaluate::layer_values(layer, s.time()).unwrap().0;
            let q = evaluate::layer_values(after, s.time()).unwrap().0;
            assert_eq!(
                q,
                if moving.contains(&layer.id) {
                    [p[0] + 17., p[1] - 9.]
                } else {
                    p
                }
            );
        }
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, duplicated);
        s.delete_selected_layers();
        assert_eq!(
            s.session.snapshot().document.composition().layers.len(),
            before.composition().layers.len()
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, duplicated);
    }
    #[test]
    fn timeline_label_drop_uses_playhead_and_time_area_uses_ruler() {
        let mut s = studio();
        s.frame = 12;
        s.timeline_drop = Rect::from_min_max(egui::pos2(0., 200.), egui::pos2(1000., 600.));
        s.ux.timeline_ruler = Some(Rect::from_min_max(
            egui::pos2(400., 200.),
            egui::pos2(1000., 222.),
        ));
        let doc = s.session.snapshot().document;
        let frames = editor::timeline_frames(&doc).unwrap();
        assert_eq!(s.project_drop_frame(egui::pos2(150., 580.), &doc), 12);
        assert_eq!(
            s.project_drop_frame(egui::pos2(700., 580.), &doc),
            frames / 2
        );
    }
    #[test]
    fn hand_shortcut_returns_to_selection_without_starting_playback() {
        let mut s = studio();
        let ctx = egui::Context::default();
        s.alpha.tool = alpha::Tool::Pen;
        let key = |pressed| egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        for (events, hand) in [
            (
                vec![egui::Event::PointerMoved(egui::pos2(50., 50.)), key(true)],
                true,
            ),
            (vec![key(false)], false),
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    s.ux.viewer_rect = Some(Rect::from_min_max(
                        egui::pos2(0., 0.),
                        egui::pos2(600., 400.),
                    ));
                    s.ux.viewer_layer = Some(ui.layer_id());
                    s.app_shortcuts(&ctx);
                },
            );
            output.textures_delta.clear();
            assert_eq!(s.alpha.tool == alpha::Tool::Hand, hand);
            assert!(!s.playing);
            if !hand {
                assert!(s.alpha.tool == alpha::Tool::Select);
            }
        }
    }
    #[test]
    fn saved_key_and_dock_preferences_round_trip() {
        let mut p = Preferences::default();
        p.keys.insert("select".into(), "B".into());
        p.docks.insert("Project".into(), "right".into());
        let reloaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(reloaded.keys["select"], "B");
        assert_eq!(reloaded.docks["Project"], "right");
    }
    #[test]
    fn split_and_effect_commands_preserve_composition_and_expand_selection() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        s.dispatch("split_item", &ctx);
        assert!(s.ux.split_item);
        assert!(!s.alpha.item_view);
        s.open_source_view();
        assert!(
            !s.alpha.item_view,
            "opening an item must not replace a split Composition viewer"
        );
        s.dispatch("effects", &ctx);
        assert!(s.ux.effects_open);
        s.ux.selected = before.composition().layer_order.iter().cloned().collect();
        let id = s.selected.clone();
        s.expand_layer_selection(&id, true);
        assert_eq!(s.expanded_layers.len(), s.selected_ids().len());
        s.expand_layer_selection(&id, false);
        assert!(s.expanded_layers.is_empty());
        assert_eq!(s.session.snapshot().document, before);
        s.dispatch("effect_invert", &ctx);
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .all(|l| l.effects.iter().any(|e| e.kind == "invert")));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn optional_panels_do_not_squeeze_out_composition() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let doc = s.session.snapshot().document;
        let frames = editor::timeline_frames(&doc).unwrap();
        s.toggle_split_view();
        s.ux.effects_open = true;
        for _ in 0..2 {
            let mut size = Vec2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 820.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.workspace_surface(ui, &ctx, "Timeline", "bottom", |s, ui| {
                        s.timeline_panel(ui, &ctx, &doc)
                    });
                    s.workspace_surface(ui, &ctx, "Project", "left", |s, ui| {
                        s.project_contents(ui, &doc)
                    });
                    s.workspace_surface(ui, &ctx, "Properties", "right", |s, ui| {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| s.inspector_ui(ui, doc.composition(), frames));
                    });
                    s.workspace_surface(ui, &ctx, "Effects", "floating", |s, ui| {
                        s.effects_controls(ui)
                    });
                    s.workspace_surface(ui, &ctx, "Item viewer", "right", |s, ui| {
                        s.item_viewer(ui, &ctx)
                    });
                    s.workspace_surface(ui, &ctx, "Composition", "center", |_, ui| {
                        size = ui.available_size()
                    });
                },
            );
            output.textures_delta.clear();
            assert!(size.x > 250. && size.y > 200., "Composition lost: {size:?}");
        }
    }
    #[test]
    fn default_docks_leave_a_visible_composition_and_full_timeline_drop_area() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let doc = s.session.snapshot().document;
        let frames = editor::timeline_frames(&doc).unwrap();
        for _ in 0..2 {
            let mut available = Vec2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 820.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.workspace_surface(ui, &ctx, "Timeline", "bottom", |s, ui| {
                        s.timeline_panel(ui, &ctx, &doc)
                    });
                    s.workspace_surface(ui, &ctx, "Project", "left", |s, ui| {
                        s.project_contents(ui, &doc)
                    });
                    s.workspace_surface(ui, &ctx, "Properties", "right", |s, ui| {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| s.inspector_ui(ui, doc.composition(), frames));
                    });
                    s.workspace_surface(ui, &ctx, "Composition", "center", |_, ui| {
                        available = ui.available_size();
                    });
                },
            );
            output.textures_delta.clear();
            assert!(
                available.x > 300. && available.y > 200.,
                "Composition must remain visible: {available:?}"
            );
            assert!(
                s.timeline_drop.width() > 1000. && s.timeline_drop.height() > 150.,
                "Full timeline area must accept drops: {:?}",
                s.timeline_drop
            );
        }
    }
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            keys: SHORTCUTS
                .iter()
                .map(|(id, _, key)| (id.to_string(), key.to_string()))
                .collect(),
            node_positions: Default::default(),
            space_hand: true,
            ui_scale: 1.,
            docks: BTreeMap::new(),
            floating: BTreeMap::new(),
            split_item: false,
            effects: false,
            font: false,
            hidden_panels: BTreeSet::new(),
            collapsed_panels: BTreeSet::new(),
            timeline_width: 340.,
            timeline_columns: timeline_columns::defaults(),
            dock_tree: None,
        }
    }
}
#[derive(Default)]
pub struct State {
    pub imported_drop_frame: Option<u64>,
    pub panel_regions: BTreeMap<String, (Rect, egui::LayerId)>,
    pub hover_panel: String,
    pub clipboard: Option<(u64, Document, BTreeSet<String>, bool)>,
    pub middle_zoom: Option<egui::Pos2>,
    pub anchor_drag: Option<(aetherflow_headless::document::Layer, egui::Pos2)>,
    pub open_comps: Vec<String>,
    pub comp_frames: BTreeMap<String, i64>,
    pub comp_session: Option<u64>,
    pub project_selected: BTreeSet<String>,
    pub project_visible: Vec<String>,
    pub project_focus: bool,
    pub project_rect: Option<Rect>,
    pub project_layer: Option<egui::LayerId>,
    pub closed_folders: BTreeSet<String>,
    pub effects_browser: bool,
    pub show_modes: bool,
    pub effect_search: String,
    pub preferences_open: bool,
    pub project_settings: bool,
    pub inspector_project: bool,
    pub project_rename: Option<(String, String, bool)>,
    pub effects_open: bool,
    pub prefs: Preferences,
    pub selected: BTreeSet<String>,
    pub selection_context: Option<(u64, String)>,
    pub property_filter: String,
    pub viewer_rect: Option<Rect>,
    pub viewer_layer: Option<egui::LayerId>,
    pub previous_tool: Option<alpha::Tool>,
    pub timeline_ruler: Option<Rect>,
    pub timeline_layer: Option<egui::LayerId>,
    pub split_item: bool,
    pub shortcut_search: String,
    pub preference_error: String,
    pub dock_drag: Option<(String, egui::Pos2)>,
}
fn preferences_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|p| PathBuf::from(p).join("Library/Application Support/AetherFlow/preferences.json"))
}
impl Studio {
    pub(super) fn update_hover_panel(&mut self, ctx: &egui::Context) {
        if self.dialog_open() || ctx.egui_wants_keyboard_input() {
            return;
        }
        if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
            if let Some((name, _)) = self.ux.panel_regions.iter().find(|(_, (rect, layer))| {
                rect.contains(pos) && ctx.layer_id_at(pos) == Some(*layer)
            }) {
                self.ux.hover_panel = name.clone();
                self.ux.project_focus = name == "Project";
            }
        }
    }
    pub(super) fn copy_authoring_selection(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let snap = self.session.snapshot();
        let ids = if self.ux.project_focus {
            if self.ux.project_selected.is_empty() {
                self.project_drag_ids(&self.project_selection)
                    .into_iter()
                    .collect()
            } else {
                self.ux.project_selected.clone()
            }
        } else {
            self.selected_ids()
        };
        self.ux.clipboard = Some((snap.session_id, snap.document, ids, self.ux.project_focus));
        self.status = "Selection copied".into();
    }
    pub(super) fn paste_authoring_selection(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let Some((session, source, ids, project)) = self.ux.clipboard.clone() else {
            return;
        };
        if session != self.session.snapshot().session_id {
            self.status = "Copy items from the current project before pasting".into();
            return;
        }
        if project && !self.ux.project_focus {
            let old = self.ux.project_selected.clone();
            self.ux.project_selected = ids.clone();
            if let Some(id) = ids.first() {
                self.insert_project_items(id, self.frame, None);
            }
            self.ux.project_selected = old;
            return;
        }
        if !project && self.ux.project_focus {
            self.status = "Paste copied layers into a Composition or Timeline panel".into();
            return;
        }
        let mut next = self.session.snapshot().document;
        let mut copies = BTreeSet::new();
        let mut remap = BTreeMap::new();
        let mut parent_remap = BTreeMap::new();
        if project {
            for id in &ids {
                if let Some(asset) = source.assets.iter().find(|a| &a.id == id) {
                    let mut copy = asset.clone();
                    copy.id = editor::unique_layer_id(&next);
                    copy.name.push_str(" copy");
                    remap.insert(id.clone(), copy.id.clone());
                    copies.insert(copy.id.clone());
                    next.assets.push(copy);
                } else if let Some(comp) = source.compositions.iter().find(|c| &c.id == id) {
                    let mut copy = comp.clone();
                    copy.id = editor::unique_layer_id(&next);
                    copy.name.push_str(" copy");
                    copy.layers.clear();
                    copy.layer_order.clear();
                    remap.insert(id.clone(), copy.id.clone());
                    copies.insert(copy.id.clone());
                    next.compositions.push(copy);
                    let mut layer_map = BTreeMap::new();
                    for layer in &comp.layers {
                        let mut layer = layer.clone();
                        let original = layer.id.clone();
                        layer.id = editor::unique_layer_id(&next);
                        layer_map.insert(original, layer.id.clone());
                        next.compositions.last_mut().unwrap().layers.push(layer);
                    }
                    parent_remap.extend(layer_map.clone());
                    let copy = next.compositions.last_mut().unwrap();
                    copy.layer_order = comp
                        .layer_order
                        .iter()
                        .map(|id| layer_map[id].clone())
                        .collect();
                    for layer in &mut copy.layers {
                        if let Some(matte) = &mut layer.matte {
                            matte.layer = layer_map[&matte.layer].clone();
                        }
                    }
                } else {
                    self.status = "Copy and duplicate currently support source items and compositions; select items inside folders".into();
                    return;
                }
            }
            for comp in &mut next.compositions {
                if copies.contains(&comp.id) {
                    for layer in &mut comp.layers {
                        if let Some(source) = &mut layer.source {
                            if let Some(id) = remap.get(source) {
                                *source = id.clone();
                            }
                        }
                    }
                }
            }
        } else {
            for id in &source.composition().layer_order {
                if !ids.contains(id) {
                    continue;
                }
                let mut layer = source
                    .composition()
                    .layers
                    .iter()
                    .find(|l| &l.id == id)
                    .unwrap()
                    .clone();
                layer.id = editor::unique_layer_id(&next);
                remap.insert(id.clone(), layer.id.clone());
                copies.insert(layer.id.clone());
                next.composition_mut().layer_order.push(layer.id.clone());
                next.composition_mut().layers.push(layer);
            }
            let available: BTreeSet<_> = next
                .composition()
                .layers
                .iter()
                .map(|l| l.id.clone())
                .collect();
            for layer in &mut next.composition_mut().layers {
                if copies.contains(&layer.id) {
                    if let Some(matte) = &mut layer.matte {
                        if let Some(id) = remap.get(&matte.layer) {
                            matte.layer = id.clone();
                        } else if !available.contains(&matte.layer) {
                            layer.matte = None;
                        }
                    }
                }
            }
        }
        if copies.is_empty() {
            return;
        }
        if !project {
            parent_remap.extend(remap.clone());
        }
        for (old, new) in &parent_remap {
            if let Some(mut link) = parenting::link(&source, old) {
                if let Some(parent) = &link.parent {
                    if let Some(mapped) = parent_remap.get(parent) {
                        link.parent = Some(mapped.clone());
                    } else if !next.composition().layers.iter().any(|l| &l.id == parent) {
                        let layer = source
                            .composition()
                            .layers
                            .iter()
                            .find(|l| &l.id == old)
                            .unwrap();
                        link.offset = parenting::correction(&source, layer, self.time()).unwrap();
                        link.parent = None;
                    }
                }
                next.extensions
                    .entry(parenting::EXT.into())
                    .or_insert_with(|| serde_json::json!({}))[new] =
                    serde_json::to_value(link).unwrap();
                editor::feature(&mut next, "layer-parenting.v1");
            }
        }
        if project {
            if let Some(metadata) = source
                .extensions
                .get("org.aetherflow.text")
                .and_then(|v| v.as_object())
            {
                for (old, new) in &remap {
                    if let Some(value) = metadata.get(old) {
                        let mut value = value.clone();
                        value["source"] = serde_json::json!(new);
                        next.extensions
                            .entry("org.aetherflow.text".into())
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .unwrap()
                            .insert(new.clone(), value);
                    }
                }
            }
        }
        if next.compositions.len() > 1 {
            editor::feature(&mut next, "composition-instances.v1");
        }
        if let Err(error) = next.validate() {
            self.status = error.to_string();
            return;
        }
        self.replace_project(next);
        if project {
            self.project_selection = copies.first().unwrap().clone();
            self.ux.project_selected = copies;
        } else {
            self.selected = copies.first().unwrap().clone();
            self.ux.selected = copies;
            self.fields_for = None;
        }
        self.status = "Selection pasted".into();
    }
    pub(super) fn duplicate_focused_selection(&mut self) {
        if self.ux.project_focus {
            let clipboard = self.ux.clipboard.clone();
            self.copy_authoring_selection();
            self.paste_authoring_selection();
            self.ux.clipboard = clipboard;
        } else {
            self.duplicate_selected_layers();
        }
    }
    pub(super) fn move_anchor_world(
        &mut self,
        layer: &aetherflow_headless::document::Layer,
        point: [f64; 2],
    ) {
        if !self.flush_fields() {
            return;
        }
        let (position, _) = evaluate::layer_values(layer, self.time()).unwrap();
        if (position[0] - point[0]).abs() + (position[1] - point[1]).abs() < 0.000001 {
            return;
        }
        let transform = evaluate::transform(layer, self.time()).unwrap();
        let anchor = evaluate::local(point, position, &transform);
        self.apply(vec![
            editor::property(
                layer,
                "anchor",
                serde_json::json!(anchor),
                self.time(),
                false,
            ),
            editor::property(
                layer,
                "position",
                serde_json::json!(point),
                self.time(),
                false,
            ),
        ]);
    }
    pub(super) fn expand_layer_selection(&mut self, id: &str, expand: bool) {
        let selected = self.selected_ids();
        let ids = if selected.contains(id) {
            selected
        } else {
            std::collections::BTreeSet::from([id.to_string()])
        };
        for id in ids {
            if expand {
                self.expanded_layers.insert(id);
            } else {
                self.expanded_layers.remove(&id);
            }
        }
        if expand {
            self.ux.property_filter.clear();
        }
    }
    pub(super) fn toggle_split_view(&mut self) {
        self.ux.split_item = !self.ux.split_item;
        self.alpha.item_view = false;
        let doc = self.session.snapshot().document;
        if !doc.assets.iter().any(|a| a.id == self.project_selection)
            && !doc
                .compositions
                .iter()
                .any(|c| c.id == self.project_selection)
        {
            self.project_selection = doc.composition().id.clone();
        }
    }
    pub(super) fn select_project_items(&mut self, id: &str, mods: egui::Modifiers) {
        self.ux.project_focus = true;
        let mut ids = self.ux.project_selected.clone();
        if ids.is_empty() && !self.project_selection.is_empty() {
            ids.insert(self.project_selection.clone());
        }
        if mods.shift {
            if let (Some(a), Some(b)) = (
                self.ux
                    .project_visible
                    .iter()
                    .position(|x| x == &self.project_selection),
                self.ux.project_visible.iter().position(|x| x == id),
            ) {
                ids.extend(self.ux.project_visible[a.min(b)..=a.max(b)].iter().cloned());
            }
        } else if mods.command {
            if !ids.remove(id) {
                ids.insert(id.into());
            }
        } else {
            ids.clear();
            ids.insert(id.into());
        }
        self.project_selection = if ids.contains(id) {
            id.into()
        } else {
            ids.iter().next().cloned().unwrap_or_default()
        };
        self.ux.project_selected = ids;
        self.ux.inspector_project = true;
    }
    pub(super) fn project_drag_ids(&self, dragged: &str) -> Vec<String> {
        if self.ux.project_selected.contains(dragged) {
            self.ux.project_selected.iter().cloned().collect()
        } else {
            vec![dragged.into()]
        }
    }
    pub(super) fn insert_project_items(
        &mut self,
        dragged: &str,
        frame: i64,
        point: Option<[f64; 2]>,
    ) {
        if !self.flush_fields() {
            return;
        }
        let mut next = self.session.snapshot().document;
        let sources: Vec<_> = self
            .project_drag_ids(dragged)
            .into_iter()
            .filter(|id| {
                next.assets.iter().any(|a| &a.id == id)
                    || next.compositions.iter().any(|c| &c.id == id)
            })
            .collect();
        if sources.is_empty() {
            self.status =
                "Select source items inside the folder to add them to a composition".into();
            return;
        }
        let mut layers = BTreeSet::new();
        for (index, source) in sources.into_iter().enumerate() {
            match editor::instance_at(&next, &source, frame) {
                Ok((id, Command::ReplaceDocument { mut document })) => {
                    if let Some(p) = point {
                        let layer = document
                            .composition_mut()
                            .layers
                            .iter_mut()
                            .find(|l| l.id == id)
                            .unwrap();
                        layer.position = [
                            p[0] + index as f64 * 24. - layer.size[0] / 2.,
                            p[1] + index as f64 * 24. - layer.size[1] / 2.,
                        ];
                    }
                    next = document;
                    layers.insert(id);
                }
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
                _ => unreachable!(),
            }
        }
        if let Err(e) = next.validate() {
            self.status = e.to_string();
            return;
        }
        self.playing = false;
        self.replace_project(next);
        self.frame = frame;
        if let Some(id) = layers.last() {
            self.selected = id.clone();
        }
        self.ux.selected = layers;
        self.fields_for = None;
    }
    pub(super) fn open_source_view(&mut self) {
        self.alpha.item_frame = 0;
        self.alpha.item_view = !(self.ux.split_item || self.alpha.item_window);
    }
    pub(super) fn apply_effect_to_selection(&mut self, kind: &str) {
        if !aetherflow_headless::effects::CATALOG
            .iter()
            .any(|e| e.0 == kind)
            || !self.flush_fields()
        {
            return;
        }
        let ids = self.selected_ids();
        let mut doc = self.session.snapshot().document;
        let eligible: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|l| ids.contains(&l.id) && !workspace::is_audio(&doc, l))
            .map(|l| l.id.clone())
            .collect();
        if eligible.is_empty() {
            self.status = "Select a visual layer to add an effect".into();
            return;
        }
        for layer in &mut doc.composition_mut().layers {
            if eligible.contains(&layer.id) {
                layer
                    .effects
                    .push(aetherflow_headless::effects::default_effect(kind));
            }
        }
        editor::feature(&mut doc, "color-effects.v1");
        if aetherflow_headless::effects::extended(&aetherflow_headless::effects::default_effect(
            kind,
        )) {
            editor::feature(&mut doc, "image-effects.v1");
        }
        self.replace_project(doc);
        self.ux.effects_open = true;
    }
    pub(super) fn effects_system_menu(&mut self, ui: &mut egui::Ui) {
        ui.strong("Effects System");
        ui.add(egui::TextEdit::singleline(&mut self.ux.effect_search).hint_text("Search effects"));
        ui.separator();
        for category in ["Blur & Glow", "Generate", "Distort", "Color"] {
            ui.weak(category);
            for &(id, name, group) in aetherflow_headless::effects::CATALOG {
                if group == category
                    && name
                        .to_lowercase()
                        .contains(&self.ux.effect_search.to_lowercase())
                    && ui.button(name).clicked()
                {
                    self.apply_effect_to_selection(id);
                    ui.close();
                }
            }
        }
        ui.separator();
        if ui.button("Open Effect Controls").clicked() {
            self.ux.effects_open = true;
            ui.close();
        }
    }
    #[cfg(test)]
    pub(super) fn workspace_surface(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        name: &'static str,
        default: &str,
        content: impl FnOnce(&mut Studio, &mut egui::Ui),
    ) {
        if self.ux.prefs.hidden_panels.contains(name) {
            self.ux.panel_regions.remove(name);
            return;
        }
        let mut dock = self
            .ux
            .prefs
            .docks
            .get(name)
            .map(String::as_str)
            .unwrap_or(default)
            .to_owned();
        if (dock == "left" || dock == "right")
            && name != "Composition"
            && ui.available_width() < 500.
        {
            dock = "floating".into();
        }
        let size = if name == "Timeline" {
            300.
        } else if name == "Composition" {
            600.
        } else {
            270.
        };
        let floating = self.ux.prefs.floating.get(name).copied().unwrap_or([
            80.,
            100.,
            if name == "Composition" { 650. } else { 400. },
            400.,
        ]);
        let generation = self.workspace_generation;
        let show = |ui: &mut egui::Ui| {
            self.ux
                .panel_regions
                .insert(name.into(), (ui.max_rect(), ui.layer_id()));
            ui.horizontal(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text(format!("Hide {name} · reopen from Window"))
                    .clicked()
                {
                    self.ux.prefs.hidden_panels.insert(name.into());
                }
                let response = ui.add_sized(
                    [(ui.available_width() - 30.).max(30.), 22.],
                    egui::Button::new("")
                        .frame(false)
                        .sense(egui::Sense::click_and_drag()),
                );
                ui.painter().text(
                    response.rect.left_center() + egui::vec2(4., 0.),
                    egui::Align2::LEFT_CENTER,
                    format!("⠿  {name}"),
                    egui::FontId::proportional(11.),
                    Color32::from_gray(210),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                });
                ui.menu_button("⋯", |ui| {
                    for (id, label) in [
                        ("left", "Dock left"),
                        ("right", "Dock right"),
                        ("bottom", "Dock bottom"),
                        ("floating", "Float panel"),
                    ] {
                        if ui.button(label).clicked() {
                            self.ux.prefs.docks.insert(name.into(), id.into());
                            self.workspace_generation += 1;
                            ui.close();
                        }
                    }
                    if name == "Composition" && ui.button("Dock center").clicked() {
                        self.ux.prefs.docks.insert(name.into(), "center".into());
                        ui.close();
                    }
                })
                .response
                .on_hover_text(format!("{name} panel placement"));
                response.clone().on_hover_text(
                    "Drag to an edge to dock; drag inward to float. Right-click for placement.",
                );
                response.context_menu(|ui| {
                    for (value, label) in [
                        ("left", "Dock left"),
                        ("right", "Dock right"),
                        ("bottom", "Dock bottom"),
                        ("floating", "Float panel"),
                    ] {
                        if ui.button(label).clicked() {
                            self.ux.prefs.docks.insert(name.into(), value.into());
                            self.workspace_generation += 1;
                            ui.close();
                        }
                    }
                    if name == "Composition" && ui.button("Dock center").clicked() {
                        self.ux.prefs.docks.insert(name.into(), "center".into());
                        ui.close();
                    }
                });
                for event in ctx.input(|i| i.events.clone()) {
                    match event {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } if response.rect.contains(pos)
                            && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                        {
                            self.ux.dock_drag = Some((name.into(), pos));
                        }
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            ..
                        } if self.ux.dock_drag.as_ref().is_some_and(|d| d.0 == name) => {
                            let (_, start) = self.ux.dock_drag.take().unwrap();
                            if pos.distance(start) > 6. {
                                let screen = ctx.content_rect();
                                let target = if pos.x < screen.left() + 90. {
                                    "left"
                                } else if pos.x > screen.right() - 90. {
                                    "right"
                                } else if pos.y > screen.bottom() - 90. {
                                    "bottom"
                                } else if name == "Composition"
                                    && pos.distance(screen.center()) < 100.
                                {
                                    "center"
                                } else {
                                    "floating"
                                };
                                self.ux.prefs.docks.insert(name.into(), target.into());
                                self.alpha.panel_positions.insert(name.into(), pos);
                                self.ux
                                    .prefs
                                    .floating
                                    .insert(name.into(), [pos.x, pos.y, 400., 400.]);
                                self.workspace_generation += 1;
                                ctx.request_repaint();
                            }
                        }
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        } => self.ux.dock_drag = None,
                        _ => (),
                    }
                }
            });
            ui.separator();
            content(self, ui);
            let panel = self.ux.panel_regions[name].0;
            if ctx
                .pointer_hover_pos()
                .is_some_and(|p| panel.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()))
            {
                ui.painter().rect_stroke(
                    panel.shrink(1.),
                    2.,
                    egui::Stroke::new(1., Color32::from_rgb(126, 108, 180)),
                    egui::StrokeKind::Inside,
                );
            }
        };
        match dock.as_str() {
            "left" => {
                egui::Panel::left(egui::Id::new((name, generation)))
                    .resizable(true)
                    .max_size((ctx.content_rect().width() * 0.24).max(180.))
                    .default_size(size)
                    .min_size(180.)
                    .show(ui, show);
            }
            "right" => {
                egui::Panel::right(egui::Id::new((name, generation)))
                    .resizable(true)
                    .max_size((ctx.content_rect().width() * 0.24).max(180.))
                    .default_size(size)
                    .min_size(180.)
                    .show(ui, show);
            }
            "bottom" => {
                egui::Panel::bottom(egui::Id::new((name, generation)))
                    .resizable(true)
                    .default_size(size)
                    .min_size(160.)
                    .show(ui, show);
            }
            "center" => {
                egui::CentralPanel::default().show(ui, show);
            }
            _ => {
                let result = egui::Window::new(format!("{name} panel"))
                    .id(egui::Id::new((name, generation, "floating")))
                    .default_pos([floating[0], floating[1]])
                    .default_size([floating[2], floating[3]])
                    .resizable(true)
                    .show(ctx, show);
                if let Some(response) = result {
                    let r = response.response.rect;
                    self.ux
                        .prefs
                        .floating
                        .insert(name.into(), [r.left(), r.top(), r.width(), r.height()]);
                }
            }
        }
    }
    pub(super) fn load_preferences(&mut self) {
        if let Some(path) = preferences_path() {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(prefs) = serde_json::from_slice::<Preferences>(&bytes) {
                    self.ux.prefs = prefs;
                    self.ux.split_item = self.ux.prefs.split_item;
                    self.ux.effects_open = self.ux.prefs.effects;
                    self.authoring.font_open = self.ux.prefs.font;
                }
            }
        }
    }
    pub(super) fn save_preferences(&mut self) {
        self.ux.prefs.split_item = self.ux.split_item;
        self.ux.prefs.effects = self.ux.effects_open;
        self.ux.prefs.font = self.authoring.font_open;
        let Some(path) = preferences_path() else {
            self.ux.preference_error = "Application preferences folder unavailable".into();
            return;
        };
        let result = std::fs::create_dir_all(path.parent().unwrap())
            .map_err(|e| e.to_string())
            .and_then(|_| {
                let data = serde_json::to_vec_pretty(&self.ux.prefs).map_err(|e| e.to_string())?;
                storage::atomic_write(&path, &data, storage::Fault::None).map_err(|e| e.to_string())
            });
        self.ux.preference_error = result
            .err()
            .unwrap_or_else(|| "Preferences and workspace saved".into());
    }
    pub(super) fn deselect_layers(&mut self) {
        self.ux.inspector_project = false;
        if !self.flush_fields() {
            return;
        }
        self.selected.clear();
        self.ux.selected.clear();
        self.authoring.selected_keys.clear();
        self.authoring.live_layer = None;
        self.authoring.text = None;
        self.fields_for = None;
    }
    pub(super) fn selected_ids(&self) -> BTreeSet<String> {
        let doc = self.session.snapshot().document;
        let mut ids: BTreeSet<_> = doc
            .composition()
            .layer_order
            .iter()
            .filter(|id| self.ux.selected.contains(*id))
            .cloned()
            .collect();
        if ids.is_empty() && doc.composition().layer_order.contains(&self.selected) {
            ids.insert(self.selected.clone());
        }
        ids
    }
    pub(super) fn select_with_modifiers(&mut self, id: &str, mods: egui::Modifiers) {
        self.ux.inspector_project = false;
        if !self.flush_fields() {
            return;
        }
        let order = self
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .clone();
        let mut ids = self.selected_ids();
        if mods.shift {
            if let (Some(a), Some(b)) = (
                order.iter().position(|x| x == &self.selected),
                order.iter().position(|x| x == id),
            ) {
                ids.extend(order[a.min(b)..=a.max(b)].iter().cloned());
            }
        } else if mods.command {
            if !ids.remove(id) {
                ids.insert(id.into());
            }
        } else {
            ids.clear();
            ids.insert(id.into());
        }
        self.selected = if ids.contains(id) {
            id.into()
        } else {
            ids.iter().next().cloned().unwrap_or_default()
        };
        self.ux.selected = ids;
        self.fields_for = None;
    }
    pub(super) fn delete_selected_layers(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let ids = self.selected_ids();
        let mut doc = self.session.snapshot().document;
        if ids.len() >= doc.composition().layers.len() {
            self.status = "Keep at least one layer in this alpha composition".into();
            return;
        }
        // Detach surviving children at the current frame before removing parents.
        let children: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|l| {
                !ids.contains(&l.id)
                    && parenting::link(&doc, &l.id)
                        .and_then(|p| p.parent)
                        .is_some_and(|p| ids.contains(&p))
            })
            .map(|l| l.id.clone())
            .collect();
        for child in children {
            match parenting::assign(&doc, &child, None, self.time()) {
                Ok(d) => doc = d,
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            }
        }
        if let Some(map) = doc
            .extensions
            .get_mut(parenting::EXT)
            .and_then(|v| v.as_object_mut())
        {
            for id in &ids {
                map.remove(id);
            }
        }
        doc.composition_mut()
            .layers
            .retain(|l| !ids.contains(&l.id));
        doc.composition_mut()
            .layer_order
            .retain(|id| !ids.contains(id));
        self.replace_project(doc);
        self.ux.selected.clear();
    }
    pub(super) fn duplicate_selected_layers(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let ids = self.selected_ids();
        let doc = self.session.snapshot().document;
        let mut temp = Session::new(doc).unwrap();
        let mut copies = BTreeSet::new();
        for id in ids {
            let result =
                editor::duplicate(&temp.snapshot().document, &id).and_then(|(id, commands)| {
                    temp.apply(temp.revision(), &commands)?;
                    Ok(id)
                });
            match result {
                Ok(id) => {
                    copies.insert(id);
                }
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            }
        }
        self.replace_project(temp.snapshot().document);
        if let Some(id) = copies.last() {
            self.selected = id.clone();
        }
        self.ux.selected = copies;
        self.fields_for = None;
    }
    pub(super) fn move_selected_layers(&mut self, forward: bool) {
        if !self.flush_fields() {
            return;
        }
        let ids = self.selected_ids();
        let mut order = self
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .clone();
        if forward {
            for i in (0..order.len().saturating_sub(1)).rev() {
                if ids.contains(&order[i]) && !ids.contains(&order[i + 1]) {
                    order.swap(i, i + 1);
                }
            }
        } else {
            for i in 1..order.len() {
                if ids.contains(&order[i]) && !ids.contains(&order[i - 1]) {
                    order.swap(i, i - 1);
                }
            }
        }
        self.apply(vec![Command::LayerOrder { value: order }]);
    }
    pub(super) fn drop_selected_layers(&mut self, doc: &Document, dragged: &str, gap: usize) {
        let mut ids = self.selected_ids();
        if !ids.contains(dragged) {
            ids.clear();
            ids.insert(dragged.into());
        }
        let display: Vec<_> = doc
            .composition()
            .layer_order
            .iter()
            .rev()
            .cloned()
            .collect();
        let moving: Vec<_> = display
            .iter()
            .filter(|id| ids.contains(*id))
            .cloned()
            .collect();
        let before = display
            .iter()
            .take(gap)
            .filter(|id| ids.contains(*id))
            .count();
        let mut rest: Vec<_> = display.into_iter().filter(|id| !ids.contains(id)).collect();
        let at = gap.saturating_sub(before).min(rest.len());
        rest.splice(at..at, moving);
        rest.reverse();
        self.apply(vec![Command::LayerOrder { value: rest }]);
        self.ux.selected = ids;
        self.selected = dragged.into();
    }
    pub(super) fn project_drop_frame(&self, point: egui::Pos2, doc: &Document) -> i64 {
        let ruler = self.ux.timeline_ruler.unwrap_or(self.timeline_drop);
        let frames = editor::timeline_frames(doc).unwrap_or(1);
        if point.x < ruler.left() {
            return self.frame.clamp(0, frames - 1);
        }
        (self.timeline_view(doc).0 as f32
            + (point.x - ruler.left()) / ruler.width().max(1.) * self.timeline_view(doc).1 as f32)
            .round()
            .clamp(0., (frames - 1) as f32) as i64
    }
    pub(super) fn app_shortcuts(&mut self, ctx: &egui::Context) {
        self.update_hover_panel(ctx);
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if !matches!(self.alpha.tool, alpha::Tool::Points | alpha::Tool::Tangent) {
                self.deselect_layers();
            }
            self.authoring.selected_keys.clear();
            self.authoring.graph_drag = None;
            self.authoring.graph_scrub = false;
            self.key_drag = None;
        }
        let snap = self.session.snapshot();
        let context = (snap.session_id, snap.document.composition().id.clone());
        if self
            .authoring
            .key_context
            .as_ref()
            .is_some_and(|old| old != &context)
        {
            self.authoring.selected_keys.clear();
            self.authoring.key_context = None;
        }
        if self.ux.hover_panel == "Timeline"
            && !self.authoring.selected_keys.is_empty()
            && !self.dialog_open()
            && !ctx.egui_wants_keyboard_input()
            && ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            self.delete_selected_keys();
            return;
        }

        if self.ux.selection_context.as_ref() != Some(&context) {
            self.ux.selected.clear();
            if self
                .ux
                .selection_context
                .as_ref()
                .is_some_and(|old| old.0 != context.0)
            {
                self.ux.project_selected.clear();
                self.ux.closed_folders.clear();
            }
            self.ux.selection_context = Some(context);
        }
        if self.ux.previous_tool.is_some()
            && (!ctx.input(|i| i.key_down(egui::Key::Space)) || !ctx.input(|i| i.focused))
        {
            self.ux.previous_tool = None;
            self.alpha.tool = alpha::Tool::Select;
            if let Some((a, b)) = self.alpha.gesture.take() {
                self.alpha.pan += b - a;
            }
        }
        if self.dialog_open() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let hovered = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
            (self.ux.viewer_rect.is_some_and(|r| r.contains(p))
                && ctx.layer_id_at(p) == self.ux.viewer_layer)
                || self
                    .alpha
                    .item_navigation
                    .viewport
                    .is_some_and(|(r, l)| r.contains(p) && ctx.layer_id_at(p) == Some(l))
        });
        if self.ux.prefs.space_hand && hovered && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.ux.previous_tool = Some(self.alpha.tool);
            self.alpha.tool = alpha::Tool::Hand;
            self.playing = false;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                if !self.native_menus() && modifiers.command {
                    if key == egui::Key::C {
                        self.copy_authoring_selection();
                        continue;
                    }
                    if key == egui::Key::V {
                        self.paste_authoring_selection();
                        continue;
                    }
                }
                if key == egui::Key::Tab && modifiers.ctrl {
                    self.sync_comp_tabs();
                    let active = self.session.snapshot().document.composition().id.clone();
                    let count = self.ux.open_comps.len();
                    if count > 1 {
                        let index = self
                            .ux
                            .open_comps
                            .iter()
                            .position(|id| id == &active)
                            .unwrap_or(0);
                        let next = (index + if modifiers.shift { count - 1 } else { 1 }) % count;
                        let id = self.ux.open_comps[next].clone();
                        self.activate_comp(&id);
                        self.alpha.item_view = false;
                    }
                    continue;
                }
                if key == egui::Key::Delete || key == egui::Key::Backspace {
                    if self.ux.project_focus {
                        self.remove_project_selection();
                    } else {
                        self.delete_selected_layers();
                    }
                    continue;
                }
                if modifiers.command || modifiers.alt || modifiers.ctrl {
                    continue;
                }
                if key == egui::Key::PageUp || key == egui::Key::PageDown {
                    let step = if modifiers.shift { 10 } else { 1 };
                    self.frame = (self.frame
                        + if key == egui::Key::PageUp {
                            -step
                        } else {
                            step
                        })
                    .clamp(
                        0,
                        editor::timeline_frames(&self.session.snapshot().document).unwrap() - 1,
                    );
                    self.playing = false;
                    continue;
                }
                let action = self
                    .ux
                    .prefs
                    .keys
                    .iter()
                    .find(|(_, v)| v.eq_ignore_ascii_case(key.name()))
                    .map(|(id, _)| id.clone());
                match action.as_deref() {
                    Some("select") => self.alpha.tool = alpha::Tool::Select,
                    Some("hand") => self.alpha.tool = alpha::Tool::Hand,
                    Some("zoom") => self.alpha.tool = alpha::Tool::Zoom,
                    Some("orbit") => self.alpha.tool = alpha::Tool::Orbit,
                    Some("shape") => {
                        self.alpha.tool = if self.alpha.tool == alpha::Tool::Rectangle {
                            alpha::Tool::Ellipse
                        } else {
                            alpha::Tool::Rectangle
                        }
                    }
                    Some(
                        property @ ("position" | "scale" | "rotation" | "opacity" | "anchor"
                        | "animated"),
                    ) => {
                        self.ux.property_filter = if self.ux.property_filter == property {
                            String::new()
                        } else {
                            property.into()
                        };
                        self.expanded_layers.extend(self.selected_ids());
                    }
                    _ => (),
                }
            }
        }
    }
    pub(super) fn project_footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::button(ui, icons::Icon::Folder, false, "New project folder").clicked() {
                self.alpha.project_new_folder = true;
            }
            if icons::button(
                ui,
                icons::Icon::Settings,
                false,
                "Project settings · color and bit depth",
            )
            .clicked()
            {
                self.ux.project_settings = true;
            }
            ui.weak("32 bpc · linear sRGB");
        });
    }
    pub(super) fn application_windows(&mut self, ctx: &egui::Context) {
        let mut browser = self.ux.effects_browser;
        egui::Window::new("Effects System")
            .open(&mut browser)
            .default_width(300.)
            .show(ctx, |ui| {
                self.effects_system_menu(ui);
            });
        self.ux.effects_browser = browser;
        let mut open = self.ux.project_settings;
        egui::Window::new("Project Settings")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                self.time_display_settings(ui);
                egui::Grid::new("project_color_info")
                    .spacing([28., 12.])
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Working profile", "Linear sRGB / D65"),
                            ("Processing depth", "32-bit floating point per channel"),
                            ("Display / PNG output", "sRGB · 8-bit per channel"),
                            ("16-bit output", "Not supported in this alpha"),
                            ("Compositing", "Linear light · premultiplied alpha"),
                        ] {
                            ui.label(label);
                            ui.strong(value);
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.weak("Profile conversion and selectable output depth are not implemented yet.");
            });
        self.ux.project_settings = open;
        let mut open = self.ux.preferences_open;
        egui::Window::new("Application Preferences").open(&mut open).default_width(500.).show(ctx, |ui| {
            ui.checkbox(&mut self.ux.prefs.space_hand, "Hold Space over Composition for temporary Hand tool");
            if ui.add(egui::Slider::new(&mut self.ux.prefs.ui_scale,0.8..=1.5).text("Interface scale")).changed() {ctx.set_zoom_factor(self.ux.prefs.ui_scale);}
            ui.separator();ui.strong("Keyboard Commands");ui.weak("After Effects-style defaults · single-letter tool and property shortcuts");
            ui.add(egui::TextEdit::singleline(&mut self.ux.shortcut_search).hint_text("Find command"));
            let search = self.ux.shortcut_search.to_lowercase();
            egui::Grid::new("key_commands").striped(true).show(ui, |ui| {
                for (id,label,default) in SHORTCUTS {if !label.to_lowercase().contains(&search) {continue;} ui.label(*label);
                    let key = self.ux.prefs.keys.entry(id.to_string()).or_insert_with(||default.to_string());
                    ui.add(egui::TextEdit::singleline(key).desired_width(42.).char_limit(1)); *key=key.to_uppercase();ui.end_row();
                }
            });
            ui.weak("⌘N New Comp · ⌘K Comp Settings · ⌘D Duplicate · ⌘A Select All\n⌘S Save · ⇧⌘I Import · Delete Remove · Page Up/Down Step frame");
            ui.horizontal(|ui| {
                if ui.button("Restore default keys").clicked() {self.ux.prefs.keys=Preferences::default().keys;}
                if ui.button("Save preferences").clicked() {
                    let values:Vec<_>=self.ux.prefs.keys.values().collect();
                    let unique:BTreeSet<_>=values.iter().copied().collect();
                    if unique.len()!=values.len() || values.iter().any(|v| v.len()!=1 || !v.bytes().all(|b| b.is_ascii_uppercase())) {self.ux.preference_error="Use a different letter A–Z for each command".into();}
                    else {self.save_preferences();}
                }
            });ui.label(&self.ux.preference_error);
        });
        self.ux.preferences_open = open;
    }
}
