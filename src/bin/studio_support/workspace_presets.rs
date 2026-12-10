use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    version: u32,
    tree: Option<docking::Node>,
    floating: BTreeMap<String, [f32; 4]>,
    docks: BTreeMap<String, String>,
    visible: BTreeSet<String>,
    collapsed: BTreeSet<String>,
    timeline_width: f32,
    columns: [f32; 5],
    four_views: bool,
    #[serde(default)]
    full_view: Option<usize>,
    #[serde(default)]
    editor_camera: Option<aetherflow_headless::editor_camera::Navigation>,
    tabs: Vec<String>,
}
impl Studio {
    fn capture_layout(&self) -> Layout {
        Layout {
            version: 1,
            tree: self.ux.prefs.dock_tree.clone(),
            floating: self.ux.prefs.floating.clone(),
            docks: self.ux.prefs.docks.clone(),
            visible: self
                .panel_visibility()
                .into_iter()
                .filter(|v| v.2)
                .map(|v| v.1)
                .collect(),
            collapsed: self.ux.prefs.collapsed_panels.clone(),
            timeline_width: self.ux.prefs.timeline_width,
            columns: self.ux.prefs.timeline_columns,
            four_views: self.authoring.views.enabled,
            full_view: self.authoring.views.full_view,
            editor_camera: self
                .authoring
                .views
                .editor
                .enabled
                .then(|| self.authoring.views.editor.nav.clone()),
            tabs: self.ux.open_comps.clone(),
        }
    }
    fn restore_layout(&mut self, layout: Layout, bounds: Rect) -> Result<(), String> {
        if layout.version != 1 {
            return Err("Unsupported workspace version".into());
        }
        let panels = self.panel_visibility();
        let known: BTreeSet<_> = panels.iter().map(|v| v.1.clone()).collect();
        fn clean(
            node: docking::Node,
            known: &BTreeSet<String>,
            seen: &mut BTreeSet<String>,
            depth: usize,
        ) -> Option<docking::Node> {
            if depth > 12 {
                return None;
            }
            match node {
                docking::Node::Stack(names) => {
                    let names: Vec<_> = names
                        .into_iter()
                        .filter(|n| known.contains(n) && seen.insert(n.clone()))
                        .collect();
                    if names.is_empty() {
                        None
                    } else {
                        Some(docking::Node::Stack(names))
                    }
                }
                docking::Node::Split {
                    vertical,
                    ratio,
                    a,
                    b,
                } => match (
                    clean(*a, known, seen, depth + 1),
                    clean(*b, known, seen, depth + 1),
                ) {
                    (Some(a), Some(b)) => Some(docking::Node::Split {
                        vertical,
                        ratio: if ratio.is_finite() {
                            ratio.clamp(0.05, 0.95)
                        } else {
                            0.5
                        },
                        a: Box::new(a),
                        b: Box::new(b),
                    }),
                    (a, b) => a.or(b),
                },
            }
        }
        self.ux.prefs.dock_tree = layout
            .tree
            .and_then(|t| clean(t, &known, &mut BTreeSet::new(), 0));
        self.ux.prefs.docks = layout
            .docks
            .into_iter()
            .filter(|(n, _)| known.contains(n))
            .collect();
        self.ux.prefs.floating = layout
            .floating
            .into_iter()
            .filter(|(n, _)| known.contains(n))
            .map(|(n, mut b)| {
                if !b.iter().all(|v| v.is_finite()) {
                    b = [bounds.left(), bounds.top(), 400., 300.];
                }
                b[2] = b[2].clamp(120., bounds.width().max(120.));
                b[3] = b[3].clamp(100., bounds.height().max(100.));
                b[0] = b[0].clamp(bounds.left(), (bounds.right() - b[2]).max(bounds.left()));
                b[1] = b[1].clamp(bounds.top(), (bounds.bottom() - b[3]).max(bounds.top()));
                (n, b)
            })
            .collect();
        for (key, name, visible) in panels {
            let desired = layout.visible.contains(&name);
            if desired != visible {
                self.toggle_authoring_panel(&key);
            }
        }
        self.ux.prefs.collapsed_panels = layout.collapsed.intersection(&known).cloned().collect();
        self.ux.prefs.timeline_width = layout.timeline_width.clamp(60., 4000.);
        self.ux.prefs.timeline_columns = layout.columns.map(|v| v.clamp(24., 2000.));
        self.authoring.views.enabled = layout.four_views;
        self.authoring.views.full_view = layout.full_view.filter(|v| *v < 4);
        let snap = self.session.snapshot();
        if let Some(nav) = layout.editor_camera.filter(|nav| nav.valid()) {
            self.authoring.views.editor = editor_camera_ui::State {
                enabled: true,
                nav,
                scope: Some((snap.session_id, snap.document.composition().id.clone())),
                ..Default::default()
            };
        } else {
            self.authoring.views.editor = Default::default();
        }
        let doc = snap.document;
        self.ux.open_comps = layout
            .tabs
            .into_iter()
            .filter(|id| doc.compositions.iter().any(|c| &c.id == id))
            .collect();
        self.workspace_generation += 1;
        Ok(())
    }
    pub(super) fn workspace_presets_ui(&mut self, ctx: &egui::Context) {
        if !self.ux.workspace_dialog {
            return;
        }
        let mut open = true;
        egui::Window::new("Saved Workspaces")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Layouts are local to this computer and do not change project content.");
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut self.ux.workspace_name);
                });
                let name = self.ux.workspace_name.trim().to_string();
                let valid = !name.is_empty()
                    && name.chars().count() <= 64
                    && !name.chars().any(char::is_control);
                if ui
                    .add_enabled(
                        valid
                            && self.ux.prefs.workspaces.len() < 16
                            && !self.ux.prefs.workspaces.contains_key(&name),
                        egui::Button::new("Save current layout"),
                    )
                    .clicked()
                {
                    self.ux
                        .prefs
                        .workspaces
                        .insert(name.clone(), self.capture_layout());
                    self.save_preferences();
                }
                for old in self.ux.prefs.workspaces.keys().cloned().collect::<Vec<_>>() {
                    ui.horizontal(|ui| {
                        ui.label(&old);
                        if ui.small_button("Restore").clicked() {
                            let layout = self.ux.prefs.workspaces[&old].clone();
                            match self.restore_layout(layout, ctx.content_rect()) {
                                Ok(()) => {
                                    self.save_preferences();
                                    self.status = format!("Restored workspace {old}");
                                }
                                Err(e) => self.status = e,
                            }
                        }
                        if ui
                            .add_enabled(
                                valid && !self.ux.prefs.workspaces.contains_key(&name),
                                egui::Button::new("Rename"),
                            )
                            .clicked()
                        {
                            let layout = self.ux.prefs.workspaces.remove(&old).unwrap();
                            self.ux.prefs.workspaces.insert(name.clone(), layout);
                            self.save_preferences();
                        }
                        if ui.small_button("Update").on_hover_text("Replace this saved workspace with the current panel layout").clicked() {
                            self.ux.prefs.workspaces.insert(old.clone(), self.capture_layout());
                            self.save_preferences();
                            self.status = format!("Updated workspace {old}");
                        }
                        if ui.small_button("Delete").clicked() {
                            self.ux.prefs.workspaces.remove(&old);
                            self.save_preferences();
                        }
                    });
                }
                if ui.button("Reset to default layout").clicked() {
                    self.dispatch("reset", ctx);
                    self.save_preferences();
                }
                ui.small("Up to 16 named layouts. Enter a new name above to rename an entry. Update stores your current arrangement in that entry.");
            });
        self.ux.workspace_dialog = open;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_roundtrip_preserves_document_and_clamps_removed_display() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs
            .floating
            .insert("Properties".into(), [4000., 3000., 900., 700.]);
        s.ux.prefs.history = true;
        let layout = s.capture_layout();
        let bytes = serde_json::to_vec(&layout).unwrap();
        let doc = s.session.snapshot();
        s.ux.prefs.history = false;
        s.authoring.views.enabled = true;
        s.restore_layout(
            serde_json::from_slice(&bytes).unwrap(),
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 600.)),
        )
        .unwrap();
        assert!(s.ux.prefs.history);
        assert!(!s.authoring.views.enabled);
        assert_eq!(s.session.revision(), doc.revision);
        assert_eq!(s.session.snapshot().document, doc.document);
        let p = s.ux.prefs.floating["Properties"];
        assert!(p[0] + p[2] <= 800. && p[1] + p[3] <= 600.);
    }
}

#[cfg(test)]
mod editor_view_tests {
    use super::*;
    #[test]
    fn named_workspace_restores_editor_camera_without_editing_project() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot();
        s.authoring.views.enabled = true;
        s.authoring.views.editor.enabled = true;
        s.authoring.views.editor.nav =
            aetherflow_headless::editor_camera::Navigation::frame(&before.document, s.time(), None);
        s.authoring.views.editor.nav.orbit(40., 20.);
        let expected = s.editor_view();
        let layout: Layout =
            serde_json::from_slice(&serde_json::to_vec(&s.capture_layout()).unwrap()).unwrap();
        s.authoring.views.editor = Default::default();
        s.restore_layout(
            layout,
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 600.)),
        )
        .unwrap();
        assert_eq!(s.editor_view(), expected);
        assert_eq!(s.session.snapshot().document, before.document);
        assert_eq!(s.session.revision(), before.revision);
    }
}
