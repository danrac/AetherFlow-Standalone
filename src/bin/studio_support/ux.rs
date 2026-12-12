use super::*;
use std::collections::{BTreeMap, BTreeSet};

const EFFECT_PICKER_SHORTCUT: &str = "Ctrl+Space";

pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    (
        "effect_picker",
        "Search and apply effects",
        EFFECT_PICKER_SHORTCUT,
    ),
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
    ("animated", "Show keyframed properties", "U"),
    ("effects", "Show Effects", "E"),
    ("masks", "Show Masks", "M"),
    ("feather", "Show Mask Feather", "F"),
    ("audio", "Show Audio Levels", "L"),
];
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub automatic_recovery: bool,
    pub check_updates_on_launch: bool,
    pub python_executable: String,
    pub openmvg_runtime: String,
    pub workspaces: BTreeMap<String, workspace_presets::Layout>,
    pub history: bool,
    pub render_defaults: Option<alpha::RenderDefaults>,
    pub output_presets: BTreeMap<String, alpha::OutputPreset>,
    pub embed_project_path: bool,
    pub preview_cache_mib: usize,
    pub preview_divisor: u32,
    pub show_layer_bounds: bool,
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
    pub timeline_toggle_width: f32,
    pub combined_dimensions: bool,
    pub dock_tree: Option<super::docking::Node>,
    /// Directory containing direct child external-effect packages.
    pub effect_plugin_directory: String,
    /// Explicitly trusted external package IDs. Project data cannot add to this set.
    pub enabled_effect_plugins: BTreeSet<String>,
    /// Marks migration from the earlier preview, whose default was all-off.
    pub bundled_effect_defaults_initialized: bool,
    /// Release version suppressed by the user's "Skip this version" choice.
    pub skipped_update_version: Option<String>,
    /// Smart viewer source policy: follow the last focused editor, or pin one source.
    pub smart_viewer_mode: SmartViewerMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartViewerMode {
    #[default]
    Auto,
    Timeline,
    NodeEditor,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_preferences_roundtrip_and_older_preferences_default_empty() {
        let old: Preferences = serde_json::from_str("{}").unwrap();
        assert!(old.openmvg_runtime.is_empty());
        assert!(old.skipped_update_version.is_none());
        assert!(old.check_updates_on_launch);
        assert_eq!(old.smart_viewer_mode, SmartViewerMode::Auto);
        let mut prefs = old;
        prefs.check_updates_on_launch = false;
        prefs.openmvg_runtime = "/opt/aetherflow/OpenMVG".into();
        prefs.skipped_update_version = Some("1.2.23".into());
        prefs.smart_viewer_mode = SmartViewerMode::NodeEditor;
        let saved = serde_json::to_vec(&prefs).unwrap();
        let reopened: Preferences = serde_json::from_slice(&saved).unwrap();
        assert!(!reopened.check_updates_on_launch);
        assert_eq!(reopened.openmvg_runtime, "/opt/aetherflow/OpenMVG");
        assert_eq!(reopened.skipped_update_version.as_deref(), Some("1.2.23"));
        assert_eq!(reopened.smart_viewer_mode, SmartViewerMode::NodeEditor);
    }

    #[test]
    fn bundled_plugin_defaults_apply_once_and_preserve_existing_choices() {
        let bundled = [
            "com.aetherflow.builtin.blur".to_owned(),
            "com.aetherflow.builtin.glow".to_owned(),
            "com.aetherflow.builtin.particles".to_owned(),
        ]
        .into_iter()
        .collect::<BTreeSet<_>>();
        let mut fresh = Preferences::default();
        assert!(initialize_bundled_effect_defaults(&mut fresh, &bundled));
        assert_eq!(fresh.enabled_effect_plugins, bundled);
        let mut reopened: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&fresh).unwrap()).unwrap();
        assert!(reopened.bundled_effect_defaults_initialized);
        assert_eq!(
            reopened.enabled_effect_plugins,
            fresh.enabled_effect_plugins
        );
        let upgraded_bundle = [
            "com.aetherflow.builtin.blur".to_owned(),
            "com.aetherflow.builtin.glow".to_owned(),
            "com.aetherflow.builtin.particles".to_owned(),
            "com.aetherflow.builtin.wave-distort".to_owned(),
        ]
        .into_iter()
        .collect::<BTreeSet<_>>();
        assert!(!initialize_bundled_effect_defaults(
            &mut reopened,
            &upgraded_bundle
        ));
        assert_eq!(
            reopened.enabled_effect_plugins,
            fresh.enabled_effect_plugins
        );
        assert!(!initialize_bundled_effect_defaults(
            &mut fresh,
            &BTreeSet::new()
        ));

        // Empty means the user deliberately disabled every bundle after the
        // one-time migration. A package update must not turn those choices on.
        let mut all_disabled = Preferences {
            bundled_effect_defaults_initialized: true,
            ..Preferences::default()
        };
        assert!(!initialize_bundled_effect_defaults(
            &mut all_disabled,
            &upgraded_bundle
        ));
        assert!(all_disabled.enabled_effect_plugins.is_empty());

        let mut existing = Preferences::default();
        existing
            .enabled_effect_plugins
            .insert("developer.custom.effect".into());
        assert!(initialize_bundled_effect_defaults(&mut existing, &bundled));
        assert_eq!(
            existing.enabled_effect_plugins,
            ["developer.custom.effect".to_owned()].into_iter().collect()
        );
    }

    #[test]
    fn refreshing_bundled_package_preserves_all_disabled_preferences() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-disabled-plugin-refresh-{}-{unique}",
            std::process::id()
        ));
        let bundled = root.join("bundle");
        let installed = root.join("Effects");
        let package = bundled.join("external-builtin-gradient");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("aetherflow-effect.json"),
            include_bytes!(
                "../../../examples/plugins/external-builtin-gradient/aetherflow-effect.json"
            ),
        )
        .unwrap();
        std::fs::write(
            package.join("generator_worker.py"),
            include_bytes!(
                "../../../examples/plugins/external-builtin-gradient/generator_worker.py"
            ),
        )
        .unwrap();
        aetherflow_headless::plugin_api::synchronize_bundled_effect_packages(&bundled, &installed)
            .unwrap();

        let mut prefs = Preferences {
            bundled_effect_defaults_initialized: true,
            ..Preferences::default()
        };
        // Empty is an intentional all-disabled choice once migration ran.
        assert!(prefs.enabled_effect_plugins.is_empty());
        let before = serde_json::to_vec(&prefs).unwrap();
        std::fs::write(
            package.join("generator_worker.py"),
            b"new bundled worker bytes",
        )
        .unwrap();
        let sync = aetherflow_headless::plugin_api::synchronize_bundled_effect_packages(
            &bundled, &installed,
        )
        .unwrap();
        assert!(sync
            .updated
            .contains(&"com.aetherflow.builtin.gradient".into()));
        let ids = aetherflow_headless::plugin_api::bundled_effect_package_ids_exact_match(
            &bundled, &installed,
        )
        .unwrap();
        assert!(!initialize_bundled_effect_defaults(&mut prefs, &ids));
        assert_eq!(serde_json::to_vec(&prefs).unwrap(), before);
        assert!(prefs.enabled_effect_plugins.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }
    fn studio_with_gpu_effects() -> (Studio, crate::ExampleGpuEffectsTestGuard) {
        let guard = crate::enable_example_gpu_effects_for_tests();
        (studio(), guard)
    }
    #[test]
    fn quick_effect_search_accepts_keyboard_selection_on_multiple_layers() {
        let mut studio = studio();
        let doc = Document::parse(include_bytes!("../../../examples/two-solids.json")).unwrap();
        let ids = doc.composition().layer_order.clone();
        studio.session = Session::new(doc).unwrap();
        studio.selected = ids[0].clone();
        studio.ux.selected = ids.into_iter().collect();
        let ctx = egui::Context::default();
        let mut run = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |_| {
                    studio.app_shortcuts(&ctx);
                    studio.effect_picker_ui(&ctx);
                },
            );
            output.textures_delta.clear();
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        let primary = egui::Modifiers {
            command: !cfg!(target_os = "macos"),
            ctrl: true,
            ..Default::default()
        };
        let no_mod = egui::Modifiers::NONE;
        run(vec![key(egui::Key::Space, primary)]);
        run(vec![egui::Event::Text("blur".into())]);
        let expected = effect_picker_results("blur")[1].0.clone();
        run(vec![key(egui::Key::ArrowDown, no_mod)]);
        run(vec![key(egui::Key::Enter, no_mod)]);
        let document = studio.session.snapshot().document;
        assert!(document
            .composition()
            .layers
            .iter()
            .all(|layer| { layer.effects.len() == 1 && layer.effects[0].kind == expected }));
        assert!(!studio.dialog_open());
        studio.session.undo(studio.session.revision()).unwrap();
        assert!(studio
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .all(|layer| layer.effects.is_empty()));
    }

    #[test]
    fn property_shortcuts_toggle_selected_or_all_layers_without_changing_selection() {
        let mut studio = studio();
        let doc = Document::parse(include_bytes!("../../../examples/two-solids.json")).unwrap();
        let ids = doc.composition().layer_order.clone();
        studio.session = Session::new(doc).unwrap();
        studio.deselect_layers();
        studio.toggle_timeline_properties("animated");
        assert!(studio.selected_ids().is_empty());
        assert!(ids.iter().all(|id| studio.expanded_layers.contains(id)
            && studio.timeline_property_filter(id) == "animated"));
        studio.toggle_timeline_properties("animated");
        assert!(studio.expanded_layers.is_empty());
        studio.select_layer(&ids[0]);
        studio.toggle_timeline_properties("position");
        assert_eq!(studio.timeline_property_filter(&ids[0]), "position");
        assert!(!studio.expanded_layers.contains(&ids[1]));
        studio.toggle_timeline_properties("position");
        assert!(studio.expanded_layers.is_empty());
    }

    #[test]
    fn manifest_backed_invert_is_added_to_the_live_layer_and_undoes() {
        let (mut s, _gpu_effects) = studio_with_gpu_effects();
        let layer_id = s.selected.clone();
        let before = s.session.snapshot().document;

        s.apply_effect_to_selection("studio.aetherflow.invert");

        let after = s.session.snapshot().document;
        let layer = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        assert!(layer
            .effects
            .iter()
            .any(|effect| effect.kind == "studio.aetherflow.invert"));
        let rendered = render::at_frame(&after, 0).unwrap();
        assert_ne!(
            rendered.pixels,
            render::at_frame(&before, 0).unwrap().pixels
        );

        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn manifest_backed_color_suite_is_live_and_each_addition_undoes() {
        let (mut s, _gpu_effects) = studio_with_gpu_effects();
        let layer_id = s.selected.clone();
        let before = s.session.snapshot().document;
        let effect_ids = [
            "studio.aetherflow.exposure",
            "studio.aetherflow.grayscale",
            "studio.aetherflow.contrast",
            "studio.aetherflow.saturation",
            "studio.aetherflow.hue",
            "studio.aetherflow.tint",
            "studio.aetherflow.curves",
        ];
        for id in effect_ids {
            s.apply_effect_to_selection(id);
        }
        let after = s.session.snapshot().document;
        let layer = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        for id in effect_ids {
            assert!(layer.effects.iter().any(|effect| effect.kind == id));
        }
        assert_ne!(
            render::at_frame(&after, 0).unwrap().pixels,
            render::at_frame(&before, 0).unwrap().pixels
        );
        for _ in effect_ids {
            s.session.undo(s.session.revision()).unwrap();
        }
        assert_eq!(s.session.snapshot().document, before);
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
        assert!(
            s.ux.selected_panel.is_empty(),
            "hover alone must not select a panel"
        );
        assert_eq!(s.ux.hover_panel, "Composition");
    }
    #[test]
    fn clicked_panel_stays_selected_when_keyboard_focus_follows_hover() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400., 200.));
        let point = egui::pos2(50., 50.);
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.ux.panel_regions.insert(
                        "Project".into(),
                        (
                            Rect::from_min_size(rect.min, egui::vec2(190., 200.)),
                            ui.layer_id(),
                        ),
                    );
                    studio.ux.panel_regions.insert(
                        "Timeline".into(),
                        (
                            Rect::from_min_max(egui::pos2(200., 0.), rect.max),
                            ui.layer_id(),
                        ),
                    );
                    studio.update_hover_panel(ui.ctx());
                },
            );
            out.textures_delta.clear();
        };
        frame(vec![egui::Event::PointerMoved(point)]);
        frame(vec![egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(250., 50.))]);
        assert_eq!(studio.ux.hover_panel, "Timeline");
        assert_eq!(studio.ux.selected_panel, "Project");
    }

    #[test]
    fn qwer_switches_transform_mode_only_over_selected_3d_composition_layer() {
        for (key, mode) in [
            (egui::Key::Q, (true, false, false)),
            (egui::Key::W, (false, false, false)),
            (egui::Key::E, (false, true, false)),
            (egui::Key::R, (false, false, true)),
        ] {
            let mut s = studio();
            let selected = s.selected.clone();
            let document = aetherflow_headless::scene3d::toggle(
                &s.session.snapshot().document,
                &[selected],
                true,
            )
            .unwrap();
            s.replace_project(document);
            s.ux.hover_panel = "Composition".into();
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 400.),
                    )),
                    events: vec![
                        egui::Event::PointerMoved(egui::pos2(120., 120.)),
                        egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        s.ux.viewer_rect = Some(ui.max_rect());
                        s.ux.viewer_layer = Some(ui.layer_id());
                        s.app_shortcuts(&ctx);
                    });
                },
            );
            output.textures_delta.clear();
            assert_eq!(
                (
                    s.authoring.comp_gizmo.combined,
                    s.authoring.comp_gizmo.rotate,
                    s.authoring.comp_gizmo.scale,
                ),
                mode
            );
            assert!(s.alpha.tool == alpha::Tool::Select);
        }

        let mut s = studio();
        s.ux.hover_panel = "Timeline".into();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500., 400.),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Q,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |_ui| {
                    s.app_shortcuts(&ctx);
                });
            },
        );
        output.textures_delta.clear();
        assert!(s.alpha.tool == alpha::Tool::Rectangle);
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
    fn space_in_nodes_plays_graph_without_toggling_timeline() {
        for panel in ["Node Editor", "Timeline", "Composition"] {
            for initially_playing in [false, true] {
                let mut s = studio();
                s.ux.hover_panel = panel.into();
                if panel == "Node Editor" {
                    s.ux.prefs.smart_viewer_mode = SmartViewerMode::NodeEditor;
                } else {
                    s.ux.prefs.smart_viewer_mode = SmartViewerMode::Timeline;
                }
                s.playing = initially_playing;
                let ctx = egui::Context::default();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events: vec![egui::Event::Key {
                            key: egui::Key::Space,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Default::default(),
                        }],
                        ..Default::default()
                    },
                    |_| {
                        s.app_shortcuts(&ctx);
                        s.timeline_playback_shortcut(&ctx);
                        assert!(
                            ctx.input(|i| i.key_down(egui::Key::Space)),
                            "Space remains physically held"
                        );
                    },
                );
                output.textures_delta.clear();
                if panel != "Node Editor" {
                    if initially_playing {
                        assert!(!s.playing, "Space pauses playback");
                        assert_eq!(s.cache_intent, preview::CacheIntent::Idle);
                    } else {
                        assert!(s.playing, "Space starts playback on the cached run");
                        assert!(matches!(
                            s.cache_intent,
                            preview::CacheIntent::SpaceFillAndPlay { .. }
                        ));
                    }
                } else {
                    assert!(s.node_viewer_playing());
                    assert_eq!(s.playing, initially_playing, "{panel}");
                    assert_eq!(s.cache_intent, preview::CacheIntent::Idle, "{panel}");
                }
            }
        }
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
            modifiers: egui::Modifiers::ALT,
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
                    events: std::iter::once(egui::Event::ModifiersChanged(egui::Modifiers::ALT))
                        .chain(events)
                        .collect(),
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
    fn camera_tracker_effect_is_added_to_video_layer_and_opens_tracking_panel() {
        let mut s = studio();
        let source_path = std::env::temp_dir().join(format!(
            "afs-camera-tracker-effect-{}.mov",
            s.session.snapshot().session_id
        ));
        std::fs::write(&source_path, b"UI-only camera tracker fixture").unwrap();
        let mut doc = s.session.snapshot().document;
        doc.assets.push(aetherflow_headless::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(source_path.display().to_string()),
            duration: Some(4.),
            id: "camera-tracker-video".into(),
            name: "Camera tracker fixture.mov".into(),
            kind: "video".into(),
            size: [640., 360.],
            color_linear: [1.; 4],
        });
        let layer_id = doc.composition().layers[0].id.clone();
        doc.composition_mut().layers[0].source = Some("camera-tracker-video".into());
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument { document: doc }]);
        s.select_layer(&layer_id);
        s.dispatch("effect_camera_tracker", &egui::Context::default());

        let layer = s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        assert!(layer
            .effects
            .iter()
            .any(|effect| effect.kind == "camera_tracker"));
        assert!(s.tracking.open);
        assert!(!s.ux.prefs.hidden_panels.contains("Tracking"));
        assert_eq!(
            s.status,
            "3D Camera Tracker added to the selected layer; configure and analyze it in Tracking"
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420., 640.),
                )),
                ..Default::default()
            },
            |ui| s.layer_effects_inspector(ui),
        );
        assert!(
            !output.shapes.is_empty(),
            "the selected layer's Properties Effects section should render"
        );
        output.textures_delta.clear();
        std::fs::remove_file(source_path).unwrap();
    }
    #[test]
    fn optional_panels_do_not_squeeze_out_composition() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let doc = s.session.snapshot().document;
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
                        egui::ScrollArea::vertical().show(ui, |ui| s.inspector_ui(ui));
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
                        egui::ScrollArea::vertical().show(ui, |ui| s.inspector_ui(ui));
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
            automatic_recovery: true,
            check_updates_on_launch: true,
            python_executable: aetherflow_headless::scripting::default_python_executable().into(),
            openmvg_runtime: String::new(),
            render_defaults: None,
            output_presets: BTreeMap::new(),
            embed_project_path: true,
            preview_cache_mib: preview::DEFAULT_MIB,
            preview_divisor: 1,
            show_layer_bounds: false,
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
            timeline_toggle_width: 60.,
            combined_dimensions: false,
            dock_tree: None,
            effect_plugin_directory: String::new(),
            enabled_effect_plugins: BTreeSet::new(),
            bundled_effect_defaults_initialized: false,
            skipped_update_version: None,
            smart_viewer_mode: SmartViewerMode::Auto,
            history: false,
            workspaces: BTreeMap::new(),
        }
    }
}
#[derive(Clone)]
pub struct MaskRenameDraft {
    pub layer_id: String,
    pub index: usize,
    pub name: String,
    pub focus: bool,
    pub session_id: u64,
    pub revision: u64,
    pub mask_id: Option<String>,
    pub expected_mask: aetherflow_headless::document::Mask,
}

#[derive(Default)]
pub(super) struct EffectPicker {
    query: String,
    cursor: usize,
    focused: bool,
}

fn effect_picker_results(query: &str) -> Vec<(String, String, String)> {
    use aetherflow_headless::{effects, plugin_api};
    let mut choices = BTreeMap::new();
    for (id, name, category) in effects::menu_catalog() {
        if !unavailable_adjustment_package(id) && !plugin_api::has_bundled_legacy_adapter(id) {
            choices.insert(id.to_owned(), (name.to_owned(), category.to_owned()));
        }
    }
    for (plugin, enabled) in plugin_api::external_effect_plugins() {
        if enabled && plugin.manifest.implementation.kind != "worker.job.stdio.v1" {
            let manifest = plugin.manifest;
            choices.insert(manifest.id, (manifest.name, manifest.category));
        }
    }
    if let Ok(registry) = plugin_api::EffectPluginRegistry::bundled() {
        for plugin in registry.iter() {
            let manifest = &plugin.manifest;
            choices
                .entry(manifest.id.clone())
                .or_insert_with(|| (manifest.name.clone(), manifest.category.clone()));
        }
    }
    let ids: BTreeSet<_> = choices.keys().cloned().collect();
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let query = query.trim().to_lowercase();
    let mut results: Vec<_> = choices
        .into_iter()
        .filter_map(|(id, (name, category))| {
            if plugin_api::external_replacement_for_legacy_effect(&id)
                .is_some_and(|canonical| ids.contains(canonical))
            {
                return None;
            }
            let lower = name.to_lowercase();
            let haystack = format!("{lower} {} {id}", category.to_lowercase());
            words
                .iter()
                .all(|word| haystack.contains(word))
                .then_some((id, name, category))
        })
        .collect();
    results.sort_by_cached_key(|(_, name, _)| {
        let lower = name.to_lowercase();
        (!lower.starts_with(&query), lower)
    });
    results
}
#[derive(Default)]
pub struct State {
    pub workspace_dialog: bool,
    pub workspace_name: String,
    pub imported_drop_frame: Option<u64>,
    pub panel_regions: BTreeMap<String, (Rect, egui::LayerId)>,
    pub hover_panel: String,
    pub selected_panel: String,
    /// Last editor interaction that should drive the unified viewer. Composition itself
    /// deliberately does not overwrite this, so moving the pointer into the viewer does
    /// not make an automatic node preview flicker back to the timeline.
    pub viewer_focus: String,
    pub maximized_panel: Option<String>,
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
    pub plugin_manager_open: bool,
    pub plugin_manager_scanned: Option<Vec<aetherflow_headless::plugin_api::RegisteredPlugin>>,
    pub bundled_effect_plugin_ids: BTreeSet<String>,
    pub bundled_effect_plugin_conflicts: BTreeSet<String>,
    pub show_modes: bool,
    pub effect_search: String,
    pub(super) effect_picker: Option<EffectPicker>,
    pub preferences_open: bool,
    pub project_settings: bool,
    pub inspector_project: bool,
    pub project_rename: Option<(String, String, bool)>,
    pub mask_rename: Option<MaskRenameDraft>,
    pub effects_open: bool,
    pub prefs: Preferences,
    pub selected: BTreeSet<String>,
    pub selection_context: Option<(u64, String)>,
    pub property_filter: String,
    property_filters: BTreeMap<String, String>,
    pub viewer_rect: Option<Rect>,
    pub viewer_layer: Option<egui::LayerId>,
    pub previous_tool: Option<alpha::Tool>,
    pub timeline_ruler: Option<Rect>,
    pub timeline_layer: Option<egui::LayerId>,
    pub split_item: bool,
    pub shortcut_search: String,
    pub preference_error: String,
    pub dock_drag: Option<(String, egui::Pos2)>,
    /// Current tab for the Timeline / Render Queue dock stack.
    pub dock_active_tabs: BTreeMap<String, String>,
    #[cfg(test)]
    pub dock_tab_regions: BTreeMap<String, Rect>,
}
fn preferences_path() -> Option<PathBuf> {
    if let Some(path) = aetherflow_headless::app_profile::local_test_path("preferences.json") {
        Some(path)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("AetherFlow/preferences.json"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|p| {
            PathBuf::from(p).join("Library/Application Support/AetherFlow/preferences.json")
        })
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .map(|p| p.join("AetherFlow/preferences.json"))
    }
}
fn bundled_effects_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let parent = executable.parent()?;
    [
        parent.join("../Resources/Effects"),
        parent.join("Resources/Effects"),
        parent.join("Effects"),
    ]
    .into_iter()
    .find(|path| path.is_dir())
}

fn initialize_bundled_effect_defaults(
    preferences: &mut Preferences,
    bundled_ids: &BTreeSet<String>,
) -> bool {
    if preferences.bundled_effect_defaults_initialized {
        return false;
    }
    if preferences.enabled_effect_plugins.is_empty() {
        preferences
            .enabled_effect_plugins
            .extend(bundled_ids.iter().cloned());
    }
    preferences.bundled_effect_defaults_initialized = true;
    true
}
impl Studio {
    pub(super) fn adjustment_package_available(&self, kind: &str) -> bool {
        !unavailable_adjustment_package(kind)
    }

    pub(super) fn update_hover_panel(&mut self, ctx: &egui::Context) {
        if self.dialog_open() || egui::Popup::is_any_open(ctx) {
            return;
        }
        if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
            if let Some((name, _)) = self.ux.panel_regions.iter().find(|(_, (rect, layer))| {
                rect.contains(pos) && ctx.layer_id_at(pos) == Some(*layer)
            }) {
                if ctx.input(|i| i.pointer.primary_pressed()) {
                    self.ux.selected_panel = name.clone();
                    if matches!(name.as_str(), "Timeline" | "Node Editor") {
                        self.ux.viewer_focus = name.clone();
                    }
                }
                if !ctx.egui_wants_keyboard_input() {
                    self.ux.hover_panel = name.clone();
                    self.ux.project_focus = name == "Project";
                }
            }
        }
    }
    pub(super) fn effect_keyboard_focus(&self) -> bool {
        self.ux.hover_panel == "Effects"
            || (self.ux.hover_panel == "Timeline" && self.authoring.inline_effect_focus)
    }
    pub(super) fn copy_authoring_selection(&mut self) {
        if self.ux.hover_panel == "Node Editor" {
            self.copy_workflow_nodes();
            return;
        }
        if self.smart_viewer_canvas_focused() {
            self.status = "Use the node graph to add another local instance".into();
            return;
        }
        if !self.effect_keyboard_focus()
            && !self.ux.project_focus
            && !self.authoring.selected_keys.is_empty()
        {
            self.copy_keyframes();
            return;
        }
        self.authoring.key_clipboard = None;
        if self.effect_keyboard_focus() {
            if let Some(l) = self.layer() {
                let effects: Vec<_> = l
                    .effects
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| self.authoring.effect_selection.contains(i))
                    .map(|(_, e)| e)
                    .collect();
                if !effects.is_empty() {
                    self.authoring.effect_clipboard = Some(effects);
                    self.ux.clipboard = None;
                    self.status = "Effects copied".into();
                }
            }
            return;
        }
        self.authoring.effect_clipboard = None;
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
        if self.ux.hover_panel == "Node Editor" {
            self.paste_workflow_nodes();
            return;
        }
        if self.smart_viewer_canvas_focused() {
            self.status = "Use the node graph to add another local instance".into();
            return;
        }
        if self.authoring.key_clipboard.is_some() {
            if !self.ux.project_focus {
                self.paste_keyframes();
            }
            return;
        }
        if let Some(effects) = self.authoring.effect_clipboard.clone() {
            if self.ux.project_focus || !self.flush_fields() {
                return;
            }
            let ids = self.selected_ids();
            let mut doc = self.session.snapshot().document;
            let mut assigned_identity = false;
            for l in &mut doc.composition_mut().layers {
                if ids.contains(&l.id) {
                    let mut pasted = effects.clone();
                    for effect in &mut pasted {
                        effect.id = None;
                    }
                    l.effects.extend(pasted);
                    assigned_identity |= editor::ensure_effect_ids(l);
                }
            }
            if assigned_identity {
                editor::feature(&mut doc, "effect-identities.v1");
            }
            editor::feature(&mut doc, "color-effects.v1");
            editor::feature(&mut doc, "image-effects.v1");
            self.replace_project(doc);
            return;
        }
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
        if self.ux.hover_panel == "Node Editor" {
            self.duplicate_workflow_nodes();
            return;
        }
        if self.smart_viewer_canvas_focused() {
            self.status = "Use the node graph to add another local instance".into();
            return;
        }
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
    pub(super) fn timeline_property_filter(&self, layer: &str) -> &str {
        self.ux
            .property_filters
            .get(layer)
            .map_or(self.ux.property_filter.as_str(), String::as_str)
    }

    fn toggle_timeline_properties(&mut self, property: &str) {
        let mut targets = self.selected_ids();
        if targets.is_empty() {
            targets.extend(
                self.session
                    .snapshot()
                    .document
                    .composition()
                    .layer_order
                    .iter()
                    .cloned(),
            );
        }
        if targets.is_empty() {
            return;
        }
        let collapse = targets.iter().all(|id| {
            self.expanded_layers.contains(id) && self.timeline_property_filter(id) == property
        });
        if collapse {
            self.expanded_layers.retain(|id| !targets.contains(id));
            self.ux
                .property_filters
                .retain(|id, _| !targets.contains(id));
        } else {
            self.expanded_layers.extend(targets.iter().cloned());
            self.ux
                .property_filters
                .extend(targets.into_iter().map(|id| (id, property.into())));
        }
    }

    pub(super) fn expand_layer_selection(&mut self, id: &str, expand: bool) {
        let selected = self.selected_ids();
        let ids = if selected.contains(id) {
            selected
        } else {
            std::collections::BTreeSet::from([id.to_string()])
        };
        for id in ids {
            self.ux.property_filters.remove(&id);
            if expand {
                self.expanded_layers.insert(id);
            } else {
                self.expanded_layers.remove(&id);
            }
        }
        self.ux.property_filter.clear();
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
        self.insert_sources(self.project_drag_ids(dragged), frame, point);
    }

    pub(super) fn insert_source_clip(&mut self, source: &str, frame: i64, point: Option<[f64; 2]>) {
        self.insert_sources(vec![source.to_owned()], frame, point);
    }

    fn insert_sources(&mut self, sources: Vec<String>, frame: i64, point: Option<[f64; 2]>) {
        if !self.flush_fields() {
            return;
        }
        let mut next = self.session.snapshot().document;
        let sources: Vec<_> = sources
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
            let range = self.item_source_range(&next, &source);
            match editor::instance_at_source_range(&next, &source, frame, range) {
                Ok((id, Command::ReplaceDocument { mut document })) => {
                    if let Some(p) = point {
                        let layer = document
                            .composition_mut()
                            .layers
                            .iter_mut()
                            .find(|l| l.id == id)
                            .unwrap();
                        layer.position = [
                            p[0] + index as f64 * 24. - layer.size[0] / 2.
                                + layer.transform.anchor[0],
                            p[1] + index as f64 * 24. - layer.size[1] / 2.
                                + layer.transform.anchor[1],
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
        self.tracking.viewing = false;
        self.alpha.item_layer = None;
        self.alpha.item_frame = 0;
        self.alpha.item_view = !(self.ux.split_item || self.alpha.item_window);
    }
    pub(super) fn apply_effect_to_selection(&mut self, kind: &str) {
        if unavailable_adjustment_package(kind) {
            self.ux.plugin_manager_open = true;
            self.status = format!("Enable {kind} in Plugin Manager before adding it.");
            return;
        }
        if !(aetherflow_headless::effects::CATALOG
            .iter()
            .any(|e| e.0 == kind)
            || aetherflow_headless::plugin_api::bundled_manifest(kind).is_some()
            || aetherflow_headless::plugin_api::external_effect_manifest(kind).is_some())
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
            .filter(|l| {
                let supported_source = l.source.as_ref().is_some_and(|id| {
                    doc.assets.iter().any(|asset| {
                        &asset.id == id
                            && if kind == "camera_tracker" {
                                asset.kind == "video"
                            } else {
                                ["image", "video"].contains(&asset.kind.as_str())
                            }
                    })
                });
                match kind {
                    "roto_brush" | "camera_tracker" => !l.scene_3d && supported_source,
                    _ => true,
                }
            })
            .map(|l| l.id.clone())
            .collect();
        if eligible.is_empty() {
            self.status = match kind {
                "roto_brush" => "Select a 2D image or video layer for Roto Brush",
                "camera_tracker" => "Select a 2D video layer for 3D Camera Tracker",
                _ => "Select a visual layer to add an effect",
            }
            .into();
            return;
        }
        if kind == "roto_brush" {
            aetherflow_headless::roto::migrate_effects(&mut doc);
            editor::feature(&mut doc, "roto-effect.v1");
        }
        let mut assigned_identity = false;
        for layer in &mut doc.composition_mut().layers {
            if eligible.contains(&layer.id) {
                if matches!(kind, "roto_brush" | "camera_tracker")
                    && layer.effects.iter().any(|e| e.kind == kind)
                {
                    continue;
                }
                layer
                    .effects
                    .push(aetherflow_headless::effects::new_effect(kind));
                assigned_identity |= editor::ensure_effect_ids(layer);
            }
        }
        if assigned_identity {
            editor::feature(&mut doc, "effect-identities.v1");
        }
        editor::feature(&mut doc, "color-effects.v1");
        if aetherflow_headless::effects::extended(&aetherflow_headless::effects::default_effect(
            kind,
        )) {
            editor::feature(&mut doc, "image-effects.v1");
        }
        self.replace_project(doc);
        self.ux.effects_open = true;
        self.ux.prefs.hidden_panels.remove("Effects");
        if kind == "camera_tracker" {
            self.tracking.open = true;
            self.ux.prefs.hidden_panels.remove("Tracking");
            self.status = "3D Camera Tracker added to the selected layer; configure and analyze it in Tracking".into();
        }
    }
    pub(super) fn open_effect_picker(&mut self) {
        if self.ux.effect_picker.is_none() {
            self.ux.effect_picker = Some(EffectPicker::default());
        }
    }

    pub(super) fn effect_picker_ui(&mut self, ctx: &egui::Context) {
        let Some(picker) = &mut self.ux.effect_picker else {
            return;
        };
        let mut chosen = None;
        let dialog = egui::Modal::new(egui::Id::new("quick-effect-search")).show(ctx, |ui| {
            ui.set_width(330.0_f32.min(ctx.content_rect().width() * 0.9));
            let (up, down, enter) = ui.input_mut(|input| {
                (
                    input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                )
            });
            let field = ui.add(
                egui::TextEdit::singleline(&mut picker.query)
                    .hint_text("Search effects")
                    .desired_width(f32::INFINITY),
            );
            if !picker.focused {
                field.request_focus();
                picker.focused = true;
            }
            if field.changed() {
                picker.cursor = 0;
            }
            let results = effect_picker_results(&picker.query);
            if results.is_empty() {
                ui.weak("No matching effects");
                return;
            }
            picker.cursor = picker.cursor.min(results.len() - 1);
            if up {
                picker.cursor = (picker.cursor + results.len() - 1) % results.len();
            }
            if down {
                picker.cursor = (picker.cursor + 1) % results.len();
            }
            if enter {
                chosen = Some(results[picker.cursor].0.clone());
            }
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for (index, (id, label, category)) in results.into_iter().enumerate() {
                        let response = ui
                            .selectable_label(picker.cursor == index, label)
                            .on_hover_text(category);
                        if (up || down || field.changed()) && picker.cursor == index {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            chosen = Some(id);
                        }
                    }
                });
        });
        if dialog.should_close() || chosen.is_some() {
            self.ux.effect_picker = None;
        }
        if let Some(id) = chosen {
            self.apply_effect_to_selection(&id);
        }
    }

    pub(super) fn effects_system_menu(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Effects System");
            if ui.small_button("Quick Search…").clicked() {
                self.open_effect_picker();
                ui.close();
            }
            if ui.small_button("Plugin Manager…").clicked() {
                self.ux.plugin_manager_open = true;
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.ux.effect_search).hint_text("Search effects"));
        ui.separator();
        let mut categories: BTreeSet<String> = [
            "Keying",
            "Blur & Glow",
            "Generate",
            "Stylize",
            "Distort",
            "Color",
            "Legacy Color",
            "Tracking & Stabilization",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        categories.extend(
            aetherflow_headless::plugin_api::external_effect_plugins()
                .into_iter()
                .filter(|(_, enabled)| *enabled)
                .map(|(plugin, _)| plugin.manifest.category),
        );
        let external_ids: BTreeSet<_> = aetherflow_headless::plugin_api::external_effect_plugins()
            .into_iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(plugin, _)| plugin.manifest.id)
            .collect();
        for category in categories {
            ui.weak(&category);
            let search = self.ux.effect_search.to_lowercase();
            for (plugin, _enabled) in aetherflow_headless::plugin_api::external_effect_plugins()
                .into_iter()
                .filter(|(plugin, enabled)| *enabled && plugin.manifest.category == category)
            {
                if plugin.manifest.name.to_lowercase().contains(&search)
                    && ui.button(&plugin.manifest.name).clicked()
                {
                    self.apply_effect_to_selection(&plugin.manifest.id);
                    ui.close();
                }
            }
            if let Ok(plugins) = aetherflow_headless::plugin_api::EffectPluginRegistry::bundled() {
                for plugin in plugins.iter().filter(|plugin| {
                    plugin.manifest.category == category
                        && !external_ids.contains(&plugin.manifest.id)
                }) {
                    let name = plugin.manifest.name.clone();
                    if name.to_lowercase().contains(&search) && ui.button(&name).clicked() {
                        self.apply_effect_to_selection(&plugin.manifest.id);
                        ui.close();
                    }
                }
            }
            for (id, name, group) in aetherflow_headless::effects::menu_catalog() {
                if aetherflow_headless::plugin_api::external_replacement_for_legacy_effect(id)
                    .is_some_and(|replacement| external_ids.contains(replacement))
                {
                    continue;
                }
                // Bundled plugins are presented from their validated manifests
                // below, rather than duplicated in the legacy static list.
                if aetherflow_headless::plugin_api::bundled_manifest(id).is_some() {
                    continue;
                }
                // The manifest-backed replacement is shown above; retain the
                // legacy ID only for loading and rendering existing projects.
                if aetherflow_headless::plugin_api::has_bundled_legacy_adapter(id) {
                    continue;
                }
                if aetherflow_headless::plugin_api::external_effect_manifest(id).is_some()
                    && external_ids.contains(id)
                {
                    continue;
                }
                if group == category
                    && name
                        .to_lowercase()
                        .contains(&self.ux.effect_search.to_lowercase())
                {
                    if unavailable_adjustment_package(id) {
                        ui.add_enabled(false, egui::Button::new(name))
                            .on_disabled_hover_text(
                                "Enable this effect package in Plugin Manager first.",
                            );
                        if ui.small_button("Open Plugin Manager…").clicked() {
                            self.ux.plugin_manager_open = true;
                            ui.close();
                        }
                    } else if ui.button(name).clicked() {
                        self.apply_effect_to_selection(id);
                        ui.close();
                    }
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
            if self.ux.selected_panel == name {
                ui.painter().rect_stroke(
                    panel.shrink(1.),
                    2.,
                    egui::Stroke::new(1., Color32::WHITE),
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
                    #[cfg(target_os = "macos")]
                    if let Some(binding) = self.ux.prefs.keys.get_mut("effect_picker") {
                        if timeline_commands::matches(
                            binding,
                            egui::Key::Space,
                            egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND,
                        ) {
                            *binding = EFFECT_PICKER_SHORTCUT.into();
                        }
                    }
                    self.ux.split_item = self.ux.prefs.split_item;
                    self.ux.effects_open = self.ux.prefs.effects;
                    self.authoring.font_open = self.ux.prefs.font;
                }
            }
        }
        if self.ux.prefs.effect_plugin_directory.is_empty() {
            self.ux.prefs.effect_plugin_directory = preferences_path()
                .and_then(|path| path.parent().map(|parent| parent.join("Effects")))
                .unwrap_or_else(|| std::env::temp_dir().join("AetherFlow/Effects"))
                .display()
                .to_string();
        }
        let directory = PathBuf::from(&self.ux.prefs.effect_plugin_directory);
        if let Err(error) = std::fs::create_dir_all(&directory) {
            self.ux.preference_error = format!("Cannot create effect package folder: {error}");
            return;
        }
        let bundled_directory = bundled_effects_path();
        let install_source = std::env::var_os("AETHERFLOW_EFFECTS_BUNDLE")
            .map(PathBuf::from)
            .or_else(|| bundled_directory.clone());
        let package_sync = install_source.as_ref().and_then(|bundled| {
            match aetherflow_headless::plugin_api::synchronize_bundled_effect_packages(
                bundled, &directory,
            ) {
                Ok(result) => Some(result),
                Err(error) => {
                    self.ux.preference_error =
                        format!("Could not synchronize bundled effects: {error}");
                    None
                }
            }
        });
        let verified_bundled_ids = install_source.as_ref().and_then(|bundled| {
            aetherflow_headless::plugin_api::bundled_effect_package_ids_exact_match(
                bundled, &directory,
            )
            .map_err(|error| {
                self.ux.preference_error = format!("Could not verify bundled effects: {error}");
            })
            .ok()
        });
        let bundled_ids = verified_bundled_ids.clone().unwrap_or_default();
        self.ux.bundled_effect_plugin_ids = bundled_ids.clone();
        self.ux.bundled_effect_plugin_conflicts = package_sync
            .as_ref()
            .into_iter()
            .flat_map(|result| result.conflicts.iter())
            .filter(|id| !id.contains(" ("))
            .cloned()
            .collect();
        let migrated_plugin_defaults = verified_bundled_ids
            .as_ref()
            .is_some_and(|ids| !ids.is_empty())
            && initialize_bundled_effect_defaults(&mut self.ux.prefs, &bundled_ids);
        if let Err(error) = aetherflow_headless::plugin_api::configure_external_effects_with_python(
            &directory,
            self.ux.prefs.enabled_effect_plugins.clone(),
            Some(std::path::Path::new(self.ux.prefs.python_executable.trim())),
        ) {
            self.ux.preference_error = error.to_string();
        } else if let Some(result) = package_sync {
            if !result.conflicts.is_empty() {
                self.ux.preference_error = format!(
                    "{} bundled effect package(s) differ from the shipped copy and were kept unchanged. Review them in Plugin Manager.",
                    result.conflicts.len()
                );
            } else if !result.updated.is_empty() || !result.installed.is_empty() {
                self.ux.preference_error = format!(
                    "Installed {} and updated {} bundled effect package(s). Existing enable choices were preserved.",
                    result.installed.len(),
                    result.updated.len()
                );
            }
        }
        if migrated_plugin_defaults {
            self.save_preferences();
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
        let doc = self.session.document();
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
        self.authoring.inline_effect_focus = false;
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
        if self.smart_viewer_canvas_focused() {
            self.delete_workflow_node();
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let ids = self.selected_ids();
        let mut doc = self.session.snapshot().document;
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
        let target_composition = doc.composition().id.clone();
        let bridges = match aetherflow_headless::workflows::timeline_bridges(&doc) {
            Ok(bridges) => bridges,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let bridge_owners: BTreeSet<_> = bridges
            .bridges
            .iter()
            .filter(|bridge| bridge.target_composition == target_composition)
            .map(|bridge| bridge.layer_id.clone())
            .collect();
        // Remove ordinary selected duplicates first. If the linked owner is
        // also selected, this lets its helper reclaim the generated child
        // composition only after the final reference is gone.
        doc.composition_mut()
            .layers
            .retain(|layer| !ids.contains(&layer.id) || bridge_owners.contains(&layer.id));
        doc.composition_mut()
            .layer_order
            .retain(|id| !ids.contains(id) || bridge_owners.contains(id));
        for id in ids.intersection(&bridge_owners) {
            match aetherflow_headless::workflows::remove_timeline_layer(
                &doc,
                &target_composition,
                id,
            ) {
                Ok(next) => doc = next,
                Err(error) => {
                    self.status = error;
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
        if order != self.session.snapshot().document.composition().layer_order {
            let mut document = self.session.snapshot().document;
            document.composition_mut().layer_order = order;
            let composition_id = document.composition().id.clone();
            match aetherflow_headless::workflows::sync_timeline_input_order(
                &document,
                &composition_id,
            ) {
                Ok(document) => self.replace_project(document),
                Err(error) => self.status = error,
            }
        }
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
        let mut reordered = doc.clone();
        reordered.composition_mut().layer_order = rest;
        let composition_id = reordered.composition().id.clone();
        match aetherflow_headless::workflows::sync_timeline_input_order(&reordered, &composition_id)
        {
            Ok(reordered) => self.replace_project(reordered),
            Err(error) => self.status = error,
        }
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
    pub(super) fn timeline_playback_shortcut(&mut self, ctx: &egui::Context) {
        if self.route_item_playback_space(ctx) {
            return;
        }
        if matches!(self.ux.hover_panel.as_str(), "Node Editor")
            || self.smart_viewer_canvas_focused()
        {
            if !self.dialog_open()
                && !ctx.egui_wants_keyboard_input()
                && !egui::Popup::is_any_open(ctx)
                && super::transport::consume_playback_space(ctx)
            {
                self.toggle_node_viewer_playback();
                ctx.request_repaint();
            }
            return;
        }
        let local_navigation = matches!(self.ux.hover_panel.as_str(), "Tracking" | "Chroma Key")
            || self.roto_viewer_focused();
        if !local_navigation
            && self.ux.previous_tool.is_none()
            && !self.dialog_open()
            && !ctx.egui_wants_keyboard_input()
        {
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num0)) {
                let doc = self.session.snapshot().document;
                self.toggle_ram_preview(&doc);
            } else if !egui::Popup::is_any_open(ctx)
                && super::transport::consume_playback_space(ctx)
            {
                self.toggle_cache_then_play();
            }
        }
    }

    pub(super) fn app_shortcuts(&mut self, ctx: &egui::Context) {
        self.reconcile_effect_key_targets();
        self.update_hover_panel(ctx);
        if self.ux.effect_picker.is_some() {
            return;
        }
        let picker_binding = self
            .ux
            .prefs
            .keys
            .get("effect_picker")
            .map(String::as_str)
            .unwrap_or(EFFECT_PICKER_SHORTCUT);
        if !self.dialog_open()
            && !ctx.text_edit_focused()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| {
                let mut open = false;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat,
                        ..
                    } = event
                    {
                        if timeline_commands::matches(picker_binding, *key, *modifiers) {
                            open |= !repeat;
                            return false;
                        }
                    }
                    true
                });
                open
            })
        {
            self.open_effect_picker();
            return;
        }
        if self.ux.project_focus
            && !self.dialog_open()
            && !ctx.text_edit_focused()
            && self.ux.project_rename.is_none()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| {
                let modifiers = input.modifiers;
                let delete = input.consume_key(modifiers, egui::Key::Delete);
                let backspace = input.consume_key(modifiers, egui::Key::Backspace);
                delete || backspace
            })
        {
            self.remove_project_selection();
            return;
        }
        if self.workflow_effect_key_shortcut(ctx) {
            return;
        }
        // Point editing owns Delete over its actual Composition canvas even
        // when the smart viewer is currently showing a workflow node. Resolve
        // this after any explicitly focused workflow effect key has consumed it.
        if !self.dialog_open()
            && !ctx.egui_wants_keyboard_input()
            && self.point_editor_has_canvas_focus(ctx)
        {
            let delete = ctx.input_mut(|input| {
                let delete = input.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                let backspace = input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                delete || backspace
            });
            if delete {
                self.delete_selected_path_points();
                return;
            }
        }
        if !self.dialog_open()
            && !ctx.egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ctx)
            && self.ux.hover_panel == "Timeline"
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Backtick))
        {
            let mut targets = self.selected_ids();
            if targets.is_empty() {
                targets.extend(
                    self.session
                        .snapshot()
                        .document
                        .composition()
                        .layer_order
                        .iter()
                        .cloned(),
                );
            }
            let expand = targets.iter().any(|id| !self.expanded_layers.contains(id));
            for id in targets {
                self.expand_layer_selection(&id, expand);
            }
        }
        if !self.dialog_open() && !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Backtick, pressed: true, repeat: false, modifiers, .. } if !modifiers.command && !modifiers.ctrl && !modifiers.alt))) {
            if self.ux.maximized_panel.is_some() { self.ux.maximized_panel = None; }
            else if self.ux.panel_regions.contains_key(&self.ux.hover_panel) { self.ux.maximized_panel = Some(self.ux.hover_panel.clone()); }
        }
        if !self.roto_viewer_focused()
            && !self.authoring.guides.dragging()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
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
        if (self.ux.hover_panel == "Node Editor" || self.smart_viewer_canvas_focused())
            && !self.dialog_open()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| {
                let a = i.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                let b = i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                a || b
            })
        {
            self.delete_workflow_node();
            return;
        }
        if self.effect_keyboard_focus() && !self.dialog_open() && !ctx.egui_wants_keyboard_input() {
            let delete = ctx.input_mut(|i| {
                let a = i.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                let b = i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
                a || b
            });
            if delete {
                self.delete_selected_effects();
                return;
            }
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
            if self
                .ux
                .selection_context
                .as_ref()
                .is_some_and(|old| old.0 != context.0)
            {
                self.ux.property_filter.clear();
                self.ux.property_filters.clear();
            }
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
        if self.dialog_open() || ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        // Source viewers own their navigation shortcuts.
        if matches!(self.ux.hover_panel.as_str(), "Tracking" | "Chroma Key")
            || self.smart_viewer_canvas_focused()
            || self.roto_viewer_focused()
            || self.item_viewer_under_pointer(ctx)
        {
            return;
        }
        let hovered = ctx.pointer_hover_pos().is_some_and(|p| {
            self.ux.viewer_rect.is_some_and(|r| r.contains(p))
                && ctx.layer_id_at(p) == self.ux.viewer_layer
        });
        if self.ux.prefs.space_hand
            && hovered
            && ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::Space))
        {
            self.ux.previous_tool = Some(self.alpha.tool);
            self.alpha.tool = alpha::Tool::Hand;
            self.playing = false;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            {
                if repeat
                    && !matches!(
                        key,
                        egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::PageUp
                            | egui::Key::PageDown
                    )
                {
                    continue;
                }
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
                    if !ctx.input_mut(|input| input.consume_key(modifiers, key)) {
                        continue;
                    }
                    if self.effect_keyboard_focus() {
                        self.delete_selected_effects();
                    } else if !self.ux.project_focus {
                        self.delete_selected_layers();
                    }
                    continue;
                }
                // Blender-style transform switching is viewport-local. Q/W/E/R
                // retain their normal application shortcuts everywhere else.
                if hovered
                    && self.ux.hover_panel == "Composition"
                    && self.alpha.tool == alpha::Tool::Select
                    && !modifiers.command
                    && !modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && self
                        .layer()
                        .is_some_and(|layer| layer.scene_3d && layer.camera.is_none())
                {
                    if let Some(mode) = comp_gizmo::mode_for_key(key) {
                        self.set_gizmo_mode(mode);
                        continue;
                    }
                }
                let action = SHORTCUTS
                    .iter()
                    .chain(timeline_commands::COMMANDS)
                    .find(|(id, _, default)| {
                        let binding = self
                            .ux
                            .prefs
                            .keys
                            .get(*id)
                            .map(String::as_str)
                            .unwrap_or(default);
                        timeline_commands::matches(binding, key, modifiers)
                    })
                    .map(|(id, _, _)| id.to_string());
                if let Some(action) = action.as_deref().filter(|s| s.starts_with("time_")) {
                    if repeat
                        && !(action.starts_with("time_stack_")
                            || action.starts_with("time_nudge_")
                            || action.starts_with("time_keys_")
                            || matches!(
                                action,
                                "time_previous"
                                    | "time_next"
                                    | "time_previous_ten"
                                    | "time_next_ten"
                            ))
                    {
                        continue;
                    }
                    self.timeline_command(action);
                    continue;
                }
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
                        | "animated" | "effects" | "masks" | "feather" | "audio"),
                    ) if self.ux.hover_panel == "Timeline" => {
                        self.toggle_timeline_properties(property);
                    }
                    _ => (),
                }
            }
        }
    }
    pub(super) fn project_footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::button(ui, icons::Icon::Folder, false, "New project folder").clicked() {
                self.add_project_folder();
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
            if ui
                .add_enabled(
                    !self.project_selection.is_empty(),
                    egui::Button::new("Delete").small(),
                )
                .on_hover_text("Delete the selected project items")
                .clicked()
            {
                self.remove_project_selection();
            }
            ui.weak(format!(
                "{} bpc · linear sRGB",
                aetherflow_headless::precision::depth(&self.session.snapshot().document)
            ));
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
                let mut document=self.session.snapshot().document;
                let previous=aetherflow_headless::precision::depth(&document);
                let mut bpc=previous;
                let mut precision_changed=false;
                egui::ComboBox::from_label("Bits per channel").selected_text(format!("{bpc} bpc")).show_ui(ui,|ui| {
                    for value in [8,16,32] {precision_changed |= ui.selectable_value(&mut bpc,value,format!("{value} bpc{}",if value==32 {" · floating point"}else{" · integer"})).clicked();}
                });
                if precision_changed && aetherflow_headless::precision::set(&mut document,bpc).is_ok(){self.replace_project(document);}

                egui::Grid::new("project_color_info")
                    .spacing([28., 12.])
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Working profile", "Linear sRGB / D65"),
                            ("Processing", "Selected precision at image/effect boundaries"),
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
                ui.weak("Working precision is separate from output format. Integer modes clamp to 0–1; 32 bpc retains HDR. Explicit precision currently uses CPU compositing.");
            });
        self.ux.project_settings = open;
        let mut open = self.ux.preferences_open;
        egui::Window::new("AetherFlow Preferences")
            .open(&mut open)
            .default_width(500.)
            .max_height((ctx.content_rect().height() - 64.).max(80.))
            .vscroll(true)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new("Runtime & Models")
                    .default_open(false)
                    .show(ui, |ui| self.runtime_manager(ui, ctx));

                egui::CollapsingHeader::new("Playback & Cache")
                    .default_open(true)
                    .show(ui, |ui| {
                        icons::property_row(ui, "Preview cache", |ui| {
                            ui.add(
                                icons::Number::new(&mut self.ux.prefs.preview_cache_mib)
                                    .range(256..=8192)
                                    .suffix(" MiB"),
                            );
                        });
                        ui.label("Default: 2048 MiB")
                            .on_hover_text("Preview textures share system memory on Apple Silicon.");
                    });

                egui::CollapsingHeader::new("Application Updates")
                    .show(ui, |ui| {
                        ui.checkbox(&mut self.ux.prefs.check_updates_on_launch, "Check for updates on launch");
                        ui.small("Uses this build's release channel. Downloads and installation require your choice.");
                        if ui.button("Check for updates").clicked() { self.check_software_updates(ctx, true); }
                    });

                egui::CollapsingHeader::new("Project & Recovery")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.checkbox(
                            &mut self.ux.prefs.embed_project_path,
                            "Link renders to their saved project",
                        )
                        .on_hover_text("File → Open Project from Render can follow this link.");
                        ui.checkbox(
                            &mut self.ux.prefs.automatic_recovery,
                            "Save recovery checkpoints every 30 seconds",
                        )
                        .on_hover_text(
                            "Recovery keeps media references; it does not duplicate media files.",
                        );
                    });

                egui::CollapsingHeader::new("Interface & Interaction")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.checkbox(
                            &mut self.ux.prefs.space_hand,
                            "Hold Option+Space over Composition for Hand tool",
                        );
                        let mut scale = self.ux.prefs.ui_scale * 100.;
                        if icons::property_row(ui, "Interface scale", |ui| {
                            ui.add(icons::Number::new(&mut scale).range(80.0..=150.0).suffix("%"))
                        }).changed() {
                            self.ux.prefs.ui_scale = scale / 100.;
                            ctx.set_zoom_factor(self.ux.prefs.ui_scale);
                        }
                    });

                egui::CollapsingHeader::new("Keyboard Commands")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ux.shortcut_search)
                                .hint_text("Find command"),
                        );
                        let search = self.ux.shortcut_search.to_lowercase();
                        egui::ScrollArea::vertical()
                            .id_salt("preferences-keyboard-commands")
                            .max_height(300.)
                            .show(ui, |ui| {
                                egui::Grid::new("key_commands")
                                    .striped(true)
                                    .show(ui, |ui| {
                                        for (id, label, default) in
                                            SHORTCUTS.iter().chain(timeline_commands::COMMANDS)
                                        {
                                            if !label.to_lowercase().contains(&search) {
                                                continue;
                                            }
                                            ui.label(*label);
                                            let key = self
                                                .ux
                                                .prefs
                                                .keys
                                                .entry(id.to_string())
                                                .or_insert_with(|| default.to_string());
                                            ui.add(
                                                egui::TextEdit::singleline(key)
                                                    .desired_width(130.)
                                                    .char_limit(32),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                        ui.weak("⌘N New Comp · ⌘D Duplicate · ⌘S Save · Delete Remove");
                        ui.horizontal(|ui| {
                            if ui.button("Restore defaults").clicked() {
                                self.ux.prefs.keys = Preferences::default().keys;
                            }
                            if ui.button("Save Preferences").clicked() {
                                let values: Vec<_> = SHORTCUTS
                                    .iter()
                                    .chain(timeline_commands::COMMANDS)
                                    .map(|(id, _, default)| {
                                        timeline_commands::binding(
                                            self.ux
                                                .prefs
                                                .keys
                                                .get(*id)
                                                .map(String::as_str)
                                                .unwrap_or(default),
                                        )
                                    })
                                    .collect();
                                let unique: BTreeSet<_> =
                                    values.iter().map(|v| format!("{v:?}")).collect();
                                if unique.len() != values.len()
                                    || values.iter().any(Option::is_none)
                                {
                                    self.ux.preference_error = "Use unique shortcuts. Primary-key combinations support Up, Down, and Space.".into();
                                } else {
                                    self.save_preferences();
                                }
                            }
                        });
                        if !self.ux.preference_error.is_empty() {
                            ui.colored_label(Color32::LIGHT_RED, &self.ux.preference_error);
                        }
                    });
            });
        self.ux.preferences_open = open;

        let mut manager_open = self.ux.plugin_manager_open;
        egui::Window::new("Plugin Manager")
            .open(&mut manager_open)
            .default_size([620., 660.])
            .resizable(true)
            .show(ctx, |ui| self.plugin_manager_contents(ui));
        self.ux.plugin_manager_open = manager_open;
    }

    fn plugin_manager_contents(&mut self, ui: &mut egui::Ui) {
        if self.ux.prefs.effect_plugin_directory.is_empty() {
            self.ux.prefs.effect_plugin_directory = preferences_path()
                .and_then(|path| path.parent().map(|parent| parent.join("Effects")))
                .unwrap_or_else(|| std::env::temp_dir().join("AetherFlow/Effects"))
                .display()
                .to_string();
        }
        ui.horizontal(|ui| {
            ui.heading("Effects");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("↻")
                    .on_hover_text("Refresh installed effects")
                    .clicked()
                {
                    match aetherflow_headless::plugin_api::EffectPluginRegistry::load_directory(
                        &self.ux.prefs.effect_plugin_directory,
                    ) {
                        Ok(registry) => {
                            self.ux.plugin_manager_scanned =
                                Some(registry.iter().cloned().collect());
                            self.ux.preference_error.clear();
                        }
                        Err(error) => self.ux.preference_error = error.to_string(),
                    }
                }
            });
        });
        let plugins = self.ux.plugin_manager_scanned.clone().unwrap_or_else(|| {
            aetherflow_headless::plugin_api::external_effect_plugins()
                .into_iter()
                .map(|(plugin, _)| plugin)
                .collect()
        });
        if plugins.is_empty() {
            ui.weak("No effects installed");
        }
        let mut prefs_changed = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for plugin in plugins {
                let id = plugin.manifest.id.clone();
                let supported = aetherflow_headless::plugin_api::supports_external_image_worker(&plugin)
                    || aetherflow_headless::plugin_api::supports_external_analysis_job(&plugin)
                    || aetherflow_headless::plugin_api::supports_external_gpu_image_effect(&plugin);
                let mut enabled = self.ux.prefs.enabled_effect_plugins.contains(&id);
                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.strong(&plugin.manifest.name);
                                ui.weak(format!("v{}", plugin.manifest.version));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(supported, egui::Checkbox::new(&mut enabled, "Load"))
                                    .on_hover_text(if supported { "Load at startup" } else { "Unsupported effect package" })
                                    .changed()
                                {
                                    if enabled && supported { self.ux.prefs.enabled_effect_plugins.insert(id.clone()); }
                                    else { self.ux.prefs.enabled_effect_plugins.remove(&id); }
                                    prefs_changed = true;
                                }
                            });
                        });
                        if self.ux.bundled_effect_plugin_conflicts.contains(&id) {
                            ui.horizontal(|ui| {
                                ui.colored_label(Color32::YELLOW, "Package update skipped");
                                if ui.small_button("Restore").clicked() {
                                    let result = bundled_effects_path()
                                        .ok_or_else(|| "Bundled effect packages are unavailable".to_owned())
                                        .and_then(|bundled_directory| aetherflow_headless::plugin_api::restore_bundled_effect_package(
                                            bundled_directory, &self.ux.prefs.effect_plugin_directory, &id
                                        ).map_err(|error| error.to_string()));
                                    match result {
                                        Ok(_) => {
                                            self.ux.bundled_effect_plugin_conflicts.remove(&id);
                                            self.ux.bundled_effect_plugin_ids.insert(id.clone());
                                            match aetherflow_headless::plugin_api::EffectPluginRegistry::load_directory(&self.ux.prefs.effect_plugin_directory) {
                                                Ok(registry) => self.ux.plugin_manager_scanned = Some(registry.iter().cloned().collect()),
                                                Err(error) => self.ux.preference_error = error.to_string(),
                                            }
                                        }
                                        Err(error) => self.ux.preference_error = error,
                                    }
                                }
                            });
                        }
                    });
                ui.add_space(5.);
            }
        });
        if !self.ux.preference_error.is_empty() {
            ui.colored_label(Color32::YELLOW, &self.ux.preference_error);
        }
        ui.weak("Changes apply after restart");
        if prefs_changed {
            self.save_preferences();
        }
    }
}

fn unavailable_adjustment_package(kind: &str) -> bool {
    matches!(
        kind,
        "studio.aetherflow.levels"
            | "studio.aetherflow.hue-saturation"
            | aetherflow_headless::plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID
            | aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID
            | aetherflow_headless::effects::UNMULT_ID
            | aetherflow_headless::effects::ROUGHEN_EDGES_ID
            | aetherflow_headless::effects::REPEAT_TILE_ID
            | aetherflow_headless::effects::FILL_ID
            | aetherflow_headless::effects::CHANNEL_MIXER_ID
            | aetherflow_headless::effects::SHARPEN_ID
            | aetherflow_headless::effects::GAUSSIAN_BLUR_ID
            | aetherflow_headless::effects::FAST_BOX_BLUR_ID
            | aetherflow_headless::effects::FRACTAL_NOISE_ID
            | aetherflow_headless::effects::POSTERIZE_ID
            | aetherflow_headless::effects::THRESHOLD_ID
            | aetherflow_headless::effects::BRIGHTNESS_CONTRAST_ID
            | aetherflow_headless::effects::VIBRANCE_ID
            | aetherflow_headless::effects::BLACK_WHITE_ID
            | aetherflow_headless::effects::TRITONE_ID
            | aetherflow_headless::effects::SHIFT_CHANNELS_ID
            | aetherflow_headless::effects::COLOR_BALANCE_ID
            | aetherflow_headless::effects::CHANNEL_THRESHOLD_ID
            | aetherflow_headless::effects::RGB_THRESHOLD_ID
            | aetherflow_headless::effects::GAUSSIAN_BLUR_LEGACY_ID
            | aetherflow_headless::effects::PAGE_CURL_ID
            | aetherflow_headless::effects::PALETTE_MAP_ID
            | aetherflow_headless::effects::GLASS_RELIEF_ID
            | aetherflow_headless::effects::PLASTIC_SHADING_ID
            | aetherflow_headless::effects::RAINFALL_ID
            | aetherflow_headless::effects::SNOWFALL_ID
            | aetherflow_headless::effects::WATER_RIPPLES_ID
            | aetherflow_headless::effects::WAVE_WORLD_ID
            | aetherflow_headless::effects::BUBBLES_ID
            | aetherflow_headless::effects::STARFIELD_ID
            | aetherflow_headless::effects::SURFACE_FIBERS_ID
            | aetherflow_headless::effects::CARD_WIPE_ID
            | aetherflow_headless::effects::CYLINDER_WRAP_ID
            | aetherflow_headless::effects::SPHERE_WRAP_ID
            | aetherflow_headless::effects::BEZIER_WARP_ID
            | aetherflow_headless::effects::ORGANIC_DISPLACEMENT_ID
            | aetherflow_headless::effects::DETAIL_UPSCALE_ID
            | aetherflow_headless::effects::COLOR_PROFILE_CONVERTER_ID
            | aetherflow_headless::effects::SCREEN_KEY_ID
            | aetherflow_headless::effects::TIMECODE_OVERLAY_ID
            | aetherflow_headless::effects::NUMBERS_OVERLAY_ID
            | aetherflow_headless::effects::WRITE_ON_ID
            | aetherflow_headless::effects::PAINT_BEADS_ID
            | aetherflow_headless::effects::PIXEL_SCATTER_ID
            | aetherflow_headless::effects::BALL_GRID_ID
            | aetherflow_headless::effects::SURFACE_SPOTLIGHT_ID
            | aetherflow_headless::effects::BASIC_3D_ID
            | aetherflow_headless::effects::COLOR_GRADING_ID
            | aetherflow_headless::effects::ADD_GRAIN_ID
            | aetherflow_headless::effects::REMOVE_GRAIN_ID
            | aetherflow_headless::effects::VR_BLUR_ID
            | aetherflow_headless::effects::VR_DENOISE_ID
            | aetherflow_headless::effects::VR_GLOW_ID
            | aetherflow_headless::effects::VR_FRACTAL_NOISE_ID
            | aetherflow_headless::effects::VR_COLOR_GRADIENTS_ID
            | aetherflow_headless::effects::VR_DIGITAL_GLITCH_ID
            | aetherflow_headless::effects::VR_PLANE_TO_SPHERE_ID
            | aetherflow_headless::effects::VR_SPHERE_TO_PLANE_ID
            | aetherflow_headless::effects::VR_CONVERTER_ID
            | aetherflow_headless::effects::BEVEL_ALPHA_ID
            | aetherflow_headless::effects::BEVEL_EDGES_ID
            | aetherflow_headless::effects::RADIAL_SHADOW_ID
            | aetherflow_headless::effects::CARTOON_ID
            | aetherflow_headless::effects::BRUSH_STROKES_ID
            | aetherflow_headless::effects::VR_ROTATE_SPHERE_ID
            | aetherflow_headless::effects::VR_SHARPEN_ID
            | aetherflow_headless::effects::VR_CHROMATIC_ABERRATIONS_ID
            | aetherflow_headless::effects::WARP_ID
            | aetherflow_headless::effects::ADVANCED_LIGHTNING_ID
            | aetherflow_headless::effects::WARP_DISSOLVE_ID
            | aetherflow_headless::effects::CINEON_CONVERTER_ID
            | aetherflow_headless::effects::BLOCK_REVEAL_ID
            | aetherflow_headless::effects::LUMINANCE_IMAGE_WIPE_ID
            | aetherflow_headless::effects::SERRATED_WIPE_ID
            | aetherflow_headless::effects::TWIST_WIPE_ID
            | aetherflow_headless::effects::GLASS_WIPE_ID
            | aetherflow_headless::effects::AUTO_LEVELS_ID
            | aetherflow_headless::effects::AUTO_CONTRAST_ID
            | aetherflow_headless::effects::AUTO_COLOR_ID
            | aetherflow_headless::effects::EQUALIZE_ID
            | aetherflow_headless::effects::CURL_NOISE_ID
            | aetherflow_headless::effects::HEXAGONAL_TILES_ID
            | aetherflow_headless::effects::FILM_BURN_ID
            | aetherflow_headless::effects::MEDIAN_LEGACY_ID
            | aetherflow_headless::effects::LINE_REMOVAL_ID
            | aetherflow_headless::effects::REFINE_SOFT_MATTE_ID
            | aetherflow_headless::effects::REFINE_HARD_MATTE_ID
            | aetherflow_headless::effects::SOURCE_COMPOSITE_ID
            | aetherflow_headless::effects::COLOR_KEY_ID
            | aetherflow_headless::effects::KEY_CLEANER_ID
            | aetherflow_headless::effects::COLOR_RANGE_ID
            | aetherflow_headless::effects::COLOR_DIFFERENCE_KEY_ID
            | aetherflow_headless::effects::SPILL_SUPPRESSOR_ID
            | aetherflow_headless::effects::ADVANCED_SPILL_SUPPRESSOR_ID
            | aetherflow_headless::effects::EXTRACT_ID
            | aetherflow_headless::effects::LINEAR_COLOR_KEY_ID
            | aetherflow_headless::effects::VARIABLE_RADIAL_BLUR_ID
            | aetherflow_headless::effects::CAMERA_LENS_BLUR_ID
            | aetherflow_headless::effects::SELECTIVE_COLOR_ID
            | aetherflow_headless::effects::COLORAMA_ID
            | aetherflow_headless::effects::WAVE_WARP_ID
            | aetherflow_headless::effects::EYEDROPPER_FILL_ID
            | aetherflow_headless::effects::RADIO_WAVES_ID
            | aetherflow_headless::effects::PERSPECTIVE_PIN_ID
            | aetherflow_headless::effects::WOVEN_THREADS_ID
            | aetherflow_headless::effects::FRACTAL_ID
            | aetherflow_headless::effects::DUAL_LENS_WARP_ID
            | aetherflow_headless::effects::LIGHT_RAYS_ID
            | aetherflow_headless::effects::RADIAL_LIGHT_BURST_ID
            | aetherflow_headless::effects::LENS_FLARE_ID
            | aetherflow_headless::effects::CELL_PATTERN_ID
            | aetherflow_headless::effects::FLEXIBLE_BEND_ID
            | aetherflow_headless::effects::TWO_POINT_BEND_ID
            | aetherflow_headless::effects::DIRECTIONAL_SMEAR_ID
            | aetherflow_headless::effects::SPLIT_WARP_ID
            | aetherflow_headless::effects::DUAL_SPLIT_WARP_ID
            | aetherflow_headless::effects::COLOR_NEUTRALIZER_ID
            | aetherflow_headless::effects::SHADOW_HIGHLIGHT_ID
            | aetherflow_headless::effects::CHANNEL_BLUR_ID
            | aetherflow_headless::effects::CROSS_BLUR_ID
            | aetherflow_headless::effects::BILATERAL_BLUR_ID
            | aetherflow_headless::effects::SMART_BLUR_ID
            | aetherflow_headless::effects::TWIRL_LEGACY_ID
            | aetherflow_headless::effects::SLANT_ID
            | aetherflow_headless::effects::REDUCE_INTERLACE_FLICKER_ID
            | aetherflow_headless::effects::FAST_RADIAL_BLUR_ID
            | aetherflow_headless::effects::PULSED_RIPPLE_ID
            | aetherflow_headless::effects::TRANSFORM_EFFECT_ID
            | aetherflow_headless::effects::CORNER_PIN_ID
            | aetherflow_headless::effects::OPTICS_COMPENSATION_ID
            | aetherflow_headless::effects::TILE_GRID_ID
            | aetherflow_headless::effects::MAGNIFY_ID
            | aetherflow_headless::effects::CHANGE_TO_COLOR_ID
            | aetherflow_headless::effects::LEVELS_INDIVIDUAL_ID
            | aetherflow_headless::effects::OCIO_CDL_TRANSFORM_ID
            | aetherflow_headless::effects::BROADCAST_COLORS_ID
            | aetherflow_headless::effects::CHANGE_COLOR_ID
            | aetherflow_headless::effects::MATTE_CHOKER_ID
            | aetherflow_headless::effects::LIGHT_SWEEP_ID
            | aetherflow_headless::effects::LENS_DISTORTION_ID
            | aetherflow_headless::effects::SCALED_TILES_ID
            | aetherflow_headless::effects::BEAM_ID
            | aetherflow_headless::effects::RIPPLE_ID
            | aetherflow_headless::effects::FOUR_COLOR_GRADIENT_ID
            | aetherflow_headless::effects::ELLIPSE_ID
            | aetherflow_headless::effects::CHECKERBOARD_ID
            | aetherflow_headless::effects::GRID_ID
            | aetherflow_headless::effects::CIRCLE_ID
            | aetherflow_headless::effects::TWIRL_ID
            | aetherflow_headless::effects::SPHERIZE_ID
            | aetherflow_headless::effects::BULGE_ID
            | aetherflow_headless::effects::OFFSET_ID
            | aetherflow_headless::effects::POLAR_COORDINATES_ID
            | aetherflow_headless::effects::MIRROR_ID
            | aetherflow_headless::effects::HDR_COMPANDER_ID
            | aetherflow_headless::effects::HDR_HIGHLIGHT_COMPRESSION_ID
            | aetherflow_headless::effects::OUT_OF_RANGE_DISPLAY_ID
            | aetherflow_headless::effects::SCALE_WIPE_ID
            | aetherflow_headless::effects::RADIAL_SCALE_WIPE_ID
            | aetherflow_headless::effects::LIGHT_WIPE_ID
            | aetherflow_headless::effects::NOISE_HLS_ID
            | aetherflow_headless::effects::NOISE_HLS_AUTO_ID
            | aetherflow_headless::effects::CHANNEL_COMBINER_ID
            | aetherflow_headless::effects::NOISE_ALPHA_ID
            | aetherflow_headless::effects::MEDIAN_ID
            | aetherflow_headless::effects::DUST_SCRATCHES_ID
            | aetherflow_headless::effects::BLOCK_DISSOLVE_ID
            | aetherflow_headless::effects::IRIS_WIPE_ID
            | aetherflow_headless::effects::GRID_WIPE_ID
            | aetherflow_headless::effects::LINE_SWEEP_ID
            | aetherflow_headless::effects::MULTI_TONE_TINT_ID
            | aetherflow_headless::effects::CONVOLUTION_KERNEL_ID
            | aetherflow_headless::effects::MOSAIC_ID
            | aetherflow_headless::effects::SIMPLE_CHOKER_ID
            | aetherflow_headless::effects::CHANNEL_OFFSET_ID
            | aetherflow_headless::effects::LEAVE_COLOR_ID
            | aetherflow_headless::effects::VIDEO_LIMITER_ID
            | aetherflow_headless::effects::RADIAL_BLUR_ID
            | aetherflow_headless::effects::KALEIDOSCOPE_ID
            | aetherflow_headless::effects::UNSHARP_MASK_ID
            | aetherflow_headless::effects::MINIMAX_ID
            | aetherflow_headless::effects::COLOR_EMBOSS_ID
            | aetherflow_headless::effects::VIGNETTE_ID
            | aetherflow_headless::effects::SCATTER_ID
            | aetherflow_headless::effects::STROBE_LIGHT_ID
            | aetherflow_headless::effects::ARITHMETIC_ID
            | aetherflow_headless::effects::REMOVE_COLOR_MATTING_ID
            | aetherflow_headless::effects::GAMMA_PEDESTAL_GAIN_ID
            | aetherflow_headless::effects::PHOTO_FILTER_ID
            | aetherflow_headless::effects::FIND_EDGES_ID
            | aetherflow_headless::effects::NOISE_ID
            | aetherflow_headless::effects::LINEAR_WIPE_ID
            | aetherflow_headless::effects::RADIAL_WIPE_ID
            | aetherflow_headless::effects::VENETIAN_BLINDS_ID
            | aetherflow_headless::effects::COLOR_BALANCE_HLS_ID
            | aetherflow_headless::effects::EMBOSS_ID
            | aetherflow_headless::effects::SOLID_COMPOSITE_ID
    ) && !aetherflow_headless::plugin_api::external_effect_is_enabled(kind)
}

#[cfg(test)]
mod deletion_regressions {
    use super::*;

    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        Studio::from_parts(tx, rx, std::env::temp_dir())
    }

    fn connected_timeline_layer() -> (Document, String) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target = doc.composition().id.clone();
        let mut workflow =
            aetherflow_headless::workflows::new_workflow("delete-flow", "Delete Flow");
        let mut composition = aetherflow_headless::workflows::new_node(&workflow, "composition");
        aetherflow_headless::workflows::bind(&doc, &mut composition, &target).unwrap();
        composition.timeline_inputs = vec![None];
        let target_node = composition.id.clone();
        workflow.nodes.push(composition);
        let mut source = aetherflow_headless::workflows::new_node(&workflow, "object");
        aetherflow_headless::workflows::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_node = source.id.clone();
        workflow.nodes.push(source);
        aetherflow_headless::workflows::store(
            &mut doc,
            &aetherflow_headless::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let connected = aetherflow_headless::workflows::connect_timeline_input(
            &doc,
            "delete-flow",
            &target_node,
            0,
            &source_node,
            "Image",
        )
        .unwrap();
        let owner = aetherflow_headless::workflows::timeline_bridges(&connected)
            .unwrap()
            .bridges[0]
            .layer_id
            .clone();
        (connected, owner)
    }

    #[test]
    fn final_sphere_can_be_deleted_rendered_reopened_and_undone() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (mut doc, id) =
            aetherflow_headless::primitives::add(&s.session.snapshot().document, "sphere").unwrap();
        doc.composition_mut().layers.retain(|l| l.id == id);
        doc.composition_mut().layer_order = vec![id.clone()];
        let mut surface = aetherflow_headless::lighting::surface(&doc, &id).unwrap();
        surface.smooth = true;
        surface.enabled = true;
        let light = aetherflow_headless::lighting::light(&doc);
        aetherflow_headless::lighting::set(&mut doc, &id, surface, light).unwrap();
        s.replace_project(doc);
        s.select_layer(&id);
        s.ux.hover_panel = "Composition".into();
        let before = s.session.snapshot();
        s.delete_selected_layers();
        let empty = s.session.snapshot();
        assert!(
            empty.document.composition().layers.is_empty(),
            "{}",
            s.status
        );
        assert!(empty.document.composition().layer_order.is_empty());
        let reopened = Document::parse(&serde_json::to_vec(&empty.document).unwrap()).unwrap();
        assert!(render::at_frame(&reopened, 0)
            .unwrap()
            .pixels
            .iter()
            .all(|p| p[3] == 0.));
        let source = before.document.composition().layers[0]
            .source
            .clone()
            .unwrap();
        s.project_selection = source.clone();
        s.ux.project_selected = std::collections::BTreeSet::from([source.clone()]);
        s.remove_project_selection();
        assert!(
            !s.session
                .snapshot()
                .document
                .assets
                .iter()
                .any(|a| a.id == source),
            "{}",
            s.status
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, empty.document);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        s.perform(
            Action::Example(Box::new(reopened)),
            &egui::Context::default(),
        );
        assert!(s.selected.is_empty());
        assert!(s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .is_empty());
    }

    #[test]
    fn deleting_timeline_owner_disconnects_once_and_undo_restores_exact_bridge() {
        let mut s = studio();
        let (connected, owner) = connected_timeline_layer();
        s.replace_project(connected.clone());
        let history_before = s.session.history().current;
        s.select_layer(&owner);
        s.ux.hover_panel = "Composition".into();

        s.delete_selected_layers();
        let deleted = s.session.snapshot().document;
        assert!(aetherflow_headless::workflows::timeline_bridges(&deleted)
            .unwrap()
            .bridges
            .is_empty());
        let workflow = aetherflow_headless::workflows::read(&deleted).unwrap();
        let composition_node = workflow.workflows[0]
            .nodes
            .iter()
            .find(|node| node.kind == "composition")
            .unwrap();
        assert!(composition_node
            .timeline_inputs
            .first()
            .is_none_or(Option::is_none));
        assert_eq!(s.session.history().current, history_before + 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, connected);
    }

    #[test]
    fn selecting_timeline_owner_selects_exact_workflow_composition_input() {
        let mut s = studio();
        let (connected, owner) = connected_timeline_layer();
        let bridge = aetherflow_headless::workflows::timeline_bridges(&connected)
            .unwrap()
            .bridges[0]
            .clone();
        s.replace_project(connected);
        let revision = s.session.revision();
        s.select_layer(&owner);
        assert_eq!(s.authoring.nodes.workflows.active, bridge.workflow_id);
        assert_eq!(
            s.authoring.nodes.workflows.selected.as_deref(),
            Some(bridge.target_node.as_str())
        );
        assert_eq!(s.session.revision(), revision);
    }

    #[test]
    fn selecting_ordinary_layer_preserves_workflow_selection() {
        let mut s = studio();
        let (connected, _) = connected_timeline_layer();
        s.replace_project(connected);
        s.authoring.nodes.workflows.active = "other-workflow".into();
        s.authoring.nodes.workflows.selected = Some("other-node".into());
        let ordinary = s
            .session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| {
                aetherflow_headless::workflows::timeline_bridges(&s.session.snapshot().document)
                    .unwrap()
                    .bridges
                    .iter()
                    .all(|bridge| bridge.layer_id != layer.id)
            })
            .unwrap()
            .id
            .clone();
        s.select_layer(&ordinary);
        assert_eq!(s.authoring.nodes.workflows.active, "other-workflow");
        assert_eq!(
            s.authoring.nodes.workflows.selected.as_deref(),
            Some("other-node")
        );
    }

    #[test]
    fn deleting_duplicate_of_timeline_owner_keeps_bridge_owned_link() {
        let mut s = studio();
        let (connected, owner) = connected_timeline_layer();
        s.replace_project(connected.clone());
        s.select_layer(&owner);
        s.duplicate_selected_layers();
        let duplicate = s.selected.clone();
        assert_ne!(duplicate, owner);
        assert_eq!(
            aetherflow_headless::workflows::timeline_bridges(&s.session.snapshot().document)
                .unwrap()
                .bridges
                .len(),
            1
        );
        s.ux.hover_panel = "Composition".into();
        s.delete_selected_layers();
        let after = s.session.snapshot().document;
        assert_eq!(
            aetherflow_headless::workflows::timeline_bridges(&after)
                .unwrap()
                .bridges
                .len(),
            1
        );
        assert!(after
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == owner));
        assert!(after.compositions.iter().any(|composition| {
            composition.id
                == aetherflow_headless::workflows::timeline_bridges(&after)
                    .unwrap()
                    .bridges[0]
                    .generated_composition
        }));
    }
    #[test]
    fn precompose_refuses_owned_timeline_layer_without_mutating_document() {
        let (doc, owner) = connected_timeline_layer();
        let before = doc.clone();
        let error =
            super::super::authoring::precompose(&doc, &BTreeSet::from([owner])).unwrap_err();
        assert!(error.contains("Disconnect the linked workflow output"));
        assert_eq!(doc, before);
    }

    #[test]
    fn composition_from_item_has_one_live_instance_and_source_duration() {
        let mut doc = editor::demo();
        editor::materialize_sources(&mut doc).unwrap();
        let source = doc.assets[0].id.clone();
        doc.assets[0].duration = Some(2.25);
        let before = doc.clone();
        let (new, id) = editor::composition_from_item(&doc, &source).unwrap();
        assert_eq!(new.composition().id, id);
        assert_eq!(new.composition().layers.len(), 1);
        assert_eq!(
            new.composition().layers[0].source.as_deref(),
            Some(source.as_str())
        );
        assert_eq!(new.composition().duration, Time::new(9, 4).unwrap());
        assert_eq!(
            new.composition().layers[0]
                .timing
                .as_ref()
                .unwrap()
                .out_point,
            Time::new(9, 4).unwrap()
        );
        assert_eq!(new.assets, before.assets);
        assert_eq!(new.compositions[0], before.compositions[0]);
        Document::parse(&serde_json::to_vec(&new).unwrap()).unwrap();
    }

    #[test]
    fn plugin_manager_uses_compact_effect_cards_without_runtime_paths_or_descriptions() {
        let mut s = studio();
        let temp = std::env::temp_dir().join(format!(
            "aetherflow-plugin-manager-ui-test-{}",
            std::process::id()
        ));
        let package = temp.join("one-effect");
        std::fs::create_dir_all(&package).unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/channel-gain-persistent/aetherflow-effect.json");
        std::fs::copy(source, package.join("aetherflow-effect.json")).unwrap();
        let registry =
            aetherflow_headless::plugin_api::EffectPluginRegistry::load_directory(&temp).unwrap();
        s.ux.plugin_manager_scanned = Some(registry.iter().cloned().collect());
        s.ux.prefs.effect_plugin_directory = "/private/effects".into();

        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            s.plugin_manager_contents(ui);
        });
        let visible_text: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        let text = visible_text.join(" ");
        assert!(text.contains("Persistent Channel Gain Example"), "{text}");
        assert!(text.contains("v0.1.0"), "{text}");
        assert!(text.contains("Load"), "{text}");
        for hidden in [
            "Plug-in folder",
            "Python runtime",
            "/private/effects",
            "Applies configurable RGB gain",
            "studio.example.channel-gain-persistent",
        ] {
            assert!(!text.contains(hidden), "unexpected `{hidden}` in {text}");
        }
        std::fs::remove_dir_all(temp).unwrap();
    }
}
