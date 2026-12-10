use super::*;
use aetherflow_headless::editor_camera::{self, Navigation};
#[derive(Default)]
pub struct State {
    pub enabled: bool,
    pub nav: Navigation,
    pub scope: Option<(u64, String)>,
    pub(super) drag: Option<(egui::Pos2, u8)>,
    pub(super) pilot: Option<Pilot>,
}
pub(super) struct Pilot {
    id: String,
    session: u64,
    revision: u64,
    frame: i64,
    dirty: bool,
    last_motion: Instant,
}
impl Studio {
    pub(super) fn editor_view(&self) -> Option<Navigation> {
        (self.authoring.views.enabled
            && (self.authoring.views.editor.enabled || self.authoring.views.editor.pilot.is_some()))
        .then(|| self.authoring.views.editor.nav.clone())
    }
    pub(super) fn editor_camera_tools(&mut self, ui: &mut egui::Ui) {
        let snap = self.session.snapshot();
        let scope = (snap.session_id, snap.document.composition().id.clone());
        if self.authoring.views.editor.scope.as_ref() != Some(&scope) {
            self.authoring.views.editor = State {
                scope: Some(scope),
                ..Default::default()
            };
        }
        self.refresh_camera_pilot();
        if self.authoring.views.editor.pilot.is_some() {
            if ui.selectable_label(true,"Pilot camera").on_hover_text("Camera edits are ON · Option/Alt + left orbit, middle pan, right dolly · Click to lock").clicked() { self.commit_camera_pilot(); self.authoring.views.editor.pilot = None; }
            return;
        }
        let was = self.authoring.views.editor.enabled;
        egui::ComboBox::from_id_salt("view-camera-mode")
            .selected_text(if was {
                "Editor Perspective"
            } else {
                "Active Camera"
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.authoring.views.editor.enabled,
                    false,
                    "Active Camera",
                );
                ui.selectable_value(
                    &mut self.authoring.views.editor.enabled,
                    true,
                    "Editor Perspective",
                );
            }).response.on_hover_text("Editor Perspective: right-drag orbit · middle or Space-drag pan · wheel dolly · F selected · Shift+F all");
        if !self.authoring.views.editor.enabled {
            let cameras: Vec<_> = snap
                .document
                .composition()
                .layers
                .iter()
                .filter(|l| l.camera.is_some())
                .collect();
            let visible: Vec<_> = cameras.iter().filter(|l| l.visible).collect();
            // None means legacy/animated multiple-camera selection, not the default camera.
            let current = if visible.len() > 1 {
                None
            } else {
                Some(visible.first().map(|l| l.id.clone()))
            };
            let mut selected = current.clone();
            let label = if visible.len() > 1 {
                "Multiple enabled · automatic"
            } else {
                visible
                    .first()
                    .map_or("Default camera", |l| l.name.as_str())
            };
            egui::ComboBox::from_id_salt("render-camera-selection")
                .selected_text(label)
                .show_ui(ui,|ui| {
                    ui.selectable_value(&mut selected,Some(None),"Default camera");
                    for layer in &cameras {
                        ui.selectable_value(&mut selected,Some(Some(layer.id.clone())),&layer.name);
                    }
                }).response.on_hover_text("Select the rendered camera. Changes visibility of camera layers; animation and trims are preserved.");
            if selected != current {
                if let Some(layer) = selected {
                    self.apply(vec![Command::ActivateCamera { layer }]);
                }
            }
            if !visible.is_empty()
                && !visible
                    .iter()
                    .any(|l| evaluate::layer_active(l, self.time()))
            {
                ui.small("Outside camera range · default view");
            }
        }

        if !self.authoring.views.editor.enabled
            && ui
                .small_button("Pilot camera")
                .on_hover_text("Navigate and edit the active render camera")
                .clicked()
        {
            if let Some(layer) = snap
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.camera.is_some() && evaluate::layer_active(l, self.time()))
            {
                self.start_camera_pilot(&layer.id);
            } else {
                self.status = "Create or activate a camera to pilot it".into();
            }
        }
        if self.authoring.views.editor.enabled {
            if !was {
                self.authoring.views.editor.nav =
                    Navigation::frame(&snap.document, self.time(), None);
                self.authoring.views.navigation[0] = Default::default();
            }
            if ui.small_button("Create camera from view").on_hover_text("Create and activate a new camera. Existing cameras and keyframes are preserved. Undoable.").clicked() {
                self.create_render_camera_from_view();
            }
            if ui
                .small_button("Frame selected")
                .on_hover_text("F in the editor viewport")
                .clicked()
            {
                self.frame_editor_camera(true);
            }
            if ui
                .small_button("Frame all")
                .on_hover_text("Shift+F in the editor viewport")
                .clicked()
            {
                self.frame_editor_camera(false);
            }
        }
    }
    pub(super) fn create_render_camera_from_view(&mut self) {
        let before = self.session.snapshot().document;
        self.apply(vec![Command::CameraFromView {
            view: self.authoring.views.editor.nav.clone(),
        }]);
        let after = self.session.snapshot().document;
        if let Some(layer) = after.composition().layers.iter().find(|l| {
            l.camera.is_some() && !before.composition().layers.iter().any(|old| old.id == l.id)
        }) {
            self.select_layer(&layer.id);
            self.authoring.views.editor.enabled = false;
            if self.authoring.views.enabled {
                self.start_camera_pilot(&layer.id);
            }
        }
    }
    pub(super) fn frame_editor_camera(&mut self, selected: bool) {
        let old = self.authoring.views.editor.nav.clone();
        self.authoring.views.editor.nav = Navigation::frame(
            &self.session.snapshot().document,
            self.time(),
            selected.then(|| self.selected_ids()).as_ref(),
        );
        self.authoring.views.editor.nav.yaw = old.yaw;
        self.authoring.views.editor.nav.pitch = old.pitch;
        if self.authoring.views.editor.pilot.is_some() {
            self.authoring.views.editor.nav.roll = old.roll;
            self.authoring.views.editor.nav.focal = old.focal;
        }
    }
    pub(super) fn editor_camera_input(&mut self, ui: &egui::Ui, viewport: Rect) -> bool {
        self.refresh_camera_pilot();
        let before_nav = self.authoring.views.editor.nav.clone();
        let ctx = ui.ctx();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            if let Some(pilot) = &mut self.authoring.views.editor.pilot {
                pilot.revision = u64::MAX;
            }
            self.authoring.views.editor.drag = None;
            self.refresh_camera_pilot();
            return true;
        }
        let hovered = ctx
            .pointer_hover_pos()
            .is_some_and(|p| viewport.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()));
        let was = self.authoring.views.editor.drag.is_some();
        if hovered && !ctx.egui_wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F)) {
                self.frame_editor_camera(false);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
                self.frame_editor_camera(true);
            }
            let scroll = ctx.input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            self.authoring.views.editor.nav.dolly(scroll as f64);
        }
        let c = self.session.snapshot().document;
        let comp = c.composition();
        let display_scale =
            (viewport.width() / comp.width as f32).min(viewport.height() / comp.height as f32);
        let focal = self
            .authoring
            .views
            .editor
            .nav
            .focal
            .unwrap_or(comp.width.max(comp.height) as f64 * 1.5)
            * display_scale as f64;
        let state = &mut self.authoring.views.editor;
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                } if viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    if modifiers.alt && button == egui::PointerButton::Secondary {
                        state.drag = Some((pos, 2));
                    } else if button == egui::PointerButton::Secondary
                        || (modifiers.alt && button == egui::PointerButton::Primary)
                    {
                        state.drag = Some((pos, 0));
                    } else if button == egui::PointerButton::Middle
                        || (button == egui::PointerButton::Primary
                            && ctx.input(|i| i.key_down(egui::Key::Space)))
                    {
                        state.drag = Some((pos, 1));
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((previous, mode)) = state.drag {
                        let d = pos - previous;
                        if mode == 0 {
                            state.nav.orbit(d.x as f64, d.y as f64);
                        } else if mode == 2 {
                            state.nav.dolly((d.x - d.y) as f64);
                        } else {
                            state.nav.pan(d.x as f64, d.y as f64, focal.max(1.));
                        }
                        state.drag = Some((pos, mode));
                    }
                }
                egui::Event::PointerButton { pressed: false, .. }
                | egui::Event::WindowFocused(false) => state.drag = None,
                _ => (),
            }
        }
        let navigating = was || state.drag.is_some();
        if before_nav != state.nav {
            if let Some(pilot) = &mut state.pilot {
                pilot.dirty = true;
                pilot.last_motion = Instant::now();
            }
        }
        if state.pilot.as_ref().is_some_and(|p| p.dirty) {
            if state.drag.is_none()
                && (was
                    || state
                        .pilot
                        .as_ref()
                        .unwrap()
                        .last_motion
                        .elapsed()
                        .as_millis()
                        > 180)
            {
                self.commit_camera_pilot();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        navigating
    }
    pub(super) fn start_camera_pilot(&mut self, id: &str) {
        let snap = self.session.snapshot();
        let Some(layer) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id && l.camera.is_some())
        else {
            return;
        };
        match Navigation::from_camera(&snap.document, layer, self.time()) {
            Ok(nav) => {
                self.playing = false;
                self.authoring.views.full_view = Some(0);
                self.authoring.views.focus = 0;
                self.authoring.views.navigation[0] = Default::default();
                self.authoring.views.editor = State {
                    enabled: false,
                    nav,
                    scope: Some((snap.session_id, snap.document.composition().id.clone())),
                    pilot: Some(Pilot {
                        id: id.into(),
                        session: snap.session_id,
                        revision: snap.revision,
                        frame: self.frame,
                        dirty: false,
                        last_motion: Instant::now(),
                    }),
                    ..Default::default()
                };
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn refresh_camera_pilot(&mut self) {
        let snap = self.session.snapshot();
        let Some(pilot) = &self.authoring.views.editor.pilot else {
            return;
        };
        if pilot.session != snap.session_id
            || !snap.document.composition().layers.iter().any(|l| {
                l.id == pilot.id && l.camera.is_some() && evaluate::layer_active(l, self.time())
            })
        {
            self.authoring.views.editor.pilot = None;
            self.authoring.views.editor.drag = None;
            return;
        }
        if pilot.revision != snap.revision || pilot.frame != self.frame {
            let id = pilot.id.clone();
            self.start_camera_pilot(&id);
        }
    }
    fn commit_camera_pilot(&mut self) {
        let snap = self.session.snapshot();
        let Some(pilot) = &self.authoring.views.editor.pilot else {
            return;
        };
        if !pilot.dirty
            || pilot.session != snap.session_id
            || pilot.revision != snap.revision
            || pilot.frame != self.frame
        {
            self.refresh_camera_pilot();
            return;
        }
        let Some(layer) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == pilot.id)
        else {
            return;
        };
        let pose = self.authoring.views.editor.nav.pose();
        let time = self.time();
        let commands = [
            "objectPositionX",
            "objectPositionY",
            "objectPositionZ",
            "objectRotationX",
            "objectRotationY",
            "objectRotationZ",
        ]
        .into_iter()
        .zip(pose.position.into_iter().chain(pose.rotation))
        .map(|(p, v)| editor::property(layer, p, serde_json::json!(v), time, false))
        .collect();
        self.apply(commands);
        if let Some(pilot) = &mut self.authoring.views.editor.pilot {
            pilot.dirty = false;
            pilot.revision = self.session.revision();
        }
    }
    pub(super) fn preview_camera_document(
        &self,
        doc: &Document,
    ) -> aetherflow_headless::Result<Document> {
        match self.editor_view() {
            Some(nav) => editor_camera::preview_document(doc, &nav),
            None => Ok(doc.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_navigation_displays_completed_pose_without_caching_it_as_current() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(2);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        s.authoring.views.enabled = true;
        s.authoring.views.editor.enabled = true;
        s.authoring.views.editor.nav = Navigation::frame(&before.document, s.time(), None);
        s.request_render(&ctx);
        let first = requests.try_recv().unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        assert_ne!(first.doc, before.document);
        s.authoring.views.editor.nav.orbit(20., 5.);
        s.request_render(&ctx);
        let second = requests.try_recv().unwrap();
        assert_eq!(first.generation, second.generation);
        let completed_ticket = second.ticket;
        let completed_view = second.view.clone();
        results
            .send(RenderResult {
                divisor: second.divisor,
                view: completed_view.clone(),
                generation: second.generation,
                revision: second.revision,
                frame: second.frame,
                session: second.session,
                started: Instant::now(),
                priority: second.priority,
                ticket: completed_ticket,
                result: RenderOutcome::Ready(
                    egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                    "test".into(),
                ),
            })
            .unwrap();
        s.request_render(&ctx);
        assert!(s.texture.is_some());
        assert!(s.preview_cache.frames.is_empty());
        assert_eq!(s.shown_editor, completed_view);
        assert_eq!(s.shown_editor, s.editor_view());
        assert_eq!(s.stale_count, 0);
        assert_eq!(s.session.revision(), before.revision);
        assert_eq!(s.session.snapshot().document, before.document);
        // A third view pose is already queued by the result-processing frame;
        // retire it before checking that disabling the view sends base content.
        let _queued_view_pose = requests.try_recv().unwrap();
        s.authoring.views.enabled = false;
        s.request_render(&ctx);
        let active = requests.try_recv().unwrap();
        assert_eq!(active.doc, before.document);
    }
    #[test]
    fn create_camera_action_updates_live_editor_and_returns_to_active_view() {
        let (tx, _) = mpsc::sync_channel(2);
        let (_, rx) = mpsc::channel();
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot();
        s.authoring.views.enabled = true;
        s.authoring.views.editor.enabled = true;
        s.authoring.views.editor.nav = Navigation::frame(&before.document, s.time(), None);
        s.authoring.views.editor.nav.orbit(60., 20.);
        s.create_render_camera_from_view();
        assert!(!s.authoring.views.editor.enabled);
        assert!(s.layer().unwrap().camera.is_some());
        assert_eq!(s.session.revision(), before.revision + 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
    }
}

#[cfg(test)]
mod pilot_tests {
    use super::*;
    fn draw(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600., 400.))),
                events,
                ..Default::default()
            },
            |ui| {
                let rect = ui.available_rect_before_wrap();
                s.editor_camera_input(ui, rect);
            },
        );
        out.textures_delta.clear();
    }
    fn button(pos: egui::Pos2, b: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: b,
            pressed,
            modifiers: egui::Modifiers::ALT,
        }
    }
    #[test]
    fn maya_drags_preview_then_commit_one_undoable_camera_edit() {
        for b in [
            egui::PointerButton::Primary,
            egui::PointerButton::Middle,
            egui::PointerButton::Secondary,
        ] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
            s.authoring.views.enabled = true;
            s.new_camera();
            assert_eq!(s.authoring.views.full_view, Some(0));
            assert!(s.authoring.views.editor.pilot.is_some());
            let before = s.session.snapshot();
            let ctx = egui::Context::default();
            let a = egui::pos2(180., 180.);
            let z = a + egui::vec2(40., 12.);
            draw(&mut s, &ctx, vec![]);
            draw(&mut s, &ctx, vec![egui::Event::PointerMoved(a)]);
            draw(&mut s, &ctx, vec![button(a, b, true)]);
            draw(&mut s, &ctx, vec![egui::Event::PointerMoved(z)]);
            assert_eq!(s.session.snapshot().document, before.document);
            assert_ne!(
                s.preview_camera_document(&before.document).unwrap(),
                before.document
            );
            draw(&mut s, &ctx, vec![button(z, b, false)]);
            assert_eq!(s.session.revision(), before.revision + 1, "{b:?}");
            assert_ne!(s.session.snapshot().document, before.document);
            s.session.undo(s.session.revision()).unwrap();
            assert_eq!(s.session.snapshot().document, before.document);
            s.refresh_camera_pilot();
            assert!(!s.authoring.views.editor.pilot.as_ref().unwrap().dirty);
        }
    }
    #[test]
    fn escape_cancels_pilot_gesture_without_document_changes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.authoring.views.enabled = true;
        s.new_camera();
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        let a = egui::pos2(120., 120.);
        draw(&mut s, &ctx, vec![]);
        draw(&mut s, &ctx, vec![egui::Event::PointerMoved(a)]);
        draw(
            &mut s,
            &ctx,
            vec![button(a, egui::PointerButton::Primary, true)],
        );
        draw(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(a + egui::vec2(30., 20.))],
        );
        draw(
            &mut s,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert_eq!(s.session.snapshot().document, before.document);
        assert!(!s.authoring.views.editor.pilot.as_ref().unwrap().dirty);
    }
}
