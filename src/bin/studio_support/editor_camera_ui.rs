use super::*;
use aetherflow_headless::editor_camera::{self, Navigation};
#[derive(Default)]
pub struct State {
    pub enabled: bool,
    pub nav: Navigation,
    pub scope: Option<(u64, String)>,
    pub(super) drag: Option<(egui::Pos2, u8, egui::PointerButton)>,
    // Process-unique gesture identity: even coalesced release/repress must
    // retire the previous motion lane; resetting view state cannot alias it.
    pub(super) drag_generation: u64,
    pub(super) pilot: Option<Pilot>,
    /// Explicit modifier-free primary-button navigation while piloting.
    pub(super) pilot_orbit: bool,
    /// Normal authored-camera view: only explicit navigation gesture creates a draft.
    pub(super) automatic:bool,
}
pub(super) struct Pilot {
    id: String,
    session: u64,
    revision: u64,
    frame: i64,
    dirty: bool,
    // Pin the gesture to its initial authoring frame while playback advances.
    playback_gesture: bool,
    last_motion: Instant,
}
// Playing camera edits must never create implicit keys, override expressions,
// or change a procedural camera pose. Parked Pilot retains its original policy.
fn playback_pilot_read_only(layer:&Layer)->bool {
    !layer.tracks.is_empty() || !layer.expressions.is_empty() || !layer.animation_nodes.is_empty() || !layer.modifiers.is_empty()
}
fn apply_camera_drag(state:&mut State,pos:egui::Pos2,focal:f64) {
    if let Some((previous,mode,button))=state.drag {
        let d=pos-previous;
        if d==Vec2::ZERO {return;}
        if mode==0 {state.nav.orbit(d.x as f64,d.y as f64);}
        else if mode==2 {state.nav.dolly((d.x-d.y) as f64);}
        else {state.nav.pan(d.x as f64,d.y as f64,focal.max(1.));}
        state.drag=Some((pos,mode,button));
    }
}
impl Studio {
    pub(super) fn editor_view(&self) -> Option<Navigation> {
        let state=&self.authoring.views.editor;
        ((self.authoring.views.enabled&&state.enabled)
            ||state.pilot.is_some()&&(self.authoring.views.enabled||state.automatic))
            .then(||state.nav.clone())
    }
    /// Unified dropdown. Viewing the existing render route never writes
    /// visibility; only explicit Set Active Camera/New actions author.
    pub(super) fn editor_camera_tools(&mut self,ui:&mut egui::Ui){
        let _cpu=aetherflow_headless::profile_capture::scope("Studio / camera menu");
        let doc=self.session.shared_document();let scope=(self.session.session_id(),doc.composition().id.clone());
        if self.authoring.views.editor.scope.as_ref()!=Some(&scope){
            self.authoring.views.editor=State{scope:Some(scope),..Default::default()};
        }
        let cameras:Vec<_>=doc.composition().layers.iter().filter(|l|l.camera.is_some()).collect();
        let enabled:Vec<_>=cameras.iter().filter(|l|l.visible).collect();
        let active=cameras.iter().find(|l|evaluate::layer_active(l,self.time()));
        let current_label=active.map_or("Default Camera",|l|l.name.as_str());
        let editing=self.authoring.views.enabled&&self.authoring.views.editor.enabled;
        let label=if editing{"Editor Perspective"}else{current_label};
        enum Action{Render,Editor,Activate(Option<String>),Add}
        let mut action=None;
        let control=ui.add_enabled_ui(self.authoring.views.editor.drag.is_none()&&!self.gizmo_active(),|ui|{
            egui::ComboBox::from_id_salt("viewer-camera-selector").width(126.).selected_text(label)
                .show_ui(ui,|ui|{
                    ui.small("View through · inspection");
                    if ui.selectable_label(!editing,format!("Render Camera · {current_label}")).clicked(){action=Some(Action::Render);ui.close();}
                    if ui.selectable_label(editing,"Editor Perspective").clicked(){action=Some(Action::Editor);ui.close();}
                    ui.separator();ui.small("Set active camera · changes render");
                    if ui.selectable_label(enabled.is_empty(),"Default Camera").clicked(){action=Some(Action::Activate(None));ui.close();}
                    for layer in &cameras{
                        let exclusive=enabled.len()==1&&enabled[0].id==layer.id;
                        let option=ui.selectable_label(exclusive,&layer.name);
                        if option.clicked(){action=Some(Action::Activate(Some(layer.id.clone())));ui.close();}
                        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("camera-selector-option",layer.id.clone())),option.rect));
                    }
                    if enabled.len()>1{ui.small("Multiple enabled · automatic selection by frame");}
                    if active.is_none()&&!enabled.is_empty(){ui.small("Outside enabled camera range · default view");}
                    ui.separator();
                    if ui.button(if editing{"Add Camera from View"}else{"Add Camera"}).clicked(){action=Some(Action::Add);ui.close();}
                }).response.on_hover_text(if editing{"Editor perspective is inspection only"}
                    else{"Authored camera: right/Alt-primary orbit, middle pan, Alt-right dolly. Plain object selection and viewer zoom stay separate."})
        }).inner;
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("camera-selector-test"),control.rect));
        let _=control;
        if let Some(action)=action{
            // A completed gesture commits through its existing native owner
            // before selection changes; an uncommitted one cannot switch.
            if self.authoring.views.editor.drag.is_some(){return;}
            if self.authoring.views.editor.pilot.as_ref().is_some_and(|p|p.dirty){self.commit_camera_pilot();}
            self.authoring.views.editor.pilot=None;self.authoring.views.editor.automatic=false;
            self.authoring.views.editor.pilot_orbit=false;
            match action{
                Action::Render=>self.authoring.views.editor.enabled=false,
                Action::Editor=>{
                    if !editing{self.authoring.views.enabled=true;self.authoring.views.focus=0;
                        self.authoring.views.editor.enabled=true;self.cache_intent=preview::CacheIntent::Idle;
                        if self.ux.prefs.smart_viewer_mode==ux::SmartViewerMode::Auto{self.ux.viewer_focus="Timeline".into();}
                        self.authoring.views.editor.nav=Navigation::frame(&doc,self.time(),None);}
                }
                Action::Activate(layer)=>{
                    self.authoring.views.editor.enabled=false;
                    let unchanged=match layer.as_ref(){None=>enabled.is_empty(),Some(id)=>enabled.len()==1&&enabled[0].id==*id};
                    if !unchanged{self.apply(vec![Command::ActivateCamera{layer}]);}
                }
                Action::Add=>{
                    if editing{self.create_render_camera_from_view();}else{
                        let c=doc.composition();
                        self.apply(vec![Command::CameraFromView{view:Navigation{target:[c.width as f64*0.5,c.height as f64*0.5,0.],
                            distance:c.width.max(c.height) as f64*1.5,..Default::default()}}]);
                        if let Some(l)=self.session.document().composition().layers.iter().find(|l|l.camera.is_some()&&!c.layers.iter().any(|old|old.id==l.id)).cloned(){self.select_layer(&l.id);}
                    }
                    self.authoring.views.editor.enabled=false;
                }
            }
        }
    }
    /// Normal authored-camera navigation is always available without a user
    /// mode. Lazily capture an exact active camera only for a dedicated
    /// gesture, preserving the current quad arrangement and selected object.
    pub(super) fn authored_camera_input(&mut self,ui:&egui::Ui,viewport:Rect)->bool{
        let _cpu=aetherflow_headless::profile_capture::scope("Studio / authored camera input");
        let ctx=ui.ctx();
        if self.authoring.views.editor.enabled{return self.editor_camera_input(ui,viewport);}
        if self.gizmo_active()||self.dialog_open(){return false;}
        let active=self.session.document().composition().layers.iter().find(|l|l.camera.is_some()&&evaluate::layer_active(l,self.time())).map(|l|l.id.clone());
        if self.authoring.views.editor.automatic&&self.authoring.views.editor.pilot.as_ref().is_some_and(|p|Some(&p.id)!=active.as_ref()){
            self.authoring.views.editor.pilot=None;self.authoring.views.editor.drag=None;self.authoring.views.editor.automatic=false;
        }
        if self.authoring.views.editor.pilot.is_none(){
            let starts=ctx.input(|i|i.events.iter().any(|e|match e{
                egui::Event::PointerButton{pos,button,pressed:true,modifiers}=>{
                    viewport.contains(*pos)&&(*button==egui::PointerButton::Secondary||*button==egui::PointerButton::Middle||*button==egui::PointerButton::Primary&&modifiers.alt)
                },_=>false}));
            let owns=ctx.pointer_hover_pos().is_some_and(|p|ctx.layer_id_at(p)==Some(ui.layer_id()));
            if !starts||!owns||ctx.egui_wants_keyboard_input()||ctx.input(|i|i.key_down(egui::Key::Space)){return false;}
            let Some(id)=active else{return false;};
            let doc=self.session.shared_document();
            let Some(layer)=doc.composition().layers.iter().find(|l|l.id==id)else{return false;};
            let Ok(nav)=Navigation::from_camera(&doc,layer,self.time())else{return false;};
            let session=self.session.session_id();let revision=self.session.revision();
            self.authoring.views.editor=State{nav,scope:Some((session,doc.composition().id.clone())),
                automatic:true,pilot:Some(Pilot{id,session,revision,frame:self.frame,dirty:false,playback_gesture:false,last_motion:Instant::now()}),..Default::default()};
            self.cache_intent=preview::CacheIntent::Idle;
        }
        let automatic=self.authoring.views.editor.automatic;
        // Explicit legacy/test pilot mode retains its API, but the ordinary
        // user path never routes modifier-free primary to camera.
        let busy=self.editor_camera_input(ui,viewport);
        if automatic&&self.authoring.views.editor.drag.is_none()&&self.authoring.views.editor.pilot.as_ref().is_none_or(|p|!p.dirty){
            self.authoring.views.editor.pilot=None;self.authoring.views.editor.automatic=false;
            ctx.request_repaint();
        }
        busy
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
            self.authoring.views.editor.pilot=None;self.authoring.views.editor.pilot_orbit=false;
            self.authoring.views.editor.automatic=false;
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
            self.authoring.views.editor.nav.pilot_camera = old.pilot_camera;
        }
    }
    pub(super) fn editor_camera_input(&mut self, ui: &egui::Ui, viewport: Rect) -> bool {
        let _cpu=aetherflow_headless::profile_capture::scope("Studio / editor camera input");
        self.refresh_camera_pilot();
        let before_nav = self.authoring.views.editor.nav.clone();
        let ctx = ui.ctx();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && (self.authoring.views.editor.drag.is_some()||!ctx.egui_wants_keyboard_input()) {
            return self.cancel_camera_navigation(true);
        }
        if ctx.input(|i| !i.focused) {
            return self.cancel_camera_navigation(false);
        }
        if self.dialog_open() { return false; }
        let hovered = ctx
            .pointer_hover_pos()
            .is_some_and(|p| viewport.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()));
        let was = self.authoring.views.editor.drag.is_some();
        // Plain Space belongs to the temporary screen-space hand, never a
        // camera pose. Even an unregistered/newly opened canvas must not
        // author Pilot Camera movement if the hand has not captured yet.
        if !was && hovered && ctx.input(|i|i.key_down(egui::Key::Space)) && !ctx.egui_wants_keyboard_input(){
            return true;
        }
        if hovered && !ctx.egui_wants_keyboard_input()&&!self.authoring.views.editor.automatic {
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
        let c = self.session.shared_document();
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
        let primary_orbit=state.pilot.is_some() && state.pilot_orbit;
        let mut gesture_started=false;
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                } if state.drag.is_none() && viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    let mode=if modifiers.alt && button==egui::PointerButton::Secondary {Some(2)}
                    else if button==egui::PointerButton::Middle {Some(1)}
                    else if button==egui::PointerButton::Secondary ||
                        (button==egui::PointerButton::Primary && (modifiers.alt||primary_orbit)) {Some(0)}
                    else {None};
                    if let Some(mode)=mode {
                        state.drag=Some((pos,mode,button));
                        static CAMERA_DRAGS:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
                        state.drag_generation=CAMERA_DRAGS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                        gesture_started=true;
                    }
                }
                egui::Event::PointerMoved(pos) => apply_camera_drag(state,pos,focal),
                egui::Event::PointerButton { pos, pressed: false, button, .. }
                    if state.drag.is_some_and(|(_,_,captured)|captured==button) => {
                        // Backends may coalesce pointer moves, including the
                        // last movement into the button-release event.
                        apply_camera_drag(state,pos,focal);
                        state.drag=None;
                    }
                egui::Event::WindowFocused(false) => state.drag = None,
                _ => (),
            }
        }
        let navigating = was || gesture_started || state.drag.is_some();
        // Keep one authored gesture while the wall clock continues. A moving
        // playhead does not end capture or insert animation keys.
        if self.playing && (gesture_started || before_nav!=state.nav) {
            if let Some(pilot)=&mut state.pilot {
                pilot.playback_gesture=true;
                if comp.layers.iter().find(|l|l.id==pilot.id).is_some_and(playback_pilot_read_only){
                    self.status="Animated camera · playback navigation is preview only; pause to edit keys".into();
                }
            }
        }
        if before_nav != state.nav {
            // The render request precedes docked UI input in this frame.
            // Wake the renderer on the new pose immediately, not on a past
            // pose or only after the delayed wheel/gesture commit timer.
            ctx.request_repaint();
            if let Some(pilot) = &mut state.pilot {
                pilot.dirty = true;
                pilot.last_motion = Instant::now();
            }
        }
        if state.pilot.as_ref().is_some_and(|p| p.dirty) {
            if state.drag.is_none()
                && (was || gesture_started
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
        // A press without motion does not author anything or pin the camera
        // after release. Wheel/F navigation uses the existing idle commit.
        if self.authoring.views.editor.drag.is_none() {
            if let Some(pilot)=&mut self.authoring.views.editor.pilot {
                if !pilot.dirty {pilot.playback_gesture=false;}
            }
        }
        navigating
    }

    pub(super) fn cancel_camera_navigation(&mut self, exit_orbit:bool)->bool {
        let state=&mut self.authoring.views.editor;
        let active=state.drag.is_some() || state.pilot.as_ref().is_some_and(|p|p.dirty)
            || (exit_orbit && state.pilot_orbit && state.pilot.is_some());
        if !active {return false;}
        if let Some(pilot)=&mut state.pilot {pilot.revision=u64::MAX;pilot.playback_gesture=false;}
        state.drag=None;
        let previous_orbit=state.pilot_orbit;
        self.refresh_camera_pilot();
        self.authoring.views.editor.pilot_orbit=previous_orbit && !exit_orbit;
        true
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
                // Switching into the live Pilot view retires cache-fill
                // intent, but does not stop an already-running wall clock.
                self.cache_intent=preview::CacheIntent::Idle;
                // A user's explicit camera pilot is a Timeline composition
                // interaction. Auto Smart Viewer must not retain stale Node
                // Editor focus from earlier work; explicit Node mode remains.
                if self.ux.prefs.smart_viewer_mode==ux::SmartViewerMode::Auto{
                    self.ux.viewer_focus="Timeline".into();
                }
                self.authoring.views.full_view = Some(0);
                self.authoring.views.focus = 0;
                self.authoring.views.navigation[0] = Default::default();
                self.authoring.views.editor = State {
                    enabled: false,
                    nav,
                    pilot_orbit: true,
                    scope: Some((snap.session_id, snap.document.composition().id.clone())),
                    pilot: Some(Pilot {
                        id: id.into(),
                        session: snap.session_id,
                        revision: snap.revision,
                        frame: self.frame,
                        dirty: false,
                        playback_gesture: false,
                        last_motion: Instant::now(),
                    }),
                    ..Default::default()
                };
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn refresh_camera_pilot(&mut self) {
        let Some(pilot) = &self.authoring.views.editor.pilot else {
            return;
        };
        let session=self.session.session_id();let revision=self.session.revision();
        let layer=self.session.document().composition().layers.iter().find(|l|
            l.id==pilot.id&&l.camera.is_some()&&evaluate::layer_active(l,self.time()));
        if pilot.session!=session || layer.is_none() {
            self.authoring.views.editor.pilot = None;
            self.authoring.views.editor.pilot_orbit = false;
            self.authoring.views.editor.drag = None;
            return;
        }
        if pilot.revision==revision && pilot.frame!=self.frame {
            // A captured playback gesture keeps its initial pose and frame;
            // revision/ownership changes still cancel rather than overwrite.
            if pilot.playback_gesture || (self.playing&&self.authoring.views.editor.drag.is_some()) {
                self.authoring.views.editor.pilot.as_mut().unwrap().playback_gesture=true;
                return;
            }
            // A genuinely static camera's pose is unchanged by time. Avoid
            // expensive scene-bounds reframing on every playback frame.
            if self.playing && !pilot.dirty && layer.is_some_and(|l|!playback_pilot_read_only(l)) {
                self.authoring.views.editor.pilot.as_mut().unwrap().frame=self.frame;
                return;
            }
        }
        if pilot.revision != revision || pilot.frame != self.frame {
            let id = pilot.id.clone();
            // Resampling a piloted camera on a playhead change is not a new
            // user command to enter Pilot mode. Keep the transport running.
            let playing=self.playing;
            let orbit=self.authoring.views.editor.pilot_orbit;
            let automatic=self.authoring.views.editor.automatic;
            let full=self.authoring.views.full_view;
            let focus=self.authoring.views.focus;
            let navigation=std::mem::take(&mut self.authoring.views.navigation);
            self.start_camera_pilot(&id);
            self.playing=playing;
            self.authoring.views.editor.pilot_orbit=orbit;self.authoring.views.editor.automatic=automatic;
            self.authoring.views.full_view=full;
            self.authoring.views.focus=focus;
            self.authoring.views.navigation=navigation;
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
            || (pilot.frame != self.frame && !pilot.playback_gesture)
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
        let playing_gesture=pilot.playback_gesture;
        if playing_gesture && playback_pilot_read_only(layer) {
            // No implicit keyframes while playing. Restore the actual camera
            // at the current playhead, not the temporary navigated pose.
            let state=&mut self.authoring.views.editor;
            if let Some(p)=&mut state.pilot {p.revision=u64::MAX;p.dirty=false;p.playback_gesture=false;}
            self.refresh_camera_pilot();
            self.status="Animated camera preview ended · pause playback to edit camera keys".into();
            return;
        }
        let mut pose = self.authoring.views.editor.nav.pose();
        let time = evaluate::frame_time(snap.document.composition(),pilot.frame).unwrap();
        // A wrapped viewport yaw is visually equivalent, but writing 348°
        // in place of -12° would create a long unintended keyed turn.
        if let Ok(Some(old))=evaluate::object_transform(layer,time) {
            for (angle,previous) in pose.rotation.iter_mut().zip(old.rotation) {
                *angle=previous+(*angle-previous+180.).rem_euclid(360.)-180.;
            }
        }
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
        let was_playing=self.playing;
        let clock=(self.play_start,self.play_frame);
        self.apply(commands);
        if playing_gesture && was_playing {
            self.playing=true;
            self.play_start=clock.0;self.play_frame=clock.1;
        }
        if self.session.revision()==snap.revision {
            // If the transaction was rejected (or a no-op), never leave a
            // dirty work-copy displaying a camera pose that was not authored.
            if let Some(pilot)=&mut self.authoring.views.editor.pilot {pilot.revision=u64::MAX;pilot.playback_gesture=false;}
            self.refresh_camera_pilot();
            return;
        }
        if let Some(pilot) = &mut self.authoring.views.editor.pilot {
            pilot.dirty = false;
            pilot.playback_gesture=false;
            pilot.frame=self.frame;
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
        assert_ne!(first.doc.as_ref(), &before.document);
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
        // A parked exact proxy is complete; the adaptive scheduler must
        // not queue an identical render before its refinement interval.
        assert!(requests.try_recv().is_err());
        s.authoring.views.enabled = false;
        s.request_render(&ctx);
        let active = requests.try_recv().unwrap();
        assert_eq!(active.doc.as_ref(), &before.document);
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
    fn real_view(s:&mut Studio,ctx:&egui::Context,events:Vec<egui::Event>)->egui::FullOutput {
        let mut out=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,Vec2::new(820.,560.))),
            events,..Default::default()
        },|ui|{
            s.app_shortcuts(ctx);
            s.timeline_playback_shortcut(ctx);
            ui.horizontal(|ui|s.four_view_tools(ui));
            let doc=s.session.snapshot().document;
            s.four_views(ui,ctx,&doc);
        });
        out.textures_delta.clear();out
    }
    fn physical(pos:egui::Pos2,b:egui::PointerButton,pressed:bool,modifiers:egui::Modifiers)->egui::Event{
        egui::Event::PointerButton{pos,button:b,pressed,modifiers}
    }
    fn new_camera_and_explicit_pilot(s:&mut Studio){
        s.new_camera();let id=s.session.document().composition().layers.iter().find(|l|l.camera.is_some()&&evaluate::layer_active(l,s.time())).unwrap().id.clone();
        s.start_camera_pilot(&id);
    }
    #[test]
    fn single_camera_selector_explicit_native_activation_is_undoable(){
        let(tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(8);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.session=Session::new(editor::blank()).unwrap();s.new_camera();s.new_camera();
        let other=s.session.document().composition().layers.iter().find(|l|l.camera.is_some()&&!l.visible).unwrap().id.clone();
        let before=s.session.snapshot();let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,600.))),events,focused:true,..Default::default()},|ui|{ui.horizontal(|ui|s.editor_camera_tools(ui));});};
        let click=|s:&mut Studio,p:egui::Pos2|{draw(s,vec![egui::Event::PointerMoved(p),physical(p,egui::PointerButton::Primary,true,Default::default())]);draw(s,vec![physical(p,egui::PointerButton::Primary,false,Default::default())]);};
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let selector=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("camera-selector-test"))).unwrap();click(&mut s,selector.center());
        draw(&mut s,vec![]);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("camera-selector-option",other.clone())))).unwrap();click(&mut s,option.center());
        assert_eq!(s.session.revision(),before.revision+1);
        assert!(s.session.document().composition().layers.iter().any(|l|l.id==other&&l.visible));
        assert!(s.authoring.views.editor.pilot.is_none()&&!s.authoring.views.editor.enabled);
        let revision=s.session.revision();s.session.undo(revision).unwrap();assert_eq!(s.session.document(),&before.document);
    }
    #[test]
    fn automatic_authored_camera_navigation_keeps_plain_selection_and_authors_one_undo(){
        for four in [false,true]{
            let(tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(8);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let(doc,object,camera)=animated_active_camera_safety_fixture();
            s.session=Session::new(doc).unwrap();s.authoring.views.enabled=four;
            assert!(s.authoring.views.editor.pilot.is_none());assert_eq!(s.authoring.views.full_view,None);
            s.select_layer(&object);let before=s.session.snapshot();let ctx=egui::Context::default();
            let p=egui::pos2(150.,150.);let q=p+egui::vec2(35.,15.);
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{
                let mut busy=false;
                let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,420.))),events,focused:true,..Default::default()},|ui|{
                    let rect=ui.available_rect_before_wrap();ui.allocate_rect(rect,egui::Sense::hover());
                    busy=s.authored_camera_input(ui,rect);
                });busy
            };
            draw(&mut s,vec![]);draw(&mut s,vec![egui::Event::PointerMoved(p)]);
            assert!(!draw(&mut s,vec![physical(p,egui::PointerButton::Primary,true,Default::default())]));
            assert!(!draw(&mut s,vec![physical(p,egui::PointerButton::Primary,false,Default::default())]));
            assert!(s.authoring.views.editor.pilot.is_none());assert_eq!(s.session.revision(),before.revision);
            assert!(draw(&mut s,vec![physical(p,egui::PointerButton::Secondary,true,Default::default())]));
            assert!(s.authoring.views.editor.automatic&&!s.authoring.views.editor.pilot_orbit);
            assert!(draw(&mut s,vec![egui::Event::PointerMoved(q)]));
            draw(&mut s,vec![physical(q,egui::PointerButton::Secondary,false,Default::default())]);
            assert_eq!(s.session.revision(),before.revision+1);assert_eq!(s.authoring.views.full_view,None);
            assert!(s.selected_ids().contains(&object));assert!(s.authoring.views.editor.pilot.is_none());
            let after=s.session.document();
            for old in before.document.composition().layers.iter().filter(|l|l.id!=camera){
                assert_eq!(after.composition().layers.iter().find(|l|l.id==old.id).unwrap(),old,"camera gesture changed unrelated layer {}",old.id);
            }
            let old=before.document.composition().layers.iter().find(|l|l.id==camera).unwrap();
            let moved=after.composition().layers.iter().find(|l|l.id==camera).unwrap();
            assert_ne!(moved,old);assert_eq!(aetherflow_headless::scene_render_settings::active_camera(after,s.time()).unwrap().id,camera);
            let future=evaluate::frame_time(after.composition(),9).unwrap();
            for track in &old.tracks {
                let new=moved.tracks.iter().find(|t|t.property==track.property).unwrap();
                assert_eq!(track.keys.iter().find(|k|k.time==future),new.keys.iter().find(|k|k.time==future),"current-frame gesture changed future key");
            }
            let revision=s.session.revision();s.session.undo(revision).unwrap();assert_eq!(s.session.document(),&before.document);
        }
    }
    fn pilot_scene()->(Studio,String) {
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.session=aetherflow_headless::session::Session::new(doc).unwrap();
        s.authoring.views.enabled=true;new_camera_and_explicit_pilot(&mut s);
        (s,id)
    }
    #[test]
    fn space_drag_in_piloted_camera_view_pans_display_without_authoring(){
        let (mut s,object)=pilot_scene();
        let ctx=egui::Context::default();
        s.authoring.views.editor.pilot_orbit=true;
        s.select_layer(&object);
        s.ux.selected_panel="Composition".into();
        let _=real_view(&mut s,&ctx,vec![]);
        let before=s.session.snapshot();
        assert!(s.session.saved(&before));
        let nav=s.editor_view().unwrap();
        let p=s.authoring.views.navigation[0].viewport.unwrap().0.center();
        let q=p+egui::vec2(38.,22.);
        let space=|pressed|egui::Event::Key{key:egui::Key::Space,physical_key:Some(egui::Key::Space),pressed,repeat:false,modifiers:egui::Modifiers::NONE};
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(p),space(true),physical(p,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        assert!(s.authoring.views.editor.drag.is_none());
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(q)]);
        let _=real_view(&mut s,&ctx,vec![physical(q,egui::PointerButton::Primary,false,egui::Modifiers::NONE),space(false)]);
        assert_eq!(s.authoring.views.navigation[0].pan,egui::vec2(38.,22.));
        assert_eq!(s.editor_view().unwrap(),nav);
        assert!(s.session.current(&before)&&!s.session.dirty());
        assert_eq!(s.selected,object);
        assert!(s.authoring.views.editor.drag.is_none()&&!s.playing);
    }
    #[test]
    fn pilot_orbit_real_viewport_primary_secondary_alt_and_release_only() {
        for (button,mods,explicit) in [
            (egui::PointerButton::Primary,egui::Modifiers::NONE,true),
            (egui::PointerButton::Secondary,egui::Modifiers::NONE,false),
            (egui::PointerButton::Primary,egui::Modifiers::ALT,false)
        ] {
            let (mut s,object)=pilot_scene();let ctx=egui::Context::default();
            s.authoring.views.editor.pilot_orbit=explicit;
            s.select_layer(&object);
            let _=real_view(&mut s,&ctx,vec![]);
            let before=s.session.snapshot();let nav=s.editor_view().unwrap();
            let a=egui::pos2(290.,220.);
            if explicit {
                let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,button,true,mods),physical(a,button,false,mods)]);
                assert_eq!(s.editor_view().unwrap(),nav);
                assert_eq!(s.session.revision(),before.revision);
            }
let b=a+egui::vec2(44.,32.);let z=b+egui::vec2(12.,7.);
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,button,true,mods)]);
            assert!(s.authoring.views.editor.drag.is_some(),"real viewport did not capture {button:?} {mods:?}");
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(b)]);
            let mid=s.editor_view().unwrap();
            assert_ne!(mid.yaw,nav.yaw);assert_ne!(mid.pitch,nav.pitch);
            assert_eq!(mid.distance,nav.distance);assert_eq!(mid.target,nav.target);
            assert_eq!(s.session.snapshot().document,before.document);
            // An unrelated release must not end the captured gesture.
            let other=if button==egui::PointerButton::Primary {egui::PointerButton::Secondary}else{egui::PointerButton::Primary};
            let _=real_view(&mut s,&ctx,vec![physical(b,other,false,egui::Modifiers::NONE)]);
            assert!(s.authoring.views.editor.drag.is_some());
            // The last position can be supplied only on release by a coalescing backend.
            let _=real_view(&mut s,&ctx,vec![physical(z,button,false,mods)]);
            let view=s.editor_view().unwrap();
            assert!((view.yaw-mid.yaw+3.6).abs()<1e-6 || (view.yaw-mid.yaw+3.6-360.).abs()<1e-6);
            assert!((view.pitch-mid.pitch-2.1).abs()<1e-6);
            assert_eq!(s.session.revision(),before.revision+1);
            assert_eq!(s.selected,object);
            assert!(!s.playing);assert!(s.authoring.views.editor.drag.is_none());
            let authored=s.session.snapshot().document;
            let camera=authored.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap();
            let pose=camera.object_transform.as_ref().unwrap();
            assert!(pose.rotation[1].abs()<90.,"do not author 300-degree yaw jumps");
            assert_eq!(aetherflow_headless::document::Document::parse(&authored.serialize().unwrap()).unwrap(),authored);
            s.history(false);assert_eq!(s.session.snapshot().document,before.document);
            s.history(true);assert_eq!(s.session.snapshot().document,authored);
        }
    }
    #[test]
    fn pilot_camera_static_and_animated_pointer_playback_keep_clock_and_authoring_boundary() {
        for animated in [false,true] {
            let (mut s,_)=pilot_scene();let ctx=egui::Context::default();
            let id=s.authoring.views.editor.pilot.as_ref().unwrap().id.clone();
            if animated {
                for frame in [0,9] {
                    let layer=s.session.document().composition().layers.iter().find(|l|l.id==id).unwrap().clone();
                    let time=evaluate::frame_time(s.session.document().composition(),frame).unwrap();
                    let x=layer.object_transform.as_ref().unwrap().position[0]+frame as f64;
                    s.apply(vec![editor::property(&layer,"objectPositionX",serde_json::json!(x),time,true)]);
                }
            }
            let _=real_view(&mut s,&ctx,vec![]);
            let before=s.session.snapshot();let original=s.editor_view().unwrap();
            s.toggle_cache_then_play();assert!(s.playing);
            let clock=(s.play_start,s.play_frame);
            let p=egui::pos2(290.,220.);let q=p+egui::vec2(42.,27.);let z=q+egui::vec2(13.,4.);
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(p),physical(p,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
            assert!(s.playing&&s.authoring.views.editor.drag.is_some());
            s.frame=3;let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(q)]);
            assert!(s.playing&&s.authoring.views.editor.drag.is_some());assert_ne!(s.editor_view().unwrap(),original);
            assert_eq!(s.session.snapshot().document,before.document);
            s.frame=6;let _=real_view(&mut s,&ctx,vec![physical(z,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
            assert!(s.playing);assert_eq!((s.play_start,s.play_frame),clock);assert_eq!(s.frame,6);
            assert!(s.authoring.views.editor.drag.is_none());
            if animated {
                assert_eq!(s.session.snapshot().document,before.document);assert_eq!(s.session.revision(),before.revision);
                assert!(s.status.contains("preview ended"));
                let layer=s.session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
                let expected=Navigation::from_camera(s.session.document(),layer,s.time()).unwrap();assert_eq!(s.editor_view().unwrap(),expected);
            } else {
                assert_eq!(s.session.revision(),before.revision+1);
                let layer=s.session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
                assert!(layer.tracks.is_empty());assert_ne!(s.session.snapshot().document,before.document);
                s.history(false);assert_eq!(s.session.snapshot().document,before.document);
            }
        }
    }
    #[test]
    fn animated_pilot_worker_uses_current_playback_frame_before_docked_ui() {
        let (tx,requests)=mpsc::sync_channel(8);let (_,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.session=Session::new(doc).unwrap();s.authoring.views.enabled=true;s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;new_camera_and_explicit_pilot(&mut s);
        let id=s.authoring.views.editor.pilot.as_ref().unwrap().id.clone();
        for frame in [0,9] {
            let l=s.session.document().composition().layers.iter().find(|l|l.id==id).unwrap().clone();
            let t=evaluate::frame_time(s.session.document().composition(),frame).unwrap();
            s.apply(vec![editor::property(&l,"objectPositionX",serde_json::json!(l.object_transform.as_ref().unwrap().position[0]+frame as f64*10.),t,true)]);
        }
        s.refresh_camera_pilot();s.toggle_cache_then_play();s.frame=6;
        // Native update calls request_render before the docked viewer itself.
        s.request_render(&ctx);let r=requests.try_recv().unwrap();assert_eq!(r.frame,6);
        let l=s.session.document().composition().layers.iter().find(|l|l.id==id).unwrap();
        let expected=Navigation::from_camera(s.session.document(),l,s.time()).unwrap();
        assert_eq!(r.view,Some(expected));assert!(s.playing);
    }
    #[test]
    fn pilot_playback_one_pending_worker_coalesces_pose_and_later_frame() {
        let (tx,requests)=mpsc::sync_channel(8);let (results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.session=Session::new(doc).unwrap();s.authoring.views.enabled=true;s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;new_camera_and_explicit_pilot(&mut s);
        let _=real_view(&mut s,&ctx,vec![]);s.toggle_cache_then_play();
        let a=egui::pos2(290.,220.);let b=a+egui::vec2(18.,10.);let c=b+egui::vec2(13.,7.);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE),egui::Event::PointerMoved(b)]);
        s.frame=1;s.request_render(&ctx);let first=requests.try_recv().unwrap();assert_eq!(first.frame,1);
        s.frame=4;let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(c)]);s.request_render(&ctx);
        assert!(requests.try_recv().is_err());assert!(s.render_epochs.is_work_current(first.ticket));
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"playing pilot test".into())};
        results.send(ready(&first)).unwrap();s.request_render(&ctx);let latest=requests.try_recv().unwrap();assert_eq!(latest.frame,4);assert_ne!(latest.view,first.view);
        results.send(ready(&latest)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,latest.view);assert_eq!(s.shown.map(|k|k.2),Some(4));
        results.send(ready(&first)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,latest.view);assert_eq!(s.shown.map(|k|k.2),Some(4));
        s.frame=7;let _=real_view(&mut s,&ctx,vec![physical(c,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);assert!(s.playing);
        s.request_render(&ctx);let committed=requests.try_recv().unwrap();assert_eq!(committed.frame,7);assert_ne!(committed.revision,latest.revision);
    }
    #[test]
    fn actual_editor_perspective_playing_right_drag_coalesces_frame_and_pose_without_camera_edits() {
        for (hz,worker_ms) in [(60u64,21u64),(120,90)] {
            let (tx,requests)=mpsc::sync_channel(8);let (results,rx)=mpsc::sync_channel(8);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
            let (mut doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
            editor::feature(&mut doc,"render-engine-properties.v1");editor::feature(&mut doc,"scene-antialias.v1");editor::feature(&mut doc,"scene-quality.v1");
            doc.composition_mut().scene_samples=16;doc.composition_mut().render_engine.preview.scene_reflections=true;doc.composition_mut().render_engine.preview.reflection_samples=32;
            s.session=Session::new(doc.clone()).unwrap();s.authoring.views.enabled=true;
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.ux.prefs.preview_divisor=1;
            let _=real_view(&mut s,&ctx,vec![]);
            s.authoring.views.editor.enabled=true;s.authoring.views.full_view=Some(0);s.authoring.views.focus=0;
            s.authoring.views.editor.nav=Navigation::frame(&doc,s.time(),None);
            let _=real_view(&mut s,&ctx,vec![]);
            assert!(s.editor_view().is_some_and(|nav|nav.pilot_camera.is_none()));
            let before=s.session.snapshot();
            let selection=s.selected.clone();
            s.toggle_cache_then_play();assert!(s.playing);
            let clock=(s.play_start,s.play_frame);
            let fps=doc.composition().fps.seconds();
            let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::from_gray(r.frame as u8)]),"editor playing pointer".into())};
            let mut point=egui::pos2(290.,220.);
            let button=egui::PointerButton::Secondary;
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point),physical(point,button,true,egui::Modifiers::NONE)]);
            assert!(s.authoring.views.editor.drag.is_some());
            let mut pending:Option<(RenderRequest,u64)>=None;
            let mut sample=0u64;let mut completions=0u64;
            let mut last_pose=None;let mut displayed_frames=std::collections::BTreeSet::new();
            let mut duplicate=None;
            // Same Timeline playback clock arithmetic as production; explicit
            // virtual time keeps the worker lag deterministic without GPU.
            for now in 0..800u64 {
                let frame=clock.1+(now as f64*fps/1000.) as i64;
                let mut event=s.frame!=frame;s.frame=frame;
                if now*hz>=sample*1000 {
                    sample+=1;point+=egui::vec2(0.7,0.3);
                    let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point)]);
                    event=true;
                }
                if pending.as_ref().is_some_and(|(_,at)|now>=*at){
                    let (r,_)=pending.take().unwrap();
                    assert!(s.render_epochs.is_work_current(r.ticket),"advancing clock and pointer must not cancel active proxy");
                    let pose=r.view.clone();let frame=r.frame;
                    results.send(ready(&r)).unwrap();
                    if duplicate.is_none()&&completions==0 {duplicate=Some(ready(&r));}
                    s.request_render(&ctx);
                    assert_eq!(s.shown_editor,pose);assert_eq!(s.shown.map(|k|k.2),Some(frame));
                    assert_ne!(last_pose,pose);last_pose=pose;
                    displayed_frames.insert(frame);completions+=1;event=false;
                }
                if event{s.request_render(&ctx);}
                if let Ok(r)=requests.try_recv(){
                    assert!(pending.is_none(),"only one live Editor Perspective motion render");
                    assert_eq!(r.frame,s.frame);assert_eq!(r.view,s.editor_view());assert_eq!(r.divisor,4);
                    assert_eq!(r.doc.composition().scene_samples,1);
                    assert_eq!(r.doc.composition().render_engine.preview.reflection_samples,4);
                    pending=Some((r,now+worker_ms));
                }
                assert!(requests.try_recv().is_err());
                if completions==2 {if let Some(old)=duplicate.take(){
                    let shown=(s.shown,s.shown_editor.clone());
                    results.send(old).unwrap();s.request_render(&ctx);
                    assert_eq!((s.shown,s.shown_editor.clone()),shown);
                }}
                assert!(s.playing);assert_eq!((s.play_start,s.play_frame),clock);
            }
            assert!(completions>=800/worker_ms-2,"coalesced completed poses {completions}");
            assert!(displayed_frames.len()>3,"displayed time must advance as well as orbit");
            let old=pending.take().expect("pending motion at release").0;
            point+=egui::vec2(2.,1.);
            let _=real_view(&mut s,&ctx,vec![physical(point,button,false,egui::Modifiers::NONE)]);
            assert!(s.playing);assert_eq!((s.play_start,s.play_frame),clock);
            assert!(s.authoring.views.editor.drag.is_none());
            s.request_render(&ctx);
            let exact=requests.try_recv().expect("retire gesture and request newest time/pose");
            assert!(!s.render_epochs.is_scope_current(old.ticket));
            assert_eq!(exact.frame,s.frame);assert_eq!(exact.view,s.editor_view());
            let shown=(s.shown,s.shown_editor.clone());
            results.send(ready(&old)).unwrap();s.request_render(&ctx);assert_eq!((s.shown,s.shown_editor.clone()),shown);
            results.send(ready(&exact)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,exact.view);assert_eq!(s.shown.map(|k|k.2),Some(exact.frame));
            s.toggle_cache_then_play();assert!(!s.playing);s.request_render(&ctx);
            // A stopped realtime lane may retain the identical current proxy
            // or ask for it again; either must settle exactly at parked Full.
            if let Ok(r)=requests.try_recv(){assert_eq!(r.view,s.editor_view());assert_eq!(r.frame,s.frame);results.send(ready(&r)).unwrap();s.request_render(&ctx);}
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);assert_eq!(half.frame,s.frame);
            results.send(ready(&half)).unwrap();s.request_render(&ctx);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);assert_eq!(full.view,s.editor_view());
            assert_eq!(full.doc.composition().scene_samples,16);assert_eq!(full.doc.composition().render_engine.preview.reflection_samples,32);
            assert_eq!(full.doc.composition().render_engine.final_render,doc.composition().render_engine.final_render);
            results.send(ready(&full)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,full.view);assert_eq!(s.shown.map(|k|k.2),Some(full.frame));assert!(s.adaptive_viewport.presented);
            assert_eq!(s.session.snapshot().document,before.document);assert_eq!(s.session.revision(),before.revision);assert_eq!(s.selected,selection);
            assert_eq!(s.preview_cache.frame_count(),0);assert_eq!(s.preview_cache.adaptive_frame_count(),0);
            eprintln!("Editor Perspective right-drag + virtual clock {hz}Hz/{worker_ms}ms: {completions} distinct completed poses, {} displayed frame times; exact parked Full and no authored camera edit.",displayed_frames.len());
        }
    }
    #[test]
    fn pilot_orbit_real_viewport_toolbar_select_and_escape_cancel() {
        let (mut s,object)=pilot_scene();let ctx=egui::Context::default();
        let a=egui::pos2(290.,220.);let z=a+egui::vec2(45.,25.);
        s.select_layer(&object);
        let _=real_view(&mut s,&ctx,vec![]);
        let before=s.session.snapshot();
        // Actual unmodified press and release in one frame (coalesced drag).
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE),physical(z,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert_eq!(s.session.revision(),before.revision+1);
        s.history(false);
        let _=real_view(&mut s,&ctx,vec![]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(z)]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:Some(egui::Key::Escape),pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}]);
        assert_eq!(s.session.snapshot().document,before.document);
        assert_eq!(s.selected,object);
        assert!(!s.authoring.views.editor.pilot_orbit);
        assert!(s.authoring.views.editor.pilot.is_some());
        let _=real_view(&mut s,&ctx,vec![physical(z,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        assert!(s.authoring.views.editor.drag.is_none(),"Select mode preserves primary object selection");
        let _=real_view(&mut s,&ctx,vec![physical(a,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        // The visible toolbar control can re-enter primary orbit without Alt.
        let view=real_view(&mut s,&ctx,vec![]);
        fn find(shape:&egui::Shape)->Option<egui::Pos2>{match shape {
            egui::Shape::Text(t) if t.galley.text()=="Orbit"=>Some(t.pos+t.galley.size()*0.5),
            egui::Shape::Vec(items)=>items.iter().find_map(find),_=>None}}
        let orbit=view.shapes.iter().find_map(|shape|find(&shape.shape)).expect("Orbit toolbar button");
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(orbit),physical(orbit,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        let _=real_view(&mut s,&ctx,vec![physical(orbit,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert!(s.authoring.views.editor.pilot_orbit);
    }

    #[test]
    fn pilot_orbit_pointer_auto_proxy_stale_and_parked_refinement() {
        let (tx,requests)=mpsc::sync_channel(12);let (results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.session=aetherflow_headless::session::Session::new(doc).unwrap();
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=true;new_camera_and_explicit_pilot(&mut s);
        let ctx=egui::Context::default();
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"orbit scheduling fixture".into())};
        let a=egui::pos2(290.,220.);let b=a+egui::vec2(18.,10.);let c=b+egui::vec2(12.,7.);
        let _=real_view(&mut s,&ctx,vec![]);
        s.toggle_cache_then_play();assert!(s.playing);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        assert!(s.playing);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(b)]);
        s.request_render(&ctx);let first=requests.try_recv().unwrap();assert_eq!(first.divisor,4);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(c)]);
        s.request_render(&ctx);
        assert!(requests.try_recv().is_err(),"continuous input must not replace the active render");
        assert!(s.render_epochs.is_work_current(first.ticket));
        results.send(ready(&first)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown_editor,first.view,"the real completed intermediate pose is displayed");
        let current=requests.try_recv().unwrap();assert_eq!(current.divisor,4);
        assert_ne!(first.view,current.view);
        assert!(current.ticket.foreground_epoch>first.ticket.foreground_epoch);
        results.send(ready(&current)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown_editor,current.view);
        let _=real_view(&mut s,&ctx,vec![physical(c,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert!(s.playing);s.toggle_cache_then_play();assert!(!s.playing);
        s.request_render(&ctx);
        let committed=requests.try_recv().unwrap();assert_eq!(committed.divisor,4);
        assert_ne!(current.revision,committed.revision);
        results.send(ready(&committed)).unwrap();s.request_render(&ctx);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
        results.send(ready(&half)).unwrap();s.request_render(&ctx);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
        // Resume motion before full result completes: the old pose/quality cannot publish.
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(b)]);
        s.request_render(&ctx);let next=requests.try_recv().unwrap();assert_eq!(next.divisor,4);
        results.send(ready(&full)).unwrap();s.request_render(&ctx);assert_ne!(s.shown_editor,next.view);
        results.send(ready(&next)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,next.view);
        let _=real_view(&mut s,&ctx,vec![physical(b,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert!(!s.playing);
    }
    #[test]
    fn layout_motion_lod_pilot_orbit_work_copy_and_parked_original() {
        let (tx,requests)=mpsc::sync_channel(12);let (results,rx)=mpsc::sync_channel(12);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        s.session=aetherflow_headless::session::Session::new(doc).unwrap();
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=true;new_camera_and_explicit_pilot(&mut s);
        s.set_viewport_layout(true);s.viewport_layout_lod=true;
        let ctx=egui::Context::default();
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"orbit scheduling fixture".into())};
        let a=egui::pos2(290.,220.);let b=a+egui::vec2(18.,10.);let c=b+egui::vec2(12.,7.);
        let _=real_view(&mut s,&ctx,vec![]);
        s.toggle_cache_then_play();assert!(s.playing);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        assert!(s.playing);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(b)]);
        s.request_render(&ctx);let first=requests.try_recv().unwrap();assert_eq!(first.divisor,2);assert!(first.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(c)]);
        s.request_render(&ctx);
        assert!(requests.try_recv().is_err(),"continuous input must not replace the active render");
        assert!(s.render_epochs.is_work_current(first.ticket));
        results.send(ready(&first)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown_editor,first.view,"the real completed intermediate pose is displayed");
        let current=requests.try_recv().unwrap();assert_eq!(current.divisor,2);assert!(current.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        assert_ne!(first.view,current.view);
        assert!(current.ticket.foreground_epoch>first.ticket.foreground_epoch);
        results.send(ready(&current)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown_editor,current.view);
        let _=real_view(&mut s,&ctx,vec![physical(c,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert!(s.playing);s.toggle_cache_then_play();assert!(!s.playing);
        s.request_render(&ctx);
        let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);assert!(!full.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        assert_ne!(current.revision,full.revision);assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
        // The selected resolution is requested immediately. Resume motion
        // before it completes; that older exact pose/quality cannot publish.
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(a),physical(a,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
        let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(b)]);
        s.request_render(&ctx);let next=requests.try_recv().unwrap();assert_eq!(next.divisor,2);assert!(next.doc.extensions.contains_key("org.aetherflow.layout-motion-lod"));
        results.send(ready(&full)).unwrap();s.request_render(&ctx);assert_ne!(s.shown_editor,next.view);
        results.send(ready(&next)).unwrap();s.request_render(&ctx);assert_eq!(s.shown_editor,next.view);
        let _=real_view(&mut s,&ctx,vec![physical(b,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
        assert!(!s.playing);
    }
    #[test]
    fn pilot_orbit_continuous_pointer_samples_do_not_starve_preview_worker() {
        // Deterministic virtual worker timing, actual egui viewport pointer
        // events and Studio request/result admission. This is not a GPU
        // benchmark or OS pointer-to-screen latency measurement.
        for (pointer_hz, worker_ms) in [(60u64,21u64),(120,21),(120,90)] {
            let (tx,requests)=mpsc::sync_channel(2);
            let (results,rx)=mpsc::sync_channel(2);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let (doc,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
            s.session=Session::new(doc).unwrap();
            s.ux.prefs.preview_divisor=1;
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
            s.authoring.views.enabled=true;new_camera_and_explicit_pilot(&mut s);
            let ctx=egui::Context::default();
            let _=real_view(&mut s,&ctx,vec![]);
            let before=s.session.snapshot();
            let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"motion timing fixture".into())};
            let mut point=egui::pos2(290.,220.);
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point),
                physical(point,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
            assert!(s.authoring.views.editor.drag.is_some());
            let mut worker:Option<(RenderRequest,u64)>=None;
            let mut sample_i=0u64;
            let mut completions=0u64;
            let mut intermediate=0u64;
            let mut last_generation=0u64;
            let mut last_pose=None;
            let mut last_completion=None;
            let mut max_commit_gap=0u64;
            let mut duplicate:Option<RenderResult>=None;
            // Every virtual millisecond, inject pointer samples at the
            // selected rate or an actual worker completion. The old
            // implementation invalidated the active ticket at each move,
            // making even a 21ms worker starve at 60Hz input.
            for now in 0..800u64 {
                let mut event=false;
                if now*pointer_hz>=sample_i*1000 {
                    sample_i+=1;
                    point+=egui::vec2(0.7,0.2);
                    let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point)]);
                    event=true;
                }
                if worker.as_ref().is_some_and(|(_,due)|now>=*due) {
                    let (r,due)=worker.take().unwrap();
                    assert_eq!(due,now);
                    assert!(s.render_epochs.is_work_current(r.ticket),"motion must not cancel the admitted worker");
                    let expected=r.view.clone();
                    let epoch=r.ticket.foreground_epoch;
                    assert!(epoch>last_generation,"completed camera poses must be monotonic request generations");
                    last_generation=epoch;
                    results.send(ready(&r)).unwrap();
                    if completions==0 {duplicate=Some(ready(&r));}
                    s.request_render(&ctx);
                    assert_eq!(s.shown_editor,expected,"present the exact pose that actually completed");
                    assert_eq!(s.shown.map(|x|x.2),Some(0));
                    if s.shown_editor!=s.editor_view(){intermediate+=1;}
                    assert_ne!(last_pose,expected,"worker should advance through sampled positions while input continues");
                    last_pose=expected;
                    completions+=1;
                    if let Some(t)=last_completion {max_commit_gap=max_commit_gap.max(now-t);}
                    last_completion=Some(now);
                    event=false; // request_render already driven by result
                }
                if event{s.request_render(&ctx);}
                if let Ok(r)=requests.try_recv(){
                    assert!(worker.is_none(),"only one in-flight request; no queue of stale camera poses");
                    assert_eq!(r.divisor,4);assert_eq!(r.revision,before.revision);
                    assert_eq!(r.view,s.editor_view(),"the next admitted work is the newest available pose");
                    worker=Some((r,now+worker_ms));
                }
                assert!(requests.try_recv().is_err());
                if completions==2 {
                    if let Some(old)=duplicate.take(){
                        let shown=s.shown_editor.clone();
                        let stale=s.stale_count;
                        results.send(old).unwrap();s.request_render(&ctx);
                        assert!(s.stale_count>stale);
                        assert_eq!(s.shown_editor,shown,"duplicate older generation must not overwrite");
                    }
                }
            }
            assert_eq!(s.session.revision(),before.revision,"camera motion preview must not author intermediate keys");
            assert!(completions>=800/worker_ms-2,"{pointer_hz}Hz/{worker_ms}ms: {completions} commits");
            assert!(intermediate>0);
            assert!(max_commit_gap<=worker_ms+1);
            assert_eq!(s.preview_cache.frame_count(),0);
            assert_eq!(s.preview_cache.adaptive_frame_count(),0);
            // Release even with a worker still in flight. The final pointer
            // event contributes its position, commits exactly one Undoable
            // revision, and forces a new exact pose request before refinement.
            let old=worker.take().expect("one unfinished request at release").0;
            point+=egui::vec2(1.,0.5);
            let _=real_view(&mut s,&ctx,vec![physical(point,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
            assert!(s.authoring.views.editor.drag.is_none());
            assert_eq!(s.session.revision(),before.revision+1);
            s.request_render(&ctx);
            let exact=requests.try_recv().expect("release must request exact newest pose");
            assert_eq!(exact.view,s.editor_view());assert_eq!(exact.revision,s.session.revision());
            assert!(!s.render_epochs.is_scope_current(old.ticket));
            let shown=s.shown_editor.clone();
            results.send(ready(&old)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,shown);
            results.send(ready(&exact)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,exact.view);
            assert!(s.adaptive_viewport.presented);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
            results.send(ready(&half)).unwrap();s.request_render(&ctx);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
            results.send(ready(&full)).unwrap();s.request_render(&ctx);
            results.send(ready(&old)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown_editor,full.view);assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Authored);
            assert!(requests.try_recv().is_err());
            s.session.undo(s.session.revision()).unwrap();
            assert_eq!(s.session.snapshot().document,before.document);
            eprintln!("Camera pointer {}Hz / virtual worker {}ms: {} texture selections, {} intermediate, max virtual commit gap {}ms; strict release/refine.",pointer_hz,worker_ms,completions,intermediate,max_commit_gap);
        }
    }

    #[test]
    #[ignore="requires native GPU; actual worker + egui native texture commit during timed viewport pointer events"]
    fn native_pilot_orbit_continuous_motion_presents_gpu_frames() {
        use aetherflow_headless::{gpu_context,gpu_backend};
        use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();
        let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{
            backends,..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));
        let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;
        let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let state=eframe::egui_wgpu::RenderState{
            instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),
            queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),
            renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),
            surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
        };
        let ctx=egui::Context::default();
        let capture=Arc::new(profiler::Capture::default());
        let (tx,rx,epochs)=worker_with_profiler(ctx.clone(),capture.clone());
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.render_epochs=epochs;s.profiler.capture=capture;s.gpu_render_state=Some(state);
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        let fixture=std::env::var_os("AF_CAMERA_MOTION_DENSE_FIXTURE");
        let closed_fixture=std::env::var_os("AF_CLOSED_RELIEF_FIXTURE");
        let doc=if let Some(path)=closed_fixture.as_ref(){
            storage::open(std::path::Path::new(path)).unwrap()
        }else if let Some(path)=fixture.as_ref(){
            let mut d=storage::open(std::path::Path::new(path)).unwrap();
            if let Some(id)=d.compositions.iter().find(|c|c.name.starts_with("01 ")).map(|c|c.id.clone()){
                d.active_composition=Some(id);
            }
            d
        }else{
            let (d,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();d
        };
        s.session=Session::new(doc).unwrap();s.authoring.views.enabled=true;
        if std::env::var_os("AF_LAYOUT_UI_MOTION").is_some(){s.set_viewport_layout(true);assert!(s.viewport_layout_for_document(s.session.document()));}
        let lod=std::env::var_os("AF_LAYOUT_UI_LOD").is_some();
        if lod{assert!(s.viewport_layout);s.viewport_layout_lod=true;}
        let existing_camera=s.session.document().composition().layers.iter().find(|l|l.camera.is_some()).map(|l|l.id.clone());
        if let Some(id)=existing_camera{s.start_camera_pilot(&id);}else{new_camera_and_explicit_pilot(&mut s);}
        let _=real_view(&mut s,&ctx,vec![]);
        let mut receipts=Vec::new();
        let simultaneous=std::env::var_os("AF_CAMERA_MOTION_PLAYBACK").is_some();
        for pointer_hz in [60u64,120] {
            let before=s.session.snapshot();
            if simultaneous {s.frame=0;s.toggle_cache_then_play();assert!(s.playing);}
            let clock=(s.play_start,s.play_frame);
            let mut point=egui::pos2(290.,220.);
            s.profiler.start();
            let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point),
                physical(point,egui::PointerButton::Primary,true,egui::Modifiers::NONE)]);
            assert!(s.authoring.views.editor.drag.is_some());
            let ui_capture=aetherflow_headless::profile_capture::begin();
            let start=Instant::now();let interval=Duration::from_secs_f64(1./pointer_hz as f64);
            let gesture_duration=Duration::from_millis(if fixture.is_some(){2200}else{1400});
            let mut input_count=0u64;
            while start.elapsed()<gesture_duration {
                if simultaneous {
                    let fps=s.session.document().composition().fps.seconds();
                    s.frame=(start.elapsed().as_secs_f64()*fps)as i64;
                }
                point+=egui::vec2(0.6,0.15);
                let _=real_view(&mut s,&ctx,vec![egui::Event::PointerMoved(point)]);
                s.request_render(&ctx);
                input_count+=1;
                let next=start+interval.mul_f64(input_count as f64);
                if let Some(delay)=next.checked_duration_since(Instant::now()){
                    std::thread::sleep(delay);
                }
            }
            let actual_elapsed=start.elapsed().as_secs_f64()*1000.;
            let ui_stages=ui_capture.finish_report();
            assert!(!ui_stages.stages.iter().any(|stage|stage.label=="Studio / camera guide document prepare"),
                "never clone/validate another scene for camera guide paint during an admitted camera drag");
            assert!(ui_stages.counters.iter().any(|counter|counter.label=="Studio / camera hold guide evaluations skipped"&&counter.sum>0),
                "actual camera motion must exercise held native image paint without stale guides");
            if closed_fixture.is_some(){
                let n=s.profiler.capture.closed_motion_faces_for_test();
                assert!(n>0,"actual pilot camera drag did not render closed-relief proxy geometry");
            }
            if lod{
                assert!(s.profiler.capture.lod_faces_for_test()>0,"eligible camera-motion worker must submit real reduced native faces");
                assert!(s.profiler.capture.lod_mixed_distance_for_test(),"one native frame must preserve near original source alongside far reduced source");
            }
            let snapshot=s.profiler.camera_motion_snapshot();
            let samples=snapshot.iter().filter(|sample|sample.revision==before.revision).collect::<Vec<_>>();
            assert!(samples.len()>=3,"{pointer_hz} target Hz: only {} actual GPU commits during pointer movement",samples.len());
            assert!(samples.windows(2).all(|w|w[0].scope_epoch==w[1].scope_epoch&&w[0].request_generation<w[1].request_generation));
            let expected_divisor=preview::AdaptiveStage::Proxy.viewport_divisor(
                s.ux.prefs.preview_divisor,s.viewport_layout_for_document(s.session.document()));
            assert!(samples.iter().all(|sample|sample.revision==before.revision&&sample.divisor==expected_divisor));
            assert!(samples.iter().any(|sample|!sample.exact_latest_pose),"timed input must exercise intermediate native poses");
            if simultaneous {
                assert!(s.playing && s.frame>0);assert_eq!((s.play_start,s.play_frame),clock);
                assert!(samples.windows(2).any(|w|w[0].frame!=w[1].frame),"actual successful native texture presentations must cross playback frames");
            }
            assert_eq!(s.session.revision(),before.revision);
            let mut request_ms=samples.iter().map(|sample|sample.request_to_texture_commit_ms).collect::<Vec<_>>();
            request_ms.sort_by(f64::total_cmp);
            let gaps=samples.windows(2).map(|w|w[1].capture_elapsed_ms-w[0].capture_elapsed_ms).collect::<Vec<_>>();
            let n=request_ms.len();
            let p50=(request_ms[(n-1)/2]+request_ms[n/2])*0.5;
            let p95=request_ms[(n*95).div_ceil(100)-1];
            receipts.push(serde_json::json!({"target_input_hz":pointer_hz,"pointer_samples":input_count,
                "actual_input_hz":input_count as f64*1000./actual_elapsed,"drag_wall_ms":actual_elapsed,
                "actual_gpu_texture_commits":samples.len(),"intermediate_pose_commits":samples.iter().filter(|sample|!sample.exact_latest_pose).count(),
                "request_to_texture_commit_ms":{"p50":p50,"p95":p95,"sorted_samples":request_ms},
                "commit_interval_ms":gaps,"motion_generations":samples,"studio_cpu_stages":ui_stages}));
            // Release is authored once. Wait on the actual renderer until
            // exact newest authored pose reaches Full, then ensure no motion
            // results were admitted after release's scope boundary.
            let _=real_view(&mut s,&ctx,vec![physical(point,egui::PointerButton::Primary,false,egui::Modifiers::NONE)]);
            assert_eq!(s.session.revision(),before.revision+1);
            assert!(s.authoring.views.editor.drag.is_none());
            if simultaneous {assert!(s.playing);assert_eq!((s.play_start,s.play_frame),clock);s.toggle_cache_then_play();assert!(!s.playing);}
            let release=Instant::now();
            loop{
                s.request_render(&ctx);
                if s.adaptive_viewport.stage==preview::AdaptiveStage::Authored && s.adaptive_viewport.presented
                    && s.shown_editor==s.editor_view()
                    && s.shown==Some((s.session.session_id(),s.session.revision(),s.frame)){
                    break;
                }
                if s.adaptive_viewport.presented{s.adaptive_viewport.age_for_test();}
                assert!(release.elapsed()<Duration::from_secs(30),"parked exact Full never completed");
                std::thread::sleep(Duration::from_millis(8));
            }
            assert_eq!(s.profiler.camera_motion_snapshot().len(),snapshot.len(),"no released motion result may commit over parked Full");
            if closed_fixture.is_some(){
                assert!(s.profiler.capture.closed_authored_faces_for_test()>0,"parked camera did not restore authored closed relief");
                let d=s.preview_camera_document(s.session.document()).unwrap();
                if !s.viewport_layout {
                    let parked=render::at_time_gpu_preview_cancelable(&d,s.time(),1,&||false).unwrap().readback_image().unwrap();
                    let exact=render::at_time_gpu_cancelable(&d,s.time(),&||false).unwrap().readback_image().unwrap();
                    assert!(parked.pixels==exact.pixels,"parked exact camera and final closed geometry differ");
                }
            }
            assert_eq!(s.preview_cache.frame_count(),0);assert_eq!(s.preview_cache.adaptive_frame_count(),0);
            s.profiler.stop();
        }
        let receipt=serde_json::json!({"scope":"native viewport input events and actual preview worker / GPU texture commits; no OS pointer automation or swapchain timing",
            "dense_fixture":fixture.is_some(),"closed_relief_fixture":closed_fixture.is_some(),"simultaneous_playback":simultaneous,"cases":receipts});
        eprintln!("Camera motion native presentation: {}",receipt);
        if let Some(path)=std::env::var_os("AF_CAMERA_MOTION_RECEIPT"){
            std::fs::write(path,serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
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
            new_camera_and_explicit_pilot(&mut s);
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
    fn plume_pilot_advances_without_waiting_for_composition_cache(){
        let (tx,_)=mpsc::sync_channel(1);
        let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.authoring.views.enabled=true;
        new_camera_and_explicit_pilot(&mut s);
        let before=s.session.snapshot();
        s.toggle_cache_then_play();
        for frame in [1,2,19,6]{
            s.frame=frame;
            s.refresh_camera_pilot();
            assert!(s.playing);
            assert_eq!(s.cache_intent,preview::CacheIntent::Idle);
            assert_eq!(s.authoring.views.editor.pilot.as_ref().unwrap().frame,frame);
        }
        s.toggle_cache_then_play();
        assert!(!s.playing);
        assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    fn adaptive_pilot_transport_proxy_and_parked_refinement() {
        let (tx,requests)=mpsc::sync_channel(4);let (results,rx)=mpsc::sync_channel(4);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let ctx=egui::Context::default();
        s.ux.prefs.preview_divisor=1;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.authoring.views.enabled=true;new_camera_and_explicit_pilot(&mut s);
        let before=s.session.snapshot();
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"pilot test".into())};
        s.toggle_cache_then_play();
        assert!(s.playing);assert_eq!(s.cache_intent,preview::CacheIntent::Idle);
        for frame in [1,2,19,6] {
            s.frame=frame;s.refresh_camera_pilot();s.request_render(&ctx);
            let r=requests.try_recv().unwrap();assert_eq!(r.divisor,4);assert_eq!(r.frame,frame);
            results.send(ready(&r)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown.map(|x|x.2),Some(frame));
            assert_eq!(s.adaptive_viewport.stage,preview::AdaptiveStage::Proxy);
        }
        s.toggle_cache_then_play();assert!(!s.playing);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let half=requests.try_recv().unwrap();
        assert_eq!(half.divisor,2);assert_eq!(s.shown.map(|x|x.2),Some(6));
        results.send(ready(&half)).unwrap();s.request_render(&ctx);
        s.adaptive_viewport.age_for_test();s.request_render(&ctx);let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
        results.send(ready(&full)).unwrap();s.request_render(&ctx);
        assert_eq!(s.shown.map(|x|x.2),Some(6));assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    fn escape_cancels_pilot_gesture_without_document_changes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.authoring.views.enabled = true;
        new_camera_and_explicit_pilot(&mut s);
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
