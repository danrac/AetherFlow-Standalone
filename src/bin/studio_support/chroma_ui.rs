use super::*;
use aetherflow_headless::document::{Key, Track};
use aetherflow_headless::{effects, gpu_frame::GpuFrame};
struct Pending {
    session: u64,
    revision: u64,
    frame: i64,
    key: String,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    rx: mpsc::Receiver<Result<PendingResult, String>>,
}
enum PendingResult {
    Rendered(
        Arc<GpuFrame>,
        aetherflow_headless::gpu_display::GpuDisplayTexture,
    ),
    Picked(Option<[f64; 3]>),
}
#[derive(Default)]
pub struct State {
    pub open: bool,
    layer: String,
    effect: usize,
    mode: String,
    pick: bool,
    key: String,
    image: Option<Arc<GpuFrame>>,
    texture: Option<egui::TextureId>,
    display_key: Option<String>,
    pending: Option<Pending>,
    navigation: view_navigation::Navigation,
    drafts: std::collections::BTreeMap<String, (u64, f64)>,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
impl State {
    /// Invalidate the displayed frame as soon as any request identity changes.
    /// A newer render can fail; retaining the previous frame would let its
    /// pixels be sampled under the new revision's key.
    fn invalidate_for_request_key(&mut self, request_key: &str) -> bool {
        invalidate_request_key(
            &self.key,
            request_key,
            &mut self.pending,
            &mut self.image,
            &mut self.texture,
            &mut self.display_key,
        )
    }

    pub(super) fn clear_gpu_preview(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        clear_displayed_frame(&mut self.image, &mut self.texture, &mut self.display_key);
        self.key.clear();
    }
}

fn clear_displayed_frame<T>(
    source: &mut Option<T>,
    texture: &mut Option<egui::TextureId>,
    display_key: &mut Option<String>,
) {
    *source = None;
    *texture = None;
    *display_key = None;
}

fn invalidate_request_key<T>(
    current_key: &str,
    request_key: &str,
    pending: &mut Option<Pending>,
    source: &mut Option<T>,
    texture: &mut Option<egui::TextureId>,
    display_key: &mut Option<String>,
) -> bool {
    if current_key == request_key {
        return false;
    }
    if let Some(pending) = pending.take() {
        pending
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    clear_displayed_frame(source, texture, display_key);
    true
}
fn set_value(
    e: &mut aetherflow_headless::document::Effect,
    name: &str,
    value: f64,
    time: Time,
    key: bool,
) {
    if key || e.animation.contains_key(name) {
        let track = e.animation.entry(name.into()).or_insert(Track {
            property: name.into(),
            interpolation: "linear".into(),
            keys: vec![],
        });
        track.keys.retain(|k| k.time != time);
        track.keys.push(Key {
            time,
            value: serde_json::json!(value),
            tangents: None,
        });
        track.keys.sort_by(|a, b| a.time.compare(b.time));
    } else if name == "amount" {
        e.amount = value;
    } else {
        e.params.insert(name.into(), value);
    }
}
impl Studio {
    fn commit_chroma_pick(
        &mut self,
        mut document: aetherflow_headless::document::Document,
        rgb: [f64; 3],
    ) {
        let assigned_effect_ids = {
            let selected_layer = document
                .composition_mut()
                .layers
                .iter_mut()
                .find(|candidate| candidate.id == self.chroma.layer)
                .unwrap();
            let selected = &mut selected_layer.effects[self.chroma.effect];
            for (name, value) in ["screenR", "screenG", "screenB"].iter().zip(rgb) {
                set_value(selected, name, value, self.time(), false);
            }
            editor::ensure_effect_ids(selected_layer)
        };
        if assigned_effect_ids {
            editor::feature(&mut document, "effect-identities.v1");
        }
        self.replace_project(document);
        self.chroma.pick = false;
        self.chroma.key.clear();
        self.status = "Screen color sampled from the keyer's input".into();
    }

    pub(super) fn chroma_controls(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        index: usize,
        e: &mut aetherflow_headless::document::Effect,
        changed: &mut bool,
    ) {
        let luma = e.kind == "luma_key";
        let time = self.time();
        let evaluated = effects::animated(e, time);
        ui.horizontal(|ui| {
            if ui
                .button(if luma {
                    "Inspect matte"
                } else {
                    "Sample input / inspect matte"
                })
                .clicked()
            {
                self.chroma.open = true;
                self.chroma.layer = layer.id.clone();
                self.chroma.effect = index;
                self.chroma.pick = !luma;
                self.chroma.mode = "Refined matte".into();
                self.chroma.key.clear();
                self.ux.prefs.hidden_panels.remove("Chroma Key");
            }
            if ui.small_button("Reset").clicked() {
                *e = effects::default_effect(&e.kind);
                *changed = true;
            }
        });
        let mut despill_enabled = effects::parameter(&evaluated, "despill") > 0.;
        if !luma
            && ui
                .checkbox(&mut despill_enabled, "Enable despill")
                .changed()
        {
            set_value(
                e,
                "despill",
                if despill_enabled { 0.75 } else { 0. },
                time,
                false,
            );
            *changed = true;
        }
        let groups = if luma {
            vec![
                (
                    "Linear luminance",
                    vec!["lower", "upper", "softness", "invert"],
                ),
                ("Matte", vec!["black", "white", "gamma"]),
                ("Edges · input image pixels", vec!["grow", "feather"]),
                ("Mix", vec!["amount"]),
            ]
        } else {
            vec![
                ("Screen", vec!["similarity", "softness"]),
                ("Matte", vec!["black", "white", "gamma"]),
                ("Edges · input image pixels", vec!["grow", "feather"]),
                ("Despill", vec!["despill", "balance"]),
                ("Mix", vec!["amount"]),
            ]
        };
        let mut navigate = None;
        for (group, names) in groups {
            egui::CollapsingHeader::new(group)
                .default_open(true)
                .show(ui, |ui| {
                    if group == "Screen" {
                        navigate = super::workspace::effect_color_group_at_time(
                            ui,
                            e,
                            changed,
                            "Screen color",
                            ["screenR", "screenG", "screenB"],
                            time,
                            true,
                        )
                        .or(navigate);
                    }
                    for name in names {
                        let (_, label, _, min, max) = if name == "amount" {
                            ("amount", "Mix", 1., 0., 1.)
                        } else {
                            effects::parameters(&e.kind)
                                .into_iter()
                                .find(|p| p.0 == name)
                                .unwrap()
                        };
                        let draft_key = format!("{}:{index}:{name}", layer.id);
                        let current = if name == "amount" {
                            evaluated.amount
                        } else {
                            effects::parameter(&evaluated, name)
                        };
                        let mut value = self
                            .chroma
                            .drafts
                            .get(&draft_key)
                            .filter(|(rev, _)| *rev == self.session.revision())
                            .map_or(current, |(_, v)| *v);
                        let e = std::cell::RefCell::new(&mut *e);
                        let edited = std::cell::Cell::new(false);
                        let sampled = value;
                        icons::property_columns(
                            ui,
                            icons::PROPERTY_ANIMATION_GUTTER,
                            |ui| {
                                let mut e = e.borrow_mut();
                                let value = sampled;
                                let has = e
                                    .animation
                                    .get(name)
                                    .is_some_and(|t| t.keys.iter().any(|k| k.time == time));
                                if icons::animation_key(
                                    ui,
                                    icons::keyframe_icon(has),
                                    "Add / remove keyframe at playhead",
                                )
                                .clicked()
                                {
                                    if has {
                                        let t = e.animation.get_mut(name).unwrap();
                                        t.keys.retain(|k| k.time != time);
                                        if t.keys.is_empty() {
                                            e.animation.remove(name);
                                            set_value(&mut e, name, value, time, false);
                                        }
                                    } else {
                                        set_value(&mut e, name, value, time, true);
                                    }
                                    edited.set(true);
                                }
                            },
                            |ui, width| {
                                ui.add_sized(
                                    [width, icons::PROPERTY_ROW_HEIGHT],
                                    egui::Label::new(label).truncate(),
                                );
                            },
                            |ui| {
                                let mut e = e.borrow_mut();
                                let response = if name == "invert" {
                                    let mut enabled = value >= 0.5;
                                    let r = ui.checkbox(&mut enabled, "");
                                    if r.changed() {
                                        value = if enabled { 1. } else { 0. };
                                    }
                                    r
                                } else {
                                    ui.add(icons::Number::new(&mut value).range(min..=max).speed(
                                        if name == "grow" || name == "feather" {
                                            1.
                                        } else {
                                            0.01
                                        },
                                    ))
                                };
                                if response.changed() {
                                    self.chroma.drafts.insert(
                                        draft_key.clone(),
                                        (self.session.revision(), value),
                                    );
                                }
                                if (response.drag_stopped()
                                    || response.lost_focus()
                                    || (response.changed()
                                        && !response.dragged()
                                        && !response.has_focus()))
                                    && self.chroma.drafts.remove(&draft_key).is_some()
                                {
                                    set_value(&mut e, name, value, time, false);
                                    edited.set(true);
                                }
                            },
                        );
                        *changed |= edited.get();
                    }
                });
        }
        if let Some(time) = navigate {
            let document = self.session.snapshot().document;
            self.frame = super::workspace::effect_time_to_frame(&document, time);
            self.playing = false;
        }
    }
    pub(super) fn chroma_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let Some(layer) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == self.chroma.layer)
        else {
            if let Some(pending) = self.chroma.pending.take() {
                pending
                    .cancelled
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            clear_displayed_frame(
                &mut self.chroma.image,
                &mut self.chroma.texture,
                &mut self.chroma.display_key,
            );
            self.clear_chroma_preview_gpu();
            ui.label("Open Inspect matte from a Chroma Key or Luma Key effect.");
            return;
        };
        let Some(effect) = layer
            .effects
            .get(self.chroma.effect)
            .filter(|e| matches!(e.kind.as_str(), "chroma_key" | "luma_key"))
        else {
            if let Some(pending) = self.chroma.pending.take() {
                pending
                    .cancelled
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            clear_displayed_frame(
                &mut self.chroma.image,
                &mut self.chroma.texture,
                &mut self.chroma.display_key,
            );
            self.clear_chroma_preview_gpu();
            ui.label("Effect moved or removed. Reopen it from Effect Controls.");
            return;
        };
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            layer.id,
            self.chroma.effect,
            self.frame,
            self.chroma.mode,
            self.chroma.pick
        );
        if self.chroma.invalidate_for_request_key(&key) {
            self.clear_chroma_preview_gpu();
        }
        if let Some(pending) = self.chroma.pending.take() {
            match pending.rx.try_recv() {
                Ok(result) => {
                    let valid = pending.session == snap.session_id
                        && pending.revision == snap.revision
                        && pending.frame == self.frame
                        && pending.key == key
                        && self.gpu_device_lost.is_none()
                        && !pending.cancelled.load(std::sync::atomic::Ordering::Relaxed);
                    if valid {
                        match result {
                            Ok(PendingResult::Rendered(source, display)) => {
                                let completed_key = pending.key.clone();
                                match self.present_chroma_preview_gpu(Arc::new(display)) {
                                    Ok(texture) => {
                                        self.chroma.image = Some(source);
                                        self.chroma.texture = Some(texture);
                                        self.chroma.display_key = Some(completed_key);
                                    }
                                    Err(error) => self.status = error,
                                }
                            }
                            Ok(PendingResult::Picked(rgb)) => {
                                if let Some(rgb) = rgb {
                                    self.commit_chroma_pick(snap.document.clone(), rgb);
                                } else {
                                    self.status = "Cannot sample fully transparent input".into();
                                }
                            }
                            Err(error) => self.status = error,
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    self.chroma.pending = Some(pending);
                }
            }
        }
        if self.gpu_device_lost.is_none() && self.chroma.pending.is_none() && self.chroma.key != key
        {
            self.chroma.key = key.clone();
            let mut input = layer.clone();
            input.effects.truncate(self.chroma.effect);
            let document = snap.document.clone();
            let time = self.time();
            let (tx, rx) = mpsc::sync_channel(1);
            let repaint = ctx.clone();
            let effect = effects::animated(effect, time);
            let mode = self.chroma.mode.clone();
            let pick = self.chroma.pick;
            let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_cancelled = cancelled.clone();
            let render_key = self.chroma.key.clone();
            std::thread::spawn(move || {
                let is_cancelled = || worker_cancelled.load(std::sync::atomic::Ordering::Relaxed);
                let result =
                    render::effect_input_gpu_cancelable(&document, &input, time, 0, &is_cancelled)
                        .and_then(|source| {
                            let display = if pick {
                                source.clone()
                            } else {
                                aetherflow_headless::gpu_chroma_diagnostic::render(
                                    &source,
                                    &effect,
                                    &mode,
                                    &is_cancelled,
                                )?
                            };
                            aetherflow_headless::gpu_display::prepare_canvas_sized(
                                &display,
                                display.width(),
                                display.height(),
                                &is_cancelled,
                            )
                            .map(|display| PendingResult::Rendered(Arc::new(source), display))
                        })
                        .map_err(|error| error.to_string());
                let _ = tx.send(result);
                repaint.request_repaint();
            });
            self.chroma.pending = Some(Pending {
                session: snap.session_id,
                revision: snap.revision,
                frame: self.frame,
                key: render_key,
                cancelled,
                rx,
            });
        }
        ui.horizontal(|ui| {
            ui.label(&layer.name);
            if effect.kind == "chroma_key"
                && ui
                    .selectable_label(self.chroma.pick, "Eyedropper · 3×3")
                    .clicked()
            {
                self.chroma.pick = !self.chroma.pick;
                self.chroma.key.clear();
            }
            let bg=view_navigation::source_background(self.session.document(),None);
            view_navigation::backdrop_button(ui,&mut self.viewer_checker,bg);
            egui::ComboBox::from_id_salt("key-diagnostic")
                .selected_text(if self.chroma.mode.is_empty() {
                    "Final result"
                } else {
                    &self.chroma.mode
                })
                .show_ui(ui, |ui| {
                    for mode in ["Final result", "Raw matte", "Refined matte", "Despill"] {
                        if mode == "Despill" && effect.kind == "luma_key" {
                            continue;
                        }
                        if ui
                            .selectable_value(&mut self.chroma.mode, mode.into(), mode)
                            .changed()
                        {
                            self.chroma.key.clear();
                        }
                    }
                });
        });
        ui.small("Inspection is viewer-only. Exports always use the effect result. Sample this effect’s input, never the underlying composition.");
        let Some(input) = &self.chroma.image else {
            ui.spinner();
            return;
        };
        if self.chroma.display_key.as_deref() != Some(key.as_str()) {
            ui.spinner();
            return;
        }
        if self.chroma.texture.is_none() {
            ui.spinner();
            return;
        }
        ui.small("GPU-resident diagnostic · input/effect pixels stay on device");
        let (viewport, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::click(),
        );
        let navigating=self.chroma
            .navigation
            .interact_for(ui, viewport, alpha::Tool::Select,"chroma",view_navigation::HandTap::None);
        let texture = self.chroma.texture.unwrap();
        let size = Vec2::new(input.width() as f32, input.height() as f32);
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(
            viewport.center() + self.chroma.navigation.pan,
            size * fit * self.chroma.navigation.zoom,
        );
        let painter=ui.painter().with_clip_rect(viewport.intersect(ui.clip_rect()));
        view_navigation::paint_backdrop(&painter,target,view_navigation::backdrop(self.viewer_checker,view_navigation::source_background(self.session.document(),None)));
        painter.image(
                texture,
                target,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        if !navigating && self.gpu_device_lost.is_none()
            && self.chroma.pick
            && self.chroma.pending.is_none()
            && response.clicked()
        {
            if let Some(pos) = response
                .interact_pointer_pos()
                .filter(|p| target.contains(*p))
            {
                let xy = (pos - target.min) / target.size() * size;
                let x = (xy.x.floor() as i32).clamp(0, input.width() as i32 - 1) as u32;
                let y = (xy.y.floor() as i32).clamp(0, input.height() as i32 - 1) as u32;
                let source = input.clone();
                let key = self.chroma.key.clone();
                let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let worker_cancelled = cancelled.clone();
                let (tx, rx) = mpsc::sync_channel(1);
                let repaint = ctx.clone();
                std::thread::spawn(move || {
                    let check = || worker_cancelled.load(std::sync::atomic::Ordering::Relaxed);
                    let result =
                        aetherflow_headless::gpu_chroma_diagnostic::pick_3x3(&source, x, y, &check)
                            .map(PendingResult::Picked)
                            .map_err(|error| error.to_string());
                    let _ = tx.send(result);
                    repaint.request_repaint();
                });
                self.chroma.pending = Some(Pending {
                    session: snap.session_id,
                    revision: snap.revision,
                    frame: self.frame,
                    key,
                    cancelled,
                    rx,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_for(key: &str) -> (Pending, Arc<std::sync::atomic::AtomicBool>) {
        let (_, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        (
            Pending {
                session: 1,
                revision: 1,
                frame: 1,
                key: key.to_owned(),
                cancelled: cancelled.clone(),
                rx,
            },
            cancelled,
        )
    }

    #[test]
    fn every_request_identity_change_drops_old_display_before_render_failure() {
        let old_key = "session:1:revision:4:layer:A:effect:0:frame:10:mode:Final result:pick:false";
        let changed_keys = [
            "session:1:revision:5:layer:A:effect:0:frame:10:mode:Final result:pick:false",
            "session:1:revision:4:layer:A:effect:0:frame:11:mode:Final result:pick:false",
            "session:1:revision:4:layer:A:effect:0:frame:10:mode:Raw matte:pick:false",
            "session:1:revision:4:layer:A:effect:0:frame:10:mode:Final result:pick:true",
            "session:1:revision:4:layer:B:effect:0:frame:10:mode:Final result:pick:false",
        ];
        for next_key in changed_keys {
            let mut state = State::default();
            state.key = old_key.to_owned();
            state.display_key = Some(old_key.to_owned());
            state.texture = Some(egui::TextureId::User(7));
            let (pending, cancelled) = pending_for(old_key);
            state.pending = Some(pending);

            assert!(state.invalidate_for_request_key(next_key));
            // A failed replacement render leaves no visible texture/source to
            // sample or commit under the new ticket.
            assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
            assert!(state.pending.is_none());
            assert!(state.image.is_none());
            assert!(state.texture.is_none());
            assert!(state.display_key.is_none());
            assert_ne!(state.key, next_key);
        }

        // The actual source slot can be exercised without constructing a GPU
        // frame: the same clearing helper owns the production Option fields.
        let mut displayed_source = Some("old resident source");
        let mut native_texture = Some(egui::TextureId::User(11));
        let mut displayed_key = Some(old_key.to_owned());
        clear_displayed_frame(
            &mut displayed_source,
            &mut native_texture,
            &mut displayed_key,
        );
        assert!(displayed_source.is_none());
        assert!(native_texture.is_none());
        assert!(displayed_key.is_none());
    }

    #[test]
    fn request_change_without_pending_clears_existing_display_and_keeps_new_request_eligible() {
        let old_key = "session:1:revision:4:layer:A:effect:0:frame:10:mode:Final result:pick:false";
        let next_key =
            "session:1:revision:5:layer:A:effect:0:frame:10:mode:Final result:pick:false";
        let current_key = old_key.to_owned();
        let mut pending = None;
        let mut source = Some("old resident source");
        let mut texture = Some(egui::TextureId::User(12));
        let mut display_key = Some(old_key.to_owned());

        assert!(invalidate_request_key(
            &current_key,
            next_key,
            &mut pending,
            &mut source,
            &mut texture,
            &mut display_key,
        ));
        assert!(pending.is_none());
        assert!(source.is_none());
        assert!(texture.is_none());
        assert!(display_key.is_none());
        assert_ne!(
            current_key, next_key,
            "replacement request must remain eligible"
        );
        // Production assigns State.key only when it actually schedules the
        // replacement worker, after this invalidation has returned.
    }

    #[test]
    fn closing_or_dropping_state_cancels_pending_work() {
        let mut state = State::default();
        let (pending, cancelled) = pending_for("active");
        state.pending = Some(pending);
        state.clear_gpu_preview();
        assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));

        let mut state = State::default();
        let (pending, cancelled) = pending_for("active");
        state.pending = Some(pending);
        drop(state);
        assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn picker_commits_effect_input_color_once_and_undo_restores_it() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = s.session.snapshot().document;
        let id = s.selected.clone();
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .effects = vec![effects::default_effect("chroma_key")];
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        s.replace_project(doc);
        let snap = s.session.snapshot();
        s.chroma.layer = id.clone();
        s.chroma.effect = 0;
        s.chroma.pick = true;
        s.commit_chroma_pick(snap.document.clone(), [0., 0., 1.]);
        assert_eq!(s.session.revision(), snap.revision + 1);
        let after = s.session.snapshot().document;
        let e = &after
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .effects[0];
        assert!(effects::parameter(e, "screenG") < 1e-6);
        assert!((effects::parameter(e, "screenB") - 1.).abs() < 1e-6);
        assert!(e.id.is_some());
        assert!(after
            .required_features
            .iter()
            .any(|feature| feature == "effect-identities.v1"));
        assert!(!s.chroma.pick);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, snap.document);
    }
}
